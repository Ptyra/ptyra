export type Slot = {
  x: number;
  y: number;
  w: number;
  h: number;
  color: boolean;
};

export type GlyphBatch = {
  slots: Slot[];
  x: Float32Array;
  y: Float32Array;
  r: Uint8Array;
  g: Uint8Array;
  b: Uint8Array;
  a: Float32Array;
  n: number;
};

export function makeBatch(capacity = 16384): GlyphBatch {
  return {
    slots: new Array(capacity),
    x: new Float32Array(capacity),
    y: new Float32Array(capacity),
    r: new Uint8Array(capacity),
    g: new Uint8Array(capacity),
    b: new Uint8Array(capacity),
    a: new Float32Array(capacity),
    n: 0,
  };
}

export function pushGlyph(
  batch: GlyphBatch,
  slot: Slot,
  x: number,
  y: number,
  r: number,
  g: number,
  b: number,
  a: number,
): void {
  if (batch.n >= batch.x.length) {
    const next = makeBatch(batch.x.length * 2);
    next.slots = batch.slots.concat(new Array(batch.x.length));
    next.x.set(batch.x);
    next.y.set(batch.y);
    next.r.set(batch.r);
    next.g.set(batch.g);
    next.b.set(batch.b);
    next.a.set(batch.a);
    next.n = batch.n;
    batch.slots = next.slots;
    batch.x = next.x;
    batch.y = next.y;
    batch.r = next.r;
    batch.g = next.g;
    batch.b = next.b;
    batch.a = next.a;
  }
  const i = batch.n;
  batch.slots[i] = slot;
  batch.x[i] = x;
  batch.y[i] = y;
  batch.r[i] = r;
  batch.g[i] = g;
  batch.b[i] = b;
  batch.a[i] = a;
  batch.n += 1;
}

export const ATLAS_SIZE = 2048;
const ATLAS = ATLAS_SIZE;

/** Draws text centered in a cell row by the font's own height. The "top" baseline cuts
 * the tops off some fonts, such as the dot of an i in DejaVu Sans Mono on Linux.
 * Box and block characters are stretched to fill the cell, so they join their neighbors. */
export function fillCellText(ctx: CanvasRenderingContext2D, text: string, x: number, top: number, cellW: number, cellH: number): void {
  ctx.textBaseline = "alphabetic"; // first: the measurements are relative to it
  if (/^[\u2500-\u259f]$/.test(text)) {
    // These reach every edge of the font's own cell.
    const full = ctx.measureText(text < "\u2580" ? "\u253c" : "\u2588");
    const left = full.actualBoundingBoxLeft;
    const ascent = full.actualBoundingBoxAscent;
    ctx.save();
    ctx.beginPath();
    ctx.rect(x, top, cellW, cellH);
    ctx.clip();
    // Half a pixel past each edge, so the clip cuts off the glyph's soft edge and no seam shows.
    ctx.translate(x - 0.5, top - 0.5);
    ctx.scale((cellW + 1) / (left + full.actualBoundingBoxRight), (cellH + 1) / (ascent + full.actualBoundingBoxDescent));
    ctx.fillText(text, left, ascent);
    ctx.restore();
    return;
  }
  const { fontBoundingBoxAscent: ascent, fontBoundingBoxDescent: descent } = ctx.measureText("M");
  ctx.fillText(text, x, top + Math.round((cellH + ascent - descent) / 2));
}

function fontAtScale(font: string, scale: number): string {
  if (scale === 1) {
    return font;
  }
  return font.replace(/(\d+(?:\.\d+)?)px/, (_match, size: string) => `${Number(size) * scale}px`);
}

export type PackedSlot = Slot & { gen: number };

export class AtlasPacker {
  readonly slots = new Map<string, PackedSlot>();
  packX = 0;
  packY = 0;
  rowH = 0;
  gen = 0;
  overflowed = false;
  private inFrame = false;

  beginFrame(): boolean {
    const reset = this.overflowed;
    if (reset) {
      this.reset();
    }
    this.inFrame = true;
    this.overflowed = false;
    return reset;
  }

  endFrame(): void {
    this.inFrame = false;
  }

  reset(): void {
    this.slots.clear();
    this.packX = 0;
    this.packY = 0;
    this.rowH = 0;
    this.gen += 1;
  }

  lookup(key: string): PackedSlot | undefined {
    return this.slots.get(key);
  }

