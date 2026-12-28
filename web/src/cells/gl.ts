import type { Cell, Color, Screen } from "../source.ts";
import { AtlasPacker, ATLAS_SIZE, fillCellText, type PackedSlot } from "./atlas.ts";
import { cursorRects, defaultLook, type Metrics } from "./render.ts";

const VERT = `#version 300 es
precision highp float;
uniform vec2 u_screen;
layout(location=0) in vec4 a_rect;
layout(location=1) in vec4 a_uv;
layout(location=2) in vec4 a_color;
layout(location=3) in float a_kind;
out vec2 v_uv;
out vec4 v_color;
out float v_kind;
void main() {
  vec2 corners[6] = vec2[](vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0));
  vec2 c = corners[gl_VertexID];
  vec2 pos = a_rect.xy + c * a_rect.zw;
  gl_Position = vec4(pos.x / u_screen.x * 2.0 - 1.0, 1.0 - pos.y / u_screen.y * 2.0, 0.0, 1.0);
  v_uv = a_uv.xy + c * a_uv.zw;
  v_color = a_color;
  v_kind = a_kind;
}
`;

const FRAG = `#version 300 es
precision mediump float;
uniform sampler2D u_atlas;
in vec2 v_uv;
in vec4 v_color;
in float v_kind;
out vec4 frag;
void main() {
  if (v_kind < 0.5) {
    frag = v_color;
    return;
  }
  vec4 tex = texture(u_atlas, v_uv);
  if (v_kind > 1.5) {
    frag = tex;
  } else {
    frag = vec4(v_color.rgb, v_color.a * tex.a);
  }
}
`;

const STRIDE = 13;
const KIND_SOLID = 0;
const KIND_GLYPH = 1;
const KIND_COLOR = 2;
const XTERM = new Uint32Array(256);

function packRgb(r: number, g: number, b: number): number {
  return (r << 16) | (g << 8) | b;
}

function fillXterm(): void {
  for (let i = 0; i < 16; i += 1) {
    const base = [
      [0, 0, 0],
      [205, 0, 0],
      [0, 205, 0],
      [205, 205, 0],
      [0, 0, 238],
      [205, 0, 205],
      [0, 205, 205],
      [229, 229, 229],
      [127, 127, 127],
      [255, 0, 0],
      [0, 255, 0],
      [255, 255, 0],
      [92, 92, 255],
      [255, 0, 255],
      [0, 255, 255],
      [255, 255, 255],
    ][i]!;
    XTERM[i] = packRgb(base[0]!, base[1]!, base[2]!);
  }
  for (let i = 16; i <= 231; i += 1) {
    const n = i - 16;
    const level = (v: number) => (v === 0 ? 0 : 55 + v * 40);
    XTERM[i] = packRgb(level(Math.floor(n / 36)), level(Math.floor(n / 6) % 6), level(n % 6));
  }
  for (let i = 232; i < 256; i += 1) {
    const gray = 8 + (i - 232) * 10;
    XTERM[i] = packRgb(gray, gray, gray);
  }
}
fillXterm();

function resolvePacked(color: Color, palette: Screen["palette"], fallback: number): number {
  if (color.kind === "rgb") {
    return packRgb(color.r, color.g, color.b);
  }
  if (color.kind === "indexed") {
    const entry = palette[color.index];
    if (entry) {
      return packRgb(entry[0], entry[1], entry[2]);
    }
    return XTERM[color.index] ?? fallback;
  }
  return fallback;
}

function cellColors(
  cell: Cell,
  palette: Screen["palette"],
  fg: number,
  bg: number,
): { fg: number; bg: number } {
  let outFg = resolvePacked(cell.fg, palette, fg);
  let outBg = resolvePacked(cell.bg, palette, bg);
  if (cell.attrs.inverse) {
    const swap = outFg;
    outFg = outBg;
    outBg = swap;
  }
  packedScratch.fg = outFg;
  packedScratch.bg = outBg;
  return packedScratch;
}

const packedScratch = { fg: 0, bg: 0 };

function compile(gl: WebGL2RenderingContext, type: number, source: string): WebGLShader {
  const shader = gl.createShader(type);
  if (!shader) {
    throw new Error("shader");
  }
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    throw new Error(gl.getShaderInfoLog(shader) ?? "compile");
  }
  return shader;
}

function fontAtScale(font: string, scale: number): string {
  if (scale === 1) {
    return font;
  }
  return font.replace(/(\d+(?:\.\d+)?)px/, (_match, size: string) => `${Number(size) * scale}px`);
}

