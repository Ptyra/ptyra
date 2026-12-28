import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createMockSource } from "../mock-source.ts";
import type { Cell, Color, PtyraSource, Screen, SourceUpdate } from "../source.ts";
import { stubSource } from "../stub-source.ts";
import { CellCanvas, setPaintNotice } from "./CellCanvas.tsx";
import { pastCommands } from "./commands.ts";

const originalGetContext = HTMLCanvasElement.prototype.getContext;
const originalDpr = Object.getOwnPropertyDescriptor(window, "devicePixelRatio");
const originalClientWidth = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
const originalClientHeight = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientHeight");

type DrawCall = { op: string; args: unknown[] };

function stubContext(calls?: DrawCall[]): CanvasRenderingContext2D {
  const ctx = {
    canvas: null as unknown as HTMLCanvasElement,
    fillStyle: "",
    strokeStyle: "",
    font: "",
    textBaseline: "alphabetic",
    textAlign: "start",
    globalAlpha: 1,
    lineWidth: 1,
    fillRect() {},
    fillText(...args: unknown[]) {
      calls?.push({ op: "fillText", args });
    },
    clearRect() {},
    drawImage() {},
    setTransform() {},
    save() {},
    restore() {},
    beginPath() {},
    closePath() {},
    moveTo() {},
    lineTo() {},
    stroke() {},
    strokeRect() {},
    rect() {},
    clip() {},
    setLineDash() {},
    measureText(text: string) {
      return { width: text.length * 8, fontBoundingBoxAscent: 12, fontBoundingBoxDescent: 4 };
    },
  };
  return ctx as unknown as CanvasRenderingContext2D;
}

const DEFAULT: Color = { kind: "default" };

function cell(text: string): Cell {
  return {
    text,
    width: 1,
    fg: DEFAULT,
    bg: DEFAULT,
    attrs: {},
    underline: { style: "none" },
  };
}

function promptScreen(): Screen {
  const cols = 8;
  const blank = () => Array.from({ length: cols }, () => cell(" "));
  const prompt = blank();
  prompt[0] = cell("$");
  prompt[1] = cell(" ");
  return {
    pane: "p1",
    seq: 1,
    buffer: "primary",
    rows: [blank(), blank(), prompt, blank()],
    palette: [],
    cursor: { row: 2, col: 2, visible: true },
  };
}

function editorSource(editor: string | undefined): PtyraSource {
  const screen = promptScreen();
  return stubSource({
    subscribe(listener) {
      listener({ screen, editor });
      return () => {};
    },
  });
}

function stubCanvas(): void {
  HTMLCanvasElement.prototype.getContext = function getContext(this: HTMLCanvasElement, kind: string) {
    if (kind !== "2d") {
      return null;
    }
    const ctx = stubContext();
    Object.defineProperty(ctx, "canvas", { configurable: true, value: this });
    return ctx;
  } as typeof HTMLCanvasElement.prototype.getContext;
}

function inputSource(): PtyraSource & { sent: string[]; pasted: string[] } {
  const sent: string[] = [];
  const pasted: string[] = [];
  const screen = promptScreen();
  return {
    ...stubSource({
      subscribe(listener) {
        listener({ screen });
        return () => {};
      },
      async sendKeys(_pane, keys) {
        sent.push(keys);
      },
      async paste(_pane, text) {
        pasted.push(text);
      },
    }),
    sent,
    pasted,
  };
}

afterEach(() => {
  cleanup();
  HTMLCanvasElement.prototype.getContext = originalGetContext;
  if (originalDpr) {
    Object.defineProperty(window, "devicePixelRatio", originalDpr);
  }
  if (originalClientWidth) {
    Object.defineProperty(HTMLElement.prototype, "clientWidth", originalClientWidth);
  }
  if (originalClientHeight) {
    Object.defineProperty(HTMLElement.prototype, "clientHeight", originalClientHeight);
  }
});

