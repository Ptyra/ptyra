import type { ReportedAgent, Tiles, TreeNode, TreePane } from "../source.ts";

export const SPLIT_FULL = "A tab holds at most two columns and two rows";

export type Tab = TreeNode["tabs"][number];

export function tabOf(tree: TreeNode[], pane: string | undefined): Tab | undefined {
  const tabs = tree.flatMap((node) => node.tabs).filter((tab) => tab.panes.length > 0);
  if (!pane) {
    return tabs[0];
  }
  return tabs.find((tab) => tab.panes.some((item) => item.id === pane)) ?? tabs[0];
}

export function paneOf(tree: TreeNode[], pane: string | undefined): TreePane | undefined {
  if (!pane) {
    return undefined;
  }
  for (const node of tree) {
    for (const tab of node.tabs) {
      const found = tab.panes.find((item) => item.id === pane);
      if (found) {
        return found;
      }
    }
  }
  return undefined;
}

export function tiledIds(tab: Tab | undefined): string[] {
  if (!tab) {
    return [];
  }
  if (tab.tiles?.groups.length) {
    return tab.tiles.groups.flat();
  }
  return tab.panes[0] ? [tab.panes[0].id] : [];
}

export function zoomedPane(tab: Tab | undefined): string | undefined {
  return tab?.panes.find((pane) => pane.zoomed)?.id;
}

export function canSplit(tiles: Tiles | null | undefined, pane: string, direction: string): boolean {
  if (direction !== "right" && direction !== "below") {
    return false;
  }
  if (!tiles || tiles.groups.length === 0) {
    return true;
  }
  const group = tiles.groups.find((item) => item.includes(pane));
  if (!group) {
    return tiles.groups.flat().length <= 1;
  }
  if (tiles.groups.flat().length <= 1) {
    return true;
  }
  if (direction === tiles.dir) {
    return tiles.groups.length === 1;
  }
  return group.length === 1;
}

export function neighbor(
  tiles: Tiles | null | undefined,
  pane: string,
  dir: "left" | "right" | "up" | "down",
): string | undefined {
  if (!tiles) {
    return undefined;
  }
  const pos = positionOf(tiles, pane);
  if (!pos) {
    return undefined;
  }
  const delta = dir === "left" ? [-1, 0] : dir === "right" ? [1, 0] : dir === "up" ? [0, -1] : [0, 1];
  const col = pos.col + delta[0]!;
  const row = pos.row + delta[1]!;
  // A tile may span two cells, so find the one that covers the target cell.
  return tiles.groups.flat().find((id) => {
    const next = positionOf(tiles, id);
    return (
      next &&
      col >= next.col &&
      col < next.col + next.colSpan &&
      row >= next.row &&
      row < next.row + next.rowSpan
    );
  });
}

export function positionOf(
  tiles: Tiles,
  pane: string,
): { col: number; row: number; colSpan: number; rowSpan: number } | undefined {
  const groupIndex = tiles.groups.findIndex((group) => group.includes(pane));
  if (groupIndex < 0) {
    return undefined;
  }
  const group = tiles.groups[groupIndex]!;
  const index = group.indexOf(pane);
  const across = tiles.dir === "right";
  const col = across ? groupIndex : index;
  const row = across ? index : groupIndex;
  const colSpan = across ? 1 : group.length === 1 && tiles.groups.some((item) => item.length > 1) ? 2 : 1;
  const rowSpan = across ? (group.length === 1 && tiles.groups.some((item) => item.length > 1) ? 2 : 1) : 1;
  return { col, row, colSpan, rowSpan };
}

export function displayAgent(pane: TreePane | undefined): { name: string; state: string } | undefined {
  if (!pane) {
    return undefined;
  }
  if (pane.occupant) {
    return { name: pane.occupant, state: pane.state && pane.state !== "" ? pane.state : "unknown" };
  }
  const reported: ReportedAgent | null | undefined = pane.agent;
  if (reported?.name) {
    return { name: reported.name, state: reported.state || "unknown" };
  }
  return undefined;
}

const AGENT_CLIS = new Set(["claude", "codex", "grok", "opencode", "gemini", "aider"]);

/** The agent CLI a running command line starts, if any. It names a paste target, never a state. */
export function agentCli(command: string | undefined): string | undefined {
  const words = (command ?? "").split(/&&|\|\||[;|]/).at(-1)!.trim().split(/\s+/);
  const program = words.find((word) => !/^\w+=/.test(word) && !["npx", "bunx", "exec", "command"].includes(word));
  const name = program?.split("/").at(-1);
  return name && AGENT_CLIS.has(name) ? name : undefined;
}

export function paneWhere(pane: TreePane | undefined): string | undefined {
  return pane?.ssh || pane?.cwd;
}
