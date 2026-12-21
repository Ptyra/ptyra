//! Text shaping for the native window, with Core Text (M35). The server never shapes:
//! it sends cells, and the window turns each row into glyphs here.

use std::collections::HashMap;
use std::ptr::NonNull;

use objc2_core_foundation::{
    CFArray, CFAttributedString, CFDictionary, CFIndex, CFNumber, CFRange, CFRetained, CFString,
    CFType, CGPoint, Type,
};
use objc2_core_text::{
    kCTFontAttributeName, kCTFontFeatureSettingsAttribute, kCTFontOpenTypeFeatureTag,
    kCTFontOpenTypeFeatureValue, kCTFontVariationAttribute, kCTFontVariationAxisDefaultValueKey,
    kCTFontVariationAxisIdentifierKey, CTFont, CTFontDescriptor, CTFontSymbolicTraits, CTLine,
    CTRun,
};

/// The font the window asks for: `PTYRA_FONT`, `PTYRA_FONT_SIZE`,
/// `PTYRA_FONT_FEATURES`, and `PTYRA_FONT_VARIATIONS`.
#[derive(Clone, Debug, PartialEq)]
pub struct FontSpec {
    /// `None` is the system monospaced font.
    pub family: Option<String>,
    pub size: f64,
    /// OpenType feature tags and values: `calt`, `ss01=1`, `-liga` for 0.
    pub features: Vec<(String, i64)>,
    /// Variable axes: `wght=600`.
    pub variations: Vec<(String, f64)>,
}

impl FontSpec {
    pub fn parse(family: Option<&str>, size: f64, features: &str, variations: &str) -> Self {
        let items = |list: &str| -> Vec<String> {
            list.split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_string)
                .collect()
        };
        let features = items(features)
            .into_iter()
            .filter_map(|item| match item.strip_prefix('-') {
                Some(tag) => Some((tag.to_string(), 0)),
                None => match item.split_once('=') {
                    Some((tag, value)) => {
                        Some((tag.trim().to_string(), value.trim().parse().ok()?))
                    }
                    None => Some((item, 1)),
                },
            })
            .filter(|(tag, _)| tag.len() == 4)
            .collect();
        let variations = items(variations)
            .into_iter()
            .filter_map(|item| {
                let (tag, value) = item.split_once('=')?;
                let tag = tag.trim();
                (tag.len() == 4).then_some((tag.to_string(), value.trim().parse().ok()?))
            })
            .collect();
        Self {
            family: family.filter(|name| !name.is_empty()).map(str::to_string),
            size: if size > 0.0 { size } else { 13.0 },
            features,
            variations,
        }
    }

    pub fn from_env() -> Self {
        let var = |key: &str| std::env::var(key).unwrap_or_default();
        let family = var("PTYRA_FONT");
        Self::parse(
            Some(family.as_str()),
            var("PTYRA_FONT_SIZE").parse().unwrap_or(13.0),
            &var("PTYRA_FONT_FEATURES"),
            &var("PTYRA_FONT_VARIATIONS"),
        )
    }
}

/// A Core Text font that may cross threads. Apple documents Core Text font objects
/// as safe to use from several threads at once, which the bindings do not encode.
#[derive(Clone, Debug)]
pub struct Font(pub CFRetained<CTFont>);

// SAFETY: CTFont is immutable and thread-safe (Core Text Programming Guide,
// "Core Text objects can be accessed from any thread").
unsafe impl Send for Font {}
// SAFETY: as above.
unsafe impl Sync for Font {}

impl std::ops::Deref for Font {
    type Target = CTFont;
    fn deref(&self) -> &CTFont {
        &self.0
    }
}

/// One glyph to draw. `col` is the first cell of its cluster, so a ligature over
/// several cells starts at its first one. `x` and `y` are its offset in points from
/// that cell's origin on the baseline.
#[derive(Clone, Debug)]
pub struct Glyph {
    pub col: u16,
    pub id: u16,
    /// The PostScript name of the font that supplied it, after fallback.
    pub font: std::sync::Arc<str>,
    /// A color glyph (emoji) keeps its own colors.
    pub color: bool,
    pub x: f64,
    pub y: f64,
    /// The glyph's advance in points, to center a narrow glyph in a wide cell.
    pub advance: f64,
    pub ct: Font,
}