describe("CellCanvas", () => {
  it("hidpi_backing_store_is_device_pixel_ratio_times_css_size", async () => {
    Object.defineProperty(window, "devicePixelRatio", { configurable: true, value: 2 });
    Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 400 });
    Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 240 });
    HTMLCanvasElement.prototype.getContext = function getContext(this: HTMLCanvasElement, kind: string) {
      if (kind !== "2d") {
        return null;
      }
      const ctx = stubContext();
      Object.defineProperty(ctx, "canvas", { configurable: true, value: this });
      return ctx;
    } as typeof HTMLCanvasElement.prototype.getContext;

    render(<CellCanvas source={createMockSource()} />);
    const canvas = (await screen.findByTestId("pane-canvas")) as HTMLCanvasElement;
    await waitFor(() => {
      expect(canvas.style.width).not.toBe("");
    });
    const cssWidth = parseFloat(canvas.style.width);
    expect(cssWidth).toBeGreaterThan(0);
    expect(canvas.width).toBe(cssWidth * 2);
  });

  it("lost_gpu_context_gets_a_fresh_painted_canvas", async () => {
    HTMLCanvasElement.prototype.getContext = function getContext(this: HTMLCanvasElement, kind: string) {
      if (kind !== "2d") {
        return null;
      }
      const ctx = stubContext();
      Object.defineProperty(ctx, "canvas", { configurable: true, value: this });
      return ctx;
    } as typeof HTMLCanvasElement.prototype.getContext;

    render(<CellCanvas source={createMockSource()} />);
    const first = (await screen.findByTestId("pane-canvas")) as HTMLCanvasElement;
    await waitFor(() => expect(first.style.width).not.toBe(""));
    const lost = new Event("webglcontextlost", { cancelable: true });
    act(() => {
      first.dispatchEvent(lost);
    });
    expect(lost.defaultPrevented).toBe(true);
    const second = (await screen.findByTestId("pane-canvas")) as HTMLCanvasElement;
    expect(second).not.toBe(first);
    await waitFor(() => expect(second.style.width).not.toBe(""));
  });

  it("draws_pending_editor_text_at_the_cursor", async () => {
    const calls: DrawCall[] = [];
    HTMLCanvasElement.prototype.getContext = function getContext(this: HTMLCanvasElement, kind: string) {
      if (kind !== "2d") {
        return null;
      }
      const ctx = stubContext(calls);
      Object.defineProperty(ctx, "canvas", { configurable: true, value: this });
      return ctx;
    } as typeof HTMLCanvasElement.prototype.getContext;

    render(<CellCanvas source={editorSource("echo hi")} />);
    await waitFor(() => {
      expect(calls.some((call) => call.op === "fillText" && call.args[0] === "e")).toBe(true);
    });
    const cellW = 8;
    const cellH = 18;
    const pending = [..."echo hi"];
    for (let i = 0; i < pending.length; i += 1) {
      const col = 2 + i;
      const row = col < 8 ? 2 : 3;
      const x = (col < 8 ? col : col - 8) * cellW;
      const y = row * cellH + 13; // the baseline that centers a 12 + 4 px font in 18 px
      expect(
        calls.some(
          (call) =>
            call.op === "fillText" && call.args[0] === pending[i] && call.args[1] === x && call.args[2] === y,
        ),
      ).toBe(true);
    }
  });

  it("draws_nothing_extra_when_the_editor_is_closed", async () => {
    const calls: DrawCall[] = [];
    HTMLCanvasElement.prototype.getContext = function getContext(this: HTMLCanvasElement, kind: string) {
      if (kind !== "2d") {
        return null;
      }
      const ctx = stubContext(calls);
      Object.defineProperty(ctx, "canvas", { configurable: true, value: this });
      return ctx;
    } as typeof HTMLCanvasElement.prototype.getContext;

    render(<CellCanvas source={editorSource(undefined)} />);
    await waitFor(() => {
      expect(calls.some((call) => call.op === "fillText" && call.args[0] === "$")).toBe(true);
    });
    expect(calls.some((call) => call.op === "fillText" && call.args[0] === "e")).toBe(false);
  });

  it("paste_on_the_terminal_input_calls_paste_not_send_keys", async () => {
    stubCanvas();
    const source = inputSource();
    render(<CellCanvas source={source} />);
    const input = await screen.findByTestId("pane-input");
    const paste = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(paste, "clipboardData", {
      value: { getData: () => "hello paste" },
    });
    act(() => {
      input.dispatchEvent(paste);
    });
    expect(paste.defaultPrevented).toBe(true);
    expect(source.pasted).toEqual(["hello paste"]);
    expect(source.sent).toEqual([]);
  });

  it("a_pasted_image_is_saved_and_its_path_pasted", async () => {
    stubCanvas();
    const source = inputSource();
    const errors: string[] = [];
    let fail = false;
    source.attach = async ({ name, mime }) => {
      if (fail) throw new Error("disk full");
      return { path: `/state/it's ${name}`, name, mime };
    };
    render(<CellCanvas source={source} onError={(message) => errors.push(message)} />);
    const input = await screen.findByTestId("pane-input");
    const pasteImage = (text: string) => {
      const paste = new Event("paste", { bubbles: true, cancelable: true });
      const files = [new File(["png"], "shot.png", { type: "image/png" })];
      Object.defineProperty(paste, "clipboardData", { value: { getData: () => text, files } });
      input.dispatchEvent(paste);
    };
    pasteImage("");
    await waitFor(() => expect(source.pasted).toEqual(["'/state/it'\\''s shot.png' "]));
    pasteImage("copied cells");
    expect(source.pasted[1]).toBe("copied cells");
    fail = true;
    pasteImage("");
    await waitFor(() => expect(errors).toEqual(["disk full"]));
    expect(source.pasted).toHaveLength(2);
  });

  it("cmd_backspace_reaches_the_program", async () => {
    stubCanvas();
    const source = inputSource();
    render(<CellCanvas source={source} />);
    const input = await screen.findByTestId("pane-input");
    for (const key of ["Backspace", "k"]) {
      input.dispatchEvent(new KeyboardEvent("keydown", { key, metaKey: true, bubbles: true, cancelable: true }));
    }
    expect(source.sent).toEqual(["\x15"]);
  });

  it("typing_a_via_the_input_event_calls_send_keys", async () => {
    stubCanvas();
    const source = inputSource();
    render(<CellCanvas source={source} />);
    const input = (await screen.findByTestId("pane-input")) as HTMLTextAreaElement;
    act(() => {
      input.value = "a";
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(source.sent).toEqual(["a"]);
    expect(input.value).toBe("");
  });

  it("switching_screen_pane_reports_the_canvas_grid_size", async () => {
    stubCanvas();
    Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 400 });
    Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 240 });
    const first = promptScreen();
    const second = { ...promptScreen(), pane: "p2", seq: 2 };
    const listeners = new Set<Parameters<PtyraSource["subscribe"]>[0]>();
    const resized: { rows: number; cols: number }[] = [];
    const source: PtyraSource = stubSource({
      subscribe(listener) {
        listeners.add(listener);
        listener({ screen: first, shown: "p1" });
        return () => {
          listeners.delete(listener);
        };
      },
      async resize(_pane, rows, cols) {
        resized.push({ rows, cols });
      },
    });
    render(<CellCanvas source={source} />);
    await screen.findByTestId("pane-canvas");
    await waitFor(() => expect(resized.length).toBeGreaterThan(0));
    const grid = resized.at(-1)!;
    resized.length = 0;
    act(() => {
      for (const listener of listeners) {
        listener({ screen: second, shown: "p2" });
      }
    });
    expect(resized).toEqual([grid]);
  });

  // A hidden or unlaid-out tile has no size. Reporting it as one column made zsh think its
  // prompt wrapped onto many lines, and its next redraw erased the screen above the prompt.
  it("canvas_without_a_size_reports_no_resize", async () => {
    stubCanvas();
    Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 0 });
    Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 0 });
    const resized: { rows: number; cols: number }[] = [];
    const source: PtyraSource = stubSource({
      subscribe(listener) {
        listener({ screen: promptScreen(), shown: "p1" });
        return () => {};
      },
      async resize(_pane, rows, cols) {
        resized.push({ rows, cols });
      },
    });
    render(<CellCanvas source={source} />);
    await screen.findByTestId("pane-canvas");
    await new Promise((done) => setTimeout(done, 50));
    expect(resized).toEqual([]);
  });

  it("enter_keydown_sends_return_once", async () => {
    stubCanvas();
    const source = inputSource();
    render(<CellCanvas source={source} />);
    const input = await screen.findByTestId("pane-input");
    const enter = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
    act(() => {
      input.dispatchEvent(enter);
      (input as HTMLTextAreaElement).value = "\n";
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(enter.defaultPrevented).toBe(true);
    expect(source.sent).toEqual(["\r"]);
  });
});

