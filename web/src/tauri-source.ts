import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Block, PtyraSource } from "./source.ts";

type Listener = Parameters<PtyraSource["subscribe"]>[0];

export function createTauriSource(): PtyraSource {
  return {
    subscribe(listener: Listener) {
      let stop: (() => void) | undefined;
      let cancelled = false;
      void listen("ptyra://update", (event) => {
        listener(event.payload as Parameters<Listener>[0]);
      }).then(async (unlisten) => {
        if (cancelled) {
          unlisten();
          return;
        }
        stop = unlisten;
        const latest = await invoke<Parameters<Listener>[0]>("snapshot");
        if (!cancelled) {
          listener(latest);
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