pub struct Shaper {
    /// Regular, bold, italic, bold italic.
    fonts: [Font; 4],
    cell: (f64, f64),
    ascent: f64,
    /// Shaped words by style and text, with columns relative to the word's start.
    // ponytail: cleared when it passes WORD_CACHE entries; an LRU if that churns.
    words: std::sync::Mutex<WordCache>,
}

const WORD_CACHE: usize = 50_000;

/// Shaped words by style and text.
type WordCache = HashMap<(usize, String), std::sync::Arc<[Glyph]>>;

fn tag_number(tag: &str) -> i32 {
    tag.bytes()
        .fold(0i32, |acc, byte| (acc << 8) | i32::from(byte))
}

fn system_mono(size: f64) -> CFRetained<CTFont> {
    use objc2_app_kit::{NSFont, NSFontWeightRegular};
    let font = NSFont::monospacedSystemFontOfSize_weight(size, unsafe { NSFontWeightRegular });
    // NSFont and CTFont are toll-free bridged.
    let raw = objc2::rc::Retained::into_raw(font).cast::<CTFont>();
    unsafe { CFRetained::from_raw(NonNull::new(raw).expect("system font")) }
}

/// The spec's features (and, unless `features_only`, its variations) applied to `font`.
fn apply(font: &CTFont, spec: &FontSpec, features_only: bool) -> CFRetained<CTFont> {
    let mut keys: Vec<&CFString> = Vec::new();
    let mut values: Vec<CFRetained<CFType>> = Vec::new();
    if !spec.features.is_empty() {
        let settings: Vec<CFRetained<CFDictionary<CFString, CFType>>> = spec
            .features
            .iter()
            .map(|(tag, value)| {
                let tag = CFString::from_str(tag);
                let value = CFNumber::new_i64(*value);
                CFDictionary::from_slices(
                    unsafe { &[kCTFontOpenTypeFeatureTag, kCTFontOpenTypeFeatureValue] },
                    &[tag.as_ref(), value.as_ref()],
                )
            })
            .collect();
        let array = CFArray::from_retained_objects(&settings);
        keys.push(unsafe { kCTFontFeatureSettingsAttribute });
        values.push(unsafe { CFRetained::cast_unchecked(array) });
    }
    if !spec.variations.is_empty() && !features_only {
        let tags: Vec<CFRetained<CFNumber>> = spec
            .variations
            .iter()
            .map(|(tag, _)| CFNumber::new_i32(tag_number(tag)))
            .collect();
        let amounts: Vec<CFRetained<CFNumber>> = spec
            .variations
            .iter()
            .map(|(_, value)| CFNumber::new_f64(*value))
            .collect();
        let tags: Vec<&CFNumber> = tags.iter().map(|tag| &**tag).collect();
        let amounts: Vec<&CFNumber> = amounts.iter().map(|amount| &**amount).collect();
        let dict = CFDictionary::<CFNumber, CFNumber>::from_slices(&tags, &amounts);
        keys.push(unsafe { kCTFontVariationAttribute });
        values.push(unsafe { CFRetained::cast_unchecked(dict) });
    }
    if keys.is_empty() {
        return font.retain();
    }
    let values: Vec<&CFType> = values.iter().map(|value| &**value).collect();
    let attributes = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
    unsafe {
        let descriptor = CTFontDescriptor::with_attributes(attributes.as_opaque());
        font.copy_with_attributes(0.0, std::ptr::null(), Some(&descriptor))
    }
}

fn styled(base: &CTFont, spec: &FontSpec, traits: CTFontSymbolicTraits) -> CFRetained<CTFont> {
    let styled = unsafe { base.copy_with_symbolic_traits(0.0, std::ptr::null(), traits, traits) };
    match styled {
        Some(font) => apply(&font, spec, true),
        None => base.retain(),
    }
}

