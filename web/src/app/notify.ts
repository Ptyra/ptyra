import type { Ask, Notification, TreeNode } from "../source.ts";

const RATE_MS = 5000;

export function badgeCount(asks: Ask[], tree: TreeNode[]): number {
  const blocked = tree
    .flatMap((node) => node.tabs.flatMap((tab) => tab.panes))
    .filter((pane) => !pane.occupant && pane.agent?.state === "blocked").length;
  return asks.length + blocked;
}

export function message(n: Notification, title: string): { title: string; body: string } {
  if (n.kind === "ask") {
    return { title, body: n.prompt };
  }
  if (n.kind === "failed") {
    return { title, body: `${n.command} exited ${n.exit}` };
  }
  if (n.kind === "done") {
    return { title, body: "done" };
  }
  return { title, body: n.state };
}

export class Reactions {
  private last = new Map<string, number>();
  private unseenEntries: Notification[] = [];

  constructor(private now: () => number) {}

  react(n: Notification, looking: boolean, active: boolean): "drop" | "notify" | "bounce" {
    if (looking) {
      return "drop";
    }
    const t = this.now();
    const prev = this.last.get(n.pane);
    if (prev !== undefined && t - prev < RATE_MS) {
      return "drop";
    }
    this.last.set(n.pane, t);
    this.unseenEntries = this.unseenEntries.filter((entry) => entry.pane !== n.pane);
    this.unseenEntries.push(n);
    return active ? "notify" : "bounce";
  }

  look(pane: string): void {
    this.unseenEntries = this.unseenEntries.filter((entry) => entry.pane !== pane);
  }

  /** Latest entry per unseen pane, newest first. */
  unseen(): Notification[] {
    return [...this.unseenEntries].reverse();
  }

  latest(): string | undefined {
    return this.unseen()[0]?.pane;
  }
}
