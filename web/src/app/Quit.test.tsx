import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { createMockSource } from "../mock-source.ts";
import { App } from "./App.tsx";

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

function setup(options: { idle?: boolean; down?: boolean } = {}) {
  const source = createMockSource({
    asks: [],
    panes: [{ id: "pane-1", agent: options.idle ? undefined : { name: "claude", state: "working" } }, { id: "pane-2", title: "Codeboard" }],
    blocks: options.idle ? [] : [{ id: "b1", pane: "pane-2", command: "sleep 9", state: "running",
      exit: null, durationMs: null, via: "keyboard", principal: "" }],
  });
  let ask = () => {};
  source.onQuit = listener => { ask = listener; return () => {}; };
  const quit = source.quit = vi.fn(async () => {});
  if (options.down) {
    const subscribe = source.subscribe;
    source.subscribe = listener => subscribe(update => listener({ ...update, status: { lease: null, server: "down" } }));
  }
  render(<App source={source} />);
  return { source, quit, ask: () => act(async () => ask()) };
}

const click = (name: string) => act(async () => { fireEvent.click(screen.getByRole("button", { name })); });

it("asks before quitting, names what is running, and keeps it by default", async () => {
  const { quit, ask } = setup();
  await ask();
  const dialog = screen.getByRole("dialog", { name: "Quit ptyra?" });
  expect(dialog).toHaveTextContent("2 shells are open.");
  expect(dialog).toHaveTextContent("claude is running in pane-1.");
  expect(dialog).toHaveTextContent("sleep 9 is running in Codeboard.");
  expect(screen.getByText("Keep running")).toHaveFocus();
  expect(quit).not.toHaveBeenCalled();
  await click("Keep running");
  expect(quit.mock.calls).toEqual([[false]]);
});

it("stops the server only from its own button, and says when it could not", async () => {
  const { quit, ask } = setup();
  quit.mockRejectedValueOnce("Could not stop the server: denied");
  await ask();
  await click("Stop everything");
  expect(quit.mock.calls).toEqual([[true]]);
  expect(screen.getByRole("alert")).toHaveTextContent("Could not stop the server: denied");
  expect(screen.getByText("Keep running")).toBeEnabled();
});

it("Cancel and Escape stay in the app", async () => {
  const { quit, ask } = setup();
  await ask();
  await click("Cancel");
  expect(screen.queryByRole("dialog")).toBeNull();
  await ask();
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(quit.mock.calls).toEqual([[null], [null]]);
});

it("quits without a question when nothing is running or the server is down", async () => {
  for (const options of [{ idle: true }, { down: true }]) {
    const { quit, ask } = setup(options);
    await ask();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(quit.mock.calls).toEqual([[false]]);
    cleanup();
  }
});
