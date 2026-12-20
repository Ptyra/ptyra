import { useEffect, useMemo, useRef, useState } from "react";
import type { Ask, Block, Notification, PtyraSource, Screen, Status, TreeNode } from "../source.ts";
import { HistoryDrawer } from "./HistoryDrawer.tsx";
import { Navigator } from "./Navigator.tsx";
import { SplitDialog } from "./SplitDialog.tsx";
import { StatusLine } from "./StatusLine.tsx";
import { Dialog } from "./Dialog.tsx";
import { Switcher } from "./Switcher.tsx";
import { badgeCount, message, Reactions } from "./notify.ts";
import { DEFAULT_PANELS, type Panels } from "./state.ts";
import { canSplit, neighbor, paneOf, tabOf, tiledIds } from "./tiles.ts";
import { slotsFor, Tiles } from "./Tiles.tsx";
import { TopBar } from "./TopBar.tsx";
import "./app.css";

function paneTitle(tree: TreeNode[], pane: string): string {
  const found = paneOf(tree, pane);
  return found?.occupant || found?.agent?.name || pane;
}

/** Panes on screen in the shown tab: tiled, shown in a slot, or focused. */
function onScreen(tree: TreeNode[], focused: string | undefined, shownBySlot: Record<string, string>): Set<string> {
  const seen = new Set<string>(tiledIds(tabOf(tree, focused)));
  for (const slot of slotsFor(tree, focused, shownBySlot).slots) {
    seen.add(slot.shown);
  }
  if (focused) {
    seen.add(focused);
  }
  return seen;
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
  const [notice, setNotice] = useState<string | null>(null);
  const [switcherOpen, setSwitcherOpen] = useState(false);
  const [unseen, setUnseen] = useState<Notification[]>([]);
  // ssh splits not yet remembered: pane -> destination, and whether the tree has shown it.
  const pendingSsh = useRef(new Map<string, { dest: string; seen: boolean }>());
  const focusedRef = useRef<string | undefined>(undefined);
  const openedRef = useRef(new Set<string>());
  const treeRef = useRef(tree);
  treeRef.current = tree;
  const shownBySlotRef = useRef(shownBySlot);
  shownBySlotRef.current = shownBySlot;
  const reactionsRef = useRef(new Reactions(() => Date.now()));
  const showPaneRef = useRef<(pane: string) => void>(() => {});
  const syncUnseen = () => {
    setUnseen(reactionsRef.current.unseen());
  };
  const [windowActive, setWindowActive] = useState(() => document.hasFocus());
  const activeRef = useRef(windowActive);
  const setActive = (active: boolean) => {
    activeRef.current = active;
    setWindowActive(active);
  };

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
        // A tile's update carries only its own pane's blocks: keep the other tiles' blocks.
        const owner = update.pane;
        const next = update.blocks;
        const ids = new Set(next.map((block) => block.id));
        setBlocks((current) =>
          owner
            ? [
                ...current.filter((block) => block.pane !== owner && !ids.has(block.id)),
                ...next,
              ]
            : next,
        );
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
      setActive(true);
      const pane = focusedRef.current;
      if (pane) {
        void source.focus(pane);
      }
    };
    const onBlur = () => {
      setActive(false);
    };
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", onBlur);
    // The app's own window events win: a web view can keep focus while its app is hidden.
    const stopWindow = source.onWindowFocus?.(setActive);
    return () => {
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", onBlur);
      stopWindow?.();
    };
  }, [source]);

  const blocked = status.server === "refused" || refused !== null;
  const down = status.server === "down" || status.server === "mismatch";

  useEffect(() => {
    if (blocked || down) {
      return;
    }
    const live = new Set(
      tree.flatMap((node) => node.tabs.flatMap((tab) => tab.panes.map((pane) => pane.id))),
    );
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
  showPaneRef.current = showPane;

  const openSplit = (slot: string, direction: "right" | "below") => {
    if (!canSplit(tabOf(treeRef.current, slot)?.tiles, slot, direction)) {
      return;
    }
    setSplitError(null);
    setNotice(null);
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
        const seen = treeRef.current.some((node) =>
          node.tabs.some((tab) => tab.panes.some((item) => item.id === pane)),
        );
        pendingSsh.current.set(pane, { dest: ssh, seen });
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
      if ((event.key === "p" || event.key === "P") && !event.shiftKey && !event.altKey) {
        event.preventDefault();
        setSwitcherOpen((open) => !open);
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
    return source.onMenu?.((payload) => {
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
      } else if (payload === "go-to-pane") {
        setSwitcherOpen((open) => !open);
      }
    });
  }, [source, tiles, shownBySlot, blocks]);

  // A destination is remembered once a shell there reports its host (OSC 7), so a typo or
  // an offline machine is not kept. A pane that ends first gets a notice: its tile closes
  // too fast to read ssh's own error.
  useEffect(() => {
    const panes = tree.flatMap((node) => node.tabs.flatMap((tab) => tab.panes));
    for (const [id, pending] of pendingSsh.current) {
      const pane = panes.find((item) => item.id === id);
      if (pane?.host) {
        pendingSsh.current.delete(id);
        void source.rememberDestination(pending.dest);
      } else if (pane) {
        pending.seen = true;
      } else if (pending.seen) {
        pendingSsh.current.delete(id);
        setNotice(`ssh ${pending.dest} ended before a shell started`);
      }
    }
  }, [source, tree]);

  useEffect(() => {
    const slot = slotOf(focused);
    void source.setSplitMenu?.(
      slot ? canSplit(tiles, slot, "right") : false,
      slot ? canSplit(tiles, slot, "below") : false,
    );
  }, [source, focused, tiles]);

  useEffect(() => {
    void source.setBadge?.(badgeCount(asks, tree));
  }, [source, asks, tree]);

  useEffect(() => {
    if (!windowActive) {
      return;
    }
    for (const pane of onScreen(tree, focused, shownBySlot)) {
      reactionsRef.current.look(pane);
    }
    syncUnseen();
  }, [tree, focused, shownBySlot, windowActive]);

  useEffect(() => {
    const react = (n: Notification) => {
      const active = activeRef.current;
      const looking =
        active && onScreen(treeRef.current, focusedRef.current, shownBySlotRef.current).has(n.pane);
      const action = reactionsRef.current.react(n, looking, active);
      syncUnseen();
      if (action === "drop") {
        return;
      }
      const { title, body } = message(n, paneTitle(treeRef.current, n.pane));
      try {
        void source.notify?.(title, body, n.pane)?.catch(() => {});
      } catch {
        // A refused banner still leaves the bounce and the unseen pane.
      }
      if (action === "bounce") {
        void source.bounce?.();
      }
    };
    const showIfPresent = (pane: string | undefined) => {
      if (pane && paneOf(treeRef.current, pane)) {
        showPaneRef.current(pane);
      }
    };
    const stopNote = source.onNotification?.(react);
    const stopDock = source.onDockClick?.(() => {
      showIfPresent(reactionsRef.current.latest());
    });
    const stopClick = source.onNotificationClick?.((pane) => {
      showIfPresent(pane);
    });
    return () => {
      stopNote?.();
      stopDock?.();
      stopClick?.();
    };
  }, [source]);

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
              <p>
                {status.message ??
                  (status.server === "mismatch" ? "protocol mismatch" : "server down")}
              </p>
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
          {panels.history ? (
            <HistoryDrawer source={source} pane={shown} blocks={focusedBlocks} />
          ) : null}
        </div>
      </div>
      <StatusLine status={status} notice={notice} />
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
      {switcherOpen ? (
        <Switcher
          tree={tree}
          asks={asks}
          unseen={unseen}
          onShow={showPane}
          onClose={() => setSwitcherOpen(false)}
        />
      ) : null}
      {confirmClose ? (
        <Dialog
          label="Close pane"
          testId="close-confirm"
          onCancel={() => setConfirmClose(null)}
          onSubmit={() => {
            const pane = confirmClose;
            setConfirmClose(null);
            void source.closePane(pane);
          }}
        >
          <p>A block is running in {confirmClose}. Close this pane?</p>
          <div className="dialog-actions">
            <button type="button" className="btn g" autoFocus onClick={() => setConfirmClose(null)}>
              Cancel
            </button>
            <button type="submit" className="btn">
              Close
            </button>
          </div>
        </Dialog>
      ) : null}
      <span hidden>{paneOf(tree, shown)?.id ?? ""}</span>
    </div>
  );
}
