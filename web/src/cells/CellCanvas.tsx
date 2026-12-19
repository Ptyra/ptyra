import { useEffect, useRef } from "react";
import type { PtyraSource, Screen } from "../source.ts";
import { keysFromEvent } from "./keys.ts";
import { defaultBackground, drawRows, rowEqual, type Metrics } from "./render.ts";

export type PaintNotice = {
  screen: Screen;
  drawMs: number;
  at: number;
};

let paintNotice: ((notice: PaintNotice) => void) | null = null;

export function setPaintNotice(next: ((notice: PaintNotice) => void) | null): void {
  paintNotice = next;
}

const FONT = "13px ui-monospace, SFMono-Regular, Menlo, monospace";

function currentDpr(): number {
  const dpr = window.devicePixelRatio;
  return dpr > 0 ? dpr : 1;
}

function measure(ctx: CanvasRenderingContext2D, dpr: number): Metrics {
  ctx.font = FONT;
  const cellW = Math.max(1, Math.ceil(ctx.measureText("M").width));
  const cellH = 18;
  return { cellW, cellH, font: FONT, dpr };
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

export function CellCanvas({ source }: { source: PtyraSource }) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const lastRef = useRef<Screen | null>(null);
  const metricsRef = useRef<Metrics | null>(null);

  useEffect(() => {
    const wrap = wrapRef.current;
    const canvas = canvasRef.current;
    if (!wrap || !canvas) {
      return;
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) {
      return;
    }

    const paint = (screen: Screen) => {
      const t0 = paintNotice ? performance.now() : 0;
      const dpr = currentDpr();
      const metrics = measure(ctx, dpr);
      metricsRef.current = metrics;
      const cols = screen.rows.reduce((max, row) => Math.max(max, row.length), 0);
      const box = contentBox(wrap);
      const width = Math.max(cols * metrics.cellW, box.width || 0);
      const height = Math.max(screen.rows.length * metrics.cellH, box.height || 0);
      const backW = Math.max(1, Math.round(width * dpr));
      const backH = Math.max(1, Math.round(height * dpr));
      const last = lastRef.current;
      const resized = canvas.width !== backW || canvas.height !== backH;
      if (resized) {
        canvas.width = backW;
        canvas.height = backH;
      }
      canvas.style.width = `${width}px`;
      canvas.style.height = `${height}px`;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      const bg = defaultBackground(screen.palette);
      wrap.style.background = bg;
      const full =
        resized ||
        !last ||
        last.pane !== screen.pane ||
        last.buffer !== screen.buffer ||
        last.rows.length !== screen.rows.length ||
        !paletteEqual(last.palette, screen.palette);

      const dirty: number[] = [];
      if (full) {
        for (let y = 0; y < screen.rows.length; y += 1) {
          dirty.push(y);
        }
      } else {
        for (let y = 0; y < screen.rows.length; y += 1) {
          if (!rowEqual(last.rows[y], screen.rows[y])) {
            dirty.push(y);
          }
        }
        const cursorMoved =
          last.cursor?.row !== screen.cursor?.row ||
          last.cursor?.col !== screen.cursor?.col ||
          last.cursor?.visible !== screen.cursor?.visible;
        if (cursorMoved) {
          if (last.cursor) {
            dirty.push(last.cursor.row);
          }
          if (screen.cursor) {
            dirty.push(screen.cursor.row);
          }
        }
      }

      const unique = [...new Set(dirty)].filter((y) => y >= 0 && y < screen.rows.length);
      if (full) {
        ctx.fillStyle = bg;
        ctx.fillRect(0, 0, width, height);
      }
      for (const y of unique) {
        ctx.clearRect(0, y * metrics.cellH, width, metrics.cellH);
      }
      if (unique.length > 0) {
        drawRows(ctx, screen, metrics, unique);
      }
      lastRef.current = screen;
      if (paintNotice) {
        const at = performance.now();
        paintNotice({ screen, drawMs: at - t0, at });
      }
    };

    const reportSize = () => {
      const metrics = metricsRef.current ?? measure(ctx, currentDpr());
      metricsRef.current = metrics;
      const box = contentBox(wrap);
      const cols = Math.max(1, Math.floor((box.width || metrics.cellW) / metrics.cellW));
      const rows = Math.max(1, Math.floor((box.height || metrics.cellH) / metrics.cellH));
      void source.resize(rows, cols);
    };

    const onKey = (event: KeyboardEvent) => {
      const keys = keysFromEvent(event);
      if (keys === null) {
        return;
      }
      event.preventDefault();
      void source.sendKeys(keys);
    };
    const onPaste = (event: ClipboardEvent) => {
      event.preventDefault();
      const text = event.clipboardData?.getData("text") ?? "";
      if (text) {
        void source.paste(text);
      }
    };

    const onDpr = () => {
      metricsRef.current = null;
      reportSize();
      if (lastRef.current) {
        paint(lastRef.current);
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

    canvas.addEventListener("keydown", onKey);
    canvas.addEventListener("paste", onPaste);
    const observer =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(() => {
            reportSize();
            if (lastRef.current) {
              paint(lastRef.current);
            }
          });
    observer?.observe(wrap);
    armDpr();
    reportSize();

    const unsub = source.subscribe((update) => {
      if (update.screen) {
        paint(update.screen);
      }
    });
    canvas.focus();
    return () => {
      unsub();
      observer?.disconnect();
      dprQuery?.removeEventListener("change", onDpr);
      canvas.removeEventListener("keydown", onKey);
      canvas.removeEventListener("paste", onPaste);
    };
  }, [source]);

  return (
    <div ref={wrapRef} className="pane-canvas-wrap">
      <canvas ref={canvasRef} tabIndex={0} data-testid="pane-canvas" />
    </div>
  );
}
