import type { MouseEvent } from "react";
import type { RenameTarget } from "./RenameDialog.tsx";
import type { Tab } from "./tiles.ts";
import type { Ask } from "../source.ts";
import { stateClass, visibleState } from "./state.ts";

function tabState(tab: Tab, asks: Ask[]): string {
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

const WORDMARK = "M77 1200V470H199V571Q214 519 253.0 489.5Q292 460 350 460Q403 460 443.5 486.0Q484 512 506.5 559.5Q529 607 529 670V819Q529 914 480.0 972.0Q431 1030 350 1030Q292 1030 252.5 1000.0Q213 970 198 916L202 1046V1200ZM303 922Q351 922 377.5 896.0Q404 870 404 816V674Q404 620 377.5 594.0Q351 568 303 568Q255 568 228.5 597.0Q202 626 202 679V811Q202 864 228.5 893.0Q255 922 303 922ZM955 1020Q878 1020 832.5 975.5Q787 931 787 855V583H635V470H787V315H913V470H1132V583H913V852Q913 876 926.5 891.5Q940 907 964 907H1127V1020ZM1365 1200 1443 990 1236 470H1368L1474 751Q1483 776 1492.0 805.5Q1501 835 1505 860Q1508 835 1516.5 805.5Q1525 776 1534 751L1632 470H1764L1496 1200ZM1897 1020V470H2019V577Q2029 523 2068.5 491.5Q2108 460 2171 460Q2255 460 2302.0 514.0Q2349 568 2349 665V717H2224V671Q2224 621 2198.0 594.5Q2172 568 2124 568Q2074 568 2048.0 598.0Q2022 628 2022 683V1020ZM2639 1030Q2555 1030 2506.5 982.5Q2458 935 2458 858Q2458 778 2513.0 730.5Q2568 683 2664 683H2798V644Q2798 561 2701 561Q2657 561 2631.0 578.0Q2605 595 2602 626H2482Q2486 552 2544.5 506.0Q2603 460 2702 460Q2807 460 2865.0 509.0Q2923 558 2923 647V1020H2801V917Q2794 970 2751.0 1000.0Q2708 1030 2639 1030ZM2679 928Q2734 928 2766.0 901.0Q2798 874 2798 829V764H2670Q2629 764 2605.0 787.0Q2581 810 2581 846Q2581 883 2606.5 905.5Q2632 928 2679 928Z";

// The brand lockup (docs/brand/lockup-dark.svg): the mark without its tile, then the wordmark.
function Mark() {
  return (
    <span className="brand" role="img" aria-label="ptyra" title="ptyra">
      <svg className="mark" viewBox="8 8 84 84" aria-hidden="true">
        <g fill="none" strokeWidth="9">
          <rect x="12" y="12" width="34" height="34" rx="8" stroke="#24db86" />
          <rect x="54" y="12" width="34" height="34" rx="8" stroke="#f5c84c" />
          <rect x="12" y="54" width="34" height="34" rx="8" stroke="#a77bf3" />
          <rect x="54" y="54" width="34" height="34" rx="8" stroke="#ff5263" />
        </g>
        <circle cx="29" cy="29" r="7" fill="#24db86" />
      </svg>
      <svg className="wordmark" viewBox="0 300 3510 910" aria-hidden="true">
        <path d={WORDMARK} fill="currentColor" />
        <rect x="3030" y="410" width="480" height="610" fill="#24db86" />
      </svg>
    </span>
  );
}

/** A click leaves the keyboard in the terminal, so the next Space or Enter does not press the button again. */
const keepFocus = (event: MouseEvent) => event.preventDefault();

export function TopBar({
  narrow,
  onRename,
  tabs,
  onCloseTab,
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
  onExtensions,
}: {
  narrow?: boolean;
  onRename: (target: RenameTarget) => void;
  tabs: Tab[];
  onCloseTab: (id: string) => void;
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
  onExtensions: () => void;
}) {
  return (
    <header className="top">
      <Mark />
      {tabs.map((tab) => {
        const active = tab.panes.some((pane) => pane.id === shown);
        const state = tabState(tab, asks);
        const panes = new Set(tab.panes.map((pane) => pane.id));
        const askOpen = asks.some((ask) => panes.has(ask.pane));
        const failed = failures.some(pane => panes.has(pane));
        const dotClass = askOpen ? "wait" : failed ? "fail" : stateClass(state);
        const rename = () => onRename({ kind: "tab", id: tab.id, title: tab.title });
        return (
          <div key={tab.id} className={active ? "tab on" : "tab"}>
            <button
              type="button"
              className={active ? "tab-label on" : "tab-label"}
              title={tab.title + " · Double-click or press F2 to rename"}
              onDoubleClick={rename}
              onKeyDown={event => {
                if (event.key === "F2") rename();
              }}
              data-testid={`tab-${tab.id}`}
              data-needs-you={askOpen || failed ? "true" : "false"}
              onClick={() => onShow(tab.panes[0].id)}
            >
              <span className={`dot ${dotClass}`} data-state={visibleState(state)} />
              {tab.title}
            </button>
            {active && (
              <button type="button" className="tab-action" aria-label="Rename tab" title="Rename tab" onMouseDown={keepFocus} onClick={rename}>
                <svg aria-hidden="true" width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4">
                  <path d="M2 14l3.5-.8L14 4.7 11.3 2 2.8 10.5zM9.5 3.8l2.7 2.7" />
                </svg>
              </button>
            )}
            {active && tabs.length > 1 && (
              <button type="button" className="tab-action close" aria-label="Close tab" title="Close tab" onMouseDown={keepFocus} onClick={() => onCloseTab(tab.id)}>
                <svg aria-hidden="true" width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6">
                  <path d="M3 3l10 10M13 3L3 13" />
                </svg>
              </button>
            )}
          </div>
        );
      })}
      <button type="button" className="tab plus" title="New tab" onMouseDown={keepFocus} onClick={onCreateTab}>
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
      <button type="button" className="tog" title="Extensions" aria-label="Extensions" onClick={onExtensions}>
        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.3" aria-hidden="true">
          <path d="M6.2 2.5h3.6v2.2a1.6 1.6 0 1 0 0 3.2V10H6.2V7.9a1.6 1.6 0 1 1 0-3.2V2.5Z" />
          <path d="M10 6.3h2.2a1.6 1.6 0 1 1 0 3.2H10" />
        </svg>
      </button>
      <button type="button" className="tog" title="Settings" aria-label="Settings" onClick={onSettings}>
        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.3" aria-hidden="true">
          <path d="M1 4h3m4 0h7M1 12h7m4 0h3" />
          <circle cx="6" cy="4" r="2" /><circle cx="10" cy="12" r="2" />
        </svg>
      </button>
    </header>
  );
}