  place(key: string, w: number, h: number): PackedSlot | null {
    const hit = this.slots.get(key);
    if (hit) {
      return hit;
    }
    if (this.packX + w + 1 > ATLAS) {
      this.packX = 0;
      this.packY += this.rowH + 1;
      this.rowH = 0;
    }
    if (this.packY + h + 1 > ATLAS) {
      if (this.inFrame) {
        this.overflowed = true;
        return null;
      }
      this.reset();
    }
    const slot: PackedSlot = {
      x: this.packX,
      y: this.packY,
      w,
      h,
      color: false,
      gen: this.gen,
    };
    this.slots.set(key, slot);
    this.packX += w + 1;
    this.rowH = Math.max(this.rowH, h);
    return slot;
  }
}

const VERT = `
attribute vec2 a_pos;
attribute vec2 a_uv;
attribute vec4 a_color;
attribute float a_kind;
uniform vec2 u_screen;
varying vec2 v_uv;
varying vec4 v_color;
varying float v_kind;
void main() {
  vec2 clip = vec2(a_pos.x / u_screen.x * 2.0 - 1.0, 1.0 - a_pos.y / u_screen.y * 2.0);
  gl_Position = vec4(clip, 0.0, 1.0);
  v_uv = a_uv;
  v_color = a_color;
  v_kind = a_kind;
}
`;

const FRAG = `
precision mediump float;
varying vec2 v_uv;
varying vec4 v_color;
varying float v_kind;
uniform sampler2D u_atlas;
void main() {
  vec4 tex = texture2D(u_atlas, v_uv);
  if (v_kind > 1.5) {
    gl_FragColor = tex;
  } else {
    gl_FragColor = vec4(v_color.rgb, v_color.a * tex.a);
  }
}
`;

