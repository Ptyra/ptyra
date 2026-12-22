import { expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createTauriSource } from "./tauri-source.ts";
import type { Screen } from "./source.ts";

let emit: (event: { payload: unknown }) => void;
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (_: string, receive: typeof emit) => {
    emit = receive;
    return () => {};
  }),
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async () => [
    { screen: { pane: "p1", buffer: "primary", seq: 3, palette: [], rows: [[], []] } },
  ]),
}));

it("routes the desktop notification events and commands", async () => {
  const source = createTauriSource();
  const listener = vi.fn();
  const note = { kind: "ask", pane: "p2", ask: "a1", prompt: "Ship it?" };
  const stopNote = source.onNotification!(listener);
  expect(listen).toHaveBeenLastCalledWith("ptyra://notification", expect.any(Function));
  emit({ payload: note });
  const stopDock = source.onDockClick!(listener);
  expect(listen).toHaveBeenLastCalledWith("ptyra://dock-click", expect.any(Function));
  emit({ payload: null });
  const stopClick = source.onNotificationClick!(listener);
  expect(listen).toHaveBeenLastCalledWith("ptyra://notification-click", expect.any(Function));
  emit({ payload: { pane: "p2" } });
  const stopWindow = source.onWindowFocus!(listener);
  expect(listen).toHaveBeenLastCalledWith("ptyra://window-focus", expect.any(Function));
  emit({ payload: false });
  expect(listener.mock.calls).toEqual([[note], [], ["p2"], [false]]);
  stopNote();
  stopDock();
  stopClick();
  stopWindow();
  await source.bounce!();
  await source.setBadge!(0);
  await source.notify!("Agent", note.prompt, note.pane);
  expect(invoke).toHaveBeenCalledWith("bounce");
  expect(invoke).toHaveBeenCalledWith("set_badge", { count: 0 });
  expect(invoke).toHaveBeenCalledWith("notify", { title: "Agent", body: "Ship it?", pane: "p2" });
});

it("applies queued sparse rows by y and preserves unchanged rows on cursor updates", async () => {
  const seen: Screen[] = [];
  const stop = createTauriSource().subscribe(({ screen }) => {
    if (screen) seen.push(screen);
  });
  const delta = { pane: "p1", buffer: "primary", base_seq: 3, seq: 9, cursor: null,
    rows: [{ y: 1, cells: [{ text: "Z" }] }] };
  emit({ payload: { screen_rows: delta } });
  await vi.waitFor(() => expect(seen).toHaveLength(2));
  expect(seen[1].rows[0]).toBe(seen[0].rows[0]);
  expect(seen[0].rows[1]).toHaveLength(0);
  expect(seen[1].rows[1][0].text).toBe("Z");
  const cursor = { row: 1, col: 1, visible: true };
  emit({ payload: { screen_rows: { ...delta, base_seq: 9, rows: [], cursor } } });
  expect(seen[2].rows).toBe(seen[1].rows);
  expect(seen[2].cursor).toEqual(cursor);
  emit({ payload: { screen_rows: delta } });
  expect(seen).toHaveLength(3);
  stop();
});

it("applies row updates to a pane that is not focused and drew before the listener started", async () => {
  const at = (pane: string, seq: number) => ({ pane, screen: { pane, buffer: "primary", seq, palette: [], rows: [[]] } });
  vi.mocked(invoke).mockResolvedValueOnce([{ screen: at("p1", 3).screen }, at("p1", 3), at("p2", 7)]);
  const seen: Screen[] = [];
  const stop = createTauriSource().subscribe(({ screen }) => {
    if (screen?.pane === "p2") seen.push(screen);
  });
  await vi.waitFor(() => expect(seen).toHaveLength(1));
  emit({ payload: { pane: "p2", screen_rows: { pane: "p2", buffer: "primary", base_seq: 7, seq: 8, cursor: null, rows: [{ y: 0, cells: [{ text: "Z" }] }] } } });
  expect(seen[1].rows[0][0].text).toBe("Z");
  stop();
});
