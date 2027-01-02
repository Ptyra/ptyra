import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Block, Notification, PtyraSource, Screen, SourceUpdate } from "./source.ts";

type Listener = Parameters<PtyraSource["subscribe"]>[0];

type Update = SourceUpdate & {
  screen_rows?: Pick<Screen, "pane" | "seq" | "buffer"> & {
    base_seq: number;
    cursor: Screen["cursor"] | null;
    rows: { y: number; cells: Screen["rows"][number] }[];
  };
};

export function screenListener(listener: Listener) {
  const screens = new Map<string, Screen>();
  return function deliver({ screen_rows: delta, ...update }: Update) {
    const pane = update.pane ?? update.screen?.pane ?? delta?.pane;
    let screen = pane ? screens.get(pane) : undefined;
    if (update.screen) {
      screen = update.screen;
    }
    if (delta && screen && screen.pane === delta.pane && screen.seq === delta.base_seq) {
      const rows = delta.rows.length ? screen.rows.slice() : screen.rows;
      for (const row of delta.rows) rows[row.y] = row.cells;
      screen = {
        ...screen,
        rows,
        seq: delta.seq,
        buffer: delta.buffer,
        cursor: delta.cursor ?? undefined,
      };
      update.screen = screen;
    } else if (delta && !update.screen) {
      return;
    }
    if (screen) {
      screens.set(screen.pane, screen);
      if (!update.screen) {
        update.screen = screen;
      }
      update.pane = update.pane ?? screen.pane;
    }
    listener(update);
  };
}

export function createTauriSource(): PtyraSource {
  return {
    dictate: navigator.userAgent.includes("Macintosh") ? () => invoke<void>("dictate") : undefined,
    updates: {
      status: () => invoke("update_status"),
      setAutoCheck: enabled => invoke("set_auto_check", { enabled }),
      check: () => invoke("check_update"),
      install(version, onProgress) {
        const progress = new Channel<string>();
        progress.onmessage = onProgress;
        return invoke("install_update", { version, progress });
      },
      restartServer: () => invoke("restart_server"),
    },
    rename: (kind, id, title) => invoke("rename", { kind, id, title }),
    history: (pane, append) => invoke("chat_action", { action: { kind: "history", pane, append } }),
    storeKey: (name, base, key) => invoke("chat_action", { action: { kind: "key", name, base, key } }),
    subscription: (provider, login) => invoke("chat_action", { action: { kind: "subscription", provider, login } }),
    attach: file => invoke("chat_action", { action: { kind: "attach", ...file } }),
    cancel: id => invoke("cancel", { id }),
    complete: chat => invoke("complete", { chat }),
    borders: (save) => invoke("borders", { save: save ?? null }),
    guards: (save) => invoke("guards", { save: save ?? null }),
    look: (save) => invoke("look", { save: save ?? null }),
    itermColors: () => invoke("iterm_colors"),
    subscribe(listener: Listener) {
      let stop: (() => void) | undefined;
      let cancelled = false;
      const deliver = screenListener(listener);
      let pending: Update[] | undefined = [];
      void listen<Update>("ptyra://update", ({ payload }) => {
        if (pending) pending.push(payload);
        else if (!cancelled) deliver(payload);
      }).then(async (unlisten) => {
        if (cancelled) {
          unlisten();
          return;
        }
        stop = unlisten;
        const latest = await invoke<Update[]>("snapshot");
        if (!cancelled) {
          latest.forEach(deliver);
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
      return invoke("open_tile", { pane });
    },
    openTile(pane) {
      return invoke("open_tile", { pane });
    },
    closeTile(pane) {
      return invoke("close_tile", { pane });
    },
    scroll(pane, rows, delta) {
      return invoke("scroll", { pane, rows, delta });
    },
    wheel(pane, row, col, lines) {
      return invoke("wheel", { pane, row, col, lines });
    },
    mouse(pane, event) {
      return invoke("mouse", { pane, event });
    },
    sendKeys(pane, keys) {
      return invoke("send_keys", { pane, keys });
    },
    paste(pane, text) {
      return invoke("paste", { pane, text });
    },
    answer(pane, askId, choice) {
      return invoke("answer", { pane, askId, choice });
    },
    focus(pane) {
      return invoke("focus", { pane });
    },
    resize(pane, rows, cols) {
      return invoke("resize", { pane, rows, cols });
    },
    split(pane, direction, ssh, branch, base) {
      return invoke<string>("split", { pane, direction, ssh: ssh ?? null, branch: branch ?? null, base: base ?? null });
    },
    closePane(pane) {
      return invoke("close_pane", { pane });
    },
    zoom(pane) {
      return invoke("zoom", { pane });
    },
    recentDestinations() {
      return invoke<string[]>("recent_destinations");
    },
    rememberDestination(dest) {
      return invoke("remember_destination", { dest });
    },
    createTab() {
      return invoke("create_tab");
    },
    searchBlocks(pane, query) {
      return invoke<Block[]>("search_blocks", { pane, query });
    },
    extensions: () => invoke("extensions"),
    extension: (action, name) => invoke("extension", { action, name }),
    extensionEvents: (since) => invoke("extension_events", { since }),
    github: (action, params) => invoke("github", { action, params }),
    telegram: (action, params) => invoke("telegram", { action, params: params ?? {} }),
    slack: (action, params) => invoke("slack", { action, params: params ?? {} }),
    paneReply: (pane) => invoke("pane_reply", { pane }),
    paneRemote: (pane, to) => invoke("pane_remote", { pane, to }),
    openExtension: (name) => invoke("open_extension", { name }),
    restart() {
      return invoke("restart");
    },
    setSplitMenu(right, down) {
      return invoke("set_split_menu", { right, down });
    },
    onMenu(listener) {
      const stop = listen<string>("ptyra://menu", ({ payload }) => listener(payload));
      return () => void stop.then((unlisten) => unlisten());
    },
    onQuit(listener) {
      const stop = listen("ptyra://quit", () => listener());
      return () => void stop.then((unlisten) => unlisten());
    },
    quit: stop => invoke("quit", { stop }),
    onNotification(listener) {
      const stop = listen<Notification>("ptyra://notification", ({ payload }) => listener(payload));
      return () => void stop.then((unlisten) => unlisten());
    },
    onDockClick(listener) {
      const stop = listen("ptyra://dock-click", () => listener());
      return () => void stop.then((unlisten) => unlisten());
    },
    onWindowFocus(listener) {
      const stop = listen<boolean>("ptyra://window-focus", ({ payload }) => listener(payload));
      return () => void stop.then((unlisten) => unlisten());
    },
    onNotificationClick(listener) {
      const stop = listen<{ pane: string }>("ptyra://notification-click", ({ payload }) => listener(payload.pane));
      return () => void stop.then((unlisten) => unlisten());
    },
    bounce() {
      return invoke("bounce");
    },
    setBadge(count) {
      return invoke("set_badge", { count });
    },
    notify(title, body, pane) {
      return invoke("notify", { title, body, pane });
    },
  };
}

export async function loadPanels(): Promise<{ navigator: boolean; history: boolean }> {
  return invoke("get_panels");
}

export async function savePanels(panels: { navigator: boolean; history: boolean }): Promise<void> {
  await invoke("set_panels", panels);
}
