import { describe, expect, it } from "vitest";
import type { Cell, Color, Screen } from "../source.ts";
import { collectDirtyRows, cursorRects, drawScreen, historyScreen, withEditor } from "./render.ts";

type Call = {
  op: string;
  args: unknown[];
  fillStyle: string;
  font: string;
};

function recordingContext(): { ctx: CanvasRenderingContext2D; calls: Call[] } {
  const calls: Call[] = [];
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    font: "",
    textBaseline: "alphabetic",
    textAlign: "start",
    globalAlpha: 1,
    lineWidth: 1,
    fillRect(...args: unknown[]) {
      calls.push({ op: "fillRect", args, fillStyle: String(ctx.fillStyle), font: ctx.font });
    },
    fillText(...args: unknown[]) {
      calls.push({ op: "fillText", args, fillStyle: String(ctx.fillStyle), font: ctx.font });
    },
    strokeText() {},
    clearRect() {},
    save() {},
    restore() {},
    beginPath() {},
    closePath() {},
    moveTo() {},
    lineTo() {},
    stroke() {},
    rect() {},
    clip() {},
    setLineDash() {},
    measureText(text: string) {
      return { width: text.length * 8, fontBoundingBoxAscent: 12, fontBoundingBoxDescent: 4 };
    },
  };
  return { ctx: ctx as unknown as CanvasRenderingContext2D, calls };
}

const DEFAULT: Color = { kind: "default" };
const NONE = { style: "none" as const };

function cell(text: string, width: 0 | 1 | 2, extra: Partial<Cell> = {}): Cell {
  return {
    text,
    width,
    fg: extra.fg ?? DEFAULT,
    bg: extra.bg ?? DEFAULT,
    attrs: extra.attrs ?? {},
    underline: extra.underline ?? NONE,
    link: extra.link,
  };
}

function screen(rows: Cell[][], palette: Screen["palette"] = []): Screen {
  return {
    pane: "p1",
    seq: 1,
    buffer: "primary",
    rows,
    palette,
  };
}

const METRICS = { cellW: 10, cellH: 16, font: "14px monospace" };

describe("drawScreen", () => {
  it("renders_wide_and_spacer_cells", () => {
    const { ctx, calls } = recordingContext();
    const row = [
      cell("漢", 2),
      cell("", 0),
      cell("a", 1),
      cell("🙂", 2),
    ];
    drawScreen(ctx, screen([row]), METRICS);

    const texts = calls.filter((call) => call.op === "fillText");
    expect(texts.map((call) => call.args[1])).toEqual([0, 2 * METRICS.cellW, 3 * METRICS.cellW]);
    expect(texts.map((call) => call.args[0])).toEqual(["漢", "a", "🙂"]);
    expect(texts.some((call) => call.args[0] === "")).toBe(false);
    expect(calls.some((call) => typeof call.args[1] === "number" && (call.args[1] as number) >= 4 * METRICS.cellW)).toBe(
      false,
    );
    expect(texts.every((call) => (call.args[1] as number) < 4 * METRICS.cellW)).toBe(true);
  });

  it("inverse_swaps_colors", () => {
    const { ctx, calls } = recordingContext();
    const fg: Color = { kind: "rgb", r: 10, g: 20, b: 30 };
    const bg: Color = { kind: "rgb", r: 200, g: 210, b: 220 };
    drawScreen(
      ctx,
      screen([[cell("X", 1, { fg, bg, attrs: { inverse: true } })]]),
      METRICS,
    );

    const bgFill = calls.find((call) => call.op === "fillRect");
    const text = calls.find((call) => call.op === "fillText");
    expect(bgFill?.fillStyle).toBe("rgb(10, 20, 30)");
    expect(text?.fillStyle).toBe("rgb(200, 210, 220)");
  });

  it("default_colors_come_from_palette", () => {
    const { ctx, calls } = recordingContext();
    const palette: Screen["palette"] = Array.from({ length: 258 }, () => [0, 0, 0, 255]);
    palette[256] = [11, 22, 33, 255];
    palette[257] = [44, 55, 66, 255];
    drawScreen(ctx, screen([[cell("Z", 1)]], palette), METRICS);

    const bgFill = calls.find((call) => call.op === "fillRect");
    const text = calls.find((call) => call.op === "fillText");
    expect(bgFill?.fillStyle).toBe("rgb(44, 55, 66)");
    expect(text?.fillStyle).toBe("rgb(11, 22, 33)");
  });
});

