import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Block, PtyraSource, Screen } from "./source.ts";

type Listener = Parameters<PtyraSource["subscribe"]>[0];

type Update = Parameters<Listener>[0] & {
  screen_rows?: Pick<Screen, "pane" | "seq" | "buffer"> & {
    base_seq: number;
    cursor: Screen["cursor"] | null;
    rows: { y: number; cells: Screen["rows"][number] }[];
  };
};

export function createTauriSource(): PtyraSource {
  return {
    subscribe(listener: Listener) {
      let stop: (() => void) | undefined;
      let cancelled = false;
      let screen: Screen | undefined;
      let pending: Update[] | undefined = [];
      function deliver({ screen_rows: delta, ...update }: Update) {
        if (update.screen) screen = update.screen;
        if (delta && screen && screen.pane === delta.pane && screen.seq === delta.base_seq) {
          const rows = delta.rows.length ? screen.rows.slice() : screen.rows;
          for (const row of delta.rows) rows[row.y] = row.cells;
          screen = { ...screen, rows, seq: delta.seq, buffer: delta.buffer, cursor: delta.cursor ?? undefined };
          update.screen = screen;
        }
        listener(update);
      }
      void listen<Update>("ptyra://update", ({ payload }) => {
        if (pending) pending.push(payload);
        else if (!cancelled) deliver(payload);
      }).then(async (unlisten) => {
        if (cancelled) {
          unlisten();
          return;
        }
        stop = unlisten;
        const latest = await invoke<Parameters<Listener>[0]>("snapshot");
        if (!cancelled) {
          deliver(latest);
          pending?.forEach(deliver);
          pending = undefined;
        }
      });
      return () => {
        cancelled = true;
        stop?.();
      };
    },
    show(pane) {
      return invoke("show", { pane });
    },
    sendKeys(keys) {
      return invoke("send_keys", { keys });
    },
    paste(text) {
      return invoke("paste", { text });
    },
    answer(askId, choice) {
      return invoke("answer", { askId, choice });
    },
    focus() {
      return invoke("focus");
    },
    resize(rows, cols) {
      return invoke("resize", { rows, cols });
    },
    createTab() {
      return invoke("create_tab");
    },
    searchBlocks(query) {
      return invoke<Block[]>("search_blocks", { query });
    },
    restart() {
      return invoke("restart");
    },
  };
}

export async function loadPanels(): Promise<{ navigator: boolean; history: boolean }> {
  return invoke("get_panels");
}

export async function savePanels(panels: { navigator: boolean; history: boolean }): Promise<void> {
  await invoke("set_panels", panels);
}
