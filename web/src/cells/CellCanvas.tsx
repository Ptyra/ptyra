import { useEffect, useRef, useState, type MutableRefObject } from "react";
import "./cells.css";
import type { PtyraSource, Screen } from "../source.ts";
import { keysFromEvent } from "./keys.ts";
import { createGlPainter, type GlPainter } from "./gl.ts";
import { collectDirtyRows, defaultBackground, drawRows, withEditor, type Metrics } from "./render.ts";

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
const FONT = '13px ui-monospace, SFMono-Regular, Menlo, "ptyra-symbols", monospace';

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
  const ctx = fontContext();
  if (ctx) {
    ctx.font = FONT;
    const cellW = Math.max(1, Math.ceil(ctx.measureText("M").width));
    return { cellW, cellH: 18, font: FONT, dpr };
  }
  return { cellW: 8, cellH: 18, font: FONT, dpr };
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

export function CellCanvas({
  source,
  pane,
  screen,
  focused = true,
  focusedRef,
}: {
  source: PtyraSource;
  pane?: string;
  screen?: Screen;
  focused?: boolean;
  focusedRef?: MutableRefObject<string | undefined>;
}) {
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
    document.fonts?.load(FONT, "\uf179").then(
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
    const wrap = wrapRef.current;
    const canvas = canvasRef.current;
    const input = inputRef.current;
    if (!wrap || !canvas || !input) {
      return;
    }
    lastRef.current = null;
    rawRef.current = null;
    editorRef.current = null;
    const painter: GlPainter | null = createGlPainter(canvas);
    const ctx = painter ? null : canvas.getContext("2d");

    let box = contentBox(wrap);
    let lastBg = "";
    let lastCssW = "";
    let lastCssH = "";
    const dirty: number[] = [];

    const paint = (screen: Screen) => {
      rawRef.current = screen;
      screen = withEditor(screen, editorRef.current);
      const t0 = paintNotice ? performance.now() : 0;
      const dpr = currentDpr();
      let metrics = metricsRef.current;
      if (!metrics || metrics.dpr !== dpr) {
        metrics = measure(dpr);
        metricsRef.current = metrics;
      }
      const cols = colsOf(screen);
      const width = Math.max(cols * metrics.cellW, box.width || 0);
      const height = Math.max(screen.rows.length * metrics.cellH, box.height || 0);
      const cssW = `${width}px`;
      const cssH = `${height}px`;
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
    const clearInput = () => {
      input.value = "";
    };
    const targetPane = () => pane ?? rawRef.current?.pane ?? "";
    const keysAllowed = () => {
      if (focusedRef && pane) {
        return focusedRef.current === pane;
      }
      return focused;
    };
    const sendText = (text: string) => {
      if (text && keysAllowed()) {
        const target = targetPane();
        if (target) {
          void source.sendKeys(target, text);
        }
      }
      clearInput();
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.metaKey) {
        return;
      }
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
        void source.sendKeys(target, keys);
      }
    };
    const onInput = (event: Event) => {
      const ie = event as InputEvent;
      if (composing || ie.isComposing || skipInput) {
        skipInput = false;
        clearInput();
        return;
      }
      const text = input.value.replace(/\r\n/g, "\n");
      if (text === "\n" || text === "\r") {
        clearInput();
        return;
      }
      sendText(text);
    };
    const onPaste = (event: ClipboardEvent) => {
      event.preventDefault();
      holdInput();
      clearInput();
      const text = event.clipboardData?.getData("text") ?? "";
      if (text && keysAllowed()) {
        const target = targetPane();
        if (target) {
          void source.paste(target, text);
        }
      }
    };
    const onCompositionStart = () => {
      composing = true;
    };
    const onCompositionEnd = (event: CompositionEvent) => {
      composing = false;
      holdInput();
      sendText(event.data || input.value);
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
    wrap.addEventListener("mousedown", focusInput);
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
      if (update.editor !== undefined) {
        editorRef.current = update.editor;
      } else if (update.status !== undefined) {
        editorRef.current = null;
      }
      const screenPane = update.screen?.pane;
      const paneChanged = screenPane !== undefined && lastPane !== null && screenPane !== lastPane;
      const shownChanged = update.shown !== undefined && lastShown !== null && update.shown !== lastShown;
      if (paneChanged || shownChanged) {
        reportSize();
      }
      if (screenPane !== undefined) {
        lastPane = screenPane;
      }
      if (update.shown !== undefined) {
        lastShown = update.shown;
      }
      if (update.screen && (!pane || update.screen.pane === pane)) {
        paint(update.screen);
      } else if (rawRef.current && (update.editor !== undefined || update.status !== undefined)) {
        paint(rawRef.current);
      }
    });
    reportSize();
    if (focused) {
      input.focus();
    }
    return () => {
      unsub();
      observer?.disconnect();
      dprQuery?.removeEventListener("change", onDpr);
      canvas.removeEventListener("webglcontextlost", onContextLost);
      wrap.removeEventListener("mousedown", focusInput);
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

  return (
    <div ref={wrapRef} className="pane-canvas-wrap">
      <canvas
        key={generation}
        ref={canvasRef}
        data-testid={pane ? `pane-canvas-${pane}` : "pane-canvas"}
      />
      <textarea
        key={`input-${generation}`}
        ref={inputRef}
        className="pane-input"
        data-testid={focused ? "pane-input" : pane ? `pane-input-${pane}` : "pane-input"}
        aria-label="Terminal input"
        autoCapitalize="off"
        autoComplete="off"
        autoCorrect="off"
        spellCheck={false}
      />
    </div>
  );
}
