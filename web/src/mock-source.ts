import type {
  Agent,
  Ask,
  Block,
  Cell,
  Color,
  PtyraSource,
  Screen,
  Status,
  TreeNode,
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

export function createMockSource(): PtyraSource {
  const screens: Record<string, Screen> = {
    "pane-1": makeScreen("pane-1", ["$ echo hello", "hello", "$ "], 1),
    "pane-2": makeScreen("pane-2", ["$ make test", "FAILED", "$ "], 1),
  };
  let shown = "pane-1";
  let seq = 1;
  const asks: Ask[] = [
    {
      id: "ask-1",
      pane: "pane-1",
      occupant: "builder",
      prompt: "Allow the write?",
      choices: ["Yes", "No"],
    },
  ];
  const blocks: Block[] = [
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
  const agents: Agent[] = [{ name: "builder", pane: "pane-1", state: "unknown" }];
  const tree: TreeNode[] = [
    {
      workspace: "main",
      tabs: [
        {
          id: "tab-1",
          title: "shell",
          panes: [
            { id: "pane-1", cwd: "/tmp", occupant: "builder", state: "unknown" },
            { id: "pane-2", cwd: "/tmp" },
          ],
        },
      ],
    },
  ];
  const status: Status = { lease: null, server: "running" };
  const listeners = new Set<Listener>();

  const emit = () => {
    const payload = {
      screen: screens[shown],
      tree,
      asks: [...asks],
      blocks: [...blocks],
      agents: [...agents],
      status,
      shown,
      secret: false,
    };
    for (const listener of listeners) {
      listener(payload);
    }
  };

  return {
    subscribe(listener) {
      listeners.add(listener);
      listener({
        screen: screens[shown],
        tree,
        asks: [...asks],
        blocks: [...blocks],
        agents: [...agents],
        status,
        shown,
        secret: false,
      });
      return () => {
        listeners.delete(listener);
      };
    },
    async show(pane) {
      if (screens[pane]) {
        shown = pane;
        emit();
      }
    },
    async sendKeys(keys) {
      const screen = screens[shown];
      if (!screen) {
        return;
      }
      seq += 1;
      const last = screen.rows[screen.rows.length - 1] ?? [];
      const text = last.map((item) => item.text).join("").trimEnd() + keys.replace(/\r/g, "");
      screen.rows[screen.rows.length - 1] = rowFrom(text, last.length || 40);
      screen.seq = seq;
      emit();
    },
    async paste(text) {
      await this.sendKeys(text);
    },
    async answer(askId, choice) {
      const index = asks.findIndex((ask) => ask.id === askId);
      if (index < 0) {
        return;
      }
      const ask = asks[index]!;
      if (!ask.choices.includes(choice)) {
        return;
      }
      asks.splice(index, 1);
      emit();
    },
    async focus() {},
    async resize(rows, cols) {
      const screen = screens[shown];
      if (!screen) {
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
      emit();
    },
    async createTab() {},
    async searchBlocks(query) {
      const needle = query.toLowerCase();
      return blocks.filter((block) => block.command.toLowerCase().includes(needle));
    },
    async restart() {},
  };
}
