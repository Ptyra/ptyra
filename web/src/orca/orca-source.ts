import type { Agent, Ask, Block, PtyraSource, Status, TreeNode } from "../source.ts";

export type OrcaStatus = {
  server: "running" | "down" | "refused";
  message?: string;
};

export type OrcaState = {
  status: OrcaStatus;
  tree: TreeNode[];
  agents: Agent[];
  asks: Ask[];
  pane?: string;
  blocks: Block[];
  trimmed: boolean;
};

export type OrcaPlugin = {
  request(name: string, input: unknown, options?: { timeoutMs?: number }): Promise<unknown>;
  on(name: string, handler: (payload: unknown) => void): { dispose(): void };
};

export type OrcaUpdate = {
  tree?: TreeNode[];
  asks?: Ask[];
  blocks?: Block[];
  agents?: Agent[];
  status?: Status;
  shown?: string;
  trimmed?: boolean;
};

const TIMEOUT = { timeoutMs: 10_000 };
const UNAVAILABLE = "not available in the Orca panel";

function asState(value: unknown): OrcaState | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const state = value as Partial<OrcaState>;
  if (!state.status || typeof state.status !== "object") {
    return null;
  }
  return {
    status: state.status,
    tree: Array.isArray(state.tree) ? state.tree : [],
    agents: Array.isArray(state.agents) ? state.agents : [],
    asks: Array.isArray(state.asks) ? state.asks : [],
    pane: state.pane,
    blocks: Array.isArray(state.blocks) ? state.blocks : [],
    trimmed: Boolean(state.trimmed),
  };
}

function toUpdate(state: OrcaState): OrcaUpdate {
  return {
    tree: state.tree,
    agents: state.agents,
    asks: state.asks,
    blocks: state.blocks,
    shown: state.pane,
    trimmed: state.trimmed,
    status: {
      lease: null,
      server: state.status.server,
      message: state.status.message,
    },
  };
}

function pluginFromWindow(): OrcaPlugin {
  const plugin = window.orca?.plugin;
  if (!plugin) {
    throw new Error("orca plugin is not available");
  }
  return plugin;
}

export function createOrcaSource(plugin: OrcaPlugin = pluginFromWindow()): PtyraSource {
  const listeners = new Set<(update: OrcaUpdate) => void>();
  let pane: string | undefined;
  let watching = false;
  let subscription: { dispose(): void } | undefined;

  const emit = (state: OrcaState) => {
    pane = state.pane;
    const update = toUpdate(state);
    for (const listener of listeners) {
      listener(update);
    }
  };

  const apply = (value: unknown) => {
    const state = asState(value);
    if (state) {
      emit(state);
    }
  };

  const watch = () => {
    if (watching) {
      return;
    }
    watching = true;
    subscription = plugin.on("state", apply);
  };

  return {
    subscribe(listener) {
      listeners.add(listener);
      watch();
      void plugin.request("hello", {}, TIMEOUT).then(apply);
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          subscription?.dispose();
          subscription = undefined;
          watching = false;
        }
      };
    },
    async show(next) {
      const state = await plugin.request("select", { pane: next }, TIMEOUT);
      apply(state);
    },
    async openTile(next) {
      await this.show?.(next);
    },
    async closeTile() {},
    async sendKeys() {
      throw new Error(UNAVAILABLE);
    },
    async paste() {
      throw new Error(UNAVAILABLE);
    },
    async answer(_pane, id, choice) {
      await plugin.request("answer", { id, choice }, TIMEOUT);
    },
    async focus() {
      throw new Error(UNAVAILABLE);
    },
    async resize() {
      throw new Error(UNAVAILABLE);
    },
    async split() {
      throw new Error(UNAVAILABLE);
    },
    async closePane() {
      throw new Error(UNAVAILABLE);
    },
    async zoom() {
      throw new Error(UNAVAILABLE);
    },
    async recentDestinations() {
      return [];
    },
    async rememberDestination() {},
    async createTab() {
      throw new Error(UNAVAILABLE);
    },
    async searchBlocks(target, query) {
      const found = await plugin.request("search", { pane: target || pane || "", query }, TIMEOUT);
      return Array.isArray(found) ? (found as Block[]) : [];
    },
  };
}

declare global {
  interface Window {
    orca?: {
      plugin: OrcaPlugin;
    };
  }
}
