import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { createMockSource } from "../mock-source.ts";
import type { Borders, Look, PtyraSource } from "../source.ts";
import { drawScreen } from "../cells/render.ts";
import { setTerminalFont } from "../cells/CellCanvas.tsx";
import { App } from "./App.tsx";

const tokyoNight: Look = {
  colors: {
    name: "Tokyo Night",
    foreground: "#c0caf5",
    background: "#1a1b26",
    cursor: "#c0caf5",
    ansi: [
      "#15161e", "#f7768e", "#9ece6a", "#e0af68", "#7aa2f7", "#bb9af7", "#7dcfff", "#a9b1d6",
      "#414868", "#ff899d", "#9fe044", "#faba4a", "#8db0ff", "#c7a9ff", "#a4daff", "#c0caf5",
    ],
  },
  prompt: { style: "shell", items: ["path", "branch", "duration"] },
};

const defaultLook: Look = {
  colors: null,
  prompt: { style: "shell", items: ["path", "branch", "duration"] },
};

const originalGetContext = HTMLCanvasElement.prototype.getContext;
const originalClientWidth = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
const originalClientHeight = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientHeight");

afterEach(() => {
  cleanup();
  setTerminalFont();
  HTMLCanvasElement.prototype.getContext = originalGetContext;
  if (originalClientWidth) Object.defineProperty(HTMLElement.prototype, "clientWidth", originalClientWidth);
  if (originalClientHeight) Object.defineProperty(HTMLElement.prototype, "clientHeight", originalClientHeight);
  vi.restoreAllMocks();
});

function lookSource(init: {
  look?: Look;
  rejectLook?: boolean;
  borders?: Borders;
  iterm?: Look["colors"];
} = {}): PtyraSource & { savedLook: Look | undefined; savedBorders: Borders | undefined; lookSaves: Look[] } {
  const source = createMockSource({ asks: [] }) as unknown as PtyraSource & {
    savedLook: Look | undefined;
    savedBorders: Borders | undefined;
    lookSaves: Look[];
  };
  let current = init.look ?? defaultLook;
  source.savedLook = undefined;
  source.savedBorders = init.borders;
  source.lookSaves = [];
  source.look = async (save) => {
    if (init.rejectLook) throw new Error("unknown method look.get");
    if (save) {
      source.lookSaves.push(save);
      current = save;
      source.savedLook = save;
    }
    return current;
  };
  source.borders = async (save) => {
    if (save) source.savedBorders = save;
    return source.savedBorders ?? {
      active: 0,
      profiles: [{ name: "Default", colors: Array(18).fill("#24db86") }],
    };
  };
  if (init.iterm !== undefined) {
    source.itermColors = async () => init.iterm ?? null;
  }
  return source;
}

async function openLook(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole("button", { name: "Settings" }));
  await user.click(screen.getByRole("button", { name: "Look" }));
}

it("picking a theme then Save sends its colors", async () => {
  const user = userEvent.setup();
  const source = lookSource();
  render(<App source={source} />);
  await openLook(user);
  await user.selectOptions(await screen.findByLabelText("Theme"), "Tokyo Night");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(source.savedLook?.colors).toEqual(tokyoNight.colors));
});

it("editing one color names it Custom", async () => {
  const user = userEvent.setup();
  const source = lookSource({ look: tokyoNight });
  render(<App source={source} />);
  await openLook(user);
  expect(await screen.findByLabelText("Theme")).toHaveValue("Tokyo Night");
  fireEvent.change(screen.getByLabelText("Text"), { target: { value: "#ffffff" } });
  expect(screen.getByLabelText("Theme")).toHaveValue("Custom");
});

it("Cancel sends nothing", async () => {
  const user = userEvent.setup();
  const source = lookSource();
  render(<App source={source} />);
  await openLook(user);
  await user.selectOptions(await screen.findByLabelText("Theme"), "Tokyo Night");
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(source.lookSaves).toEqual([]);
  expect(source.savedLook).toBeUndefined();
});

it("a rejected look still opens Settings and saves the font", async () => {
  const user = userEvent.setup();
  const source = lookSource({ rejectLook: true });
  render(<App source={source} />);
  await user.click(screen.getByRole("button", { name: "Settings" }));
  expect(screen.getByRole("dialog", { name: "Settings" })).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Look" }));
  expect(await screen.findByText(/server must be restarted/i)).toBeVisible();
  fireEvent.change(screen.getByLabelText("Size"), { target: { value: "16" } });
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(source.savedBorders?.font).toEqual({ family: "System", size: 16 }));
  expect(source.lookSaves).toEqual([]);
});

