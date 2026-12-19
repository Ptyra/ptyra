import { createElement } from "react";
import { createRoot } from "react-dom/client";
import { CellCanvas, setPaintNotice, type PaintNotice } from "../src/cells/CellCanvas.tsx";
import type { Cell, Color, PtyraSource, Screen } from "../src/source.ts";
import "../src/app/app.css";

const COLS = 200;
const ROWS = 60;
const FRAMES = 1000;
const WARM = 5;
const WORDS = ["fn", "let", "=>", "->", "build", "ok", "漢字", "😀", "0x1f", "error"];

type Listener = Parameters<PtyraSource["subscribe"]>[0];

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

function makeRow(frame: number, row: number): Cell[] {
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
  return cells.slice(0, COLS);
}

function makeGrid(frame: number): Screen {
  const rows: Cell[][] = [];
  for (let row = 0; row < ROWS; row += 1) {
    rows.push(makeRow(frame, row));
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

function keystrokeGrid(prev: Screen, frame: number): Screen {
  const rows = prev.rows.slice();
  const y = 10 + (frame % 2);
  rows[y] = makeRow(frame, y);
  const cursorRow = frame % 2 === 0 ? 10 : 11;
  return {
    pane: prev.pane,
    seq: frame,
    buffer: prev.buffer,
    rows,
    palette: prev.palette,
    cursor: { row: cursorRow, col: 10 + (frame % 20), visible: true },
  };
}

function percentile(sorted: number[], q: number): number {
  return sorted[Math.round((sorted.length - 1) * q)] ?? 0;
}

function stats(times: number[]): { p50: number; p99: number } {
  const sorted = times.slice().sort((a, b) => a - b);
  return { p50: percentile(sorted, 0.5), p99: percentile(sorted, 0.99) };
}

function benchSource(): PtyraSource & { push(screen: Screen): void } {
  const listeners = new Set<Listener>();
  let latest: Screen | undefined;
  return {
    subscribe(listener: Listener) {
      listeners.add(listener);
      if (latest) {
        listener({ screen: latest });
      }
      return () => {
        listeners.delete(listener);
      };
    },
    push(screen: Screen) {
      latest = screen;
      for (const listener of listeners) {
        listener({ screen });
      }
    },
    async show() {},
    async sendKeys() {},
    async paste() {},
    async answer() {},
    async focus() {},
    async resize() {},
    async createTab() {},
    async searchBlocks() {
      return [];
    },
  };
}

function waitPaint(pred: (notice: PaintNotice) => boolean): Promise<PaintNotice> {
  return new Promise((resolve) => {
    setPaintNotice((notice) => {
      if (pred(notice)) {
        resolve(notice);
      }
    });
  });
}

async function run(): Promise<string> {
  const wrap = document.getElementById("wrap");
  if (!wrap) {
    throw new Error("missing wrap");
  }
  const source = benchSource();
  const first = waitPaint((notice) => notice.screen.seq === 0);
  source.push(makeGrid(0));
  createRoot(wrap).render(createElement(CellCanvas, { source }));
  await first;

  const canvas = wrap.querySelector("canvas");
  const dpr = window.devicePixelRatio;
  if (!(canvas instanceof HTMLCanvasElement) || canvas.width < 2) {
    throw new Error("canvas missing");
  }

  const fullTimes: number[] = [];
  for (let frame = 1; frame <= FRAMES + WARM; frame += 1) {
    const painted = waitPaint((notice) => notice.screen.seq === frame);
    source.push(makeGrid(frame));
    const notice = await painted;
    if (frame > WARM) {
      fullTimes.push(notice.drawMs);
    }
  }

  let screen = makeGrid(0);
  source.push(screen);
  await waitPaint((notice) => notice.screen.seq === 0);

  const keyTimes: number[] = [];
  for (let frame = 1; frame <= FRAMES + WARM; frame += 1) {
    screen = keystrokeGrid(screen, frame);
    const painted = waitPaint((notice) => notice.screen.seq === frame);
    source.push(screen);
    const notice = await painted;
    if (frame > WARM) {
      keyTimes.push(notice.drawMs);
    }
  }

  const full = stats(fullTimes);
  const keys = stats(keyTimes);
  return [
    `dpr ${dpr} canvas ${canvas.width}x${canvas.height}`,
    `repaint frames ${FRAMES} p50 ${full.p50.toFixed(2)} p99 ${full.p99.toFixed(2)}`,
    `keystroke frames ${FRAMES} p50 ${keys.p50.toFixed(2)} p99 ${keys.p99.toFixed(2)}`,
  ].join("\n");
}

void run().then((line) => {
  const out = document.getElementById("out");
  if (out) {
    out.textContent = line;
  }
  console.log(line);
  (window as unknown as { __benchDone: boolean; __benchResult: string }).__benchDone = true;
  (window as unknown as { __benchDone: boolean; __benchResult: string }).__benchResult = line;
});
