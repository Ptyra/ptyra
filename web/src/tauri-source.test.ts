import { expect, it, vi } from "vitest";
import { createTauriSource } from "./tauri-source.ts";
import type { Screen } from "./source.ts";

let emit: (event: { payload: unknown }) => void;
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (_: string, receive: typeof emit) => {
    emit = receive;
    return () => {};
  },
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async () => ({
    screen: { pane: "p1", buffer: "primary", seq: 3, palette: [], rows: [[], []] },
  }),
}));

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
