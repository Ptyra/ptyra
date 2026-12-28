import { useEffect, useRef, useState, type MutableRefObject } from "react";
import "./cells.css";
import { terminalSelection, type Selected } from "./selection.ts";
import type { Font, MouseInput, PtyraSource, Screen } from "../source.ts";
import { quotePath, readDraft } from "../files.ts";
import { matchCommands } from "./commands.ts";
import { keysFromEvent } from "./keys.ts";
import { createGlPainter, type GlPainter } from "./gl.ts";
import { collectDirtyRows, defaultBackground, drawRows, historyScreen, withEditor, type Metrics } from "./render.ts";

export type PaintNotice = {
  screen: Screen;
  drawMs: number;
  at: number;
};

let paintNotice: ((notice: PaintNotice) => void) | null = null;

export function setPaintNotice(next: ((notice: PaintNotice) => void) | null): void {
  paintNotice = next;
}

// Prompt themes (p10k, starship) draw icons from a Nerd Font's private-use area.
// The system mono font sets the look; the bundled symbols font (cells.css)
// supplies those icons by per-glyph fallback.
const SYSTEM_FONT = 'ui-monospace, SFMono-Regular, Menlo, "ptyra-symbols", monospace';
const DEFAULT_FONT: Font = { family: "System", size: 13 };

let terminalFont: Font = DEFAULT_FONT;
const fontListeners = new Set<() => void>();

export function setTerminalFont(next?: Font): void {
  terminalFont = next && next.family && next.size >= 9 && next.size <= 32 ? next : DEFAULT_FONT;
  for (const listener of fontListeners) listener();
}

function fontCss(font: Font = terminalFont): string {
  const family = font.family === "System" || !font.family
    ? SYSTEM_FONT
    : `"${font.family}", "ptyra-symbols", monospace`;
  return `${font.size}px ${family}`;
}

function rowHeightOf(size: number): number {
  return Math.max(1, Math.round(18 * size / 13));
}

let measureCtx: CanvasRenderingContext2D | null = null;

function currentDpr(): number {
  const dpr = window.devicePixelRatio;
  return dpr > 0 ? dpr : 1;
}

function fontContext(): CanvasRenderingContext2D | null {
  if (measureCtx) {
    return measureCtx;
  }
  const canvas = document.createElement("canvas");
  measureCtx = canvas.getContext("2d");
  return measureCtx;
}

function measure(dpr: number): Metrics {
  const font = fontCss();
  const ctx = fontContext();
  if (ctx) {
    ctx.font = font;
    const cellW = Math.max(1, Math.ceil(ctx.measureText("M").width));
    return { cellW, cellH: rowHeightOf(terminalFont.size), font, dpr };
  }
  return { cellW: 8, cellH: rowHeightOf(terminalFont.size), font, dpr };
}

function contentBox(wrap: HTMLElement): { width: number; height: number } {
  const style = getComputedStyle(wrap);
  const padX = (parseFloat(style.paddingLeft) || 0) + (parseFloat(style.paddingRight) || 0);
  const padY = (parseFloat(style.paddingTop) || 0) + (parseFloat(style.paddingBottom) || 0);
  return {
    width: Math.max(0, (wrap.clientWidth || 0) - padX),
    height: Math.max(0, (wrap.clientHeight || 0) - padY),
  };
}