it("highlights a reverse drag and copies only on explicit copy", () => {
  stubCanvas();
  const view = promptScreen();
  view.rows[0] = [cell("A"), { ...cell("漢"), width: 2 }, { ...cell(""), width: 0 }, ...view.rows[0].slice(3)];
  view.rows[1][0] = cell("B");
  render(<CellCanvas source={stubSource({ subscribe(listener) {
    listener({ screen: view });
    return () => {};
  } })} />);
  const input = screen.getByTestId("pane-input");
  const drag = (type: string, x: number, y: number) =>
    input.dispatchEvent(new MouseEvent(type, { bubbles: true, clientX: x, clientY: y }));
  drag("mousedown", 8, 20);
  drag("mousemove", 16, 5);
  drag("mouseup", 16, 5);
  expect(document.querySelectorAll(".terminal-selection > div")).toHaveLength(2);
  const copied: string[] = [];
  const copy = () => {
    const event = new Event("copy", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", {
      value: { setData: (_type: string, value: string) => copied.push(value) },
    });
    input.dispatchEvent(event);
  };
  copy();
  expect(copied).toEqual(["漢\nB"]);
  drag("mousedown", 8, 20);
  drag("mouseup", 8, 20);
  copy();
  expect(copied).toHaveLength(1);
});

