import { useEffect, useMemo, useState } from "react";
import type { Ask, Notification, TreeNode, TreePane } from "../source.ts";
import { Dialog } from "./Dialog.tsx";
import { message } from "./notify.ts";
import { displayAgent, paneWhere } from "./tiles.ts";

/** Why a row is under Needs you; its dot color follows the navigator's. */
type Need = { text: string; dot: "wait" | "fail" | "done" };
export type Row = { pane: string; name: string; where: string; tab: string; reason?: string; dot?: Need["dot"] };

type Located = { pane: TreePane; tab: TreeNode["tabs"][number] };

function locate(tree: TreeNode[]): Located[] {
  return tree.flatMap((node) => node.tabs.flatMap((tab) => tab.panes.map((pane) => ({ pane, tab }))));
}

function tabLabel(tab: TreeNode["tabs"][number]): string {
  return tab.title || tab.id;
}

function rowOf(found: Located, need?: Need): Row {
  const agent = displayAgent(found.pane);
  return {
    pane: found.pane.id,
    name: found.pane.title ?? agent?.name ?? found.pane.id,
    where: paneWhere(found.pane) ?? "",
    tab: tabLabel(found.tab),
    reason: need?.text,
    dot: need?.dot,
  };
}

function unseenNeed(n: Notification): Need {
  const done = n.kind === "done" || (n.kind === "agent" && n.state !== "blocked");
  const dot = n.kind === "failed" ? "fail" : done ? "done" : "wait";
  return { text: message(n, "").body, dot };
}

function haystack(found: Located): string[] {
  const agent = displayAgent(found.pane);
  return [
    found.pane.id,
    found.pane.title ?? "",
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

  const take = (id: string, need: Need) => {
    if (taken.has(id)) {
      return;
    }
    const found = byId.get(id);
    if (!found) {
      return;
    }
    taken.add(id);
    needs.push(rowOf(found, need));
  };

  for (const ask of asks) {
    take(ask.pane, { text: ask.prompt, dot: "wait" });
  }
  for (const item of located) {
    if (!item.pane.occupant && item.pane.agent?.state === "blocked") {
      take(item.pane.id, { text: "blocked", dot: "wait" });
    }
  }
  for (const entry of unseen) {
    take(entry.pane, unseenNeed(entry));
  }

  const panes = located.filter((item) => !taken.has(item.pane.id)).map((item) => rowOf(item));
  const keep = (row: Row) => {
    const found = byId.get(row.pane);
    return found ? matches(found, filter) : false;
  };
  return { needs: needs.filter(keep), panes: panes.filter(keep) };
}

export function Switcher({
  tree,
  asks,
  unseen,
  onShow,
  onClose,
  paneColors,
}: {
  tree: TreeNode[];
  asks: Ask[];
  unseen: Notification[];
  onShow: (pane: string) => void;
  onClose: () => void;
  paneColors?: Map<string, string>;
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
        placeholder="Go to pane"
        aria-label="Go to pane"
        autoComplete="off"
        autoCorrect="off"
        autoCapitalize="off"
        spellCheck={false}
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
          {[
            { title: "Needs you", testId: "switcher-needs", list: needs },
            { title: "Panes", testId: "switcher-panes", list: panes },
          ]
            .filter((section) => section.list.length > 0)
            .map((section) => (
              <div key={section.testId} data-testid={section.testId}>
                <div className="h">{section.title}</div>
                {section.list.map((row) => (
                  <button
                    key={row.pane}
                    type="button"
                    className={rows[index]?.pane === row.pane ? "switcher-row on" : "switcher-row"}
                    data-testid={`switcher-row-${row.pane}`}
                    onClick={() => show(row.pane)}
                  >
                    <span
                      className={row.dot ? `dot ${row.dot}` : "dot none"}
                      style={row.dot ? { backgroundColor: paneColors?.get(row.pane) } : undefined}
                    />
                    <span className="switcher-name">{row.name}</span>
                    {row.name !== row.pane ? <span className="switcher-id">{row.pane}</span> : null}
                    {row.where ? <span className="switcher-where">{row.where}</span> : null}
                    <span className="switcher-tab">{row.tab}</span>
                    {row.reason ? <span className="switcher-reason">{row.reason}</span> : null}
                  </button>
                ))}
              </div>
            ))}
        </div>
      )}
    </Dialog>
  );
}
