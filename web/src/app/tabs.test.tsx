import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { createMockSource } from "../mock-source.ts";
import { App } from "./App.tsx";

afterEach(cleanup);

function setup() {
  const source = createMockSource({
    shown: "p1",
    asks: [],
    panes: [
      { id: "p1", agent: { name: "claude", state: "working" } },
      { id: "p2" }, { id: "p3" }, { id: "p4" },
    ],
    tabs: [
      { id: "a", title: "Build", panes: ["p1", "p2", "p3"] },
      { id: "b", title: "Logs", panes: ["p4"] },
    ],
    blocks: [{ id: "b1", pane: "p2", command: "sleep 9", state: "running",
      exit: null, durationMs: null, via: "keyboard", principal: "" }],
  });
  source.rename = vi.fn();
  const close = vi.spyOn(source, "closePane");
  const open = vi.spyOn(source, "openTile");
  render(<App source={source} />);
  const user = userEvent.setup();
  const ask = () => user.click(screen.getByTitle("Close tab"));
  const confirm = () => user.click(within(screen.getByRole("dialog")).getByText("Close tab"));
  return { user, source, open, close, ask, confirm };
}

it("shows actions only on the current tab and renames it with the pencil", async () => {
  const { user, source } = setup();
  await user.click(screen.getByTestId("tab-b"));
  const tab = screen.getByTestId("tab-b").parentElement;
  expect(screen.getByTitle("Close tab").parentElement).toBe(tab);
  expect(screen.getByTitle("Rename tab").parentElement).toBe(tab);
  await user.click(screen.getByTitle("Rename tab"));
  await user.keyboard("Output{Enter}");
  expect(source.rename).toHaveBeenCalledWith("tab", "b", "Output");
});

it("lists running work and keeps all shells on Cancel or Escape", async () => {
  const { user, ask, close } = setup();
  await ask();
  const dialog = screen.getByRole("dialog");
  expect(dialog).toHaveTextContent("Close tab Build?");
  expect(dialog).toHaveTextContent("This ends its 3 shells.");
  expect(dialog).toHaveTextContent("claude is running in p1.");
  expect(dialog).toHaveTextContent("sleep 9 is running in p2.");
  expect(screen.getByText("Cancel")).toHaveFocus();
  await user.click(screen.getByText("Cancel"));
  await ask();
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(close).not.toHaveBeenCalled();
});

it("shows the next tab before closing every pane of the confirmed tab", async () => {
  const { ask, confirm, close, open } = setup();
  await ask();
  open.mockClear();
  await confirm();
  expect(open).toHaveBeenCalledWith("p4");
  expect(open.mock.invocationCallOrder[0]).toBeLessThan(close.mock.invocationCallOrder[0]);
  expect(close.mock.calls).toEqual([["p1"], ["p2"], ["p3"]]);
  expect(screen.getByTestId("tab-b")).toHaveClass("on");
  expect(screen.queryByTitle("Close tab")).toBeNull();
});

it("uses the previous tab when closing the rightmost tab", async () => {
  const { user, ask, confirm, close } = setup();
  await user.click(screen.getByTestId("tab-b"));
  await ask();
  expect(screen.getByText("This ends its shell.")).toBeVisible();
  await confirm();
  expect(close.mock.calls).toEqual([["p4"]]);
  expect(screen.getByTestId("tab-a")).toHaveClass("on");
});

it("rechecks the pane list and stops at a refused close", async () => {
  const { ask, confirm, close } = setup();
  await ask();
  await act(() => close("p1"));
  close.mockClear().mockRejectedValueOnce(new Error("refused"));
  await confirm();
  expect(close.mock.calls).toEqual([["p2"]]);
  expect(screen.getByTestId("status-line")).toHaveTextContent("Could not close pane p2");
});

it("refuses to close the last tab if its neighbour disappears", async () => {
  const { ask, confirm, close } = setup();
  await ask();
  await act(() => close("p4"));
  await confirm();
  expect(close.mock.calls).toEqual([["p4"]]);
  expect(screen.queryByTitle("Close tab")).toBeNull();
});

it("dismisses the confirmation when its tab disappears", async () => {
  const { user, ask, close } = setup();
  await user.click(screen.getByTestId("tab-b"));
  await ask();
  await act(() => close("p4"));
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("shows a new tab and leaves the keyboard in its terminal", async () => {
  const { user } = setup();
  await user.click(screen.getByTestId("tab-b"));
  await user.click(screen.getByTitle("New tab"));
  const pane = await screen.findByTestId("pane-input");
  expect(screen.getByTitle("Rename tab").parentElement?.textContent).toMatch(/^pane-/);
  expect(document.activeElement).toBe(pane);
  // Cancelling a close gives the keyboard back to the terminal, not to the x.
  await user.click(screen.getByTitle("Close tab"));
  await user.keyboard("{Escape}");
  expect(document.activeElement).toBe(pane);
});
