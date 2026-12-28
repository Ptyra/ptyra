import type { Cell, Color, HistoryStyle, Screen } from "../source.ts";
import { atlasFor, fillCellText, makeBatch, pushGlyph, type GlyphBatch } from "./atlas.ts";

export type Metrics = { cellW: number; cellH: number; font: string; dpr?: number };

export type Rgb = [number, number, number];

const FALLBACK_FG: Rgb = [0xd8, 0xd8, 0xd8];
const FALLBACK_BG: Rgb = [0x10, 0x12, 0x16];

const XTERM_BASE: Rgb[] = [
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
];

const cssCache = new Map<number, string>();

function css([r, g, b]: Rgb): string {
  const key = (r << 16) | (g << 8) | b;
  const hit = cssCache.get(key);
  if (hit) {
    return hit;
  }
  const value = `rgb(${r}, ${g}, ${b})`;
  cssCache.set(key, value);
  return value;
}

const glyphBatch: GlyphBatch = makeBatch();

function xterm(index: number): Rgb {
  if (index <= 15) {
    return XTERM_BASE[index] ?? FALLBACK_FG;
  }
  if (index <= 231) {
    const n = index - 16;
    const level = (v: number) => (v === 0 ? 0 : 55 + v * 40);
    return [level(Math.floor(n / 36)), level(Math.floor(n / 6) % 6), level(n % 6)];
  }
  const gray = 8 + (index - 232) * 10;
  return [gray, gray, gray];
}

function fromPalette(palette: Screen["palette"], index: number): Rgb | undefined {
  const entry = palette[index];
  if (!entry) {
    return undefined;
  }
  return [entry[0], entry[1], entry[2]];
}

export function defaultLook(palette: Screen["palette"]): { fg: Rgb; bg: Rgb; cursor: Rgb } {
  if (palette.length >= 258) {
    const fg = fromPalette(palette, 256) ?? FALLBACK_FG;
    return {
      fg,
      bg: fromPalette(palette, 257) ?? FALLBACK_BG,
      cursor: fromPalette(palette, 258) ?? fg,
    };
  }
  if (palette.length >= 8) {
    const fg = fromPalette(palette, 7) ?? FALLBACK_FG;
    return {
      fg,
      bg: fromPalette(palette, 0) ?? FALLBACK_BG,
      cursor: fg,
    };
  }
  return { fg: FALLBACK_FG, bg: FALLBACK_BG, cursor: FALLBACK_FG };
}

export function defaultBackground(palette: Screen["palette"]): string {
  return css(defaultLook(palette).bg);
}

export function resolveColor(color: Color, palette: Screen["palette"], fallback: Rgb): Rgb {
  if (color.kind === "rgb") {
    return [color.r, color.g, color.b];
  }
  if (color.kind === "indexed") {
    return fromPalette(palette, color.index) ?? xterm(color.index);
  }
  return fallback;
}

export function colorsOf(cell: Cell, palette: Screen["palette"], look: { fg: Rgb; bg: Rgb }): { fg: Rgb; bg: Rgb } {
  let fg = resolveColor(cell.fg, palette, look.fg);
  let bg = resolveColor(cell.bg, palette, look.bg);
  if (cell.attrs.inverse) {
    const swap = fg;
    fg = bg;
    bg = swap;
  }
  return { fg, bg };
}

function sameRgb(a: Rgb, b: Rgb): boolean {
  return a[0] === b[0] && a[1] === b[1] && a[2] === b[2];
}

function sameColor(a: Color, b: Color): boolean {
  if (a.kind !== b.kind) {
    return false;
  }
  if (a.kind === "indexed" && b.kind === "indexed") {
    return a.index === b.index;
  }
  if (a.kind === "rgb" && b.kind === "rgb") {
    return a.r === b.r && a.g === b.g && a.b === b.b;
  }
  return true;
}

