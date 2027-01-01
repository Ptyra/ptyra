import type { Notification, PtyraSource, SourceUpdate } from "./source.ts";
import { screenListener } from "./tauri-source.ts";

export function createBrowserSource(key: string): PtyraSource {
  let socket: WebSocket | undefined;
  const listeners = new Set<(update: SourceUpdate) => void>();
  const notifications = new Set<(note: Notification) => void>();
  const latest = new Map<string, SourceUpdate>();
  const recent = new Set<string>();
  const pending: { resolve: (value: unknown) => void; reject: (error: Error) => void }[] = [];
  let sequence = 0;
  const completions = new Map<number, typeof pending[number]>();
  function call<T = void>(method: string, pane?: string, params?: object): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      if (socket?.readyState !== WebSocket.OPEN) return reject(new Error("Disconnected"));
      const request = { resolve: (value: unknown) => resolve(value as T), reject };
      const completion = ["complete", "chatAction", "cancel", "extension", "openExtension", "github", "telegram", "slack"].includes(method) ? ++sequence : undefined;
      socket.send(JSON.stringify({ method, pane, completion, ...params }));
      if (completion) completions.set(completion, request);
      else pending.push(request);
    });
  }
  function connect() {
    const deliver = screenListener((update) => {
      if (update.pane) {
        const previous = latest.get(update.pane);
        latest.set(update.pane, {
          pane: update.pane,
          screen: update.screen ?? previous?.screen,
          scrollback_rows: update.scrollback_rows ?? previous?.scrollback_rows,
          wheel: update.wheel ?? previous?.wheel,
          mouse: update.mouse ?? previous?.mouse,
          editor: update.shown ? update.editor ?? null : previous?.editor,
        });
      }
      for (const listener of listeners) listener(update);
    });
    const ws = new WebSocket("ws://" + location.host + "/terminal", key);
    socket = ws;
    ws.onmessage = ({ data }) => {
      const { update, result, error, notification, completion } = JSON.parse(data);
      if (notification) return notifications.forEach(listener => listener(notification));
      if (update) return deliver(update);
      const request = completion ? completions.get(completion) : pending.shift();
      if (completion) completions.delete(completion);
      if (error) request?.reject(new Error(error));
      else request?.resolve(result);
    };
    ws.onclose = () => {
      if (ws !== socket) return;
      completions.forEach(r => r.reject(new Error("Disconnected")));
      completions.clear();
      pending.splice(0).forEach(({ reject }) => reject(new Error("Disconnected")));
      deliver({ status: { server: "down", lease: null, message: "Disconnected. Reopen the private terminal link." } });
    };
  }
  return {
    rename: (kind, id, title) => call("rename", undefined, { kind, id, title }),
    history: (pane, append) => call("chatAction", undefined, { action: { kind: "history", pane, append } }),
    storeKey: (name, base, key) => call("chatAction", undefined, { action: { kind: "key", name, base, key } }),
    subscription: (provider, login) => call("chatAction", undefined, { action: { kind: "subscription", provider, login } }),
    attach: file => call("chatAction", undefined, { action: { kind: "attach", ...file } }),
    cancel: id => call("cancel", undefined, { id }),
    complete: chat => call("complete", undefined, { chat }),
    borders: (save) => call("borders", undefined, { save }),
    guards: (save) => call("guards", undefined, { save }),
    look: (save) => call("look", undefined, { save }),
    onNotification(listener) {
      notifications.add(listener);
      return () => notifications.delete(listener);
    },
    subscribe(listener) {
      listeners.add(listener);
      if (!socket) connect();
      for (const update of latest.values()) listener(update);
      return () => {
        listeners.delete(listener);
        if (!listeners.size && socket) {
          socket.onmessage = null;
          socket.close();
          socket = undefined;
          latest.clear();
        }
      };
    },
    openTile: (pane) => call("openTile", pane),
    closeTile(pane) {
      latest.delete(pane);
      return call("closeTile", pane);
    },
    focus: (pane) => call("focus", pane),
    scroll: (pane, rows, delta) => call("scroll", pane, { rows, delta }),
    wheel: (pane, row, col, lines) => call("wheel", pane, { row, col, lines }),
    mouse: (pane, event) => call("mouse", pane, { event }),
    sendKeys: (pane, keys) => call("sendKeys", pane, { keys }),
    paste: (pane, text) => call("paste", pane, { text }),
    answer: (pane, id, choice) => call("answer", pane, { id, choice }),
    resize: (pane, rows, cols) => call("resize", pane, { rows, cols }),
    split: (pane, direction, ssh, branch, base) => call("split", pane, { direction, ssh, branch, base }),
    closePane: (pane) => call("closePane", pane),
    zoom: (pane) => call("zoom", pane),
    recentDestinations: async () => [...recent],
    rememberDestination: async (dest) => { recent.add(dest); },
    createTab: () => call("createTab"),
    searchBlocks: (pane, query) => call("searchBlocks", pane, { query }),
    extensions: () => call("extensions"),
    extension: (action, name) => call("extension", undefined, { action, name }),
    extensionEvents: (since) => call("extensionEvents", undefined, { since }),
    github: (action, params) => call("github", undefined, { action, params }),
    telegram: (action, params) => call("telegram", undefined, { action, params: params ?? {} }),
    slack: (action, params) => call("slack", undefined, { action, params: params ?? {} }),
    paneReply: (pane) => call("paneReply", pane),
    paneRemote: (pane, to) => call("paneRemote", pane, { to }),
    openExtension: (name) => call("openExtension", undefined, { name }),
    restart: async () => location.reload(),
  };
}
