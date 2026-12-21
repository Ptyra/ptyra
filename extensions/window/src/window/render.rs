//! The window's Metal renderer (M35). One instanced draw of quads per frame: cell
//! backgrounds, then glyphs from an atlas, then underlines and strikes, then the
//! cursor. Glyphs come from `ptyra_window` and are rasterized once into the atlas.

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::NonNull;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo};
use objc2_core_text::CTFontOrientation;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLClearColor, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue,
    MTLCreateSystemDefaultDevice, MTLDevice, MTLLibrary, MTLLoadAction, MTLOrigin, MTLPixelFormat,
    MTLPrimitiveType, MTLRegion, MTLRenderCommandEncoder, MTLRenderPassDescriptor,
    MTLRenderPipelineDescriptor, MTLRenderPipelineState, MTLResourceOptions, MTLSize,
    MTLStoreAction, MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
};
use ptyra::frame::{Color, WireCell};
use ptyra_window::{FontSpec, Glyph, Shaper};

const SHADER: &str = r"
#include <metal_stdlib>
using namespace metal;
struct Quad { float4 rect; float4 uv; float4 color; uint kind; uint pad0; uint pad1; uint pad2; };
struct Out { float4 pos [[position]]; float2 uv; float4 color; uint kind [[flat]]; };
vertex Out vs(uint vid [[vertex_id]], uint iid [[instance_id]],
              const device Quad *quads [[buffer(0)]], constant float2 &size [[buffer(1)]]) {
  Quad q = quads[iid];
  float2 corner = float2(vid & 1, vid >> 1);
  float2 p = q.rect.xy + corner * q.rect.zw;
  Out o;
  o.pos = float4(p.x / size.x * 2.0 - 1.0, 1.0 - p.y / size.y * 2.0, 0.0, 1.0);
  o.uv = mix(q.uv.xy, q.uv.zw, corner);
  o.color = q.color;
  o.kind = q.kind;
  return o;
}
fragment float4 fs(Out in [[stage_in]], texture2d<float> atlas [[texture(0)]]) {
  constexpr sampler s(filter::nearest);
  if (in.kind == 0) return float4(in.color.rgb * in.color.a, in.color.a);
  float4 t = atlas.sample(s, in.uv);
  if (in.kind == 1) return float4(in.color.rgb, 1.0) * (t.a * in.color.a);
  return t;
}
";

const ATLAS: usize = 2048;

/// One quad. `kind` 0 is a solid rectangle, 1 an alpha glyph tinted by `color`,
/// 2 a color glyph or image drawn as is.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Quad {
    rect: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
    kind: u32,
    pad: [u32; 3],
}

/// The default colors and the cursor, from `view.frame`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub fg: [f32; 3],
    pub bg: [f32; 3],
    /// Row, column, and whether the window has focus (a block or an outline).
    pub cursor: Option<(u16, u16, bool)>,
    /// The client's selection, first and last cell, row-major.
    pub selection: Option<((u16, u16), (u16, u16))>,
    /// Space between the view's edge and the grid, in points.
    pub pad: f64,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            fg: rgb(0xd8, 0xd8, 0xd8),
            bg: rgb(0x1c, 0x1c, 0x1c),
            cursor: None,
            selection: None,
            pad: 0.0,
        }
    }
}

pub fn rgb(red: u8, green: u8, blue: u8) -> [f32; 3] {
    [
        f32::from(red) / 255.0,
        f32::from(green) / 255.0,
        f32::from(blue) / 255.0,
    ]
}

/// `#rrggbb`.
pub fn hex(text: &str) -> Option<[f32; 3]> {
    let text = text.strip_prefix('#')?;
    let value = u32::from_str_radix(text, 16).ok()?;
    let [_, red, green, blue] = value.to_be_bytes();
    (text.len() == 6).then(|| rgb(red, green, blue))
}

#[derive(Clone, Copy)]
struct Slot {
    /// Pixel rect in the atlas.
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    /// From the pen position on the baseline to the bitmap's top left, in pixels.
    left: f32,
    top: f32,
    color: bool,
}

/// A shelf packer over one RGBA texture. When it is full it starts over.
struct Atlas {
    texture: Retained<ProtocolObject<dyn MTLTexture>>,
    slots: HashMap<(std::sync::Arc<str>, u16, u8), Option<Slot>>,
    shelf_x: u32,
    shelf_y: u32,
    shelf_h: u32,
}

