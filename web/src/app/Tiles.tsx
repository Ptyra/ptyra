import type { RenameTarget } from "./RenameDialog.tsx";
import type { MutableRefObject } from "react";
import { CellCanvas, type SelectionAction } from "../cells/CellCanvas.tsx";
import type { Ask, PtyraSource, Screen, TreeNode } from "../source.ts";
import { AskBanner } from "./AskBanner.tsx";
import { TileHeader } from "./TileHeader.tsx";
import type { ChatChoice } from "./ChatMenu.tsx";
import { canSplit, paneOf, positionOf, tabOf, tiledIds, zoomedPane, type Tab } from "./tiles.ts";

export type TileSlot = { slot: string; shown: string };

export function slotsFor(
  tree: TreeNode[],
  focused: string | undefined,
  shownBySlot: Record<string, string>,
): { tab: Tab | undefined; slots: TileSlot[]; zoomed: string | undefined } {
  const tab = tabOf(tree, focused);
  const zoomed = zoomedPane(tab);
  const ids = zoomed ? [zoomed] : tiledIds(tab);
  const fallback = focused ?? ids[0];
  const slots = (ids.length > 0 ? ids : fallback ? [fallback] : []).map((slot) => ({
    slot,
    shown: shownBySlot[slot] ?? slot,
  }));
  return { tab, slots, zoomed };
}

export function Tiles({
  onRename,
  source,
  tree,
  asks, paneColors,
  screens,
  focused,
  focusedRef,
  shownBySlot,
  blocked,
  selectionActions,
  commands,
  agentIn,
  onFocus,
  onSplit,
  onZoom,
  onClose,
  onAnswer,
  onGitHub,
  onPhone,
  chats,
  onError,
}: {
  onRename: (target: RenameTarget) => void;
  source: PtyraSource;
  tree: TreeNode[];
  asks: Ask[];
  paneColors: ReadonlyMap<string, string>;
  screens: Record<string, Screen>;
  focused: string | undefined;
  focusedRef: MutableRefObject<string | undefined>;
  shownBySlot: Record<string, string>;
  blocked: boolean;
  selectionActions: (pane: string) => SelectionAction[];
  commands?: string[];
  agentIn?: (pane: string) => string | undefined;
  onFocus: (slot: string, shown: string) => void;
  onSplit: (slot: string, direction: "right" | "below") => void;
  onZoom: (pane: string) => void;
  onClose: (pane: string) => void;
  onAnswer: (pane: string, askId: string, choice: string) => void;
  onGitHub?: (pane: string) => void;
  onPhone?: (pane: string, to: string | null) => void;
  chats?: ChatChoice[];
  onError?: (message: string) => void;
}) {
  const { tab, slots, zoomed } = slotsFor(tree, focused, shownBySlot);
  const tiles = tab?.tiles ?? undefined;
  const cols = !tiles
    ? 1
    : tiles.dir === "right"
      ? Math.max(1, tiles.groups.length)
      : Math.max(1, ...tiles.groups.map((group) => group.length));
  const rows = !tiles
    ? 1
    : tiles.dir === "below"
      ? Math.max(1, tiles.groups.length)
      : Math.max(1, ...tiles.groups.map((group) => group.length));

  return (
    <div
      className={zoomed ? "tiles zoomed" : "tiles"}
      data-testid="tiles"
      style={{
        gridTemplateColumns: `repeat(${zoomed ? 1 : cols}, minmax(0, 1fr))`,
        gridTemplateRows: `repeat(${zoomed ? 1 : rows}, minmax(0, 1fr))`,
      }}
    >
      {slots.map(({ slot, shown }) => {
        const pos = !zoomed && tiles ? positionOf(tiles, slot) : { col: 0, row: 0, colSpan: 1, rowSpan: 1 };
        const pane = paneOf(tree, shown);
        const ask = asks.find((item) => item.pane === shown);
        const isFocused = focused === shown || focused === slot;
        const splitPane = slot;
        return (
          <div
            key={slot}
            className={isFocused ? "tile on" : "tile"}
            data-testid={`tile-${shown}`}
            data-slot={slot}
            data-col={pos?.col ?? 0}
            data-row={pos?.row ?? 0}
            style={{
              "--accent": paneColors.get(shown),
              gridColumn: `${(pos?.col ?? 0) + 1} / span ${pos?.colSpan ?? 1}`,
              gridRow: `${(pos?.row ?? 0) + 1} / span ${pos?.rowSpan ?? 1}`,
            } as React.CSSProperties}
            onMouseDown={() => onFocus(slot, shown)}
          >
            <TileHeader
              getReply={source.paneReply ? () => source.paneReply!(shown) : undefined}
              silentAgent={agentIn?.(shown)}
              onTerminalKey={key => { if (!blocked) void source.sendKeys(shown, key); }}
              onRename={onRename}
              pane={pane}
              shown={shown}
              canRight={canSplit(tiles, splitPane, "right")}
              canBelow={canSplit(tiles, splitPane, "below")}
              zoomed={zoomed === shown || zoomed === slot}
              onSplit={(direction) => onSplit(slot, direction)}
              onZoom={() => onZoom(shown)}
              onClose={() => onClose(shown)}
              onGitHub={onGitHub && pane?.cwd && !pane.ssh ? () => onGitHub(shown) : undefined}
              onPhone={onPhone ? to => onPhone(shown, to) : undefined}
              chats={chats}
            />
            {ask ? (
              <AskBanner ask={ask} onAnswer={(id, choice) => onAnswer(shown, id, choice)} />
            ) : null}
            {blocked ? null : (
              <CellCanvas
                source={source}
                pane={shown}
                screen={screens[shown]}
                focused={isFocused}
                focusedRef={focusedRef}
                selectionActions={selectionActions(shown)}
                commands={commands}
                onError={onError}
              />
            )}
          </div>
        );
      })}
    </div>
  );
}
