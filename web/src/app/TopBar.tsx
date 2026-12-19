import type { Ask, Block, TreeNode } from "../source.ts";
import { stateClass, visibleState } from "./state.ts";

function tabNeedsYou(tab: TreeNode["tabs"][number], asks: Ask[], blocks: Block[]): boolean {
  const panes = new Set(tab.panes.map((pane) => pane.id));
  if (asks.some((ask) => panes.has(ask.pane))) {
    return true;
  }
  return blocks.some((block) => panes.has(block.pane) && block.exit !== null && block.exit !== 0);
}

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

export function TopBar({
  tree,
  shown,
  asks,
  blocks,
  navigator,
  history,
  onShow,
  onCreateTab,
  onToggleNavigator,
  onToggleHistory,
}: {
  tree: TreeNode[];
  shown?: string;
  asks: Ask[];
  blocks: Block[];
  navigator: boolean;
  history: boolean;
  onShow: (pane: string) => void;
  onCreateTab: () => void;
  onToggleNavigator: () => void;
  onToggleHistory: () => void;
}) {
  const tabs = tree.flatMap((node) => node.tabs).filter((tab) => tab.panes.length > 0);
  return (
    <header className="top">
      {tabs.map((tab) => {
        const active = tab.panes.some((pane) => pane.id === shown);
        const state = tabState(tab, asks);
        const needs = tabNeedsYou(tab, asks, blocks);
        const panes = new Set(tab.panes.map((pane) => pane.id));
        const askOpen = asks.some((ask) => panes.has(ask.pane));
        const failed = blocks.some((block) => panes.has(block.pane) && block.exit !== null && block.exit !== 0);
        const dotClass = askOpen ? "wait" : failed ? "fail" : stateClass(state);
        return (
          <button
            key={tab.id}
            type="button"
            className={active ? "tab on" : "tab"}
            data-testid={`tab-${tab.id}`}
            data-needs-you={needs ? "true" : "false"}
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
      <button
        type="button"
        className={navigator ? "tog on" : "tog"}
        title="Show or hide the navigator"
        onClick={onToggleNavigator}
      >
        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.3">
          <rect x="1.5" y="2.5" width="13" height="11" rx="1.5" />
          <rect x="1.5" y="2.5" width="4.5" height="11" rx="1.5" fill="currentColor" opacity=".55" />
        </svg>
      </button>
      <button
        type="button"
        className={history ? "tog on" : "tog"}
        title="Show or hide history"
        onClick={onToggleHistory}
      >
        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.3">
          <rect x="1.5" y="2.5" width="13" height="11" rx="1.5" />
          <rect x="1.5" y="9" width="13" height="4.5" rx="1.5" fill="currentColor" opacity=".55" />
        </svg>
      </button>
    </header>
  );
}