pub struct Renderer {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pipeline: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    atlas: Atlas,
    shaper: Shaper,
    scale: f64,
    quads: Vec<Quad>,
    /// Per row: a key of its text and styles, and its glyphs per style.
    rows: Vec<(u64, [Vec<Glyph>; 4])>,
}

/// A row's text and bold and italic flags, hashed. Colors do not change shaping.
fn row_key(row: &[WireCell]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for cell in row {
        cell.text.hash(&mut hasher);
        (cell.attrs.bold, cell.attrs.italic).hash(&mut hasher);
    }
    hasher.finish()
}

/// Glyphs for each of the four styles present in `row`. Cells of other styles are
/// blanks in that pass.
fn shape_row(shaper: &Shaper, row: &[WireCell]) -> [Vec<Glyph>; 4] {
    std::array::from_fn(|style| {
        let (bold, italic) = (style & 1 != 0, style & 2 != 0);
        let mine = |cell: &WireCell| cell.attrs.bold == bold && cell.attrs.italic == italic;
        if !row.iter().any(|cell| mine(cell) && !cell.text.is_empty()) {
            return Vec::new();
        }
        let cells: Vec<&str> = row
            .iter()
            .map(|cell| if mine(cell) { cell.text.as_str() } else { "" })
            .collect();
        shaper.shape(&cells, bold, italic)
    })
}