function paletteEqual(a: Screen["palette"], b: Screen["palette"]): boolean {
  if (a === b) {
    return true;
  }
  if (a.length !== b.length) {
    return false;
  }
  for (let i = 0; i < a.length; i += 1) {
    const left = a[i]!;
    const right = b[i]!;
    if (left[0] !== right[0] || left[1] !== right[1] || left[2] !== right[2] || left[3] !== right[3]) {
      return false;
    }
  }
  return true;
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

function specialKeys(event: KeyboardEvent): string | null {
  const keys = keysFromEvent(event);
  if (keys === null) {
    return null;
  }
  if (event.key.length === 1 && !event.ctrlKey && !event.altKey) {
    return null;
  }
  return keys;
}

/** Past commands matching what is typed. `at` is the highlighted one, or -1. `x`, `y` and `height` place the cursor. */
type Menu = { typed: string; items: string[]; at: number; x: number; y: number; height: number };

export type SelectionAction = { label: string; run: (text: string) => void };

export function CellCanvas({
  source,
  pane,
  screen,
  focused = true,
  focusedRef,
  selectionActions,
  commands,
  onError,
}: {
  source: PtyraSource;
  pane?: string;
  screen?: Screen;
  focused?: boolean;
  focusedRef?: MutableRefObject<string | undefined>;
  selectionActions?: SelectionAction[];
  /** Past commands, newest first, offered while typing at the prompt. */
  commands?: string[];
  onError?: (message: string) => void;
}) {
  const [menu, setMenu] = useState<Menu | null>(null);
  const menuRef = useRef<Menu | null>(null);
  const pickRef = useRef<(index: number) => void>(() => {});
  const commandsRef = useRef(commands);
  commandsRef.current = commands;
  const onErrorRef = useRef(onError);
  onErrorRef.current = onError;
  const [selected, setSelected] = useState<Selected | null>(null);
  const [copied, setCopied] = useState<string>();
  const selectedRef = useRef<Selected | null>(null);
  const selectionRef = useRef<ReturnType<typeof terminalSelection> | null>(null);
  const wrapRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const lastRef = useRef<Screen | null>(null);
  const rawRef = useRef<Screen | null>(null);
  const editorRef = useRef<string | null>(null);
  const metricsRef = useRef<Metrics | null>(null);
  // A lost GPU context (sleep, GPU switch) leaves a WebGL canvas blank for good:
  // a fresh canvas gets a fresh context, and resubscribing repaints the screen.
  const [generation, setGeneration] = useState(0);
  // Glyphs drawn before the symbols font loads are cached blank: repaint once it is in.
  useEffect(() => {
    let live = true;
    document.fonts?.load(fontCss(), "\uf179").then(
      (faces) => {
        if (live && faces.length > 0) {
          setGeneration((n) => n + 1);
        }
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, []);

  useEffect(() => {
    const bump = () => {
      setGeneration((n) => n + 1);
      void document.fonts?.load(fontCss(), "\uf179");
    };
    fontListeners.add(bump);
    return () => {
      fontListeners.delete(bump);
    };
  }, []);

  useEffect(() => {
    const wrap = wrapRef.current;
    const canvas = canvasRef.current;
    const input = inputRef.current;
    if (!wrap || !canvas || !input) {
      return;
    }
    metricsRef.current = null;
    const viewport = wrap.parentElement!;
    const spacer = wrap.nextElementSibling as HTMLElement;
    lastRef.current = null;
    rawRef.current = null;
    editorRef.current = null;
    let scale = 1;
    const selection = terminalSelection(canvas, input, () => lastRef.current, () => {
      const m = metricsRef.current;
      return m && { ...m, cellW: m.cellW * scale, cellH: m.cellH * scale };
    }, (next) => {
      selectedRef.current = next;
      setSelected(next);
      setCopied(undefined);
    });
    selectionRef.current = selection;
    const painter: GlPainter | null = createGlPainter(canvas);
    const ctx = painter ? null : canvas.getContext("2d");

    let box = contentBox(wrap);
    let lastBg = "";
    let lastCssW = "";
    let lastCssH = "";
    const dirty: number[] = [];

    let history: Screen | undefined;
    let navigation: { bottom?: number; delta: number; busy: boolean } | undefined;
    let pixels = 0;
    let available = 0;
    let takesWheel = false;
    let takesMouse = false;
    // The pane's row drawn at the top: a short view crops rows, a tall one puts history above them.
    let topRow = 0;
    let offset = 0;
    const rowHeight = () => (metricsRef.current?.cellH ?? 18) * scale;
    const visibleRows = (screen: Screen) => {
      const count = Math.floor(box.height / rowHeight()) || screen.rows.length;
      return window.innerWidth < 700 && screen.buffer === "primary" ? count : Math.min(screen.rows.length, count);
    };
    let above: Screen["rows"] = [];
    const pageKey = (s: Screen, rows: number) => [s.pane, available, rows, s.rows.length, colsOf(s)].join("/");
    let loaded = "";
    let timer: number | undefined;
    let disposed = false;
    // Read the bottom page and release its frozen snapshot before any manual scroll.
    const fillAbove = async () => {
      timer = undefined;
      const live = rawRef.current;
      if (disposed || navigation || !live || !source.scroll || live.buffer !== "primary") return;
      const rows = visibleRows(live);
      if (rows <= live.rows.length || !available) return;
      const key = pageKey(live, rows);
      loaded = key;
      try {
        const [page] = await Promise.all([source.scroll(live.pane, rows, 0), source.scroll(live.pane, 0, 0)]);
        if (disposed || navigation || !page || loaded !== key || !rawRef.current) return;
        const count = Math.max(0, Math.min(rows - live.rows.length, available - page.top));
        above = historyScreen(live, page.lines.slice(0, count), page.styles).rows;
        paint(rawRef.current);
        syncScroll(0);
      } catch (error) {
        console.warn("Unable to fill terminal history", error);
      }
    };
    const syncScroll = (distance: number) => {
      const live = rawRef.current;
      const extra = live ? live.rows.length - visibleRows(live) : 0;
      const height = rowHeight();
      const total = navigation?.bottom ?? Math.max(0, available + extra);
      const size = total * height + "px";
      // Moving a viewport that is already on this row would cut short the swipe that brought it here.
      if (distance && distance === offset && spacer.style.height === size) return;
      spacer.style.height = size;
      offset = distance;
      viewport.scrollTop = (total - distance) * height;
    };
    const showMenu = (next: Menu | null) => {
      if (next === menuRef.current) return;
      menuRef.current = next;
      setMenu(next);
    };
    // Text the menu stays closed for: what a pick replaced, or everything after Escape.
    let quiet: string[] | "all" = [];
    // A key went out that the server has not answered, so the text on screen may be old.
    let stale = false;
    const updateMenu = (screen: Screen) => {
      const typed = editorRef.current ?? "";
      if (!typed) quiet = [];
      const m = metricsRef.current;
      const cursor = screen.cursor;
      const items = history || !m || !cursor || quiet === "all" || quiet.includes(typed)
        ? [] : matchCommands(commandsRef.current ?? [], typed);
      if (!items.length) return showMenu(null);
      const old = menuRef.current;
      const x = canvas.offsetLeft + cursor!.col * m!.cellW * scale;
      const y = canvas.offsetTop + cursor!.row * m!.cellH * scale;
      const height = m!.cellH * scale;
      const same = old?.typed === typed && old.items.join("\n") === items.join("\n");
      if (same && old.x === x && old.y === y && old.height === height) return;
      showMenu({ typed, items, at: same ? old.at : -1, x, y, height });
    };
    const pickCommand = (index: number) => {
      const open = menuRef.current;
      const command = open?.items[index];
      const target = targetPane();
      if (!open || !command || stale || !target) return;
      quiet = [open.typed, command];
      showMenu(null);
      send(target, "\x7f".repeat([...open.typed].length) + command);
      input.focus();
    };
    pickRef.current = pickCommand;
    /** Whether the open menu took this key. Only Down enters the list, so every other key still means what it did. */
    const menuKey = (event: KeyboardEvent): boolean => {
      const open = menuRef.current;
      if (!open || event.ctrlKey || event.altKey || event.shiftKey || !keysAllowed()) return false;
      if (event.key === "Escape") {
        quiet = "all";
        showMenu(null);
      } else if (event.key === "ArrowDown") {
        showMenu({ ...open, at: Math.min(open.at + 1, open.items.length - 1) });
      } else if (open.at < 0) {
        return false;
      } else if (event.key === "ArrowUp") {
        showMenu({ ...open, at: open.at - 1 });
      } else if (event.key === "Tab" || event.key === "Enter") {
        pickCommand(open.at);
      } else {
        return false;
      }
      event.preventDefault();
      return true;
    };
    const paint = (screen: Screen) => {
      rawRef.current = screen;
      screen = history ?? withEditor(screen, editorRef.current);
      topRow = 0;
      const t0 = paintNotice ? performance.now() : 0;
      const dpr = currentDpr();
      let metrics = metricsRef.current;
      if (!metrics || metrics.dpr !== dpr) {
        metrics = measure(dpr);
        metricsRef.current = metrics;
      }
      // Fit the desktop-owned grid without resizing its shell.
      const gridWidth = colsOf(screen) * metrics.cellW;
      scale = window.innerWidth < 700 && box.width && gridWidth ? Math.min(1.25, box.width / gridWidth) : 1;
      const visible = visibleRows(screen);
      if (!disposed && !navigation && available && visible > screen.rows.length && source.scroll) {
        const key = pageKey(screen, visible);
        if (loaded !== key && timer === undefined) timer = window.setTimeout(fillAbove, 80);
        const prefix = above.slice(-(visible - screen.rows.length));
        topRow = -prefix.length;
        screen = { ...screen, rows: prefix.concat(screen.rows),
          cursor: screen.cursor && { ...screen.cursor, row: screen.cursor.row + prefix.length } };
      }
      if (!history && screen.rows.length > visible) {
        const first = Math.max(0, (screen.cursor?.row ?? screen.rows.length - 1) + 1 - visible);
        topRow = first;
        screen = { ...screen, rows: screen.rows.slice(first, first + visible),
          cursor: screen.cursor && { ...screen.cursor, row: screen.cursor.row - first } };
      }
      const cols = colsOf(screen);
      const width = Math.max(cols * metrics.cellW, box.width / scale || 0);
      const height = Math.max(screen.rows.length * metrics.cellH, box.height / scale || 0);
      const cssW = `${width * scale}px`;
      const cssH = `${height * scale}px`;
      if (cssW !== lastCssW) {
        canvas.style.width = cssW;
        lastCssW = cssW;
      }
      if (cssH !== lastCssH) {
        canvas.style.height = cssH;
        lastCssH = cssH;
      }
      const bg = defaultBackground(screen.palette);
      if (bg !== lastBg) {
        wrap.style.background = bg;
        lastBg = bg;
      }
      updateMenu(screen);
      const last = lastRef.current;
      let resized = false;
      if (!painter && !ctx) {
        lastRef.current = screen;
        return;
      }
      if (painter) {
        resized = painter.resize(width, height, dpr);
      } else if (ctx) {
        const backW = Math.max(1, Math.round(width * dpr));
        const backH = Math.max(1, Math.round(height * dpr));
        resized = canvas.width !== backW || canvas.height !== backH;
        if (resized) {
          canvas.width = backW;
          canvas.height = backH;
        }
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      }
      const full =
        resized ||
        !last ||
        last.pane !== screen.pane ||
        last.buffer !== screen.buffer ||
        last.rows.length !== screen.rows.length ||
        !paletteEqual(last.palette, screen.palette);

      collectDirtyRows(last, screen, full, dirty);
      if (painter) {
        if (full || dirty.length > 0) {
          painter.paint(screen, metrics, full ? null : dirty);
        }
      } else if (ctx) {
        if (full) {
          ctx.fillStyle = bg;
          ctx.fillRect(0, 0, width, height);
        }
        for (const y of dirty) {
          ctx.clearRect(0, y * metrics.cellH, width, metrics.cellH);
        }
        if (dirty.length > 0) {
          drawRows(ctx, screen, metrics, dirty);
        }
      }
      lastRef.current = screen;
      if (last && last.pane !== screen.pane) selection.clear();
      else selection.refresh();
      if (paintNotice) {
        const at = performance.now();
        paintNotice({ screen, drawMs: at - t0, at });
      }
    };

    const reportSize = () => {
      const metrics = metricsRef.current ?? measure(currentDpr());
      metricsRef.current = metrics;
      box = contentBox(wrap);
      // A hidden or not yet laid out canvas has no size: report nothing rather than one
      // cell, or a shell redraws its prompt as if it wrapped and erases the screen.
      const cols = Math.floor(box.width / metrics.cellW);
      const rows = Math.floor(box.height / metrics.cellH);
      if (cols < 1 || rows < 1) {
        return;
      }
      const target = pane ?? rawRef.current?.pane ?? "";
      if (target) {
        void source.resize(target, rows, cols);
      }
    };

    let composing = false;
    let skipInput = false;
    const holdInput = () => {
      skipInput = true;
      queueMicrotask(() => {
        skipInput = false;
      });
    };
    let prefix = "";
    const clearInput = () => {
      // iOS may suppress Backspace entirely on an empty textarea.
      prefix = window.innerWidth < 700 ? "\u200b" : "";
      input.value = prefix;
    };
    const targetPane = () => pane ?? rawRef.current?.pane ?? "";
    const resume = () => {
      pixels = 0;
      if (!navigation) return;
      navigation = undefined;
      history = undefined;
      delete wrap.dataset.scrollback;
      syncScroll(0);
      void source.scroll?.(targetPane(), 0, 0).catch(() => {});
      if (rawRef.current) paint(rawRef.current);
    };

    const scroll = async (delta: number) => {
      const live = rawRef.current;
      if (!source.scroll || !live?.rows.length || (!navigation && delta >= 0)) return;
      loaded = "";
      const nav = navigation ??= { delta: 0, busy: false };
      nav.delta += delta;
      if (nav.busy) return;
      nav.busy = true;
      const rows = visibleRows(live);
      try {
        // The first pull freezes this view at the bottom. Coalesce wheel events while awaiting a page.
        if (nav.bottom === undefined) {
          const bottom = await source.scroll(live.pane, rows, 0);
          if (navigation !== nav || !bottom) return;
          nav.bottom = bottom.top;
          if (!bottom.top) return resume();
        }
        while (nav.delta && navigation === nav) {
          const step = nav.delta;
          nav.delta = 0;
          const page = await source.scroll(live.pane, rows, step);
          if (navigation !== nav || !page) return;
          if (page.top >= nav.bottom) return resume();
          selection.clear();
          history = historyScreen(live, page.lines, page.styles);
          wrap.dataset.scrollback = String(nav.bottom - page.top);
          if (!nav.delta) syncScroll(nav.bottom - page.top);
          paint(rawRef.current!);
        }
      } catch (error) {
        if (navigation === nav) {
          resume();
          console.warn("Unable to read terminal scrollback", error);
        }
      } finally {
        nav.busy = false;
      }
    };

    const onScroll = () => {
      const height = rowHeight();
      const distance = Math.round((viewport.scrollHeight - viewport.clientHeight - viewport.scrollTop) / height);
      const delta = offset - Math.max(0, distance);
      offset -= delta;
      if (delta) void scroll(delta);
    };
    /** The pane's cell under the pointer. A pointer outside the pane gets the nearest one. */
    const cellAt = (at: { clientX: number; clientY: number }, live: Screen) => {
      const rect = canvas.getBoundingClientRect();
      const clamp = (n: number, count: number) => Math.max(0, Math.min(count - 1, n));
      return {
        row: clamp(Math.floor((at.clientY - rect.top) / rowHeight()) + topRow, live.rows.length),
        col: clamp(Math.floor((at.clientX - rect.left) / ((metricsRef.current?.cellW ?? 9) * scale)), colsOf(live)),
      };
    };
    // A full-screen program scrolls its own page, so the wheel and a finger's drag go to it.
    const toProgram = (event: Event, at: { clientX: number; clientY: number }, deltaY: number) => {
      const live = rawRef.current;
      if (!takesWheel || navigation || !source.wheel || !live?.rows.length) return false;
      event.preventDefault();
      const height = rowHeight();
      pixels += deltaY;
      const lines = Math.trunc(pixels / height);
      pixels -= lines * height;
      if (!lines) return true;
      const { row, col } = cellAt(at, live);
      void source.wheel(targetPane(), row, col, lines).catch(() => {});
      return true;
    };
    // A program that took the mouse gets clicks and drags. With Shift they select text here.
    let held: { target: string; button: MouseInput["button"]; row: number; col: number } | undefined;
    const forProgram = (event: MouseEvent) =>
      takesMouse && !navigation && !event.shiftKey && event.target === input && keysAllowed();
    const sendMouse = (action: MouseInput["action"], event: MouseEvent) => {
      if (!held) return;
      const { target, button, row, col } = held;
      void source.mouse?.(target, { row, col, action, button, ctrl: event.ctrlKey, alt: event.altKey }).catch(() => {});
    };
    const onMouseDown = (event: MouseEvent) => {
      const live = rawRef.current;
      const button = (["left", "middle", "right"] as const)[event.button];
      if (!button || !source.mouse || !live?.rows.length || !forProgram(event)) return;
      event.preventDefault();
      if (held) return;
      selection.clear();
      held = { target: targetPane(), button, ...cellAt(event, live) };
      sendMouse("press", event);
      window.addEventListener("mousemove", onMouseMove);
      window.addEventListener("mouseup", onMouseUp);
    };
    const onMouseMove = (event: MouseEvent) => {
      const live = rawRef.current;
      if (!held || !live?.rows.length) return;
      // The button went up where this page could not see it.
      if (!event.buttons) return endMouse(event);
      const at = cellAt(event, live);
      if (at.row === held.row && at.col === held.col) return;
      Object.assign(held, at);
      sendMouse("move", event);
    };
    const onMouseUp = (event: MouseEvent) => {
      if (!held || (["left", "middle", "right"] as const)[event.button] !== held.button) return;
      event.preventDefault();
      if (rawRef.current?.rows.length) Object.assign(held, cellAt(event, rawRef.current));
      endMouse(event);
    };
    const endMouse = (event: MouseEvent) => {
      sendMouse("release", event);
      dropMouse();
    };
    const dropMouse = () => {
      held = undefined;
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
    };
    const onContextMenu = (event: MouseEvent) => {
      if (source.mouse && forProgram(event)) event.preventDefault();
    };
    let finger = 0;
    const onTouchStart = (event: TouchEvent) => {
      finger = event.touches[0].clientY;
      pixels = 0;
    };
    const onTouchMove = (event: TouchEvent) => {
      const touch = event.touches[0];
      if (event.touches.length === 1) toProgram(event, touch, finger - touch.clientY);
      finger = touch.clientY;
    };
    const onWheel = (event: WheelEvent) => {
      if (!source.scroll || event.ctrlKey || !event.deltaY) return;
      const unit = event.deltaMode === 1 ? rowHeight() : event.deltaMode === 2 ? box.height : 1;
      if (toProgram(event, event, event.deltaY * unit)) return;
      if (available && viewport.scrollHeight > viewport.clientHeight) return;
      event.preventDefault();
      const height = rowHeight();
      pixels += event.deltaY * unit;
      const delta = Math.trunc(pixels / height);
      pixels -= delta * height;
      if (delta) void scroll(delta);
    };

    const keysAllowed = () => {
      if (focusedRef && pane) {
        return focusedRef.current === pane;
      }
      return focused;
    };
    const send = (target: string, keys: string) => {
      stale = true;
      void source.sendKeys(target, keys);
    };
    const sendText = (text: string) => {
      resume();
      if (text && keysAllowed()) {
        const target = targetPane();
        if (target) {
          if (window.innerWidth < 700) void source.paste(target, text);
          else send(target, text);
        }
      }
      clearInput();
    };
    const onKey = (event: KeyboardEvent) => {
      if (selection.copyShortcut(event) || (event.metaKey && event.key !== "Backspace")) {
        return;
      }
      if (["Control", "Shift", "Alt"].includes(event.key)) return;
      const popup = selectedRef.current;
      selection.clear();
      if (popup && event.key === "Escape") {
        event.preventDefault();
        return;
      }
      if (source.scroll && event.shiftKey && (event.key === "PageUp" || event.key === "PageDown")) {
        event.preventDefault();
        void scroll((event.key === "PageUp" ? -1 : 1) * (rawRef.current?.rows.length ?? 1));
        return;
      }
      if (menuKey(event)) return;
      if (navigation && (event.key === "Escape" || event.key === "End")) {
        event.preventDefault();
        resume();
        return;
      }
      resume();
      const keys = specialKeys(event);
      if (keys === null) {
        return;
      }
      event.preventDefault();
      holdInput();
      clearInput();
      if (!keysAllowed()) {
        return;
      }
      const target = targetPane();
      if (target) {
        send(target, keys);
      }
    };
    const mobileText = () => input.value.startsWith(prefix) ? input.value.slice(prefix.length) : input.value;
    const mobileKey = (event: InputEvent) => {
      if (window.innerWidth >= 700) return null;
      if (event.inputType === "deleteContentBackward") return "\x7f";
      if (["insertLineBreak", "insertParagraph"].includes(event.inputType) || event.data === "\n" || event.data === "\r") return "\r";
      return null;
    };
    const onBeforeInput = (event: InputEvent) => {
      if (window.innerWidth >= 700 || composing || event.isComposing || !event.cancelable) return;
      const key = mobileKey(event);
      if (!key) return;
      event.preventDefault();
      resume();
      const target = targetPane();
      if (!skipInput && target && keysAllowed()) void source.sendKeys(target, key);
      clearInput();
    };
    const onInput = (event: Event) => {
      const ie = event as InputEvent;
      if (composing || ie.isComposing) return;
      if (skipInput) {
        skipInput = false;
        clearInput();
        return;
      }
      const text = mobileText().replace(/\r\n/g, "\n");
      const key = mobileKey(ie) ?? (window.innerWidth < 700 && text === "\n" ? "\r" : null);
      if (key) {
        resume();
        const target = targetPane();
        if (target && keysAllowed()) void source.sendKeys(target, key);
        clearInput();
        return;
      }
      if (text === "\n" || text === "\r") {
        clearInput();
        return;
      }
      sendText(text);
    };
    // A terminal carries only text, so a pasted image goes in as the path of a saved copy.
    const pasteFiles = async (target: string, files: File[]) => {
      try {
        const paths: string[] = [];
        for (const file of files) {
          const { name, mime, data } = await readDraft(file);
          paths.push(quotePath((await source.attach!({ name, mime, data })).path));
        }
        await source.paste(target, paths.join(" ") + " ");
      } catch (error) {
        onErrorRef.current?.(error instanceof Error ? error.message : "Could not paste that file.");
      }
    };
    const onPaste = (event: ClipboardEvent) => {
      resume();
      selection.clear();
      event.preventDefault();
      holdInput();
      clearInput();
      const text = event.clipboardData?.getData("text") ?? "";
      const files = [...(event.clipboardData?.files ?? [])];
      const target = targetPane();
      if (!target || !keysAllowed()) return;
      if (text) void source.paste(target, text);
      else if (files.length && source.attach) void pasteFiles(target, files);
    };
    const onCompositionStart = () => {
      composing = true;
    };
    const onCompositionEnd = (event: CompositionEvent) => {
      composing = false;
      holdInput();
      sendText(event.data || mobileText());
    };
    const focusInput = () => {
      input.focus();
    };

    const onDpr = () => {
      metricsRef.current = null;
      reportSize();
      if (rawRef.current) {
        paint(rawRef.current);
      }
      armDpr();
    };

    let dprQuery: MediaQueryList | null = null;
    const armDpr = () => {
      dprQuery?.removeEventListener("change", onDpr);
      if (typeof window.matchMedia !== "function") {
        dprQuery = null;
        return;
      }
      dprQuery = window.matchMedia(`(resolution: ${currentDpr()}dppx)`);
      dprQuery.addEventListener("change", onDpr);
    };

    const onContextLost = (event: Event) => {
      event.preventDefault();
      setGeneration((n) => n + 1);
    };
    canvas.addEventListener("webglcontextlost", onContextLost);
    viewport.addEventListener("scroll", onScroll);
    wrap.addEventListener("wheel", onWheel, { passive: false });
    wrap.addEventListener("touchstart", onTouchStart, { passive: true });
    wrap.addEventListener("touchmove", onTouchMove, { passive: false });
    // Before the selection's own listener, which leaves a claimed press alone.
    wrap.addEventListener("mousedown", onMouseDown, true);
    wrap.addEventListener("contextmenu", onContextMenu);
    wrap.addEventListener("mousedown", focusInput);
    clearInput();
    input.addEventListener("beforeinput", onBeforeInput);
    input.addEventListener("keydown", onKey);
    input.addEventListener("input", onInput);
    input.addEventListener("paste", onPaste);
    input.addEventListener("compositionstart", onCompositionStart);
    input.addEventListener("compositionend", onCompositionEnd);
    const observer =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(() => {
            reportSize();
            // A zoom or split changes the page size, so scrolled-back rows no longer line up.
            // A phone's own bars resize the page mid-swipe, so it keeps its place.
            if (window.innerWidth >= 700) resume();
            if (!navigation) syncScroll(0);
            if (rawRef.current) {
              paint(rawRef.current);
            }
          });
    observer?.observe(wrap);
    armDpr();
    reportSize();

    let lastPane: string | null = null;
    let lastShown: string | null = null;
    const unsub = source.subscribe((update) => {
      const owner = update.pane ?? update.screen?.pane ?? update.shown;
      if (pane && owner && owner !== pane) return;
      if (update.wheel !== undefined && takesWheel !== update.wheel) {
        takesWheel = update.wheel;
        pixels = 0;
        if (takesWheel) resume();
      }
      if (update.mouse !== undefined) takesMouse = update.mouse;
      if (update.scrollback_rows !== undefined && available !== update.scrollback_rows) {
        available = update.scrollback_rows;
        if (!navigation && rawRef.current && !update.screen && window.innerWidth < 700) paint(rawRef.current);
        if (!navigation) syncScroll(0);
      }
      if (update.editor !== undefined) {
        stale = false;
        editorRef.current = update.editor;
      } else if (update.shown !== undefined || update.status !== undefined) {
        editorRef.current = null;
      }
      const screenPane = update.screen?.pane;
      const paneChanged = screenPane !== undefined && lastPane !== null && screenPane !== lastPane;
      const shownChanged = update.shown !== undefined && lastShown !== null && update.shown !== lastShown;
      if (paneChanged || shownChanged) {
        above = [];
        loaded = "";
        reportSize();
      }
      if (screenPane !== undefined) {
        lastPane = screenPane;
      }
      if (update.shown !== undefined) {
        lastShown = update.shown;
      }
      if (update.screen && (!pane || update.screen.pane === pane)) {
        if (history && (history.rows.length !== visibleRows(update.screen) || colsOf(history) !== colsOf(update.screen))) resume();
        const resized = rawRef.current?.rows.length !== update.screen.rows.length;
        paint(update.screen);
        if (resized && !navigation) syncScroll(0);
      } else if (rawRef.current && (update.editor !== undefined || update.status !== undefined)) {
        paint(rawRef.current);
      }
    });
    reportSize();
    if (focused) {
      input.focus();
    }
    return () => {
      disposed = true;
      showMenu(null);
      window.clearTimeout(timer);
      viewport.removeEventListener("scroll", onScroll);
      wrap.removeEventListener("wheel", onWheel);
      wrap.removeEventListener("touchstart", onTouchStart);
      wrap.removeEventListener("touchmove", onTouchMove);
      resume();
      selection.dispose();
      unsub();
      observer?.disconnect();
      dprQuery?.removeEventListener("change", onDpr);
      canvas.removeEventListener("webglcontextlost", onContextLost);
      dropMouse();
      wrap.removeEventListener("mousedown", onMouseDown, true);
      wrap.removeEventListener("contextmenu", onContextMenu);
      wrap.removeEventListener("mousedown", focusInput);
      input.removeEventListener("beforeinput", onBeforeInput);
      input.removeEventListener("keydown", onKey);
      input.removeEventListener("input", onInput);
      input.removeEventListener("paste", onPaste);
      input.removeEventListener("compositionstart", onCompositionStart);
      input.removeEventListener("compositionend", onCompositionEnd);
    };
  }, [source, generation, pane]);

  useEffect(() => {
    if (screen && (!pane || screen.pane === pane)) {
      rawRef.current = screen;
    }
  }, [screen, pane]);

  useEffect(() => {
    if (focused) {
      inputRef.current?.focus();
    }
  }, [focused]);

  useEffect(() => {
    if (!selected) return;
    const away = (event: PointerEvent) => {
      if ((event.target as Element).closest?.(".selection-popup")) return;
      selectedRef.current = null;
      setSelected(null);
    };
    window.addEventListener("pointerdown", away);
    return () => window.removeEventListener("pointerdown", away);
  }, [selected]);

  const wrap = wrapRef.current;
  return (
    <div className="terminal-viewport">
      <div ref={wrapRef} className="pane-canvas-wrap">
        <canvas
          key={generation}
          ref={canvasRef}
          width={0} // the first paint sizes it: until then the default is a black box
          height={0}
          data-testid={pane ? `pane-canvas-${pane}` : "pane-canvas"}
        />
        <textarea
          key={`input-${generation}`}
          ref={inputRef}
          className="pane-input"
          data-testid={focused ? "pane-input" : pane ? `pane-input-${pane}` : "pane-input"}
          aria-label="Terminal input"
          enterKeyHint="enter"
          autoCapitalize="off"
          autoComplete="off"
          autoCorrect="off"
          spellCheck={false}
        />
        {menu && focused && wrap && !selected ? (
          <div
            className="command-menu"
            style={{
              ...(menu.x > wrap.clientWidth / 2
                ? { right: Math.max(4, wrap.clientWidth - menu.x) }
                : { left: Math.max(4, menu.x) }),
              maxWidth: `min(64ch, ${Math.max(menu.x, wrap.clientWidth - menu.x) - 4}px)`,
              ...(menu.y > wrap.clientHeight / 2
                ? { bottom: Math.max(4, wrap.clientHeight - menu.y + 4) }
                : { top: menu.y + menu.height + 4 }),
            }}
            onMouseDown={(event) => event.preventDefault()}
          >
            <div role="listbox" aria-label="Past commands">
              {menu.items.map((command, index) => (
                <button type="button" role="option" tabIndex={-1} key={command} title={command}
                  aria-selected={index === menu.at} onClick={() => pickRef.current(index)}>{command}</button>
              ))}
            </div>
            <p>{menu.at < 0 ? "↓ choose · Esc close" : "Tab use · Esc close"}</p>
          </div>
        ) : null}
        {selected && wrap ? (
          <div
            className="selection-popup"
            role="toolbar"
            aria-label="Selected text"
            style={{
              // Open toward the roomier side, so it stays inside the pane at any size.
              ...(selected.x > wrap.clientWidth / 2
                ? { right: Math.max(4, wrap.clientWidth - selected.x) }
                : { left: Math.max(4, selected.x) }),
              ...(selected.y > wrap.clientHeight / 2
                ? { bottom: Math.max(4, wrap.clientHeight - selected.y + 14) }
                : { top: Math.max(4, selected.y + 14) }),
            }}
            onMouseDown={(event) => event.preventDefault()}
          >
            <button type="button" onClick={() => {
              setCopied(selectionRef.current?.copy() ? "Copied" : "Copy failed");
            }}>{copied ?? "Copy"}</button>
            {selectionActions?.map(({ label, run }) => (
              <button type="button" key={label} onClick={() => {
                selectionRef.current?.clear();
                run(selected.text);
              }}>{label}</button>
            ))}
          </div>
        ) : null}
      </div>
      <div aria-hidden="true" />
    </div>
  );
}
