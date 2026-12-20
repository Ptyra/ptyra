import type { RenameTarget } from "./RenameDialog.tsx";
import type { Ask, TreeNode } from "../source.ts";
import { stateClass, visibleState } from "./state.ts";

function tabState(tab: TreeNode["tabs"][number], asks: Ask[]): string {
  if (asks.some((ask) => tab.panes.some((pane) => pane.id === ask.pane))) {
    return "blocked";
  }
  const reported = tab.panes
    .map((pane) => pane.occupant ? pane.state : pane.agent?.state)
    .find((state) => state && state !== "unknown");
  if (reported) {
    return reported;
  }
  if (tab.panes.some((pane) => pane.occupant || pane.agent)) {
    return "unknown";
  }
  return "unknown";
}

const panels = [
  { position: "left", title: "Show or hide the left panel" },
  { position: "right", title: "Show or hide the right panel" },
  { position: "bottom", title: "Show or hide the bottom panel" },
] as const;

function PanelIcon({ position }: { position: "left" | "right" | "bottom" }) {
  return (
    <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.3" aria-hidden="true">
      <rect x="1.5" y="2.5" width="13" height="11" rx="1.5" />
      {position === "left" && <rect x="1.5" y="2.5" width="4.5" height="11" rx="1.5" fill="currentColor" opacity=".55" />}
      {position === "right" && <rect x="10" y="2.5" width="4.5" height="11" rx="1.5" fill="currentColor" opacity=".55" />}
      {position === "bottom" && <rect x="1.5" y="9" width="13" height="4.5" rx="1.5" fill="currentColor" opacity=".55" />}
    </svg>
  );
}

export function TopBar({
  narrow,
  onRename,
  tree,
  shown,
  asks,
  failures,
  left,
  right,
  bottom,
  onShow,
  onCreateTab,
  onToggleLeft,
  onToggleRight,
  onToggleBottom,
  onSettings,
}: {
  narrow?: boolean;
  onRename: (target: RenameTarget) => void;
  tree: TreeNode[];
  shown?: string;
  asks: Ask[];
  failures: string[];
  left: boolean;
  right: boolean;
  bottom: boolean;
  onShow: (pane: string) => void;
  onCreateTab: () => void;
  onToggleLeft: () => void;
  onToggleRight: () => void;
  onToggleBottom: () => void;
  onSettings: () => void;
}) {
  const tabs = tree.flatMap((node) => node.tabs).filter((tab) => tab.panes.length > 0);
  return (
    <header className="top">
      {tabs.map((tab) => {
        const active = tab.panes.some((pane) => pane.id === shown);
        const state = tabState(tab, asks);
        const panes = new Set(tab.panes.map((pane) => pane.id));
        const askOpen = asks.some((ask) => panes.has(ask.pane));
        const failed = failures.some(pane => panes.has(pane));
        const dotClass = askOpen ? "wait" : failed ? "fail" : stateClass(state);
        return (
          <button
            key={tab.id}
            type="button"
            className={active ? "tab on" : "tab"}
            title={tab.title + " · Double-click or press F2 to rename"}
            onDoubleClick={() => onRename({ kind: "tab", id: tab.id, title: tab.title })}
            onKeyDown={event => {
              if (event.key === "F2") onRename({ kind: "tab", id: tab.id, title: tab.title });
            }}
            data-testid={`tab-${tab.id}`}
            data-needs-you={askOpen || failed ? "true" : "false"}
            onClick={() => {
              const pane = tab.panes[0]?.id;
              if (pane) {
                onShow(pane);
              }
            }}
          >
            <span className={`dot ${dotClass}`} data-state={visibleState(state)} />
            {tab.title}
          </button>
        );
      })}
      <button type="button" className="tab plus" title="New tab" onClick={onCreateTab}>
        +
      </button>
      <span className="spacer" />
      {panels.map(({ position, title }) => {
        if (narrow && position !== "left") return null;
        const on = position === "left" ? left : position === "right" ? right : bottom;
        const toggle = position === "left" ? onToggleLeft : position === "right" ? onToggleRight : onToggleBottom;
        return (
          <button key={position} type="button" className={on ? "tog on" : "tog"} title={narrow ? "Navigator" : title} aria-expanded={on} onClick={toggle}>
            <PanelIcon position={position} />
          </button>
        );
      })}
      <button type="button" className="tog" title="Settings" aria-label="Settings" onClick={onSettings}>
        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.3" aria-hidden="true">
          <path d="M1 4h3m4 0h7M1 12h7m4 0h3" />
          <circle cx="6" cy="4" r="2" /><circle cx="10" cy="12" r="2" />
        </svg>
      </button>
    </header>
  );
}