impl Renderer {
    pub fn new(scale: f64) -> Option<Self> {
        let device = MTLCreateSystemDefaultDevice()?;
        let queue = device.newCommandQueue()?;
        let library = device
            .newLibraryWithSource_options_error(&NSString::from_str(SHADER), None)
            .map_err(|err| eprintln!("ptyra: shader: {err}"))
            .ok()?;
        let descriptor = MTLRenderPipelineDescriptor::new();
        descriptor.setVertexFunction(
            library
                .newFunctionWithName(&NSString::from_str("vs"))
                .as_deref(),
        );
        descriptor.setFragmentFunction(
            library
                .newFunctionWithName(&NSString::from_str("fs"))
                .as_deref(),
        );
        let attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
        attachment.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        attachment.setBlendingEnabled(true);
        attachment.setSourceRGBBlendFactor(MTLBlendFactor::One);
        attachment.setSourceAlphaBlendFactor(MTLBlendFactor::One);
        attachment.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
        attachment.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
        let pipeline = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|err| eprintln!("ptyra: pipeline: {err}"))
            .ok()?;
        let texture = new_texture(&device, ATLAS, ATLAS, MTLTextureUsage::ShaderRead)?;
        Some(Self {
            device,
            queue,
            pipeline,
            atlas: Atlas {
                texture,
                slots: HashMap::new(),
                shelf_x: 0,
                shelf_y: 0,
                shelf_h: 0,
            },
            shaper: Shaper::new(&FontSpec::from_env()),
            scale,
            quads: Vec::new(),
            rows: Vec::new(),
        })
    }

    pub fn device(&self) -> &ProtocolObject<dyn MTLDevice> {
        &self.device
    }

    /// The backing scale changed (the window moved to another display).
    pub fn set_scale(&mut self, scale: f64) {
        if (scale - self.scale).abs() > f64::EPSILON {
            self.scale = scale;
            self.atlas.slots.clear();
            self.atlas.shelf_x = 0;
            self.atlas.shelf_y = 0;
            self.atlas.shelf_h = 0;
        }
    }

    /// The cell size in pixels.
    pub fn cell_px(&self) -> (f32, f32) {
        let (width, height) = self.shaper.cell();
        (
            (width * self.scale).round() as f32,
            (height * self.scale).round() as f32,
        )
    }

    /// The cell size in points.
    pub fn cell_pt(&self) -> (f64, f64) {
        let (width, height) = self.cell_px();
        (
            f64::from(width) / self.scale,
            f64::from(height) / self.scale,
        )
    }

    /// Encodes one frame of `rows` into `target` and commits it. The caller may wait
    /// on the returned buffer or present a drawable with it first.
    pub fn draw(
        &mut self,
        target: &ProtocolObject<dyn MTLTexture>,
        rows: &[Vec<WireCell>],
        look: &Look,
    ) -> Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>> {
        self.build(rows, look);
        let size = [target.width() as f32, target.height() as f32];
        let pass = MTLRenderPassDescriptor::new();
        let color = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        color.setTexture(Some(target));
        color.setLoadAction(MTLLoadAction::Clear);
        color.setStoreAction(MTLStoreAction::Store);
        color.setClearColor(MTLClearColor {
            red: f64::from(look.bg[0]),
            green: f64::from(look.bg[1]),
            blue: f64::from(look.bg[2]),
            alpha: 1.0,
        });
        let commands = self.queue.commandBuffer()?;
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass)?;
        if !self.quads.is_empty() {
            let bytes = std::mem::size_of_val(self.quads.as_slice());
            let buffer = unsafe {
                self.device.newBufferWithBytes_length_options(
                    NonNull::new(self.quads.as_ptr().cast_mut().cast::<c_void>())?,
                    bytes,
                    MTLResourceOptions::StorageModeShared,
                )
            }?;
            encoder.setRenderPipelineState(&self.pipeline);
            unsafe {
                encoder.setVertexBuffer_offset_atIndex(Some(&buffer), 0, 0);
                encoder.setVertexBytes_length_atIndex(
                    NonNull::new(size.as_ptr().cast_mut().cast::<c_void>())?,
                    std::mem::size_of_val(&size),
                    1,
                );
                encoder.setFragmentTexture_atIndex(Some(&self.atlas.texture), 0);
                encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(
                    MTLPrimitiveType::TriangleStrip,
                    0,
                    4,
                    self.quads.len(),
                );
            }
        }
        encoder.endEncoding();
        Some(commands)
    }

    /// Shapes the rows whose text or style changed since the last frame, in parallel.
    /// A row that did not change keeps its glyphs.
    fn shape_rows(&mut self, rows: &[Vec<WireCell>]) {
        self.rows
            .resize_with(rows.len(), || (u64::MAX, Default::default()));
        let missed: Vec<(usize, u64)> = rows
            .iter()
            .enumerate()
            .map(|(y, row)| (y, row_key(row)))
            .filter(|(y, key)| self.rows[*y].0 != *key)
            .collect();
        if missed.is_empty() {
            return;
        }
        // Rows are taken one at a time from a shared counter, so faster cores take
        // more of them and an efficiency core does not set the frame time.
        let threads = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(missed.len());
        let next = std::sync::atomic::AtomicUsize::new(0);
        let shaper = &self.shaper;
        let (missed, next) = (&missed, &next);
        let shaped: Vec<(usize, u64, [Vec<Glyph>; 4])> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads)
                .map(|_| {
                    scope.spawn(move || {
                        ptyra::interactive();
                        let mut done = Vec::new();
                        loop {
                            let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(&(y, key)) = missed.get(at) else {
                                return done;
                            };
                            done.push((y, key, shape_row(shaper, &rows[y])));
                        }
                    })
                })
                .collect();
            workers
                .into_iter()
                .flat_map(|worker| worker.join().unwrap_or_default())
                .collect()
        });
        for (y, key, glyphs) in shaped {
            self.rows[y] = (key, glyphs);
        }
    }

    fn build(&mut self, rows: &[Vec<WireCell>], look: &Look) {
        self.shape_rows(rows);
        let shaped_rows = std::mem::take(&mut self.rows);
        self.quads.clear();
        let (cw, ch) = self.cell_px();
        let ascent = (self.shaper.ascent() * self.scale).round() as f32;
        let line = (self.scale as f32).round().max(1.0);
        let resolve = |color: Color, default: [f32; 3]| match color {
            Color::Default => default,
            Color::Rgb(red, green, blue) => rgb(red, green, blue),
            Color::Indexed(index) => xterm(index),
        };
        let mut decorations = Vec::new();
        let mut glyphs = Vec::new();
        for (y, row) in rows.iter().enumerate() {
            let top = y as f32 * ch;
            // Each cell's ink color, after inverse, dim, and the block cursor.
            let mut ink = Vec::with_capacity(row.len());
            for (x, cell) in row.iter().enumerate() {
                let mut fg = resolve(cell.fg, look.fg);
                let mut bg = resolve(cell.bg, look.bg);
                if cell.attrs.inverse {
                    std::mem::swap(&mut fg, &mut bg);
                }
                let here = (y as u16, x as u16);
                if look
                    .selection
                    .is_some_and(|(start, end)| start <= here && here <= end)
                {
                    // A selected cell takes a third of the foreground over its background.
                    bg = std::array::from_fn(|i| bg[i] * 0.67 + look.fg[i] * 0.33);
                }
                let cursor = look
                    .cursor
                    .filter(|(row, col, _)| usize::from(*row) == y && usize::from(*col) == x);
                if let Some((_, _, focused)) = cursor {
                    if focused {
                        (fg, bg) = (bg, look.fg);
                    } else {
                        let edge = [look.fg[0], look.fg[1], look.fg[2], 1.0];
                        let left = x as f32 * cw;
                        for rect in [
                            [left, top, cw, line],
                            [left, top + ch - line, cw, line],
                            [left, top, line, ch],
                            [left + cw - line, top, line, ch],
                        ] {
                            decorations.push(solid(rect, edge));
                        }
                    }
                }
                if bg != look.bg {
                    let width = if cell.width == 2 { 2.0 } else { 1.0 };
                    self.quads.push(solid(
                        [x as f32 * cw, top, cw * width, ch],
                        [bg[0], bg[1], bg[2], 1.0],
                    ));
                }
                let alpha = if cell.attrs.dim { 0.6 } else { 1.0 };
                let tint = [fg[0], fg[1], fg[2], alpha];
                if cell.underline.style != "none" {
                    let under = match cell.underline.color {
                        Color::Default => tint,
                        color => {
                            let [red, green, blue] = resolve(color, fg);
                            [red, green, blue, 1.0]
                        }
                    };
                    let base = top + ascent + line;
                    decorations.push(solid([x as f32 * cw, base, cw, line], under));
                    if cell.underline.style == "double" {
                        decorations
                            .push(solid([x as f32 * cw, base + 2.0 * line, cw, line], under));
                    }
                }
                if cell.attrs.strike {
                    decorations.push(solid(
                        [x as f32 * cw, top + (ch / 2.0).round(), cw, line],
                        tint,
                    ));
                }
                ink.push((tint, cell.attrs.hidden, cell.width));
            }
            for (style, shaped) in shaped_rows[y].1.iter().enumerate() {
                let style = style as u8;
                for glyph in shaped {
                    let Some(&(tint, hidden, width)) = ink.get(usize::from(glyph.col)) else {
                        continue;
                    };
                    if hidden {
                        continue;
                    }
                    let Some(slot) = self.slot(glyph, style) else {
                        continue;
                    };
                    // A glyph narrower than its wide cell (most CJK) sits in the middle.
                    let room = f32::from(width.max(1)) * cw - (glyph.advance * self.scale) as f32;
                    let center = if width == 2 && glyph.x == 0.0 {
                        (room / 2.0).max(0.0)
                    } else {
                        0.0
                    };
                    let pen_x = f32::from(glyph.col) * cw + (glyph.x * self.scale) as f32 + center;
                    let pen_y = top + ascent - (glyph.y * self.scale) as f32;
                    let atlas = ATLAS as f32;
                    glyphs.push(Quad {
                        rect: [
                            (pen_x + slot.left).round(),
                            (pen_y - slot.top).round(),
                            slot.w as f32,
                            slot.h as f32,
                        ],
                        uv: [
                            slot.x as f32 / atlas,
                            slot.y as f32 / atlas,
                            (slot.x + slot.w) as f32 / atlas,
                            (slot.y + slot.h) as f32 / atlas,
                        ],
                        color: tint,
                        kind: if slot.color { 2 } else { 1 },
                        pad: [0; 3],
                    });
                }
            }
        }
        self.rows = shaped_rows;
        self.quads.extend(glyphs);
        self.quads.extend(decorations);
        let pad = (look.pad * self.scale).round() as f32;
        for quad in &mut self.quads {
            quad.rect[0] += pad;
            quad.rect[1] += pad;
        }
    }

    /// The glyph's place in the atlas, rasterizing it the first time.
    fn slot(&mut self, glyph: &Glyph, style: u8) -> Option<Slot> {
        let key = (glyph.font.clone(), glyph.id, style);
        if let Some(slot) = self.atlas.slots.get(&key) {
            return *slot;
        }
        let slot = self.rasterize(glyph);
        self.atlas.slots.insert(key, slot);
        slot
    }

    fn rasterize(&mut self, glyph: &Glyph) -> Option<Slot> {
        let mut id = glyph.id;
        let mut bounds = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0));
        unsafe {
            glyph.ct.bounding_rects_for_glyphs(
                CTFontOrientation::Horizontal,
                NonNull::from(&mut id),
                &mut bounds,
                1,
            );
        }
        let scale = self.scale;
        let pad = 1.0;
        let x0 = (bounds.origin.x * scale).floor() - pad;
        let y0 = (bounds.origin.y * scale).floor() - pad;
        let x1 = ((bounds.origin.x + bounds.size.width) * scale).ceil() + pad;
        let y1 = ((bounds.origin.y + bounds.size.height) * scale).ceil() + pad;
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        if bounds.size.width <= 0.0 || w == 0 || h == 0 || w > ATLAS / 4 || h > ATLAS / 4 {
            return None;
        }
        let mut pixels = vec![0u8; w * h * 4];
        let space = CGColorSpace::new_device_rgb()?;
        let context = unsafe {
            CGBitmapContextCreate(
                pixels.as_mut_ptr().cast(),
                w,
                h,
                8,
                w * 4,
                Some(&space),
                CGImageAlphaInfo::PremultipliedLast.0,
            )
        }?;
        CGContext::set_allows_font_smoothing(Some(&context), false);
        CGContext::set_should_smooth_fonts(Some(&context), false);
        CGContext::set_rgb_fill_color(Some(&context), 1.0, 1.0, 1.0, 1.0);
        CGContext::translate_ctm(Some(&context), -x0, -y0);
        CGContext::scale_ctm(Some(&context), scale, scale);
        let mut origin = CGPoint::new(0.0, 0.0);
        unsafe {
            glyph.ct.draw_glyphs(
                NonNull::from(&mut id),
                NonNull::from(&mut origin),
                1,
                &context,
            );
        }
        drop(context);
        let (x, y) = self.place(w as u32, h as u32)?;
        let region = MTLRegion {
            origin: MTLOrigin {
                x: x as usize,
                y: y as usize,
                z: 0,
            },
            size: MTLSize {
                width: w,
                height: h,
                depth: 1,
            },
        };
        unsafe {
            self.atlas
                .texture
                .replaceRegion_mipmapLevel_withBytes_bytesPerRow(
                    region,
                    0,
                    NonNull::new(pixels.as_mut_ptr().cast::<c_void>())?,
                    w * 4,
                );
        }
        Some(Slot {
            x,
            y,
            w: w as u32,
            h: h as u32,
            left: x0 as f32,
            top: y1 as f32,
            color: glyph.color,
        })
    }

    /// A free spot of `w` by `h`. A full atlas starts over.
    // ponytail: starting over drops every glyph; an LRU of shelves if a screen of
    // many scripts ever churns.
    fn place(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        let size = ATLAS as u32;
        let atlas = &mut self.atlas;
        if atlas.shelf_x + w > size {
            atlas.shelf_y += atlas.shelf_h;
            atlas.shelf_x = 0;
            atlas.shelf_h = 0;
        }
        if atlas.shelf_y + h > size {
            atlas.slots.clear();
            atlas.shelf_x = 0;
            atlas.shelf_y = 0;
            atlas.shelf_h = 0;
        }
        let spot = (atlas.shelf_x, atlas.shelf_y);
        atlas.shelf_x += w;
        atlas.shelf_h = atlas.shelf_h.max(h);
        Some(spot)
    }
}

