import { stubUpdates } from "./stub-source.ts";
import type {
  Agent,
  Ask,
  Block,
  Cell,
  Color,
  Look,
  Guards,
  Notification,
  PtyraSource,
  ReportedAgent,
  Screen,
  Status,
  Tiles,
  TreeNode,
  TreePane,
} from "./source.ts";

const DEFAULT: Color = { kind: "default" };

function cell(text: string, width: 0 | 1 | 2 = 1, extra: Partial<Cell> = {}): Cell {
  return {
    text,
    width,
    fg: extra.fg ?? DEFAULT,
    bg: extra.bg ?? DEFAULT,
    attrs: extra.attrs ?? {},
    underline: extra.underline ?? { style: "none" },
    link: extra.link,
  };
}

function rowFrom(text: string, cols: number): Cell[] {
  const cells: Cell[] = [];
  for (const ch of text) {
    if (cells.length >= cols) {
      break;
    }
    cells.push(cell(ch, 1));
  }
  while (cells.length < cols) {
    cells.push(cell(" ", 1));
  }
  return cells;
}

function makeScreen(pane: string, lines: string[], seq: number): Screen {
  const cols = 40;
  const rows = lines.map((line) => rowFrom(line, cols));
  while (rows.length < 8) {
    rows.push(rowFrom("", cols));
  }
  const last = lines[lines.length - 1] ?? "";
  return {
    pane,
    seq,
    buffer: "primary",
    rows,
    palette: [],
    cursor: { row: Math.max(0, lines.length - 1), col: last.length, visible: true },
  };
}

type Listener = Parameters<PtyraSource["subscribe"]>[0];

export type MockPane = TreePane & { lines?: string[]; replyText?: string };

export type MockTab = {
  id: string;
  title: string;
  tiles?: Tiles | null;
  panes: string[];
};

export type MockInit = {
  panes?: MockPane[];
  tiles?: Tiles | null;
  tabs?: MockTab[];
  asks?: Ask[];
  blocks?: Block[];
  shown?: string;
  destinations?: string[];
  splitError?: string;
};

export type MockNotifyCalls = {
  bounce: number;
  badge: number[];
  notify: { title: string; body: string; pane: string }[];
};

