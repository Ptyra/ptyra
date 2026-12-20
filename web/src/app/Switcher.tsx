import { useEffect, useMemo, useState } from "react";
import type { Ask, Notification, TreeNode, TreePane } from "../source.ts";
import { Dialog } from "./Dialog.tsx";
import { stateClass } from "./state.ts";
import { displayAgent, paneWhere } from "./tiles.ts";

export type Row = { pane: string; name: string; where: string; tab: string; reason?: string };

type Located = { pane: TreePane; tab: TreeNode["tabs"][number] };

function locate(tree: TreeNode[]): Located[] {
  return tree.flatMap((node) => node.tabs.flatMap((tab) => tab.panes.map((pane) => ({ pane, tab }))));
}

function tabLabel(tab: TreeNode["tabs"][number]): string {
  return tab.title || tab.id;
}

function rowOf(found: Located, reason?: string): Row {
  const agent = displayAgent(found.pane);
  return {
    pane: found.pane.id,
    name: agent?.name ?? found.pane.id,
    where: paneWhere(found.pane) ?? "",
    tab: tabLabel(found.tab),
    reason,
  };
}

function unseenReason(n: Notification): string {
  if (n.kind === "ask") {
    return n.prompt;
  }
  if (n.kind === "failed") {
    return `${n.command} exited ${n.exit}`;
  }
  if (n.kind === "done") {
    return "done";
  }
  return n.state;
}

function haystack(found: Located): string[] {
  const agent = displayAgent(found.pane);
  return [
    found.pane.id,
    agent?.name ?? "",
    found.pane.host ?? "",
    found.pane.ssh ?? "",
    found.pane.cwd ?? "",
    tabLabel(found.tab),
    found.tab.title,
  ];
}

function matches(found: Located, filter: string): boolean {
  const words = filter
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter((word) => word.length > 0);
  if (words.length === 0) {
    return true;
  }
  const fields = haystack(found).map((field) => field.toLowerCase());
  return words.every((word) => fields.some((field) => field.includes(word)));
}

export function switcherRows(
  tree: TreeNode[],
  asks: Ask[],
  unseen: Notification[],
  filter: string,
): { needs: Row[]; panes: Row[] } {
  const located = locate(tree);
  const byId = new Map(located.map((item) => [item.pane.id, item]));
  const taken = new Set<string>();
  const needs: Row[] = [];

  const take = (id: string, reason: string) => {
    if (taken.has(id)) {
      return;
    }
    const found = byId.get(id);
    if (!found) {
      return;
    }
    taken.add(id);
    needs.push(rowOf(found, reason));
  };

  for (const ask of asks) {
    take(ask.pane, ask.prompt);
  }
  for (const item of located) {
    if (!item.pane.occupant && item.pane.agent?.state === "blocked") {
      take(item.pane.id, "blocked");
    }
  }
  for (const entry of unseen) {
    take(entry.pane, unseenReason(entry));
  }

  const panes = located.filter((item) => !taken.has(item.pane.id)).map((item) => rowOf(item));
  const keep = (row: Row) => {
    const found = byId.get(row.pane);
    return found ? matches(found, filter) : false;
  };
  return { needs: needs.filter(keep), panes: panes.filter(keep) };
}

function reasonClass(reason: string | undefined): string {
  if (!reason) {
    return "unk";
  }
  if (reason === "blocked" || reason.endsWith("?")) {
    return "wait";
  }
  if (reason.includes(" exited ")) {
    return "fail";
  }
  if (reason === "done") {
    return "done";
  }
  return stateClass(reason);
}

export function Switcher({
  tree,
  asks,
  unseen,
  onShow,
  onClose,
}: {
  tree: TreeNode[];
  asks: Ask[];
  unseen: Notification[];
  onShow: (pane: string) => void;
  onClose: () => void;
}) {
  const [filter, setFilter] = useState("");
  const [index, setIndex] = useState(0);
  const { needs, panes } = useMemo(
    () => switcherRows(tree, asks, unseen, filter),
    [tree, asks, unseen, filter],
  );
  const rows = useMemo(() => [...needs, ...panes], [needs, panes]);

  useEffect(() => {
    setIndex((current) => {
      if (rows.length === 0) {
        return 0;
      }
      return Math.min(current, rows.length - 1);
    });
  }, [rows.length]);

  const show = (pane: string | undefined) => {
    if (!pane) {
      return;
    }
    onShow(pane);
    onClose();
  };

  const move = (delta: number) => {
    if (rows.length === 0) {
      return;
    }
    setIndex((current) => (current + delta + rows.length) % rows.length);
  };

  return (
    <Dialog
      label="Go to pane"
      testId="switcher"
      onCancel={onClose}
      onSubmit={() => show(rows[index]?.pane)}
    >
      <input
        className="search"
        data-testid="switcher-input"
        autoFocus
        value={filter}
        onChange={(event) => {
          setFilter(event.target.value);
          setIndex(0);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") {
            event.preventDefault();
            move(1);
          } else if (event.key === "ArrowUp") {
            event.preventDefault();
            move(-1);
          }
        }}
      />
      {rows.length === 0 ? (
        <div className="switcher-empty" data-testid="switcher-empty">
          No panes match
        </div>
      ) : (
        <div className="switcher-list">
          {needs.length > 0 ? (
            <div data-testid="switcher-needs">
              <div className="h">Needs you</div>
              {needs.map((row) => {
                const selected = rows[index]?.pane === row.pane;
                return (
                  <button
                    key={row.pane}
                    type="button"
                    className={selected ? "switcher-row on" : "switcher-row"}
                    data-testid={`switcher-row-${row.pane}`}
                    onClick={() => show(row.pane)}
                  >
                    <span className={`dot ${reasonClass(row.reason)}`} />
                    <span className="switcher-name">{row.name}</span>
                    <span className="switcher-id">{row.pane}</span>
                    {row.where ? <span className="switcher-where">{row.where}</span> : null}
                    <span className="switcher-tab">{row.tab}</span>
                    {row.reason ? <span className="switcher-reason">{row.reason}</span> : null}
                  </button>
                );
              })}
            </div>
          ) : null}
          {panes.length > 0 ? (
            <div data-testid="switcher-panes">
              <div className="h">Panes</div>
              {panes.map((row) => {
                const selected = rows[index]?.pane === row.pane;
                return (
                  <button
                    key={row.pane}
                    type="button"
                    className={selected ? "switcher-row on" : "switcher-row"}
                    data-testid={`switcher-row-${row.pane}`}
                    onClick={() => show(row.pane)}
                  >
                    <span className="switcher-name">{row.name}</span>
                    <span className="switcher-id">{row.pane}</span>
                    {row.where ? <span className="switcher-where">{row.where}</span> : null}
                    <span className="switcher-tab">{row.tab}</span>
                  </button>
                );
              })}
            </div>
          ) : null}
        </div>
      )}
    </Dialog>
  );
}