function sameStyle(a: Cell, b: Cell): boolean {
  return (
    sameColor(a.fg, b.fg) &&
    sameColor(a.bg, b.bg) &&
    Boolean(a.attrs.bold) === Boolean(b.attrs.bold) &&
    Boolean(a.attrs.dim) === Boolean(b.attrs.dim) &&
    Boolean(a.attrs.italic) === Boolean(b.attrs.italic) &&
    Boolean(a.attrs.strike) === Boolean(b.attrs.strike) &&
    Boolean(a.attrs.blink) === Boolean(b.attrs.blink) &&
    Boolean(a.attrs.inverse) === Boolean(b.attrs.inverse) &&
    Boolean(a.attrs.hidden) === Boolean(b.attrs.hidden) &&
    a.underline.style === b.underline.style &&
    sameColor(a.underline.color ?? { kind: "default" }, b.underline.color ?? { kind: "default" }) &&
    a.link === b.link
  );
}

export function fontOf(base: string, cell: Cell): string {
  let prefix = "";
  if (cell.attrs.italic) {
    prefix += "italic ";
  }
  if (cell.attrs.bold) {
    prefix += "bold ";
  }
  return prefix + base;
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

function blankCell(): Cell {
  return {
    text: " ",
    width: 1,
    fg: { kind: "default" },
    bg: { kind: "default" },
    attrs: {},
    underline: { style: "none" },
  };
}

function editorCell(text: string, width: 0 | 1 | 2): Cell {
  return {
    text,
    width,
    fg: { kind: "default" },
    bg: { kind: "default" },
    attrs: {},
    underline: { style: "none" },
  };
}

function graphemes(text: string): string[] {
  if (typeof Intl !== "undefined" && "Segmenter" in Intl) {
    return [...new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(text)].map((part) => part.segment);
  }
  return [...text];
}

function isCombining(cp: number): boolean {
  return /\p{M}/u.test(String.fromCodePoint(cp));
}

function isWide(cp: number): boolean {
  return (
    (cp >= 0x1100 && cp <= 0x115f) ||
    cp === 0x2329 ||
    cp === 0x232a ||
    (cp >= 0x2e80 && cp <= 0xa4cf && cp !== 0x303f) ||
    (cp >= 0xac00 && cp <= 0xd7a3) ||
    (cp >= 0xf900 && cp <= 0xfaff) ||
    (cp >= 0xfe10 && cp <= 0xfe19) ||
    (cp >= 0xfe30 && cp <= 0xfe6f) ||
    (cp >= 0xff00 && cp <= 0xff60) ||
    (cp >= 0xffe0 && cp <= 0xffe6) ||
    (cp >= 0x1f000 && cp <= 0x1faff) ||
    (cp >= 0x20000 && cp <= 0x3fffd)
  );
}

function clusterWidth(cluster: string): 0 | 1 | 2 {
  const points = [...cluster].map((ch) => ch.codePointAt(0)!);
  if (points.length > 0 && points.every(isCombining)) {
    return 0;
  }
  if (
    points.some(
      (cp) => isWide(cp) || /\p{Emoji_Presentation}/u.test(String.fromCodePoint(cp)),
    )
  ) {
    return 2;
  }
  return 1;
}

function historyColor(rgb: HistoryStyle["fg"]): Color {
  return rgb ? { kind: "rgb", r: rgb[0], g: rgb[1], b: rgb[2] } : { kind: "default" };
}

export function historyScreen(live: Screen, lines: string[], styles?: HistoryStyle[][]): Screen {
  const cols = colsOf(live);
  const blank = blankCell();
  const rows = lines.map((line, y) => {
    const row: Cell[] = [];
    for (const cluster of graphemes(line)) {
      const width = clusterWidth(cluster);
      if (row.length + width > cols) break;
      if (!width) continue;
      row.push(editorCell(cluster, width));
      if (width === 2) row.push(editorCell("", 0));
    }
    while (row.length < cols) row.push(blank);
    for (const run of styles?.[y] ?? []) {
      const fg = historyColor(run.fg);
      const bg = historyColor(run.bg);
      const underline = { style: run.underline, color: historyColor(run.underline_color) };
      for (let x = run.start; x < Math.min(cols, run.end); x++) {
        row[x] = { ...row[x], fg, bg, attrs: run.attrs, underline };
      }
    }
    return row;
  });
  return { ...live, rows, cursor: undefined };
}

/// Overlay the prompt editor's pending text at the shell cursor.
/// Empty or missing editor leaves the screen unchanged.
export function withEditor(screen: Screen, editor: string | null | undefined): Screen {
  if (!editor) {
    return screen;
  }
  const cursor = screen.cursor;
  if (!cursor) {
    return screen;
  }
  const cols = colsOf(screen);
  if (cols <= 0) {
    return screen;
  }
  const rows = screen.rows.map((row) => row.slice());
  let row = cursor.row;
  let col = cursor.col;
  let lastRow = -1;
  let lastCol = -1;
  for (const cluster of graphemes(editor)) {
    const width = clusterWidth(cluster);
    if (width === 0) {
      if (lastRow >= 0 && lastCol >= 0) {
        const line = rows[lastRow]!.slice();
        const prev = line[lastCol]!;
        line[lastCol] = { ...prev, text: prev.text + cluster };
        rows[lastRow] = line;
      }
      continue;
    }
    if ((width === 2 && col + 1 >= cols) || col >= cols) {
      row += 1;
      col = 0;
    }
    if (row < 0 || row >= rows.length) {
      break;
    }
    const line = rows[row]!.slice();
    while (line.length < cols) {
      line.push(blankCell());
    }
    line[col] = editorCell(cluster, width);
    if (width === 2 && col + 1 < line.length) {
      line[col + 1] = editorCell("", 0);
    }
    rows[row] = line;
    lastRow = row;
    lastCol = col;
    col += width;
  }
  if (col >= cols) {
    row += 1;
    col = 0;
  }
  const last = Math.max(0, rows.length - 1);
  return {
    ...screen,
    rows,
    cursor: {
      ...cursor,
      row: Math.min(Math.max(row, 0), last),
      col: row > last ? cols : col,
    },
  };
}

function paintUnderline(
  ctx: CanvasRenderingContext2D,
  cell: Cell,
  x: number,
  y: number,
  width: number,
  metrics: Metrics,
  color: string,
): void {
  if (cell.underline.style === "none" || width <= 0) {
    return;
  }
  const base = y + metrics.cellH - 2;
  ctx.strokeStyle = color;
  ctx.lineWidth = 1;
  ctx.beginPath();
  if (cell.underline.style === "double") {
    ctx.moveTo(x, base - 2);
    ctx.lineTo(x + width, base - 2);
    ctx.moveTo(x, base);
    ctx.lineTo(x + width, base);
  } else if (cell.underline.style === "dotted" || cell.underline.style === "dashed") {
    ctx.setLineDash(cell.underline.style === "dotted" ? [1, 2] : [4, 2]);
    ctx.moveTo(x, base);
    ctx.lineTo(x + width, base);
  } else if (cell.underline.style === "curly") {
    ctx.moveTo(x, base);
    for (let px = 0; px <= width; px += 2) {
      ctx.lineTo(x + px, base + (px % 4 === 0 ? 1 : -1));
    }
  } else {
    ctx.moveTo(x, base);
    ctx.lineTo(x + width, base);
  }
  ctx.stroke();
  ctx.setLineDash([]);
}

export function drawRows(
  ctx: CanvasRenderingContext2D,
  screen: Screen,
  metrics: Metrics,
  rowIndexes: number[],
): void {
  const cols = colsOf(screen);
  const limit = cols * metrics.cellW;
  const look = defaultLook(screen.palette);
  const dpr = metrics.dpr && metrics.dpr > 0 ? metrics.dpr : 1;
  const atlas = ctx.canvas ? atlasFor(ctx) : null;
  const useAtlas = atlas !== null;
  glyphBatch.n = 0;
  const fallback: { text: string; x: number; y: number; font: string; fill: string; alpha: number }[] = [];
  if (atlas) {
    atlas.beginFrame();
  }
  ctx.textAlign = "left";

  for (const y of rowIndexes) {
    const row = screen.rows[y];
    if (!row) {
      continue;
    }
    const top = y * metrics.cellH;

    let col = 0;
    while (col < row.length) {
      const start = col;
      const bg = colorsOf(row[col]!, screen.palette, look).bg;
      col += 1;
      if (row[start]!.width === 2 && col < row.length && row[col]!.width === 0) {
        col += 1;
      }
      while (col < row.length && sameRgb(colorsOf(row[col]!, screen.palette, look).bg, bg)) {
        if (row[col]!.width === 2 && col + 1 < row.length && row[col + 1]!.width === 0) {
          col += 2;
        } else {
          col += 1;
        }
      }
      const x = start * metrics.cellW;
      if (x >= limit) {
        break;
      }
      const width = Math.min(col, cols) * metrics.cellW - x;
      if (width > 0) {
        ctx.fillStyle = css(bg);
        ctx.fillRect(x, top, Math.min(width, limit - x), metrics.cellH);
      }
    }

    col = 0;
    while (col < row.length) {
      const start = col;
      const style = row[col]!;
      col += 1;
      if (style.width === 2 && col < row.length && row[col]!.width === 0) {
        col += 1;
      }
      while (col < row.length && sameStyle(row[col - 1]!, row[col]!)) {
        if (row[col]!.width === 2 && col + 1 < row.length && row[col + 1]!.width === 0) {
          col += 2;
        } else {
          col += 1;
        }
      }
      const ink = colorsOf(style, screen.palette, look);
      ctx.fillStyle = css(ink.fg);
      ctx.font = fontOf(metrics.font, style);
      ctx.globalAlpha = style.attrs.dim ? 0.6 : 1;
      for (let i = start; i < col; i += 1) {
        const cell = row[i]!;
        if (cell.width === 0) {
          continue;
        }
        const x = i * metrics.cellW;
        if (x >= limit) {
          break;
        }
        if (!useAtlas && !style.attrs.hidden && cell.text !== "") {
          fillCellText(ctx, cell.text, x, top, metrics.cellW, metrics.cellH);
        }
        if (useAtlas && !style.attrs.hidden && cell.text !== "") {
          const font = fontOf(metrics.font, style);
          const slot = atlas.slot(cell.text, font, metrics.cellW, metrics.cellH, dpr);
          if (slot) {
            pushGlyph(
              glyphBatch,
              slot,
              x * dpr,
              top * dpr,
              ink.fg[0],
              ink.fg[1],
              ink.fg[2],
              style.attrs.dim ? 0.6 : 1,
            );
          } else {
            fallback.push({
              text: cell.text,
              x,
              y: top,
              font,
              fill: css(ink.fg),
              alpha: style.attrs.dim ? 0.6 : 1,
            });
          }
        }
        const span = Math.min(cell.width, cols - i) * metrics.cellW;
        const clipped = Math.min(span, limit - x);
        if (cell.attrs.strike && clipped > 0) {
          ctx.fillRect(x, top + Math.round(metrics.cellH / 2), clipped, 1);
        }
        if (cell.underline.style !== "none") {
          const under = cell.underline.color
            ? css(resolveColor(cell.underline.color, screen.palette, ink.fg))
            : css(ink.fg);
          paintUnderline(ctx, cell, x, top, clipped, metrics, under);
        }
      }
      ctx.globalAlpha = 1;
    }
  }

  if (useAtlas && atlas && glyphBatch.n > 0) {
    atlas.resize(ctx.canvas.width, ctx.canvas.height);
    atlas.begin();
    atlas.draw(glyphBatch);
    const cssW = ctx.canvas.width / dpr;
    for (const y of rowIndexes) {
      const top = y * metrics.cellH;
      ctx.drawImage(
        atlas.canvas,
        0,
        top * dpr,
        ctx.canvas.width,
        metrics.cellH * dpr,
        0,
        top,
        cssW,
        metrics.cellH,
      );
    }
  }
  if (atlas) {
    atlas.endFrame();
  }
  for (const glyph of fallback) {
    ctx.font = glyph.font;
    ctx.fillStyle = glyph.fill;
    ctx.globalAlpha = glyph.alpha;
    fillCellText(ctx, glyph.text, glyph.x, glyph.y, metrics.cellW, metrics.cellH);
  }
  ctx.globalAlpha = 1;

  const cursor = screen.cursor;
  if (cursor?.visible && rowIndexes.includes(cursor.row)) {
    const x = cursor.col * metrics.cellW;
    if (x < limit) {
      ctx.fillStyle = css(look.cursor);
      for (const rect of cursorRects(cursor.shape, x, cursor.row * metrics.cellH, Math.min(metrics.cellW, limit - x), metrics.cellH, 1)) {
        ctx.fillRect(...rect);
      }
    }
  }
}

/// The cursor as `[x, y, width, height]` rectangles over its cell. `line` is one CSS pixel.
export function cursorRects(shape: string | undefined, x: number, y: number, w: number, h: number, line: number): [number, number, number, number][] {
  if (shape === "bar") return [[x, y, Math.min(2 * line, w), h]];
  if (shape === "underline") return [[x, y + h - 2 * line, w, 2 * line]];
  return [[x, y, w, line], [x, y + h - line, w, line], [x, y, line, h], [x + w - line, y, line, h]];
}

export function drawScreen(ctx: CanvasRenderingContext2D, screen: Screen, metrics: Metrics): void {
  const rows = screen.rows.map((_, index) => index);
  drawRows(ctx, screen, metrics, rows);
}

export function cellsEqual(a: Cell, b: Cell): boolean {
  return (
    a.text === b.text &&
    a.width === b.width &&
    sameStyle(a, b)
  );
}

export function rowEqual(a: Cell[] | undefined, b: Cell[] | undefined): boolean {
  if (a === b) {
    return true;
  }
  if (!a || !b || a.length !== b.length) {
    return false;
  }
  for (let i = 0; i < a.length; i += 1) {
    if (!cellsEqual(a[i]!, b[i]!)) {
      return false;
    }
  }
  return true;
}

export function collectDirtyRows(last: Screen | null, screen: Screen, full: boolean, out: number[]): number[] {
  out.length = 0;
  if (full || !last) {
    for (let y = 0; y < screen.rows.length; y += 1) {
      out.push(y);
    }
    return out;
  }
  const seen = dirtySeen;
  if (seen.length < screen.rows.length) {
    dirtySeen = new Uint8Array(screen.rows.length);
  } else {
    seen.fill(0, 0, screen.rows.length);
  }
  const flags = dirtySeen;
  const mark = (y: number) => {
    if (y < 0 || y >= screen.rows.length || flags[y]) {
      return;
    }
    flags[y] = 1;
    out.push(y);
  };
  for (let y = 0; y < screen.rows.length; y += 1) {
    if (!rowEqual(last.rows[y], screen.rows[y])) {
      mark(y);
    }
  }
  const cursorMoved =
    last.cursor?.row !== screen.cursor?.row ||
    last.cursor?.col !== screen.cursor?.col ||
    last.cursor?.visible !== screen.cursor?.visible ||
    last.cursor?.shape !== screen.cursor?.shape;
  if (cursorMoved) {
    if (last.cursor) {
      mark(last.cursor.row);
    }
    if (screen.cursor) {
      mark(screen.cursor.row);
    }
  }
  return out;
}

let dirtySeen = new Uint8Array(64);