it("font size outside 9 to 32 or a family with quotes, semicolons, or control characters cannot be saved", async () => {
  const user = userEvent.setup();
  const source = lookSource();
  render(<App source={source} />);
  await openLook(user);
  const size = await screen.findByLabelText("Size");
  fireEvent.change(size, { target: { value: "8" } });
  await user.click(screen.getByRole("button", { name: "Save" }));
  expect(source.savedBorders?.font).toBeUndefined();
  fireEvent.change(size, { target: { value: "33" } });
  await user.click(screen.getByRole("button", { name: "Save" }));
  expect(source.savedBorders?.font).toBeUndefined();
  fireEvent.change(size, { target: { value: "13" } });
  await user.selectOptions(screen.getByLabelText("Font"), "Other");
  fireEvent.change(screen.getByLabelText("Font name"), { target: { value: 'Menlo";' } });
  await user.click(screen.getByRole("button", { name: "Save" }));
  expect(source.savedBorders?.font).toBeUndefined();
  fireEvent.change(screen.getByLabelText("Font name"), { target: { value: "Menlo\u0001Mono" } });
  await user.click(screen.getByRole("button", { name: "Save" }));
  expect(source.savedBorders?.font).toBeUndefined();
});

it("changing the font re-measures cells and sends a new grid size", async () => {
  const user = userEvent.setup();
  const source = lookSource();
  const resized: { rows: number; cols: number }[] = [];
  source.resize = async (_pane, rows, cols) => {
    resized.push({ rows, cols });
  };
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 400 });
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 360 });
  HTMLCanvasElement.prototype.getContext = function getContext(this: HTMLCanvasElement, kind: string) {
    if (kind !== "2d") return null;
    const ctx = {
      canvas: this,
      font: "",
      fillStyle: "",
      strokeStyle: "",
      textBaseline: "alphabetic",
      textAlign: "start",
      globalAlpha: 1,
      lineWidth: 1,
      fillRect() {},
      fillText() {},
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
      setLineDash() {},
      measureText(text: string) {
        return { width: text.length * 8 };
      },
    };
    return ctx as unknown as CanvasRenderingContext2D;
  } as typeof HTMLCanvasElement.prototype.getContext;
  render(<App source={source} />);
  await waitFor(() => expect(resized.length).toBeGreaterThan(0));
  const before = resized.at(-1)!;
  await openLook(user);
  fireEvent.change(await screen.findByLabelText("Size"), { target: { value: "26" } });
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => {
    const after = resized.at(-1)!;
    expect(after.rows).toBeLessThan(before.rows);
  });
});

it("Import from iTerm fills Custom and saves nothing", async () => {
  const user = userEvent.setup();
  const imported = { ...tokyoNight.colors!, name: "iTerm" };
  const source = lookSource({ iterm: imported });
  render(<App source={source} />);
  await openLook(user);
  await user.click(await screen.findByRole("button", { name: "Import from iTerm" }));
  expect(screen.getByLabelText("Theme")).toHaveValue("Custom");
  expect(screen.getByLabelText("Text")).toHaveValue("#c0caf5");
  expect(source.lookSaves).toEqual([]);
});

it("hides Import from iTerm when the command returns none", async () => {
  const user = userEvent.setup();
  const source = lookSource({ iterm: null });
  render(<App source={source} />);
  await openLook(user);
  await screen.findByLabelText("Theme");
  expect(screen.queryByRole("button", { name: "Import from iTerm" })).toBeNull();
});

it("the cursor uses palette entry 258 when it is there", () => {
  const calls: { fillStyle: string }[] = [];
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    font: "",
    textBaseline: "alphabetic",
    textAlign: "start",
    globalAlpha: 1,
    lineWidth: 1,
    fillRect() {
      calls.push({ fillStyle: String(ctx.fillStyle) });
    },
    fillText() {},
    clearRect() {},
    save() {},
    restore() {},
    beginPath() {},
    closePath() {},
    moveTo() {},
    lineTo() {},
    stroke() {},
    setLineDash() {},
    measureText(text: string) {
      return { width: text.length * 8 };
    },
  } as unknown as CanvasRenderingContext2D;
  const palette = Array.from({ length: 259 }, () => [0, 0, 0, 255] as [number, number, number, number]);
  palette[256] = [11, 22, 33, 255];
  palette[257] = [44, 55, 66, 255];
  palette[258] = [1, 2, 3, 255];
  drawScreen(ctx, {
    pane: "p1",
    seq: 1,
    buffer: "primary",
    rows: [[{
      text: " ",
      width: 1,
      fg: { kind: "default" },
      bg: { kind: "default" },
      attrs: {},
      underline: { style: "none" },
    }]],
    palette,
    cursor: { row: 0, col: 0, visible: true },
  }, { cellW: 8, cellH: 18, font: "13px monospace" });
  expect(calls.some((call) => call.fillStyle === "rgb(1, 2, 3)")).toBe(true);
});

it("saving before the saved look has loaded never replaces it", async () => {
  const source = lookSource({ look: tokyoNight });
  const look = source.look!;
  source.look = (save) => save ? look(save) : new Promise(() => {});
  render(<App source={source} />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  await userEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(source.savedBorders).toBeDefined());
  expect(source.lookSaves).toEqual([]);
});