function compile(gl: WebGLRenderingContext, type: number, source: string): WebGLShader {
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

export class GlyphAtlas {
  readonly canvas: HTMLCanvasElement;
  private readonly gl: WebGLRenderingContext;
  private readonly atlas: HTMLCanvasElement;
  private readonly atlasCtx: CanvasRenderingContext2D;
  private readonly texture: WebGLTexture;
  private readonly packer = new AtlasPacker();
  private dirtyAtlas = true;
  overflowed = false;
  private readonly buffer: WebGLBuffer;
  private readonly aPos: number;
  private readonly aUv: number;
  private readonly aColor: number;
  private readonly aKind: number;
  private readonly uScreen: WebGLUniformLocation;
  private verts = new Float32Array(0);

  constructor() {
    this.canvas = document.createElement("canvas");
    const gl = this.canvas.getContext("webgl", {
      alpha: true,
      premultipliedAlpha: false,
      antialias: false,
      preserveDrawingBuffer: true,
    });
    if (!gl) {
      throw new Error("webgl");
    }
    this.gl = gl;
    this.atlas = document.createElement("canvas");
    this.atlas.width = ATLAS;
    this.atlas.height = ATLAS;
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
    this.aPos = gl.getAttribLocation(program, "a_pos");
    this.aUv = gl.getAttribLocation(program, "a_uv");
    this.aColor = gl.getAttribLocation(program, "a_color");
    this.aKind = gl.getAttribLocation(program, "a_kind");
    const uScreen = gl.getUniformLocation(program, "u_screen");
    const uAtlas = gl.getUniformLocation(program, "u_atlas");
    if (!uScreen || !uAtlas) {
      throw new Error("uniforms");
    }
    this.uScreen = uScreen;
    gl.uniform1i(uAtlas, 0);
    const texture = gl.createTexture();
    const buffer = gl.createBuffer();
    if (!texture || !buffer) {
      throw new Error("gpu objects");
    }
    this.texture = texture;
    this.buffer = buffer;
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
  }

  resize(width: number, height: number): void {
    if (this.canvas.width !== width || this.canvas.height !== height) {
      this.canvas.width = width;
      this.canvas.height = height;
      this.gl.viewport(0, 0, width, height);
    }
  }

  beginFrame(): void {
    if (this.packer.beginFrame()) {
      this.atlasCtx.clearRect(0, 0, ATLAS, ATLAS);
      this.dirtyAtlas = true;
    }
    this.overflowed = false;
  }

  endFrame(): void {
    this.packer.endFrame();
    this.overflowed = this.packer.overflowed;
  }

  slot(text: string, font: string, cellW: number, cellH: number, dpr = 1): Slot | null {
    const scale = dpr > 0 ? dpr : 1;
    const key = `${scale}\0${font}\0${text}`;
    const hit = this.packer.lookup(key);
    if (hit) {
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
    const w = Math.max(1, Math.min(ATLAS, Math.max(measured, cellDeviceW)));
    const h = Math.max(1, cellDeviceH);
    const placed = this.packer.place(key, w, h);
    if (!placed) {
      this.overflowed = true;
      return null;
    }
    const x = placed.x;
    const y = placed.y;
    ctx.clearRect(x, y, w, h);
    ctx.fillStyle = "#ffffff";
    ctx.font = deviceFont;
    fillCellText(ctx, text, x, y, w, h);
    const pixels = ctx.getImageData(x, y, w, h).data;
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
    this.dirtyAtlas = true;
    return placed;
  }

  begin(): void {
    const gl = this.gl;
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    if (this.dirtyAtlas) {
      gl.bindTexture(gl.TEXTURE_2D, this.texture);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, this.atlas);
      this.dirtyAtlas = false;
    }
    gl.uniform2f(this.uScreen, this.canvas.width, this.canvas.height);
  }

  draw(batch: GlyphBatch): void {
    const stride = 9;
    const needed = batch.n * 6 * stride;
    if (this.verts.length < needed) {
      this.verts = new Float32Array(needed);
    }
    const data = this.verts;
    let o = 0;
    const write = (
      x: number,
      y: number,
      u: number,
      v: number,
      r: number,
      g: number,
      b: number,
      a: number,
      kind: number,
    ) => {
      data[o++] = x;
      data[o++] = y;
      data[o++] = u;
      data[o++] = v;
      data[o++] = r;
      data[o++] = g;
      data[o++] = b;
      data[o++] = a;
      data[o++] = kind;
    };
    for (let i = 0; i < batch.n; i += 1) {
      const slot = batch.slots[i]!;
      const x0 = batch.x[i]!;
      const y0 = batch.y[i]!;
      const x1 = x0 + slot.w;
      const y1 = y0 + slot.h;
      const u0 = slot.x / ATLAS;
      const v0 = slot.y / ATLAS;
      const u1 = (slot.x + slot.w) / ATLAS;
      const v1 = (slot.y + slot.h) / ATLAS;
      const kind = slot.color ? 2 : 1;
      const r = batch.r[i]! / 255;
      const g = batch.g[i]! / 255;
      const b = batch.b[i]! / 255;
      const a = batch.a[i]!;
      write(x0, y0, u0, v0, r, g, b, a, kind);
      write(x1, y0, u1, v0, r, g, b, a, kind);
      write(x0, y1, u0, v1, r, g, b, a, kind);
      write(x0, y1, u0, v1, r, g, b, a, kind);
      write(x1, y0, u1, v0, r, g, b, a, kind);
      write(x1, y1, u1, v1, r, g, b, a, kind);
    }
    const gl = this.gl;
    gl.bindBuffer(gl.ARRAY_BUFFER, this.buffer);
    gl.bufferData(gl.ARRAY_BUFFER, data.subarray(0, o), gl.STREAM_DRAW);
    const bytes = stride * 4;
    gl.enableVertexAttribArray(this.aPos);
    gl.vertexAttribPointer(this.aPos, 2, gl.FLOAT, false, bytes, 0);
    gl.enableVertexAttribArray(this.aUv);
    gl.vertexAttribPointer(this.aUv, 2, gl.FLOAT, false, bytes, 8);
    gl.enableVertexAttribArray(this.aColor);
    gl.vertexAttribPointer(this.aColor, 4, gl.FLOAT, false, bytes, 16);
    gl.enableVertexAttribArray(this.aKind);
    gl.vertexAttribPointer(this.aKind, 1, gl.FLOAT, false, bytes, 32);
    gl.drawArrays(gl.TRIANGLES, 0, batch.n * 6);
  }
}

const atlases = new WeakMap<CanvasRenderingContext2D, GlyphAtlas | null>();

export function atlasFor(ctx: CanvasRenderingContext2D): GlyphAtlas | null {
  if (atlases.has(ctx)) {
    return atlases.get(ctx) ?? null;
  }
  try {
    const atlas = new GlyphAtlas();
    atlases.set(ctx, atlas);
    return atlas;
  } catch {
    atlases.set(ctx, null);
    return null;
  }
}