fn line(text: &str, font: &CTFont) -> CFRetained<CTLine> {
    let string = CFString::from_str(text);
    let attributes = CFDictionary::<CFString, CFType>::from_slices(
        unsafe { &[kCTFontAttributeName] },
        &[font.as_ref()],
    );
    unsafe {
        let attributed = CFAttributedString::new(None, Some(&string), Some(attributes.as_opaque()))
            .expect("attributed string");
        CTLine::with_attributed_string(&attributed)
    }
}

impl Shaper {
    pub fn new(spec: &FontSpec) -> Self {
        let base = match &spec.family {
            Some(family) => unsafe {
                CTFont::with_name(&CFString::from_str(family), spec.size, std::ptr::null())
            },
            None => system_mono(spec.size),
        };
        let regular = apply(&base, spec, false);
        let bold = styled(&regular, spec, CTFontSymbolicTraits::TraitBold);
        let italic = styled(&regular, spec, CTFontSymbolicTraits::TraitItalic);
        let bold_italic = styled(
            &regular,
            spec,
            CTFontSymbolicTraits::TraitBold | CTFontSymbolicTraits::TraitItalic,
        );
        let measure = line("M", &regular);
        let (mut ascent, mut descent, mut leading) = (0.0, 0.0, 0.0);
        let width = unsafe { measure.typographic_bounds(&mut ascent, &mut descent, &mut leading) };
        Self {
            fonts: [regular, bold, italic, bold_italic].map(Font),
            cell: (width, (ascent + descent + leading).ceil()),
            ascent,
            words: std::sync::Mutex::new(HashMap::new()),
        }
    }

    /// The cell size in points: the advance of `M`, and the line height.
    pub fn cell(&self) -> (f64, f64) {
        self.cell
    }

    /// From the top of a cell to its baseline, in points.
    pub fn ascent(&self) -> f64 {
        self.ascent
    }

    pub fn family(&self) -> String {
        unsafe { self.fonts[0].family_name() }.to_string()
    }

    /// The regular font's value on a variable axis, or `None` if it has no such axis.
    pub fn variation(&self, tag: &str) -> Option<f64> {
        let id = CFNumber::new_i32(tag_number(tag));
        let font = &self.fonts[0];
        if let Some(current) = unsafe { font.variation() } {
            let current: CFRetained<CFDictionary<CFNumber, CFNumber>> =
                unsafe { CFRetained::cast_unchecked(current) };
            if let Some(value) = current.get(&id) {
                return value.as_f64();
            }
        }
        let axes: CFRetained<CFArray<CFDictionary<CFString, CFNumber>>> =
            unsafe { CFRetained::cast_unchecked(font.variation_axes()?) };
        axes.iter().find_map(|axis| {
            let ident = axis.get(unsafe { kCTFontVariationAxisIdentifierKey })?;
            (ident.as_i64()? == i64::from(tag_number(tag))).then(|| {
                axis.get(unsafe { kCTFontVariationAxisDefaultValueKey })?
                    .as_f64()
            })?
        })
    }

    /// Shapes one row of cells of one style. `cells` holds each cell's text. The row
    /// is shaped word by word: a run of cells that are neither empty (a blank, or the
    /// tail of a wide glyph) nor whitespace. Text never joins across a gap, ligatures
    /// do not cross a space, and whitespace draws nothing. Each word is shaped once
    /// per style and then reused.
    pub fn shape(&self, cells: &[&str], bold: bool, italic: bool) -> Vec<Glyph> {
        let style = usize::from(bold) | usize::from(italic) << 1;
        let mut out = Vec::new();
        let mut start = 0;
        while start < cells.len() {
            let gap = |cell: &&str| cell.is_empty() || cell.chars().all(char::is_whitespace);
            if gap(&cells[start]) {
                start += 1;
                continue;
            }
            let end = cells[start..]
                .iter()
                .position(gap)
                .map_or(cells.len(), |len| start + len);
            let word = self.word(style, &cells[start..end]);
            let base = u16::try_from(start).unwrap_or(u16::MAX);
            out.extend(word.iter().map(|glyph| Glyph {
                col: glyph.col.saturating_add(base),
                ..glyph.clone()
            }));
            start = end;
        }
        out
    }