it("scrolls the shown pane and consumes Escape without sending it to the shell", async () => {
  stubCanvas();
  const source = inputSource();
  const requests: unknown[] = [];
  source.scroll = async (pane, rows, delta) => {
    requests.push([pane, rows, delta]);
    return rows ? { top: 10 + delta, lines: ["one", "two", "three", "four"] } : null;
  };
  render(<CellCanvas source={source} />);
  const input = screen.getByTestId("pane-input");
  const wrap = input.parentElement!;
  input.dispatchEvent(new WheelEvent("wheel", { bubbles: true, deltaY: -36 }));
  await waitFor(() => expect(wrap.dataset.scrollback).toBe("2"));
  input.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  expect(wrap.dataset.scrollback).toBeUndefined();
  expect(requests).toEqual([["p1", 4, 0], ["p1", 4, -2], ["p1", 0, 0]]);
  expect(source.sent).toEqual([]);
});

it("maps the native scrollbar to retained rows and follows live output at the bottom", async () => {
  stubCanvas();
  const source = inputSource();
  const subscribe = source.subscribe;
  source.subscribe = (listener) => {
    const stop = subscribe(listener);
    listener({ pane: "p1", scrollback_rows: 20 });
    return stop;
  };
  let top = 20;
  source.scroll = async (_pane, rows, delta) =>
    rows ? { top: (top += delta), lines: ["first", "second", "third", "fourth"] } : null;
  render(<CellCanvas source={source} />);
  const wrap = screen.getByTestId("pane-input").parentElement!;
  const viewport = wrap.parentElement!;
  Object.defineProperties(viewport, { clientHeight: { value: 72 }, scrollHeight: { value: 432 } });
  expect(viewport.scrollTop).toBe(360);
  viewport.scrollTop = 180;
  viewport.dispatchEvent(new Event("scroll"));
  await waitFor(() => expect(wrap.dataset.scrollback).toBe("10"));
  // Part of a row further on, the same swipe continues from where it is.
  viewport.scrollTop = 157;
  viewport.dispatchEvent(new Event("scroll"));
  await waitFor(() => expect(wrap.dataset.scrollback).toBe("11"));
  expect(viewport.scrollTop).toBe(157);
  viewport.scrollTop = 360;
  viewport.dispatchEvent(new Event("scroll"));
  await waitFor(() => expect(wrap.dataset.scrollback).toBeUndefined());
});

