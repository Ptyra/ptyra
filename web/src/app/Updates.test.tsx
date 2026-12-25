import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { createMockSource } from "../mock-source.ts";
import { App } from "./App.tsx";

const release = { version: "2.0.0", notes: "https://github.com/Ptyra/ptyra/releases/tag/v2.0.0" };
afterEach(() => { cleanup(); vi.useRealTimers(); vi.restoreAllMocks(); });

function setup(options: { ask?: boolean; install?: boolean; stale?: boolean; unsupported?: boolean; disabled?: boolean; down?: boolean } = {}) {
  vi.useFakeTimers();
  const source = createMockSource({
    asks: options.ask ? undefined : [],
    panes: [{ id: "pane-1", agent: { name: "claude", state: "working" } }, { id: "pane-2", title: "Codeboard" }],
    blocks: [{ id: "b1", pane: "pane-2", command: "sleep 9", state: "running",
      exit: null, durationMs: null, via: "keyboard", principal: "" }],
  });
  const updates = source.updates!;
  updates.status = async () => ({ app: "1.0.0", server: options.stale ? "0.9.0" : "1.0.0",
    canInstall: options.install ?? true, autoCheck: !options.disabled, canRestart: true });
  const check = vi.spyOn(updates, "check").mockResolvedValue(release);
  const install = vi.spyOn(updates, "install");
  const restart = vi.spyOn(updates, "restartServer");
  const toggle = vi.spyOn(updates, "setAutoCheck");
  if (options.unsupported) delete source.updates;
  if (options.down) {
    const subscribe = source.subscribe;
    source.subscribe = listener => subscribe(update => listener({ ...update, status: { lease: null, server: "down" } }));
  }
  render(<App source={source} />);
  return { source, check, install, restart, toggle };
}

const tick = (ms = 3000) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });
const click = (name: string) => act(async () => { fireEvent.click(screen.getByRole("button", { name })); });

it("checks once, prefers the release, and leaves every shell running on Later", async () => {
  const { check, install, restart } = setup({ stale: true });
  await tick();
  const dialog = screen.getByRole("dialog", { name: "ptyra 2.0.0 is available" });
  expect(dialog).toHaveTextContent("ends 2 shells");
  expect(dialog).toHaveTextContent("claude is running in pane-1.");
  expect(dialog).toHaveTextContent("sleep 9 is running in Codeboard.");
  expect(screen.getByText("Later")).toHaveFocus();
  expect(screen.getByText("Release notes")).toHaveAttribute("href", release.notes);
  await click("Later");
  await tick();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(check).toHaveBeenCalledTimes(1);
  expect(install).not.toHaveBeenCalled();
  expect(restart).not.toHaveBeenCalled();
});

it("keeps startup failure silent and reports manual errors and results", async () => {
  const { check, toggle } = setup();
  check.mockRejectedValue(new Error("offline"));
  await tick();
  expect(screen.queryByText(/offline/)).toBeNull();
  await click("Settings");
  await click("Updates");
  expect(screen.getByText("App version 1.0.0")).toBeVisible();
  expect(screen.getByText("Server version 1.0.0")).toBeVisible();
  await act(async () => { fireEvent.click(screen.getByLabelText("Check for updates when ptyra opens")); });
  expect(toggle).toHaveBeenCalledWith(false);
  await click("Check now");
  expect(screen.getByText(/offline/)).toBeVisible();
  check.mockResolvedValueOnce(null);
  await click("Check now");
  expect(screen.getByText("ptyra is up to date.")).toBeVisible();
  check.mockResolvedValueOnce(release);
  await click("Check now");
  expect(screen.queryByText("Install")).toBeNull();
  await click("Cancel");
  expect(screen.getByText("Later")).toHaveFocus();
});

it("waits for an ask to close", async () => {
  const { source } = setup({ ask: true });
  await tick();
  expect(screen.queryByRole("dialog")).toBeNull();
  await act(() => source.answer("pane-1", "ask-1", "Yes"));
  expect(screen.getByText("Later")).toHaveFocus();
});

it("waits for three quiet seconds after a pane key", async () => {
  setup();
  await tick(2500);
  fireEvent.keyDown(screen.getByTestId("pane-input"), { key: "x" });
  await tick(2000);
  expect(screen.queryByRole("dialog")).toBeNull();
  await tick(1000);
  expect(screen.getByText("Later")).toHaveFocus();
});

it("opens the release page on Download", async () => {
  const open = vi.spyOn(window, "open").mockReturnValue(null);
  const { install } = setup({ install: false });
  await tick();
  await click("Download");
  expect(open).toHaveBeenCalledWith(release.notes, "_blank", "noopener");
  expect(install).not.toHaveBeenCalled();
});

it("offers a stale server restart even with automatic checks off", async () => {
  const { check, restart } = setup({ stale: true, disabled: true });
  await tick();
  expect(check).not.toHaveBeenCalled();
  expect(screen.getByRole("dialog", { name: "Restart ptyra's server?" })).toHaveTextContent("0.9.0");
  expect(screen.getByText("Later")).toHaveFocus();
  await click("Restart");
  expect(restart).toHaveBeenCalledOnce();
});

it("disables actions during installation and allows dismissal after failure", async () => {
  const { install } = setup();
  let fail!: (e: Error) => void;
  install.mockImplementation((_version, progress) => new Promise((_, reject) => {
    progress("Installing...");
    fail = reject;
  }));
  await tick();
  await click("Install");
  expect(screen.getByText("Installing...")).toBeVisible();
  expect(screen.getByText("Later")).toBeDisabled();
  expect(screen.getByText("Install")).toBeDisabled();
  await act(async () => fail(new Error("read-only disk")));
  expect(screen.getByRole("alert")).toHaveTextContent("read-only disk");
  await click("Later");
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("omits Updates for sources without support", async () => {
  setup({ unsupported: true });
  await click("Settings");
  expect(screen.queryByText("Updates")).toBeNull();
});

it("offers an update when the server is not running", async () => {
  setup({ down: true });
  await tick();
  expect(screen.getByRole("dialog", { name: "ptyra 2.0.0 is available" })).toBeVisible();
});
