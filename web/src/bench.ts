import { invoke } from "@tauri-apps/api/core";
import { createRoot } from "react-dom/client";
import { createElement } from "react";
import { CellCanvas, setPaintNotice, type PaintNotice } from "./cells/CellCanvas.tsx";
import type { PtyraSource, Screen } from "./source.ts";
import { createTauriSource } from "./tauri-source.ts";
import "./app/app.css";

const KEYS = 1000;
const KEY_WARM = 5;
const REPAINTS = 1000;
const REPAINT_WARM = 5;
const KEY_TIMEOUT_MS = 8000;
const ATTACH_TIMEOUT_MS = 20000;

type Listener = Parameters<PtyraSource["subscribe"]>[0];

function percentile(sorted: number[], q: number): number {
  return sorted[Math.round((sorted.length - 1) * q)] ?? 0;
}

function stats(times: number[]): { p50: number; p99: number } {
  const sorted = times.slice().sort((a, b) => a - b);
  return { p50: percentile(sorted, 0.5), p99: percentile(sorted, 0.99) };
}

function fail(message: string): Promise<never> {
  return invoke("bench_fail", { message }).then(() => {
    throw new Error(message);
  });
}

let lastNotice: PaintNotice | null = null;
let waiter: ((notice: PaintNotice) => void) | null = null;

const trail: string[] = [];
function onPaint(notice: PaintNotice): void {
  lastNotice = notice;
  const c = notice.screen.cursor;
  trail.push(`${Math.round(notice.at)}:seq${notice.screen.seq}:c${c ? `${c.row},${c.col}` : "-"}:r2=${JSON.stringify((notice.screen.rows[2] ?? []).map((cell) => cell.text).join("").trimEnd().slice(0, 8))}`);
  if (trail.length > 30) trail.shift();
  waiter?.(notice);
}

function armWait(
  pred: (notice: PaintNotice) => boolean,
  timeoutMs: number,
  label: string,
  immediate = false,
): Promise<PaintNotice> {
  return new Promise((resolve, reject) => {
    let seen = 0;
    const timer = window.setTimeout(() => {
      waiter = null;
      const screen = lastNotice?.screen;
      const cursor = screen?.cursor;
      const rows = screen?.rows.map((row) => row.map((cell) => cell.text).join("").replace(/\s+$/, "")) ?? [];
      reject(
        new Error(
          `${label} trail=${trail.join(" ")} timed out seen=${seen} cursor=${cursor ? `${cursor.row},${cursor.col}` : "none"} rows=${JSON.stringify(rows.filter((row) => row.length > 0))}`,
        ),
      );
    }, timeoutMs);
    waiter = (notice) => {
      seen += 1;
      if (!pred(notice)) {
        return;
      }
      window.clearTimeout(timer);
      waiter = null;
      resolve(notice);
    };
    if (immediate && lastNotice && pred(lastNotice)) {
      window.clearTimeout(timer);
      waiter = null;
      resolve(lastNotice);
    }
  });
}

function cellText(screen: Screen, row: number, col: number): string {
  return screen.rows[row]?.[col]?.text ?? "";
}

type MuxSource = PtyraSource & { push(screen: Screen): void };

// The server reports the prompt editor (a string `editor`) only once the shell
// has drawn a verified prompt. Keys sent before that reach a shell that is
// still starting: the bare tty echoes them and the shell's first prompt then
// clears the screen, so nothing typed earlier can be measured.
let markPrompt: () => void = () => undefined;
const promptReady = new Promise<void>((resolve) => {
  markPrompt = resolve;
});

function muxSource(live: PtyraSource, allowLive: { current: boolean }): MuxSource {
  const listeners = new Set<Listener>();
  return {
    subscribe(listener: Listener) {
      listeners.add(listener);
      const stop = live.subscribe((update) => {
        if (typeof update.editor === "string") {
          markPrompt();
        }
        if (!allowLive.current && update.screen && update.screen.pane !== "bench") {
          listener({
            tree: update.tree,
            asks: update.asks,
            blocks: update.blocks,
            agents: update.agents,
            status: update.status,
            shown: update.shown,
            secret: update.secret,
          });
          return;
        }
        listener(update);
      });
      return () => {
        listeners.delete(listener);
        stop();
      };
    },
    push(screen: Screen) {
      for (const listener of listeners) {
        listener({ screen });
      }
    },
    show: (pane) => live.show?.(pane) ?? live.openTile(pane),
    openTile: (pane) => live.openTile(pane),
    closeTile: (pane) => live.closeTile(pane),
    sendKeys: (pane, keys) => {
      trail.push(`${Math.round(performance.now())}:SEND${JSON.stringify(keys)}`);
      return live.sendKeys(pane, keys);
    },
    paste: (pane, text) => live.paste(pane, text),
    answer: (pane, id, choice) => live.answer(pane, id, choice),
    focus: (pane) => live.focus(pane),
    resize: (pane, rows, cols) => live.resize(pane, rows, cols),
    split: (pane, direction, ssh) => live.split(pane, direction, ssh),
    closePane: (pane) => live.closePane(pane),
    zoom: (pane) => live.zoom(pane),
    recentDestinations: () => live.recentDestinations(),
    rememberDestination: (dest) => live.rememberDestination(dest),
    createTab: () => live.createTab(),
    searchBlocks: (pane, query) => live.searchBlocks(pane, query),
    restart: live.restart ? () => live.restart!() : undefined,
  };
}