it("hands the wheel to a program that takes it, and back to history after", async () => {
  stubCanvas();
  const source = inputSource();
  const wheels: unknown[] = [];
  const scrolls: number[] = [];
  let publish: (update: SourceUpdate) => void = () => {};
  const subscribe = source.subscribe;
  source.subscribe = (listener) => {
    publish = listener;
    return subscribe(listener);
  };
  source.scroll = async (_pane, rows, delta) => {
    scrolls.push(delta);
    return rows ? { top: 10 + delta, lines: ["one", "two", "three", "four"] } : null;
  };
  source.wheel = async (...args) => { wheels.push(args); };
  render(<CellCanvas source={source} />);
  const input = screen.getByTestId("pane-input");
  const turn = (deltaY: number) => {
    const event = new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaY });
    input.dispatchEvent(event);
    return event.defaultPrevented;
  };
  publish({ pane: "p1", wheel: true });
  expect(turn(-36)).toBe(true);
  turn(9);
  turn(9);
  expect(wheels).toEqual([["p1", 0, 0, -2], ["p1", 0, 0, 1]]);
  expect(scrolls).toEqual([]);
  publish({ pane: "p1", wheel: false });
  turn(-36);
  await waitFor(() => expect(scrolls).toContain(-2));
  expect(wheels).toHaveLength(2);
});

it("hands clicks and drags to a program that takes the mouse, unless Shift is down", async () => {
  stubCanvas();
  const source = inputSource();
  const sent: string[] = [];
  let publish: (update: SourceUpdate) => void = () => {};
  const subscribe = source.subscribe;
  source.subscribe = (listener) => {
    publish = listener;
    return subscribe(listener);
  };
  source.mouse = async (pane, e) => {
    sent.push(`${pane} ${e.action} ${e.button} ${e.row},${e.col}${e.ctrl ? " ctrl" : ""}`);
  };
  render(<CellCanvas source={source} />);
  const input = screen.getByTestId("pane-input");
  const press = (init: MouseEventInit) => fireEvent.mouseDown(input, { clientX: 17, clientY: 20, buttons: 1, ...init });
  const release = (init: MouseEventInit = {}) => fireEvent.mouseUp(window, { clientX: 17, clientY: 20, ...init });
  press({});
  release();
  expect(sent).toEqual([]);

  publish({ pane: "p1", mouse: true });
  expect(press({ ctrlKey: true })).toBe(false);
  fireEvent.mouseMove(window, { clientX: 18, clientY: 21, buttons: 1 });
  fireEvent.mouseMove(window, { clientX: 26, clientY: 21, buttons: 1 });
  release({ clientX: 9000, clientY: -50 });
  fireEvent.mouseMove(window, { clientX: 0, clientY: 0 });
  expect(sent.splice(0)).toEqual(["p1 press left 1,2 ctrl", "p1 move left 1,3", "p1 release left 0,7"]);

  press({ button: 2, buttons: 2 });
  expect(fireEvent.contextMenu(input)).toBe(false);
  release({ button: 2 });
  expect(sent.splice(0)).toEqual(["p1 press right 1,2", "p1 release right 1,2"]);

  // The button went up outside the page.
  press({});
  fireEvent.mouseMove(window, { clientX: 26, clientY: 21, buttons: 0 });
  release();
  expect(sent.splice(0)).toEqual(["p1 press left 1,2", "p1 release left 1,2"]);

  press({ shiftKey: true });
  fireEvent.mouseMove(window, { clientX: 26, clientY: 21, buttons: 1, shiftKey: true });
  expect(document.querySelectorAll(".terminal-selection > div")).toHaveLength(1);
  release({ shiftKey: true });
  expect(fireEvent.contextMenu(input, { shiftKey: true })).toBe(true);
  expect(sent).toEqual([]);
});

