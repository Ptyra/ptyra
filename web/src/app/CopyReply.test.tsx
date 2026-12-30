import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import userEvent from "@testing-library/user-event";
import { Chat } from "./Chat.tsx";
import { TileHeader } from "./TileHeader.tsx";
import { createMockSource } from "../mock-source.ts";

afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

it("copies only model replies exactly, shows feedback, and resets", async () => {
  const source = createMockSource();
  const text = "  **raw**\n\n`code`\t界\n";
  source.history = async () => [{ from: "You", text: "mine" }, { from: "To p1", text: "terminal" }, { from: "Grok", text }];
  let copied = "";
  Object.defineProperty(document, "execCommand", { configurable: true, value: vi.fn(() => {
    const event = new Event("copy", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { setData: (_: string, value: string) => { copied = value; } } });
    document.activeElement?.dispatchEvent(event);
    return true;
  }) });
  render(<Chat source={source} pane="p1" providers={[]} unavailable={false} configure={() => {}} />);
  const button = await screen.findByRole("button", { name: "Copy reply" });
  expect(screen.getAllByRole("button", { name: "Copy reply" })).toHaveLength(1);
  button.focus();
  await userEvent.setup().keyboard("{Enter}");
  expect(await screen.findByText("Copied")).toBeVisible();
  expect(copied).toBe(text);
  await waitFor(() => expect(screen.queryByText("Copied")).toBeNull(), { timeout: 2200 });
  vi.mocked(document.execCommand).mockReturnValueOnce(false);
  fireEvent.click(button);
  expect(await screen.findByText("Copy failed")).toBeVisible();
});

it("shows the header button only for a held reply and starts the clipboard write before fetching finishes", async () => {
  let finish!: (text: string) => void;
  const getReply = vi.fn(() => new Promise<string>(resolve => { finish = resolve; }));
  let contents!: Promise<Blob>;
  class Item { constructor(data: Record<string, Promise<Blob>>) { contents = data["text/plain"]; } }
  vi.stubGlobal("ClipboardItem", Item);
  const write = vi.fn(async () => { await contents; });
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { write } });
  const props = { shown: "p1", onRename: vi.fn(), canRight: false, canBelow: false, zoomed: false, onSplit: vi.fn(), onZoom: vi.fn(), onClose: vi.fn(), onTerminalKey: vi.fn(), getReply };
  const view = render(<TileHeader {...props} pane={{ id: "p1" }} />);
  expect(screen.queryByRole("button", { name: "Copy reply" })).toBeNull();
  view.rerender(<TileHeader {...props} pane={{ id: "p1", reply: true }} />);
  const button = screen.getByRole("button", { name: "Copy reply" });
  expect(button).toBeVisible();
  expect(fireEvent.mouseDown(button)).toBe(false);
  fireEvent.click(button);
  expect(write).toHaveBeenCalledTimes(1);
  const text = "**unwrapped**\n" + "界".repeat(13000);
  finish(text);
  const blob = await contents;
  expect(await new Promise<string>(resolve => { const reader = new FileReader(); reader.onload = () => resolve(reader.result as string); reader.readAsText(blob); })).toBe(text);
  expect(await screen.findByText("Copied")).toBeVisible();
  write.mockRejectedValueOnce(new Error("denied"));
  fireEvent.click(button);
  finish(text);
  expect(await screen.findByText("Copy failed")).toBeVisible();
  view.rerender(<TileHeader {...props} pane={{ id: "p1" }} />);
  expect(screen.queryByRole("button", { name: "Copy reply" })).toBeNull();
});