    fn word(&self, style: usize, cells: &[&str]) -> std::sync::Arc<[Glyph]> {
        // Cells are joined with a separator in the key, so "ab" in one cell and "a",
        // "b" in two are different words.
        let key = (style, cells.join("\u{1f}"));
        if let Some(found) = self.words.lock().expect("words").get(&key) {
            return found.clone();
        }
        let mut text = String::new();
        let mut cols: Vec<u16> = Vec::new();
        for (col, cell) in cells.iter().enumerate() {
            text.push_str(cell);
            let col = u16::try_from(col).unwrap_or(u16::MAX);
            cols.extend(std::iter::repeat_n(col, cell.encode_utf16().count()));
        }
        let mut glyphs = Vec::new();
        self.shape_segment(&text, &cols, &self.fonts[style], &mut glyphs);
        let glyphs: std::sync::Arc<[Glyph]> = glyphs.into();
        let mut words = self.words.lock().expect("words");
        if words.len() >= WORD_CACHE {
            words.clear();
        }
        words.insert(key, glyphs.clone());
        glyphs
    }

    fn shape_segment(&self, text: &str, cols: &[u16], font: &CTFont, out: &mut Vec<Glyph>) {
        if text.trim().is_empty() {
            return;
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        let line = line(text, font);
        let runs: CFRetained<CFArray<CTRun>> =
            unsafe { CFRetained::cast_unchecked(line.glyph_runs()) };
        for run in runs.iter() {
            let count = unsafe { run.glyph_count() };
            let Ok(len) = usize::try_from(count) else {
                continue;
            };
            if len == 0 {
                continue;
            }
            let mut glyphs = vec![0u16; len];
            let mut positions = vec![CGPoint::new(0.0, 0.0); len];
            let mut indices: Vec<CFIndex> = vec![0; len];
            let mut advances = vec![objc2_core_foundation::CGSize::new(0.0, 0.0); len];
            let all = CFRange::new(0, 0);
            unsafe {
                run.glyphs(all, NonNull::new(glyphs.as_mut_ptr()).expect("glyphs"));
                run.positions(
                    all,
                    NonNull::new(positions.as_mut_ptr()).expect("positions"),
                );
                run.string_indices(all, NonNull::new(indices.as_mut_ptr()).expect("indices"));
                run.advances(all, NonNull::new(advances.as_mut_ptr()).expect("advances"));
            }
            let attributes: CFRetained<CFDictionary<CFString, CFType>> =
                unsafe { CFRetained::cast_unchecked(run.attributes()) };
            let run_font = attributes
                .get(unsafe { kCTFontAttributeName })
                .and_then(|value| value.downcast::<CTFont>().ok())
                .unwrap_or_else(|| font.retain());
            let name: std::sync::Arc<str> =
                unsafe { run_font.post_script_name() }.to_string().into();
            let color = unsafe { run_font.symbolic_traits() }
                .contains(CTFontSymbolicTraits::TraitColorGlyphs);
            // The x of the first glyph of each cluster, so later ones keep their offset.
            let mut origins: HashMap<usize, f64> = HashMap::new();
            for index in 0..len {
                let Ok(unit) = usize::try_from(indices[index]) else {
                    continue;
                };
                let Some(&col) = cols.get(unit) else {
                    continue;
                };
                let origin = *origins.entry(unit).or_insert(positions[index].x);
                let source = char::decode_utf16(units[unit..].iter().copied())
                    .next()
                    .and_then(Result::ok);
                if source.is_some_and(char::is_whitespace) {
                    continue;
                }
                out.push(Glyph {
                    col,
                    id: glyphs[index],
                    font: name.clone(),
                    color,
                    x: positions[index].x - origin,
                    y: positions[index].y,
                    advance: advances[index].width,
                    ct: Font(run_font.clone()),
                });
            }
        }
    }
}
