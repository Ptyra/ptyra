import type { Cell, Color, Screen } from "../src/source.ts";
import { drawScreen } from "../src/cells/render.ts";

const COLS = 200;
const ROWS = 60;
const FRAMES = 1000;
const WARM = 5;
const WORDS = ["fn", "let", "=>", "->", "build", "ok", "漢字", "😀", "0x1f", "error"];

function blank(text: string, width: 0 | 1 | 2, fg: Color, bg: Color, bold: boolean): Cell {
  return {
    text,
    width,
    fg,
    bg,
    attrs: bold ? { bold: true } : {},
    underline: { style: "none" },
  };
}

function makeGrid(frame: number): Screen {
  const rows: Cell[][] = [];
  for (let row = 0; row < ROWS; row += 1) {
    const cells: Cell[] = [];
    let n = frame * 7 + row * 13;
    const fresh = `t${frame * ROWS + row}`;
    while (cells.length < COLS) {
      const word = cells.length === 0 ? fresh : WORDS[n % WORDS.length]!;
      const color: Color = { kind: "rgb", r: (n * 37) & 255, g: (n * 91) & 255, b: (n * 53) & 255 };
      const bg: Color = n % 11 === 0 ? { kind: "indexed", index: n % 256 } : { kind: "default" };
      for (const ch of word) {
        const wide = ch === "漢" || ch === "字" || ch === "😀";
        cells.push(blank(ch, wide ? 2 : 1, color, bg, n % 5 === 0));
        if (wide) {
          cells.push(blank("", 0, color, bg, n % 5 === 0));
        }
      }
      cells.push(blank(" ", 1, color, bg, n % 5 === 0));
      n += 1;
    }
    rows.push(cells.slice(0, COLS));
  }
  return {
    pane: "bench",
    seq: frame,
    buffer: "primary",
    rows,
    palette: [],
    cursor: { row: 10, col: 10, visible: true },
  };
}

function percentile(sorted: number[], q: number): number {
  return sorted[Math.round((sorted.length - 1) * q)] ?? 0;
}

function run(): string {
  const canvas = document.getElementById("screen");
  if (!(canvas instanceof HTMLCanvasElement)) {
    throw new Error("missing canvas");
  }
  const cellW = 8;
  const cellH = 16;
  canvas.width = COLS * cellW;
  canvas.height = ROWS * cellH;
  const ctx = canvas.getContext("2d");
  if (!ctx) {
    throw new Error("no 2d context");
  }
  const metrics = { cellW, cellH, font: "13px ui-monospace, Menlo, monospace" };
  const times: number[] = [];
  for (let frame = 0; frame < FRAMES; frame += 1) {
    const screen = makeGrid(frame);
    const start = performance.now();
    drawScreen(ctx, screen, metrics);
    times.push(performance.now() - start);
  }
  const warm = times.slice(Math.min(WARM, times.length));
  const sorted = (warm.length > 0 ? warm : times).slice().sort((a, b) => a - b);
  return `frames ${FRAMES} p50 ${percentile(sorted, 0.5).toFixed(2)} p99 ${percentile(sorted, 0.99).toFixed(2)}`;
}

const line = run();
const out = document.getElementById("out");
if (out) {
  out.textContent = line;
}
console.log(line);
(window as unknown as { __benchDone: boolean; __benchResult: string }).__benchDone = true;
(window as unknown as { __benchDone: boolean; __benchResult: string }).__benchResult = line;