function withTimeout<T>(promise: Promise<T>, ms: number, label: string): Promise<T> {
  return new Promise((resolve, reject) => {
    const timer = window.setTimeout(() => reject(new Error(`${label} timed out`)), ms);
    promise.then(
      (value) => {
        window.clearTimeout(timer);
        resolve(value);
      },
      (error: unknown) => {
        window.clearTimeout(timer);
        reject(error instanceof Error ? error : new Error(String(error)));
      },
    );
  });
}

async function waitUntilRunning(source: PtyraSource): Promise<Screen> {
  return new Promise((resolve, reject) => {
    const timer = window.setTimeout(() => {
      unsub();
      reject(new Error("server attach timed out"));
    }, ATTACH_TIMEOUT_MS);
    let screen: Screen | undefined;
    let running = false;
    const unsub = source.subscribe((update) => {
      if (update.status?.server === "refused" || update.status?.server === "down" || update.status?.server === "mismatch") {
        window.clearTimeout(timer);
        unsub();
        reject(new Error(update.status.message ?? update.status.server));
        return;
      }
      if (update.status?.server === "running") {
        running = true;
      }
      if (update.screen) {
        screen = update.screen;
      }
      if (running && screen?.cursor) {
        window.clearTimeout(timer);
        unsub();
        resolve(screen);
      }
    });
  });
}

function rowText(screen: Screen, row: number): string {
  return screen.rows[row]?.map((cell) => cell.text).join("") ?? "";
}

function insertCol(screen: Screen, row: number): number {
  const cells = screen.rows[row] ?? [];
  let col = 0;
  while (col < cells.length && cells[col]!.text !== "" && cells[col]!.text !== " ") {
    col += 1;
  }
  return col;
}

function benchPane(): string {
  return lastNotice?.screen.pane ?? "";
}

async function leavePrompt(source: PtyraSource): Promise<void> {
  // At a verified prompt the server holds printable keys in the line editor
  // and writes nothing to the PTY, so the canvas never sees an echo. A
  // foreground sleep yields the editor; the tty still echoes each key.
  await withTimeout(promptReady, ATTACH_TIMEOUT_MS, "first prompt");
  await source.sendKeys(benchPane(), "sleep 120\r");
  await armWait(
    (notice) => notice.screen.rows.some((_, row) => rowText(notice.screen, row).includes("sleep 120")),
    ATTACH_TIMEOUT_MS,
    "sleep start",
    true,
  );
  const probe = "z";
  for (let attempt = 0; attempt < 20; attempt += 1) {
    await armWait((notice) => Boolean(notice.screen.cursor), KEY_TIMEOUT_MS, "cursor", true);
    const before = lastNotice?.screen;
    const cursor = before?.cursor;
    if (!before || !cursor) {
      continue;
    }
    const row = cursor.row;
    const col = insertCol(before, row);
    if (rowText(before, row).includes(probe)) {
      await clearEcho(source, probe);
      continue;
    }
    const painted = armWait(
      (notice) => cellText(notice.screen, row, col) === probe,
      800,
      "echo probe",
    );
    await source.sendKeys(benchPane(), probe);
    try {
      await painted;
      const erased = armWait(
        (notice) => !rowText(notice.screen, row).includes(probe),
        KEY_TIMEOUT_MS,
        "echo probe erase",
      );
      const erasing = source.sendKeys(benchPane(), "\x7f");
      await erased;
      await erasing;
      return;
    } catch {
      await source.sendKeys(benchPane(), "\x7f");
      await new Promise((resolve) => window.setTimeout(resolve, 100));
    }
  }
  throw new Error("tty echo did not start");
}

async function clearEcho(source: PtyraSource, ch: string): Promise<void> {
  for (let n = 0; n < 8; n += 1) {
    const screen = lastNotice?.screen;
    const cursor = screen?.cursor;
    if (!screen || !cursor) {
      throw new Error("no cursor before erase");
    }
    if (!rowText(screen, cursor.row).includes(ch)) {
      return;
    }
    const erased = armWait(
      (notice) => !rowText(notice.screen, cursor.row).includes(ch),
      1000,
      "erase echo",
    );
    const erasing = source.sendKeys(benchPane(), "\x7f");
    try {
      await erased;
      await erasing;
      return;
    } catch {
      await erasing.catch(() => undefined);
      // Try again if the tty has not yet cleared the echoed char.
    }
  }
  throw new Error("could not erase echoed char");
}