export function webgl2Available(): boolean {
  try {
    const probe = document.createElement("canvas");
    return probe.getContext("webgl2") !== null;
  } catch {
    return false;
  }
}

export class GlPainter {
  readonly canvas: HTMLCanvasElement;
  private readonly gl: WebGL2RenderingContext;
  private readonly atlas: HTMLCanvasElement;
  private readonly atlasCtx: CanvasRenderingContext2D;
  private readonly texture: WebGLTexture;
  private readonly packer = new AtlasPacker();
  private readonly vao: WebGLVertexArrayObject;
  private readonly buffer: WebGLBuffer;
  private readonly uScreen: WebGLUniformLocation;
  private data = new Float32Array(STRIDE * 4096);
  private n = 0;
  private dirtyAtlas = true;
  private atlasDirtyX0 = ATLAS_SIZE;
  private atlasDirtyY0 = ATLAS_SIZE;
  private atlasDirtyX1 = 0;
  private atlasDirtyY1 = 0;
  private dpr = 1;
  private cacheDpr = 0;
  private readonly glyphCache = new Map<string, Map<string, PackedSlot>>();
  private fontBase = "";
  private fontBold = "";
  private fontItalic = "";
  private fontBoth = "";

  constructor(canvas: HTMLCanvasElement) {
    const gl = canvas.getContext("webgl2", {
      alpha: false,
      antialias: false,
      depth: false,
      stencil: false,
      premultipliedAlpha: false,
      preserveDrawingBuffer: true,
    });
    if (!gl) {
      throw new Error("webgl2");
    }
    this.canvas = canvas;
    this.gl = gl;
    this.atlas = document.createElement("canvas");
    this.atlas.width = ATLAS_SIZE;
    this.atlas.height = ATLAS_SIZE;
    const atlasCtx = this.atlas.getContext("2d", { willReadFrequently: true });
    if (!atlasCtx) {
      throw new Error("atlas 2d");
    }
    this.atlasCtx = atlasCtx;
    const program = gl.createProgram();
    if (!program) {
      throw new Error("program");
    }
    gl.attachShader(program, compile(gl, gl.VERTEX_SHADER, VERT));
    gl.attachShader(program, compile(gl, gl.FRAGMENT_SHADER, FRAG));
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      throw new Error(gl.getProgramInfoLog(program) ?? "link");
    }
    gl.useProgram(program);
    const uScreen = gl.getUniformLocation(program, "u_screen");
    const uAtlas = gl.getUniformLocation(program, "u_atlas");
    if (!uScreen || !uAtlas) {
      throw new Error("uniforms");
    }
    this.uScreen = uScreen;
    gl.uniform1i(uAtlas, 0);
    const texture = gl.createTexture();
    const buffer = gl.createBuffer();
    const vao = gl.createVertexArray();
    if (!texture || !buffer || !vao) {
      throw new Error("gpu objects");
    }
    this.texture = texture;
    this.buffer = buffer;
    this.vao = vao;
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    const bytes = STRIDE * 4;
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 4, gl.FLOAT, false, bytes, 0);
    gl.vertexAttribDivisor(0, 1);
    gl.enableVertexAttribArray(1);
    gl.vertexAttribPointer(1, 4, gl.FLOAT, false, bytes, 16);
    gl.vertexAttribDivisor(1, 1);
    gl.enableVertexAttribArray(2);
    gl.vertexAttribPointer(2, 4, gl.FLOAT, false, bytes, 32);
    gl.vertexAttribDivisor(2, 1);
    gl.enableVertexAttribArray(3);
    gl.vertexAttribPointer(3, 1, gl.FLOAT, false, bytes, 48);
    gl.vertexAttribDivisor(3, 1);
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
    gl.disable(gl.DEPTH_TEST);
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, ATLAS_SIZE, ATLAS_SIZE, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
  }

  resize(cssW: number, cssH: number, dpr: number): boolean {
    const backW = Math.max(1, Math.round(cssW * dpr));
    const backH = Math.max(1, Math.round(cssH * dpr));
    const changed = this.canvas.width !== backW || this.canvas.height !== backH || this.dpr !== dpr;
    this.dpr = dpr;
    if (this.canvas.width !== backW || this.canvas.height !== backH) {
      this.canvas.width = backW;
      this.canvas.height = backH;
    }
    this.gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    return changed;
  }

  paint(screen: Screen, metrics: Metrics, rows: number[] | null): void {
    const gl = this.gl;
    const dpr = this.dpr;
    const look = defaultLook(screen.palette);
    const fg = packRgb(look.fg[0], look.fg[1], look.fg[2]);
    const bg = packRgb(look.bg[0], look.bg[1], look.bg[2]);
    const cols = colsOf(screen);
    const cellW = metrics.cellW * dpr;
    const cellH = metrics.cellH * dpr;
    const limit = cols * cellW;
    this.fontsFor(metrics.font);
    if (this.cacheDpr !== dpr) {
      this.glyphCache.clear();
      this.cacheDpr = dpr;
    }
    if (this.packer.beginFrame()) {
      this.glyphCache.clear();
      this.atlasCtx.clearRect(0, 0, ATLAS_SIZE, ATLAS_SIZE);
      this.dirtyAtlas = true;
      this.atlasDirtyX0 = 0;
      this.atlasDirtyY0 = 0;
      this.atlasDirtyX1 = ATLAS_SIZE;
      this.atlasDirtyY1 = ATLAS_SIZE;
      rows = null;
    }
    this.n = 0;
    const full = rows === null;
    const rowList = full ? null : rows;
    const rowCount = screen.rows.length;
    if (full) {
      gl.disable(gl.SCISSOR_TEST);
      gl.clearColor(((bg >> 16) & 255) / 255, ((bg >> 8) & 255) / 255, (bg & 255) / 255, 1);
      gl.clear(gl.COLOR_BUFFER_BIT);
      for (let y = 0; y < rowCount; y += 1) {
        this.paintRow(screen, y, metrics, fg, bg, cols, cellW, cellH, limit, dpr);
      }
    } else if (rowList) {
      gl.enable(gl.SCISSOR_TEST);
      for (const y of rowList) {
        const top = Math.round(y * cellH);
        const height = Math.round(cellH);
        const scissorY = this.canvas.height - (top + height);
        gl.scissor(0, Math.max(0, scissorY), this.canvas.width, height);
        gl.clearColor(((bg >> 16) & 255) / 255, ((bg >> 8) & 255) / 255, (bg & 255) / 255, 1);
        gl.clear(gl.COLOR_BUFFER_BIT);
        this.n = 0;
        this.paintRow(screen, y, metrics, fg, bg, cols, cellW, cellH, limit, dpr);
        this.flush();
      }
      gl.disable(gl.SCISSOR_TEST);
      this.packer.endFrame();
      return;
    }
    this.flush();
    this.packer.endFrame();
  }

  private paintRow(
    screen: Screen,
    y: number,
    metrics: Metrics,
    fg: number,
    bg: number,
    cols: number,
    cellW: number,
    cellH: number,
    limit: number,
    dpr: number,
  ): void {
    const row = screen.rows[y];
    if (!row) {
      return;
    }
    const top = y * cellH;
    let col = 0;
    while (col < row.length) {
      const start = col;
      const runBg = cellColors(row[col]!, screen.palette, fg, bg).bg;
      col += 1;
      if (row[start]!.width === 2 && col < row.length && row[col]!.width === 0) {
        col += 1;
      }
      while (col < row.length && cellColors(row[col]!, screen.palette, fg, bg).bg === runBg) {
        if (row[col]!.width === 2 && col + 1 < row.length && row[col + 1]!.width === 0) {
          col += 2;
        } else {
          col += 1;
        }
      }
      const x = start * cellW;
      if (x >= limit) {
        break;
      }
      const width = Math.min(col, cols) * cellW - x;
      if (width > 0) {
        this.solid(x, top, Math.min(width, limit - x), cellH, runBg, 1);
      }
    }

    for (let i = 0; i < row.length; i += 1) {
      const cell = row[i]!;
      if (cell.width === 0) {
        continue;
      }
      const x = i * cellW;
      if (x >= limit) {
        break;
      }
      const ink = cellColors(cell, screen.palette, fg, bg);
      const inkFg = ink.fg;
      const span = Math.min(cell.width, cols - i) * cellW;
      const clipped = Math.min(span, limit - x);
      if (!cell.attrs.hidden && cell.text !== "") {
        const font = this.fontOf(cell);
        const slot = this.slot(cell.text, font, metrics.cellW, metrics.cellH, dpr);
        if (slot) {
          this.glyph(
            x,
            top,
            slot.w,
            slot.h,
            slot.x / ATLAS_SIZE,
            slot.y / ATLAS_SIZE,
            slot.w / ATLAS_SIZE,
            slot.h / ATLAS_SIZE,
            inkFg,
            cell.attrs.dim ? 0.6 : 1,
            slot.color ? KIND_COLOR : KIND_GLYPH,
          );
        }
      }
      if (cell.attrs.strike && clipped > 0) {
        this.solid(x, top + Math.round(cellH / 2), clipped, Math.max(1, dpr), inkFg, cell.attrs.dim ? 0.6 : 1);
      }
      if (cell.underline.style !== "none" && clipped > 0) {
        const under = cell.underline.color ? resolvePacked(cell.underline.color, screen.palette, inkFg) : inkFg;
        this.underline(cell, x, top, clipped, cellH, dpr, under);
      }
    }

    const cursor = screen.cursor;
    if (cursor?.visible && cursor.row === y) {
      const x = cursor.col * cellW;
      if (x < limit) {
        const cursorLook = defaultLook(screen.palette).cursor;
        const cursorFg = packRgb(cursorLook[0], cursorLook[1], cursorLook[2]);
        for (const rect of cursorRects(cursor.shape, x, top, Math.min(cellW, limit - x), cellH, Math.max(1, dpr))) {
          this.solid(...rect, cursorFg, 1);
        }
      }
    }
  }

  private fontsFor(base: string): void {
    if (this.fontBase === base) {
      return;
    }
    this.fontBase = base;
    this.fontBold = `bold ${base}`;
    this.fontItalic = `italic ${base}`;
    this.fontBoth = `italic bold ${base}`;
  }

  private fontOf(cell: Cell): string {
    if (cell.attrs.italic && cell.attrs.bold) {
      return this.fontBoth;
    }
    if (cell.attrs.italic) {
      return this.fontItalic;
    }
    if (cell.attrs.bold) {
      return this.fontBold;
    }
    return this.fontBase;
  }

  private underline(
    cell: Cell,
    x: number,
    y: number,
    width: number,
    cellH: number,
    dpr: number,
    color: number,
  ): void {
    const t = Math.max(1, dpr);
    const base = y + cellH - 2 * dpr;
    if (cell.underline.style === "double") {
      this.solid(x, base - 2 * dpr, width, t, color, 1);
      this.solid(x, base, width, t, color, 1);
      return;
    }
    if (cell.underline.style === "dotted" || cell.underline.style === "dashed") {
      const on = cell.underline.style === "dotted" ? dpr : 4 * dpr;
      const off = cell.underline.style === "dotted" ? 2 * dpr : 2 * dpr;
      for (let px = 0; px < width; px += on + off) {
        this.solid(x + px, base, Math.min(on, width - px), t, color, 1);
      }
      return;
    }
    if (cell.underline.style === "curly") {
      for (let px = 0; px < width; px += 2 * dpr) {
        const oy = px % (4 * dpr) < 2 * dpr ? dpr : -dpr;
        this.solid(x + px, base + oy, Math.min(2 * dpr, width - px), t, color, 1);
      }
      return;
    }
    this.solid(x, base, width, t, color, 1);
  }

  private slot(text: string, font: string, cellW: number, cellH: number, dpr: number) {
    const scale = dpr > 0 ? dpr : 1;
    let byText = this.glyphCache.get(font);
    if (!byText) {
      byText = new Map();
      this.glyphCache.set(font, byText);
    }
    const cached = byText.get(text);
    if (cached) {
      return cached;
    }
    const key = `${scale}\0${font}\0${text}`;
    const hit = this.packer.lookup(key);
    if (hit) {
      byText.set(text, hit);
      return hit;
    }
    const ctx = this.atlasCtx;
    const deviceFont = fontAtScale(font, scale);
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.font = deviceFont;
    ctx.textAlign = "left";
    const measured = Math.ceil(ctx.measureText(text).width);
    const cellDeviceW = Math.max(1, Math.round(cellW * scale));
    const cellDeviceH = Math.max(1, Math.round(cellH * scale));
    const w = Math.max(1, Math.min(ATLAS_SIZE, Math.max(measured, cellDeviceW)));
    const h = Math.max(1, cellDeviceH);
    const placed = this.packer.place(key, w, h);
    if (!placed) {
      return null;
    }
    ctx.clearRect(placed.x, placed.y, w, h);
    ctx.fillStyle = "#ffffff";
    ctx.font = deviceFont;
    fillCellText(ctx, text, placed.x, placed.y, w, h);
    const pixels = ctx.getImageData(placed.x, placed.y, w, h).data;
    let color = false;
    for (let i = 0; i < pixels.length; i += 4) {
      const a = pixels[i + 3]!;
      if (a === 0) {
        continue;
      }
      if (pixels[i] !== pixels[i + 1] || pixels[i + 1] !== pixels[i + 2]) {
        color = true;
        break;
      }
    }
    placed.color = color;
    byText.set(text, placed);
    this.dirtyAtlas = true;
    this.atlasDirtyX0 = Math.min(this.atlasDirtyX0, placed.x);
    this.atlasDirtyY0 = Math.min(this.atlasDirtyY0, placed.y);
    this.atlasDirtyX1 = Math.max(this.atlasDirtyX1, placed.x + w);
    this.atlasDirtyY1 = Math.max(this.atlasDirtyY1, placed.y + h);
    return placed;
  }

  private solid(x: number, y: number, w: number, h: number, color: number, a: number): void {
    this.push(x, y, w, h, 0, 0, 0, 0, ((color >> 16) & 255) / 255, ((color >> 8) & 255) / 255, (color & 255) / 255, a, KIND_SOLID);
  }

  private glyph(
    x: number,
    y: number,
    w: number,
    h: number,
    u: number,
    v: number,
    uw: number,
    vh: number,
    color: number,
    a: number,
    kind: number,
  ): void {
    this.push(x, y, w, h, u, v, uw, vh, ((color >> 16) & 255) / 255, ((color >> 8) & 255) / 255, (color & 255) / 255, a, kind);
  }

  private push(
    x: number,
    y: number,
    w: number,
    h: number,
    u: number,
    v: number,
    uw: number,
    vh: number,
    r: number,
    g: number,
    b: number,
    a: number,
    kind: number,
  ): void {
    const need = (this.n + 1) * STRIDE;
    if (need > this.data.length) {
      const next = new Float32Array(this.data.length * 2);
      next.set(this.data);
      this.data = next;
    }
    const o = this.n * STRIDE;
    const d = this.data;
    d[o] = x;
    d[o + 1] = y;
    d[o + 2] = w;
    d[o + 3] = h;
    d[o + 4] = u;
    d[o + 5] = v;
    d[o + 6] = uw;
    d[o + 7] = vh;
    d[o + 8] = r;
    d[o + 9] = g;
    d[o + 10] = b;
    d[o + 11] = a;
    d[o + 12] = kind;
    this.n += 1;
  }

  private flush(): void {
    const gl = this.gl;
    this.uploadAtlas();
    if (this.n === 0) {
      return;
    }
    gl.uniform2f(this.uScreen, this.canvas.width, this.canvas.height);
    gl.bindVertexArray(this.vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.buffer);
    gl.bufferData(gl.ARRAY_BUFFER, this.data.subarray(0, this.n * STRIDE), gl.STREAM_DRAW);
    gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, this.n);
  }

  private uploadAtlas(): void {
    if (!this.dirtyAtlas) {
      return;
    }
    const gl = this.gl;
    gl.bindTexture(gl.TEXTURE_2D, this.texture);
    if (this.atlasDirtyX0 === 0 && this.atlasDirtyY0 === 0 && this.atlasDirtyX1 >= ATLAS_SIZE && this.atlasDirtyY1 >= ATLAS_SIZE) {
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, this.atlas);
    } else if (this.atlasDirtyX1 > this.atlasDirtyX0 && this.atlasDirtyY1 > this.atlasDirtyY0) {
      const x = this.atlasDirtyX0;
      const y = this.atlasDirtyY0;
      const w = this.atlasDirtyX1 - x;
      const h = this.atlasDirtyY1 - y;
      gl.texSubImage2D(gl.TEXTURE_2D, 0, x, y, w, h, gl.RGBA, gl.UNSIGNED_BYTE, this.atlasCtx.getImageData(x, y, w, h));
    } else {
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, this.atlas);
    }
    this.dirtyAtlas = false;
    this.atlasDirtyX0 = ATLAS_SIZE;
    this.atlasDirtyY0 = ATLAS_SIZE;
    this.atlasDirtyX1 = 0;
    this.atlasDirtyY1 = 0;
  }
}

function colsOf(screen: Screen): number {
  let cols = 0;
  for (const row of screen.rows) {
    if (row.length > cols) {
      cols = row.length;
    }
  }
  return cols;
}

export function createGlPainter(canvas: HTMLCanvasElement): GlPainter | null {
  if (!webgl2Available()) {
    return null;
  }
  try {
    return new GlPainter(canvas);
  } catch {
    return null;
  }
}
