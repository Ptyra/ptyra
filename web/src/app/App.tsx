import { useEffect, useMemo, useRef, useState } from "react";
import type { Ask, Block, PtyraSource, Screen, Status, TreeNode } from "../source.ts";
import { HistoryDrawer } from "./HistoryDrawer.tsx";
import { Navigator } from "./Navigator.tsx";
import { SplitDialog } from "./SplitDialog.tsx";
import { StatusLine } from "./StatusLine.tsx";
import { DEFAULT_PANELS, type Panels } from "./state.ts";
import { canSplit, neighbor, paneOf, tabOf, tiledIds } from "./tiles.ts";
import { slotsFor, Tiles } from "./Tiles.tsx";
import { TopBar } from "./TopBar.tsx";
import "./app.css";

function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function App({
  source,
  panels: initial = DEFAULT_PANELS,
  onPanelsChange,
}: {
  source: PtyraSource;
  panels?: Panels;
  onPanelsChange?: (panels: Panels) => void;
}) {
  const [panels, setPanels] = useState<Panels>(initial);
  const [screens, setScreens] = useState<Record<string, Screen>>({});
  const [tree, setTree] = useState<TreeNode[]>([]);
  const [asks, setAsks] = useState<Ask[]>([]);
  const [blocks, setBlocks] = useState<Block[]>([]);
  const [status, setStatus] = useState<Status>({ lease: null, server: "starting" });
  const [focused, setFocused] = useState<string | undefined>();
  const [shownBySlot, setShownBySlot] = useState<Record<string, string>>({});
  const [refused, setRefused] = useState<string | null>(null);
  const [split, setSplit] = useState<{ slot: string; direction: "right" | "below" } | null>(null);
  const [destinations, setDestinations] = useState<string[]>([]);
  const [splitError, setSplitError] = useState<string | null>(null);
  const [confirmClose, setConfirmClose] = useState<string | null>(null);
  const focusedRef = useRef<string | undefined>(undefined);
  const openedRef = useRef(new Set<string>());
  const treeRef = useRef(tree);
  treeRef.current = tree;

  const focusShown = (pane: string) => {
    focusedRef.current = pane;
    setFocused(pane);
    void source.focus(pane);
  };

  useEffect(() => {
    setPanels(initial);
  }, [initial.navigator, initial.history]);

  useEffect(() => {
    return source.subscribe((update) => {
      if (update.screen) {
        const pane = update.pane ?? update.screen.pane;
        setScreens((current) => ({ ...current, [pane]: update.screen! }));
      }
      if (update.tree) {
        setTree(update.tree);
      }
      if (update.asks) {
        setAsks(update.asks);
      }
      if (update.blocks) {
        setBlocks(update.blocks);
      }
      if (update.status) {
        setStatus(update.status);
        if (update.status.server === "refused") {
          setRefused((seen) => seen ?? update.status?.message ?? "attach refused");
        }
      }
      if (update.shown && !focusedRef.current) {
        focusedRef.current = update.shown;
        setFocused(update.shown);
      }
    });
  }, [source]);

  useEffect(() => {
    const onFocus = () => {
      const pane = focusedRef.current;
      if (pane) {
        void source.focus(pane);
      }
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [source]);

  const blocked = status.server === "refused" || refused !== null;
  const down = status.server === "down" || status.server === "mismatch";

  useEffect(() => {
    if (blocked || down) {
      return;
    }
    const live = new Set(tree.flatMap((node) => node.tabs.flatMap((tab) => tab.panes.map((pane) => pane.id))));
    const { slots } = slotsFor(tree, focusedRef.current, shownBySlot);
    const want = new Set(slots.map((slot) => slot.shown));
    for (const pane of want) {
      if (!openedRef.current.has(pane)) {
        openedRef.current.add(pane);
        void source.openTile(pane);
      }
    }
    for (const pane of [...openedRef.current]) {
      if (!live.has(pane) || (!want.has(pane) && pane !== focusedRef.current)) {
        if (!live.has(pane)) {
          openedRef.current.delete(pane);
          void source.closeTile(pane);
        }
      }
    }
    if (focusedRef.current && !live.has(focusedRef.current)) {
      const next = slots.find((slot) => live.has(slot.shown))?.shown ?? [...live][0];
      if (next) {
        focusShown(next);
      } else {
        focusedRef.current = undefined;
        setFocused(undefined);
      }
    } else if (!focusedRef.current && slots[0]) {
      focusShown(slots[0].shown);
    }
  }, [tree, blocked, down, source, shownBySlot]);

  const shown = focused;
  const tab = tabOf(tree, shown);
  const tiles = tab?.tiles ?? undefined;
  const slotOf = (pane: string | undefined) => {
    if (!pane) {
      return undefined;
    }
    const { slots } = slotsFor(tree, pane, shownBySlot);
    return slots.find((slot) => slot.shown === pane || slot.slot === pane)?.slot ?? pane;
  };

  const changePanels = (next: Panels) => {
    setPanels(next);
    onPanelsChange?.(next);
  };

  const showPane = (pane: string) => {
    if (blocked) {
      return;
    }
    const tiled = tiledIds(tabOf(tree, pane));
    if (tiled.includes(pane)) {
      setShownBySlot((current) => {
        const next = { ...current };
        for (const slot of tiled) {
          if (next[slot] === pane || slot === pane) {
            delete next[slot];
          }
        }
        return next;
      });
      focusShown(pane);
      void source.openTile(pane);
      return;
    }
    const slot = slotOf(focusedRef.current) ?? tiled[0];
    if (!slot) {
      focusShown(pane);
      void source.openTile(pane);
      return;
    }
    setShownBySlot((current) => ({ ...current, [slot]: pane }));
    openedRef.current.add(pane);
    void source.openTile(pane);
    focusShown(pane);
  };

  const openSplit = (slot: string, direction: "right" | "below") => {
    if (!canSplit(tabOf(treeRef.current, slot)?.tiles, slot, direction)) {
      return;
    }
    if (inTauri()) {
      const tiles = tabOf(treeRef.current, slot)?.tiles;
      void import("@tauri-apps/api/core").then(({ invoke }) =>
        invoke("set_split_menu", {
          right: canSplit(tiles, slot, "right"),
          down: canSplit(tiles, slot, "below"),
        }),
      );
    }
    setSplitError(null);
    setSplit({ slot, direction });
    void source.recentDestinations().then(setDestinations);
  };

  const finishSplit = async (ssh?: string) => {
    if (!split) {
      return;
    }
    try {
      const pane = await source.split(split.slot, split.direction, ssh);
      if (ssh) {
        await source.rememberDestination(ssh);
      }
      setSplit(null);
      setSplitError(null);
      openedRef.current.add(pane);
      await source.openTile(pane);
      focusShown(pane);
    } catch (error) {
      setSplitError(error instanceof Error ? error.message : String(error));
    }
  };

  const requestClose = (pane: string) => {
    const running = blocks.some((block) => block.pane === pane && block.state === "running");
    if (running) {
      setConfirmClose(pane);
      return;
    }
    void source.closePane(pane);
  };

  const zoomPane = (pane: string) => {
    void source.zoom(pane);
  };

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!event.metaKey) {
        return;
      }
      const slot = slotOf(focusedRef.current);
      if (event.key === "d" && event.shiftKey) {
        event.preventDefault();
        if (slot) {
          openSplit(slot, "below");
        }
        return;
      }
      if (event.key === "d" && !event.shiftKey && !event.altKey) {
        event.preventDefault();
        if (slot) {
          openSplit(slot, "right");
        }
        return;
      }
      if (event.key === "Enter" && event.shiftKey) {
        event.preventDefault();
        if (focusedRef.current) {
          zoomPane(focusedRef.current);
        }
        return;
      }
      if ((event.key === "w" || event.key === "W") && event.shiftKey) {
        event.preventDefault();
        if (focusedRef.current) {
          requestClose(focusedRef.current);
        }
        return;
      }
      if (event.altKey && slot && tiles) {
        const dir =
          event.key === "ArrowLeft"
            ? "left"
            : event.key === "ArrowRight"
              ? "right"
              : event.key === "ArrowUp"
                ? "up"
                : event.key === "ArrowDown"
                  ? "down"
                  : null;
        if (dir) {
          event.preventDefault();
          const next = neighbor(tiles, slot, dir);
          if (next) {
            showPane(shownBySlot[next] ?? next);
          }
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  useEffect(() => {
    if (!inTauri()) {
      return;
    }
    let stop: (() => void) | undefined;
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen<string>("ptyra://menu", ({ payload }) => {
        const slot = slotOf(focusedRef.current);
        if (payload === "split-right" && slot) {
          openSplit(slot, "right");
        } else if (payload === "split-down" && slot) {
          openSplit(slot, "below");
        } else if (payload === "zoom" && focusedRef.current) {
          zoomPane(focusedRef.current);
        } else if (payload === "close-pane" && focusedRef.current) {
          requestClose(focusedRef.current);
        } else if (payload.startsWith("focus-") && slot && tiles) {
          const dir = payload.slice("focus-".length) as "left" | "right" | "up" | "down";
          const next = neighbor(tiles, slot, dir);
          if (next) {
            showPane(shownBySlot[next] ?? next);
          }
        }
      }).then((unlisten) => {
        stop = unlisten;
      }),
    );
    return () => stop?.();
  }, [source, tiles, shownBySlot, blocks]);

  useEffect(() => {
    if (!inTauri()) {
      return;
    }
    const slot = slotOf(focused);
    void import("@tauri-apps/api/core").then(({ invoke }) =>
      invoke("set_split_menu", {
        right: slot ? canSplit(tiles, slot, "right") : false,
        down: slot ? canSplit(tiles, slot, "below") : false,
      }),
    );
  }, [focused, tiles]);

  const focusedBlocks = useMemo(
    () => blocks.filter((block) => !shown || block.pane === shown),
    [blocks, shown],
  );

  return (
    <div className="app">
      <TopBar
        tree={tree}
        shown={shown}
        asks={asks}
        blocks={blocks}
        navigator={panels.navigator}
        history={panels.history}
        onShow={showPane}
        onCreateTab={() => {
          if (!blocked) {
            void source.createTab();
          }
        }}
        onToggleNavigator={() => changePanels({ ...panels, navigator: !panels.navigator })}
        onToggleHistory={() => changePanels({ ...panels, history: !panels.history })}
      />
      <div className="body">
        {panels.navigator ? (
          <Navigator tree={tree} shown={shown} asks={asks} blocks={blocks} onShow={showPane} />
        ) : null}
        <div className="center">
          {blocked ? (
            <div className="overlay" data-testid="attach-refused">
              <p>{refused ?? status.message ?? "attach refused"}</p>
            </div>
          ) : down ? (
            <div className="overlay" data-testid="server-down">
              <p>{status.message ?? (status.server === "mismatch" ? "protocol mismatch" : "server down")}</p>
              <button type="button" className="btn" onClick={() => void source.restart?.()}>
                Restart server
              </button>
            </div>
          ) : (
            <Tiles
              source={source}
              tree={tree}
              asks={asks}
              screens={screens}
              focused={shown}
              focusedRef={focusedRef}
              shownBySlot={shownBySlot}
              blocked={blocked}
              onFocus={(_slot, pane) => {
                focusedRef.current = pane;
                setFocused(pane);
                void source.focus(pane);
              }}
              onSplit={openSplit}
              onZoom={zoomPane}
              onClose={requestClose}
              onAnswer={(pane, id, choice) => void source.answer(pane, id, choice)}
            />
          )}
          {panels.history ? <HistoryDrawer source={source} pane={shown} blocks={focusedBlocks} /> : null}
        </div>
      </div>
      <StatusLine status={status} />
      {split ? (
        <SplitDialog
          direction={split.direction}
          destinations={destinations}
          error={splitError}
          onCancel={() => {
            setSplit(null);
            setSplitError(null);
          }}
          onLocal={() => void finishSplit()}
          onRemote={(dest) => void finishSplit(dest)}
        />
      ) : null}
      {confirmClose ? (
        <div className="dialog-back" data-testid="close-confirm">
          <div className="dialog" role="dialog" aria-label="Close pane">
            <p>A block is running in {confirmClose}. Close this pane?</p>
            <div className="dialog-actions">
              <button type="button" className="btn g" onClick={() => setConfirmClose(null)}>
                Cancel
              </button>
              <button
                type="button"
                className="btn"
                onClick={() => {
                  const pane = confirmClose;
                  setConfirmClose(null);
                  void source.closePane(pane);
                }}
              >
                Close
              </button>
            </div>
          </div>
        </div>
      ) : null}
      <span hidden>{paneOf(tree, shown)?.id ?? ""}</span>
    </div>
  );
}