async function measureKeys(source: PtyraSource): Promise<number[]> {
  const times: number[] = [];
  let typed = 0;
  await clearEcho(source, "z");
  await clearEcho(source, "x");
  for (let i = 0; i < KEYS + KEY_WARM; i += 1) {
    await armWait((notice) => Boolean(notice.screen.cursor), KEY_TIMEOUT_MS, "cursor before key", true);
    const [latest] = await invoke<{ screen?: Screen }[]>("snapshot");
    const before = lastNotice?.screen ?? latest?.screen;
    const cursor = before?.cursor ?? latest?.screen?.cursor;
    if (!before || !cursor) {
      throw new Error("no cursor before key");
    }
    const row = cursor.row;
    if (typed === 0 && rowText(before, row).includes("x")) {
      await clearEcho(source, "x");
    }
    const ready = lastNotice?.screen ?? before;
    const col = insertCol(ready, row);
    const width = ready.rows[row]?.length ?? 80;
    if (typed > 0 && col >= width - 2) {
      await source.sendKeys(benchPane(), "\x7f".repeat(typed));
      await armWait((notice) => insertCol(notice.screen, row) === 0, KEY_TIMEOUT_MS, "line clear");
      typed = 0;
      i -= 1;
      continue;
    }
    const ch = "x";
    const beforeText = rowText(ready, row);
    const painted = armWait(
      (notice) =>
        rowText(notice.screen, row) !== beforeText &&
        (cellText(notice.screen, row, col) === ch ||
          (col > 0 && cellText(notice.screen, row, col - 1) === ch)),
      KEY_TIMEOUT_MS,
      `key ${i} row=${row} col=${col} before=${JSON.stringify(beforeText.trimEnd())} cursorWas=${cursor.row},${cursor.col}`,
    );
    const t0 = performance.now();
    const sending = source.sendKeys(benchPane(), ch);
    const notice = await painted;
    await sending;
    const dt = notice.at - t0;
    typed += 1;
    if (i >= KEY_WARM) {
      times.push(dt);
    }
    if (typed >= 40) {
      await source.sendKeys(benchPane(), "\x7f".repeat(typed));
      await armWait(
        (notice) => !rowText(notice.screen, row).includes(ch),
        KEY_TIMEOUT_MS,
        "line clear",
      );
      typed = 0;
    }
  }
  if (typed > 0) {
    await source.sendKeys(benchPane(), "\x7f".repeat(typed));
  }
  return times;
}

function benchCell(frame: number, row: number, col: number): Screen["rows"][number][number] {
  const n = frame * 7 + row * 13 + col;
  return {
    text: frame % 2 === 0 ? "A" : "B",
    width: 1,
    fg: { kind: "rgb", r: (n * 37) & 255, g: (n * 91) & 255, b: (n * 53) & 255 },
    bg: n % 11 === 0 ? { kind: "indexed", index: n % 256 } : { kind: "default" },
    attrs: n % 5 === 0 ? { bold: true } : {},
    underline: { style: "none" },
  };
}

function benchScreen(frame: number): Screen {
  const rows: Screen["rows"] = [];
  for (let row = 0; row < 60; row += 1) {
    const cells: Screen["rows"][number] = [];
    for (let col = 0; col < 200; col += 1) {
      cells.push(benchCell(frame, row, col));
    }
    rows.push(cells);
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

async function measureRepaint(source: MuxSource, allowLive: { current: boolean }): Promise<number[]> {
  // Draw-only: each 200x60 screen is painted by CellCanvas at the window
  // devicePixelRatio. Tauri delivery of every 200x60 JSON frame is too slow
  // to finish 1000 keys and 1000 repaints inside the 120 s cap.
  allowLive.current = false;
  const times: number[] = [];
  const total = REPAINTS + REPAINT_WARM;
  for (let frame = 0; frame < total; frame += 1) {
    const painted = armWait(
      (notice) => notice.screen.pane === "bench" && notice.screen.seq === frame,
      KEY_TIMEOUT_MS,
      `repaint ${frame}`,
    );
    source.push(benchScreen(frame));
    const notice = await painted;
    if (frame >= REPAINT_WARM) {
      times.push(notice.drawMs);
    }
  }
  return times;
}

let started = false;

export async function runDeskBench(): Promise<void> {
  if (started) {
    return;
  }
  started = true;
  const root = document.getElementById("root");
  if (!root) {
    await fail("missing root");
    return;
  }
  setPaintNotice(onPaint);
  const live = createTauriSource();
  const allowLive = { current: true };
  const source = muxSource(live, allowLive);
  createRoot(root).render(
    createElement(
      "div",
      { className: "app" },
      createElement(
        "div",
        { className: "center", style: { height: "100%" } },
        createElement(CellCanvas, { source }),
      ),
    ),
  );
  try {
    await waitUntilRunning(source);
    await armWait((notice) => Boolean(notice.screen.cursor), ATTACH_TIMEOUT_MS, "first paint", true);
    await leavePrompt(source);
    const keys = stats(await measureKeys(source));
    const repaint = stats(await measureRepaint(source, allowLive));
    await invoke("bench_done", {
      keysP50: keys.p50,
      keysP99: keys.p99,
      repaintP50: repaint.p50,
      repaintP99: repaint.p99,
    });
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    await fail(message);
  }
}