describe("withEditor", () => {
  it("gives_wide_characters_two_cells_and_keeps_combining_marks", () => {
    const row = [cell(" ", 1), cell(" ", 1), cell(" ", 1), cell(" ", 1), cell(" ", 1), cell(" ", 1)];
    const current = screen([row]);
    current.cursor = { row: 0, col: 0, visible: true };
    const next = withEditor(current, "漢e\u0301🙂");
    expect(next.rows[0]!.map((item) => [item.text, item.width])).toEqual([
      ["漢", 2],
      ["", 0],
      ["e\u0301", 1],
      ["🙂", 2],
      ["", 0],
      [" ", 1],
    ]);
    expect(next.cursor).toEqual({ row: 0, col: 5, visible: true });
  });
});

describe("collectDirtyRows", () => {
  it("reuses_identical_row_arrays_and_marks_cursor_rows", () => {
    const row0 = [cell("a", 1)];
    const row1 = [cell("b", 1)];
    const row2 = [cell("c", 1)];
    const last = screen([row0, row1, row2]);
    last.cursor = { row: 1, col: 0, visible: true };
    const nextRows = [row0, [cell("B", 1)], row2];
    const next = screen(nextRows);
    next.seq = 2;
    next.cursor = { row: 2, col: 0, visible: true };
    const dirty = collectDirtyRows(last, next, false, []);
    expect(dirty).toEqual([1, 2]);
  });

  it("full_repaint_lists_every_row", () => {
    const current = screen([[cell("a", 1)], [cell("b", 1)]]);
    expect(collectDirtyRows(null, current, true, [])).toEqual([0, 1]);
  });
});

it("restores scrollback colors by terminal column, including background padding", () => {
  const live = screen([Array(6).fill(cell(" ", 1))]);
  const [row] = historyScreen(live, ["漢x"], [[{
    start: 2, end: 5, fg: [12, 34, 56], bg: [70, 80, 90], attrs: { bold: true },
    underline: "single", underline_color: [7, 8, 9],
  }]]).rows;
  expect(row[2]).toMatchObject({ text: "x", fg: { kind: "rgb", r: 12, g: 34, b: 56 }, attrs: { bold: true } });
  expect(row[4].bg).toEqual({ kind: "rgb", r: 70, g: 80, b: 90 });
  expect(row[5].bg).toEqual(DEFAULT);
  expect(row[1].fg).toEqual(DEFAULT);
});

describe("cursor shape", () => {
  const at = (shape?: string) => ({ row: 0, col: 0, visible: true, shape });

  it("draws a bar at the left, an underline at the bottom, and otherwise an outline", () => {
    expect(cursorRects("bar", 16, 40, 20, 40, 2)).toEqual([[16, 40, 4, 40]]);
    expect(cursorRects("underline", 16, 40, 20, 40, 2)).toEqual([[16, 76, 20, 4]]);
    expect(cursorRects("block", 16, 40, 20, 40, 2)).toHaveLength(4);
    expect(cursorRects(undefined, 16, 40, 20, 40, 2)).toEqual(cursorRects("block", 16, 40, 20, 40, 2));
    expect(cursorRects("bar", 16, 40, 1, 40, 2)).toEqual([[16, 40, 1, 40]]);
  });

  it("repaints the row when only the shape changes", () => {
    const row = [cell("a", 1)];
    const last = { ...screen([row]), cursor: at("block") };
    const next = { ...screen([row]), cursor: at("bar") };
    expect(collectDirtyRows(last, next, false, [])).toEqual([0]);
  });

  it("keeps the shape while the prompt editor holds text", () => {
    const current = { ...screen([[cell(" ", 1), cell(" ", 1)]]), cursor: at("bar") };
    expect(withEditor(current, "a").cursor?.shape).toBe("bar");
  });
});