it("keeps the click that focuses a pane from its program", () => {
  stubCanvas();
  const source = inputSource();
  const mouse = vi.fn(async () => {});
  source.mouse = mouse;
  const subscribe = source.subscribe;
  source.subscribe = (listener) => {
    const stop = subscribe(listener);
    listener({ pane: "p1", mouse: true });
    return stop;
  };
  const focused = { current: "p2" as string | undefined };
  render(<CellCanvas source={source} pane="p1" focusedRef={focused} />);
  const input = screen.getByTestId("pane-input");
  fireEvent.mouseDown(input);
  fireEvent.mouseUp(window);
  expect(mouse).not.toHaveBeenCalled();
  focused.current = "p1";
  fireEvent.mouseDown(input);
  expect(mouse).toHaveBeenCalledOnce();
});

it("fills spare phone rows with history above the live prompt and releases the snapshot", async () => {
  stubCanvas();
  const width = window.innerWidth;
  const source = inputSource();
  const live = promptScreen();
  const calls: number[] = [];
  source.subscribe = listener => {
    listener({ screen: live, scrollback_rows: 2 });
    return () => {};
  };
  source.scroll = async (_, rows) => {
    calls.push(rows);
    return rows ? { top: 0, lines: ["one", "two", "live"] } : null;
  };
  const frames: Screen[] = [];
  try {
    Object.defineProperty(window, "innerWidth", { configurable: true, value: 375 });
    Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 480 });
    setPaintNotice(({ screen }) => frames.push(screen));
    render(<CellCanvas source={source} />);
    await waitFor(() => expect(frames.at(-1)?.rows.length).toBe(live.rows.length + 2));
    expect(frames.at(-1)?.rows[0][0].text).toBe("o");
    expect(frames.at(-1)?.cursor?.row).toBe(live.cursor!.row + 2);
    expect(calls).toEqual([expect.any(Number), 0]);
  } finally {
    setPaintNotice(null);
    Object.defineProperty(window, "innerWidth", { configurable: true, value: width });
  }
});

it("offers a selection's text without copying it, through output and until Escape", async () => {
  stubCanvas();
  const view = promptScreen();
  view.rows[0][0] = cell("A");
  view.rows[1][0] = cell("B");
  let update!: Parameters<PtyraSource["subscribe"]>[0];
  const source = inputSource();
  source.subscribe = (listener) => { update = listener; listener({ screen: view }); return () => {}; };
  const run = vi.fn();
  const exec = vi.fn(() => true);
  document.execCommand = exec;
  render(<CellCanvas source={source} selectionActions={[{ label: "Add to Chat", run }]} />);
  const input = screen.getByTestId("pane-input");
  const select = () => {
    fireEvent.mouseDown(input, { clientX: 0, clientY: 5 });
    fireEvent.mouseMove(window, { clientX: 8, clientY: 5 });
    expect(screen.queryByRole("toolbar", { name: "Selected text" })).toBeNull();
    fireEvent.mouseUp(window, { clientX: 8, clientY: 5 });
  };
  const marks = () => document.querySelectorAll(".terminal-selection > div").length;
  const output = (row: number, text: string, seq: number) => {
    const rows = view.rows.map((cells) => cells.slice());
    rows[row][0] = cell(text);
    act(() => update({ screen: { ...view, seq, rows } }));
  };
  select();
  expect(exec).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Copy" }));
  expect(exec).toHaveBeenCalledWith("copy");
  expect(screen.getByRole("button", { name: "Copied" })).toBeInTheDocument();

  output(1, "C", 90);
  expect(marks()).toBe(1);
  output(0, "Z", 91);
  expect(marks()).toBe(0);
  fireEvent.click(screen.getByRole("button", { name: "Add to Chat" }));
  expect(run).toHaveBeenCalledWith("A");
  expect(screen.queryByRole("toolbar")).toBeNull();

  output(0, "A", 92);
  select();
  fireEvent.keyDown(input, { key: "Escape" });
  expect(screen.queryByRole("toolbar")).toBeNull();
  expect(source.sent).toEqual([]);
  fireEvent.keyDown(input, { key: "Escape" });
  expect(source.sent).toEqual(["\x1b"]);

  // A blank selection has nothing to offer, and its highlight still clears.
  output(0, " ", 93);
  fireEvent.mouseDown(input, { clientX: 0, clientY: 5 });
  fireEvent.mouseUp(window, { clientX: 8, clientY: 5 });
  expect(marks()).toBe(1);
  expect(screen.queryByRole("toolbar")).toBeNull();
  fireEvent.keyDown(input, { key: "Escape" });
  expect(marks()).toBe(0);

  output(0, "A", 94);
  select();
  fireEvent.pointerDown(document.body);
  expect(screen.queryByRole("toolbar")).toBeNull();
});