export function createMockSource(init: MockInit = {}): PtyraSource & {
  tiles: () => Tiles | null | undefined;
  /** A pane's shell reports its host (OSC 7), as a remote shell does once ssh connects. */
  locate: (pane: string, host: string) => void;
  destinations: () => string[];
  calls: MockNotifyCalls;
  emitNotification: (n: Notification) => void;
  emitDockClick: () => void;
  emitWindowFocus: (active: boolean) => void;
  emitNotificationClick: (pane: string) => void;
  setAgent: (pane: string, agent: ReportedAgent | null) => void;
} {
  const paneList: MockPane[] = init.panes ?? [
    { id: "pane-1", cwd: "/tmp", occupant: "builder", state: "unknown", lines: ["$ echo hello", "hello", "$ "] },
    { id: "pane-2", cwd: "/tmp", lines: ["$ make test", "FAILED", "$ "] },
  ];
  const screens: Record<string, Screen> = {};
  for (const pane of paneList) {
    screens[pane.id] = makeScreen(pane.id, pane.lines ?? [`$ ${pane.id}`, "$ "], 1);
  }
  let shown = init.shown ?? paneList[0]?.id ?? "pane-1";
  let savedGuards: Guards = { disk: "block", delete: "ask", push: "ask", discard: "ask" };
  let savedLook: Look = { colors: null, prompt: { style: "shell", items: ["path", "branch", "duration"] } };
  let seq = 1;
  let tiles: Tiles | null | undefined = init.tiles;
  const asks: Ask[] = init.asks ?? [
    {
      id: "ask-1",
      pane: "pane-1",
      occupant: "builder",
      prompt: "Allow the write?",
      choices: ["Yes", "No"],
    },
  ];
  const blocks: Block[] = init.blocks ?? [
    {
      id: "b1",
      pane: "pane-1",
      command: "echo hello",
      exit: 0,
      durationMs: 12,
      via: "keyboard",
      principal: "mike",
      state: "finished",
    },
    {
      id: "b2",
      pane: "pane-2",
      command: "make test",
      exit: 1,
      durationMs: 840,
      via: "agent",
      principal: "builder",
      state: "finished",
    },
  ];
  const agents: Agent[] = paneList
    .filter((pane) => pane.occupant)
    .map((pane) => ({ name: pane.occupant!, pane: pane.id, state: pane.state ?? "unknown" }));
  const destinations = [...(init.destinations ?? [])];
  const listeners = new Set<Listener>();
  const notificationListeners = new Set<(n: Notification) => void>();
  const dockListeners = new Set<() => void>();
  const windowListeners = new Set<(active: boolean) => void>();
  const clickListeners = new Set<(pane: string) => void>();
  const calls: MockNotifyCalls = { bounce: 0, badge: [], notify: [] };
  let nextPane = paneList.length + 1;
  const tabList: MockTab[] = init.tabs
    ? init.tabs.map((tab) => ({ ...tab, panes: [...tab.panes] }))
    : [
        {
          id: "tab-1",
          title: "shell",
          tiles: tiles ?? undefined,
          panes: paneList.map((pane) => pane.id),
        },
      ];

  const paneView = (id: string): TreePane | undefined => {
    const pane = paneList.find((item) => item.id === id);
    if (!pane) {
      return undefined;
    }
    return {
      id: pane.id,
      title: pane.title,
      cwd: pane.cwd,
      occupant: pane.occupant,
      state: pane.state,
      agent: pane.agent,
      zoomed: pane.zoomed,
      host: pane.host,
      ssh: pane.ssh,
      remote: pane.remote,
      reply: pane.reply,
      from_chat: pane.from_chat,
      labels: pane.labels,
    };
  };

  const treeNow = (): TreeNode[] => [
    {
      workspace: "main",
      tabs: tabList.map((tab) => ({
        id: tab.id,
        title: tab.title,
        tiles: (init.tabs ? tab.tiles : tiles) ?? undefined,
        panes: tab.panes.map(paneView).filter((pane): pane is TreePane => pane !== undefined),
      })),
    },
  ];

  const emit = (pane?: string) => {
    const payload = {
      pane,
      screen: pane ? screens[pane] : screens[shown],
      tree: treeNow(),
      asks: [...asks],
      blocks: [...blocks],
      agents: [...agents],
      status: { lease: null, server: "running" } satisfies Status,
      shown,
      secret: false,
    };
    for (const listener of listeners) {
      listener(payload);
    }
  };

  const emitAll = () => {
    emit();
    for (const pane of Object.keys(screens)) {
      emit(pane);
    }
  };

  return {
    tiles: () => tiles,
    destinations: () => [...destinations],
    calls,
    emitNotification(n) {
      for (const listener of notificationListeners) {
        listener(n);
      }
    },
    emitDockClick() {
      for (const listener of dockListeners) {
        listener();
      }
    },
    emitWindowFocus(active) {
      for (const listener of windowListeners) {
        listener(active);
      }
    },
    emitNotificationClick(pane) {
      for (const listener of clickListeners) {
        listener(pane);
      }
    },
    setAgent(pane, agent) {
      const item = paneList.find((entry) => entry.id === pane);
      if (item) {
        item.agent = agent;
        emitAll();
      }
    },
    subscribe(listener) {
      listeners.add(listener);
      listener({
        screen: screens[shown],
        tree: treeNow(),
        asks: [...asks],
        blocks: [...blocks],
        agents: [...agents],
        status: { lease: null, server: "running" },
        shown,
        secret: false,
      });
      for (const pane of Object.keys(screens)) {
        listener({ pane, screen: screens[pane], shown });
      }
      return () => {
        listeners.delete(listener);
      };
    },
    async show(pane) {
      if (screens[pane]) {
        shown = pane;
        emitAll();
      }
    },
    async openTile(pane) {
      if (!screens[pane]) {
        screens[pane] = makeScreen(pane, [`$ ${pane}`, "$ "], ++seq);
      }
      emit(pane);
    },
    async closeTile(pane) {
      delete screens[pane];
    },
    async sendKeys(pane, keys) {
      const screen = screens[pane];
      if (!screen) {
        return;
      }
      seq += 1;
      const last = screen.rows[screen.rows.length - 1] ?? [];
      const text = last.map((item) => item.text).join("").trimEnd() + keys.replace(/\r/g, "");
      screen.rows[screen.rows.length - 1] = rowFrom(text, last.length || 40);
      screen.seq = seq;
      emit(pane);
    },
    async paste(pane, text) {
      await this.sendKeys(pane, text);
    },
    async answer(_pane, askId, choice) {
      const index = asks.findIndex((ask) => ask.id === askId);
      if (index < 0) {
        return;
      }
      const ask = asks[index]!;
      if (!ask.choices.includes(choice)) {
        return;
      }
      asks.splice(index, 1);
      emitAll();
    },
    async focus(pane) {
      shown = pane;
    },
    async resize(pane, rows, cols) {
      const screen = screens[pane];
      if (!screen) {
        return;
      }
      if (screen.rows.length === rows && (screen.rows[0]?.length ?? 0) === cols) {
        return;
      }
      seq += 1;
      screen.seq = seq;
      screen.rows = screen.rows.slice(0, rows);
      while (screen.rows.length < rows) {
        screen.rows.push(rowFrom("", cols));
      }
      screen.rows = screen.rows.map((row) => {
        const next = row.slice(0, cols);
        while (next.length < cols) {
          next.push(cell(" ", 1));
        }
        return next;
      });
      emit(pane);
    },
    async split(pane, direction, ssh) {
      if (init.splitError) {
        throw new Error(init.splitError);
      }
      const id = `pane-${nextPane++}`;
      paneList.push({ id, cwd: "/tmp", ssh, lines: ssh ? [`ssh ${ssh}`, "$ "] : [`$ ${id}`, "$ "] });
      screens[id] = makeScreen(id, paneList.at(-1)!.lines!, seq);
      const tab = tabList.find((item) => item.panes.includes(pane)) ?? tabList[0];
      if (tab && !tab.panes.includes(id)) {
        tab.panes.push(id);
      }
      if (!tiles || tiles.groups.length === 0) {
        tiles = { dir: direction, groups: [[pane], [id]] };
      } else if (direction === tiles.dir && tiles.groups.length === 1) {
        tiles = { dir: tiles.dir, groups: [...tiles.groups, [id]] };
      } else {
        tiles = {
          dir: tiles.dir,
          groups: tiles.groups.map((group) => (group.includes(pane) ? [...group, id] : group)),
        };
      }
      if (tab && init.tabs) {
        tab.tiles = tiles;
      }
      emitAll();
      return id;
    },
    async closePane(pane) {
      const index = paneList.findIndex((item) => item.id === pane);
      if (index >= 0) {
        paneList.splice(index, 1);
      }
      delete screens[pane];
      for (const tab of tabList) {
        tab.panes = tab.panes.filter((id) => id !== pane);
        const layout = init.tabs ? tab.tiles : tiles;
        if (layout) {
          const next = {
            dir: layout.dir,
            groups: layout.groups.map((group) => group.filter((id) => id !== pane)).filter((group) => group.length),
          };
          const cleaned = next.groups.length === 0 ? null : next;
          if (init.tabs) {
            tab.tiles = cleaned;
          } else {
            tiles = cleaned;
          }
        }
      }
      if (shown === pane) {
        shown = paneList[0]?.id ?? "";
      }
      emitAll();
    },
    async zoom(pane) {
      const already = paneList.some((item) => item.id === pane && item.zoomed);
      for (const item of paneList) {
        item.zoomed = !already && item.id === pane;
      }
      emitAll();
    },
    locate(pane, host) {
      const item = paneList.find((entry) => entry.id === pane);
      if (item) {
        item.host = host;
        emitAll();
      }
    },
    async paneReply(pane) {
      const item = paneList.find(entry => entry.id === pane);
      if (!item?.reply || item.replyText === undefined) throw new Error("NoReply");
      return item.replyText;
    },
    async paneRemote(pane, to) {
      const item = paneList.find((entry) => entry.id === pane);
      if (!item || item.ssh) throw new Error("Rejected");
      item.remote = to ?? undefined;
      emitAll();
    },
    async recentDestinations() {
      return [...destinations];
    },
    async rememberDestination(dest) {
      const next = dest.trim();
      if (!next) {
        return;
      }
      const index = destinations.indexOf(next);
      if (index >= 0) {
        destinations.splice(index, 1);
      }
      destinations.unshift(next);
    },
    async createTab() {
      const id = `pane-${nextPane++}`;
      paneList.push({ id, cwd: "/tmp", lines: ["$ "] });
      screens[id] = makeScreen(id, ["$ "], seq);
      tabList.push({ id: "tab-" + id, title: id, panes: [id] });
      emitAll();
      return id;
    },
    async searchBlocks(pane, query) {
      const needle = query.toLowerCase();
      return blocks.filter(
        (block) => block.pane === pane && block.command.toLowerCase().includes(needle),
      );
    },
    guards: async (save) => {
      if (save) savedGuards = save;
      return savedGuards;
    },
    look: async (save) => {
      if (save) savedLook = save;
      return savedLook;
    },
    updates: stubUpdates(),
    async restart() {},
    onNotification(listener) {
      notificationListeners.add(listener);
      return () => {
        notificationListeners.delete(listener);
      };
    },
    onDockClick(listener) {
      dockListeners.add(listener);
      return () => {
        dockListeners.delete(listener);
      };
    },
    onWindowFocus(listener) {
      windowListeners.add(listener);
      return () => {
        windowListeners.delete(listener);
      };
    },
    onNotificationClick(listener) {
      clickListeners.add(listener);
      return () => {
        clickListeners.delete(listener);
      };
    },
    async bounce() {
      calls.bounce += 1;
    },
    async setBadge(count) {
      calls.badge.push(count);
    },
    async notify(title, body, pane) {
      calls.notify.push({ title, body, pane });
    },
  };
}

export type { ReportedAgent };
