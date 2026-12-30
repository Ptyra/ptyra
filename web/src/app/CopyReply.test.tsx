import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import userEvent from "@testing-library/user-event";
import { Chat } from "./Chat.tsx";
import { TileHeader } from "./TileHeader.tsx";
import { createMockSource } from "../mock-source.ts";

/** Stands in for the browser's copy command and returns what it copied. */
function clipboard() {
  const got = { text: "" };
  Object.defineProperty(document, "execCommand", { configurable: true, value: vi.fn(() => {
    const event = new Event("copy", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { setData: (_: string, value: string) => { got.text = value; } } });
    document.activeElement?.dispatchEvent(event);
    return true;
  }) });
  return got;
}

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

it("copies only model replies exactly, shows feedback, and resets", async () => {
  const source = createMockSource();
  const text = "  **raw**\n\n`code`\t界\n";
  source.history = async () => [{ from: "You", text: "mine" }, { from: "To p1", text: "terminal" }, { from: "Grok", text }];
  const copied = clipboard();
  render(<Chat source={source} pane="p1" providers={[]} unavailable={false} configure={() => {}} />);
  const button = await screen.findByRole("button", { name: "Copy reply" });
  expect(screen.getAllByRole("button", { name: "Copy reply" })).toHaveLength(1);
  button.focus();
  await userEvent.setup().keyboard("{Enter}");
  expect(await screen.findByText("Copied")).toBeVisible();
  expect(copied.text).toBe(text);
  await waitFor(() => expect(screen.queryByText("Copied")).toBeNull(), { timeout: 2200 });
  vi.mocked(document.execCommand).mockReturnValueOnce(false);
  fireEvent.click(button);
  expect(await screen.findByText("Copy failed")).toBeVisible();
});

it("shows the header button only for a held reply and copies it once fetched", async () => {
  let finish!: (text: string) => void;
  const getReply = vi.fn(() => new Promise<string>(resolve => { finish = resolve; }));
  const copied = clipboard();
  const props = { shown: "p1", onRename: vi.fn(), canRight: false, canBelow: false, zoomed: false, onSplit: vi.fn(), onZoom: vi.fn(), onClose: vi.fn(), onTerminalKey: vi.fn(), getReply };
  const view = render(<TileHeader {...props} pane={{ id: "p1" }} />);
  expect(screen.queryByRole("button", { name: "Copy reply" })).toBeNull();
  view.rerender(<TileHeader {...props} pane={{ id: "p1", reply: true }} />);
  const button = screen.getByRole("button", { name: "Copy reply" });
  expect(button).toBeVisible();
  expect(fireEvent.mouseDown(button)).toBe(false);
  fireEvent.click(button);
  const text = "**unwrapped**\n" + "界".repeat(13000);
  finish(text);
  expect(await screen.findByText("Copied")).toBeVisible();
  expect(copied.text).toBe(text);
  vi.mocked(document.execCommand).mockReturnValueOnce(false);
  fireEvent.click(button);
  finish(text);
  expect(await screen.findByText("Copy failed")).toBeVisible();
  view.rerender(<TileHeader {...props} pane={{ id: "p1" }} />);
  expect(screen.queryByRole("button", { name: "Copy reply" })).toBeNull();
});
