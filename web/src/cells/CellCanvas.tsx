import { useEffect, useRef } from "react";
import type { PtyraSource, Screen } from "../source.ts";
import { drawRows, rowEqual, type Metrics } from "./render.ts";

const FONT = "13px ui-monospace, SFMono-Regular, Menlo, monospace";

function measure(ctx: CanvasRenderingContext2D): Metrics {
  ctx.font = FONT;
  const cellW = Math.max(1, Math.ceil(ctx.measureText("M").width));
  const cellH = 18;
  return { cellW, cellH, font: FONT };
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
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const lastRef = useRef<Screen | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) {
      return;
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) {
      return;
    }

    const paint = (screen: Screen) => {
      const metrics = measure(ctx);
      const cols = screen.rows.reduce((max, row) => Math.max(max, row.length), 0);
      const width = cols * metrics.cellW;
      const height = screen.rows.length * metrics.cellH;
      const last = lastRef.current;
      const resized = canvas.width !== width || canvas.height !== height;
      if (resized) {
        canvas.width = width;
        canvas.height = height;
      }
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
      for (const y of unique) {
        ctx.clearRect(0, y * metrics.cellH, canvas.width, metrics.cellH);
      }
      if (unique.length > 0) {
        drawRows(ctx, screen, metrics, unique);
      }
      lastRef.current = screen;
    };

    return source.subscribe((update) => {
      if (update.screen) {
        paint(update.screen);
      }
    });
  }, [source]);

  return <canvas ref={canvasRef} tabIndex={0} />;
}