it("lists past commands while typing, and only a pick changes the prompt", async () => {
  stubCanvas();
  const block = (id: number, command: string, exit = 0) =>
    ({ id: String(id), pane: "p1", command, exit, durationMs: 1, via: "client", principal: "", state: "finished" });
  const commands = pastCommands([
    block(1, "git status"), { ...block(8, "echo g\t"), reported: "echo git" }, block(10, "git push"), block(11, "git status"),
    block(12, "gti push", 127), block(13, " git secret"), block(14, "git \x1b[A"), { ...block(15, "git input"), state: "input" },
  ]);
  expect(commands).toEqual(["git status", "git push", "echo git"]);
  let update!: Parameters<PtyraSource["subscribe"]>[0];
  const source = inputSource();
  source.subscribe = (listener) => { update = listener; listener({ screen: promptScreen(), editor: "" }); return () => {}; };
  render(<CellCanvas source={source} commands={commands} />);
  const input = screen.getByTestId("pane-input");
  const typed = (editor: string | null) => act(() => update({ editor }));
  const rows = () => screen.queryAllByRole("option").map((row) => row.textContent);
  const marked = () => screen.queryByRole("option", { selected: true })?.textContent;
  const press = (key: string) => fireEvent.keyDown(input, { key });

  typed("g");
  expect(rows()).toEqual([]);
  typed("gi");
  expect(rows()).toEqual(["git status", "git push", "echo git"]);

  // With nothing highlighted, every key but Down still goes to the shell.
  for (const key of ["Tab", "ArrowUp", "Enter"]) press(key);
  expect(source.sent.splice(0)).toEqual(["\t", "\x1b[A", "\r"]);

  // The screen may be older than the keys just sent: a pick waits for the server.
  press("ArrowDown");
  press("Tab");
  expect(source.sent).toEqual([]);
  typed("gi");
  press("ArrowDown");
  expect(marked()).toBe("git push");
  press("ArrowUp");
  press("ArrowUp");
  expect(marked()).toBeUndefined();
  press("ArrowDown");
  press("Tab");
  expect(source.sent.splice(0)).toEqual(["\x7f\x7fgit status"]);
  expect(rows()).toEqual([]);
  typed("git status");
  expect(rows()).toEqual([]);

  typed("");
  typed("PUSH");
  expect(rows()).toEqual(["git push"]);
  fireEvent.click(screen.getByRole("option"));
  expect(source.sent.splice(0)).toEqual(["\x7f\x7f\x7f\x7fgit push"]);

  // Escape closes it until the next empty prompt, and the shell does not see it.
  typed("");
  typed("git");
  press("Escape");
  expect(source.sent).toEqual([]);
  typed("git p");
  expect(rows()).toEqual([]);
  typed("");
  typed("git p");
  expect(rows()).toEqual(["git push"]);
  // Away from the prompt there is nothing to complete.
  typed(null);
  expect(rows()).toEqual([]);
});
