import type {
  Agent,
  Ask,
  Block,
  Cell,
  Color,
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

export type MockPane = TreePane & { lines?: string[] };

export type MockInit = {
  panes?: MockPane[];
  tiles?: Tiles | null;
  asks?: Ask[];
  blocks?: Block[];
  shown?: string;
  destinations?: string[];
  splitError?: string;
};

export function createMockSource(init: MockInit = {}): PtyraSource & {
  tiles: () => Tiles | null | undefined;
  /** A pane's shell reports its host (OSC 7), as a remote shell does once ssh connects. */
  locate: (pane: string, host: string) => void;
  destinations: () => string[];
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
  let nextPane = paneList.length + 1;

  const treeNow = (): TreeNode[] => [
    {
      workspace: "main",
      tabs: [
        {
          id: "tab-1",
          title: "shell",
          tiles: tiles ?? undefined,
          panes: paneList.map((pane) => ({
            id: pane.id,
            cwd: pane.cwd,
            occupant: pane.occupant,
            state: pane.state,
            agent: pane.agent,
            zoomed: pane.zoomed,
            host: pane.host,
            ssh: pane.ssh,
          })),
        },
      ],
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
      emitAll();
      return id;
    },
    async closePane(pane) {
      const index = paneList.findIndex((item) => item.id === pane);
      if (index >= 0) {
        paneList.splice(index, 1);
      }
      delete screens[pane];
      if (tiles) {
        tiles = {
          dir: tiles.dir,
          groups: tiles.groups.map((group) => group.filter((id) => id !== pane)).filter((group) => group.length),
        };
        if (tiles.groups.length === 0) {
          tiles = null;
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
    async createTab() {},
    async searchBlocks(pane, query) {
      const needle = query.toLowerCase();
      return blocks.filter(
        (block) => block.pane === pane && block.command.toLowerCase().includes(needle),
      );
    },
    async restart() {},
  };
}

export type { ReportedAgent };