fn solid(rect: [f32; 4], color: [f32; 4]) -> Quad {
    Quad {
        rect,
        color,
        ..Quad::default()
    }
}

pub fn new_texture(
    device: &ProtocolObject<dyn MTLDevice>,
    width: usize,
    height: usize,
    usage: MTLTextureUsage,
) -> Option<Retained<ProtocolObject<dyn MTLTexture>>> {
    let descriptor = unsafe {
        MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
            if usage.contains(MTLTextureUsage::RenderTarget) {
                MTLPixelFormat::BGRA8Unorm
            } else {
                MTLPixelFormat::RGBA8Unorm
            },
            width,
            height,
            false,
        )
    };
    descriptor.setUsage(usage);
    device.newTextureWithDescriptor(&descriptor)
}

/// The xterm 256-color palette, for an index the server left unresolved.
fn xterm(index: u8) -> [f32; 3] {
    const BASE: [(u8, u8, u8); 16] = [
        (0, 0, 0),
        (205, 0, 0),
        (0, 205, 0),
        (205, 205, 0),
        (0, 0, 238),
        (205, 0, 205),
        (0, 205, 205),
        (229, 229, 229),
        (127, 127, 127),
        (255, 0, 0),
        (0, 255, 0),
        (255, 255, 0),
        (92, 92, 255),
        (255, 0, 255),
        (0, 255, 255),
        (255, 255, 255),
    ];
    match index {
        0..=15 => {
            let (red, green, blue) = BASE[usize::from(index)];
            rgb(red, green, blue)
        }
        16..=231 => {
            let n = index - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            rgb(level(n / 36), level(n / 6 % 6), level(n % 6))
        }
        _ => {
            let gray = 8 + (index - 232) * 10;
            rgb(gray, gray, gray)
        }
    }
}

/// `ptyra window --bench N`: N full redraws of a 200x60 grid of changing text
/// and colors into an offscreen texture, waiting for the GPU after each. Prints
/// `frames N p50 X p99 Y` in milliseconds.
pub fn bench(frames: usize) -> std::process::ExitCode {
    ptyra::interactive(); // as the window's main thread is
    let Some(mut renderer) = Renderer::new(2.0) else {
        eprintln!("ptyra: no Metal device");
        return std::process::ExitCode::from(2);
    };
    let (cw, ch) = renderer.cell_px();
    let (cols, rows) = (200usize, 60usize);
    let Some(target) = new_texture(
        renderer.device(),
        (cw * cols as f32) as usize,
        (ch * rows as f32) as usize,
        MTLTextureUsage::RenderTarget,
    ) else {
        eprintln!("ptyra: no render target");
        return std::process::ExitCode::from(2);
    };
    let words = [
        "fn", "let", "=>", "->", "build", "ok", "漢字", "😀", "0x1f", "error",
    ];
    let mut times = Vec::with_capacity(frames);
    let look = Look {
        cursor: Some((10, 10, true)),
        ..Look::default()
    };
    for frame in 0..frames {
        let grid: Vec<Vec<WireCell>> = (0..rows)
            .map(|row| {
                let mut cells = Vec::with_capacity(cols);
                let mut n = frame * 7 + row * 13;
                // A token never seen before, as a timestamp or a counter would be, so
                // each row needs a real shaping pass every frame.
                let fresh = format!("t{}", frame * rows + row);
                while cells.len() < cols {
                    let word = if cells.is_empty() {
                        fresh.as_str()
                    } else {
                        words[n % words.len()]
                    };
                    let color = Color::Rgb((n * 37) as u8, (n * 91) as u8, (n * 53) as u8);
                    for ch in word.chars() {
                        let wide = matches!(ch, '漢' | '字' | '😀');
                        let mut cell = WireCell::new(&ch.to_string(), if wide { 2 } else { 1 });
                        cell.fg = color;
                        cell.attrs.bold = n % 5 == 0;
                        if n % 11 == 0 {
                            cell.bg = Color::Indexed((n % 256) as u8);
                        }
                        cells.push(cell);
                        if wide {
                            cells.push(WireCell::new("", 0));
                        }
                    }
                    cells.push(WireCell::new("", 1));
                    n += 1;
                }
                cells.truncate(cols);
                cells
            })
            .collect();
        let start = std::time::Instant::now();
        if let Some(commands) = renderer.draw(&target, &grid, &look) {
            commands.commit();
            commands.waitUntilCompleted();
        }
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    // The first frames fill the atlas. Steady state is what a person scrolls through.
    let warm: Vec<f64> = times.iter().skip(times.len().min(5)).copied().collect();
    let mut sorted = if warm.is_empty() { times.clone() } else { warm };
    sorted.sort_by(f64::total_cmp);
    let at = |q: f64| sorted[((sorted.len() as f64 - 1.0) * q).round() as usize];
    println!("frames {frames} p50 {:.2} p99 {:.2}", at(0.5), at(0.99));
    std::process::ExitCode::SUCCESS
}
