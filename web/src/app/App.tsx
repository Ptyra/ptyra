import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { Ask, Block, Borders, Notification, PtyraSource, Screen, Status, TreeNode } from "../source.ts";
import { HistoryDrawer } from "./HistoryDrawer.tsx";
import { Navigator } from "./Navigator.tsx";
import { SplitDialog } from "./SplitDialog.tsx";
import { StatusLine } from "./StatusLine.tsx";
import { setTerminalFont, type SelectionAction } from "../cells/CellCanvas.tsx";
import { pastCommands } from "../cells/commands.ts";
import { Chat, type Quote } from "./Chat.tsx";
import { BorderSettings, defaultLayout, loadBorders } from "./BorderSettings.tsx";
import { RenameDialog, type RenameTarget } from "./RenameDialog.tsx";
import { UpdateDialog, useUpdates } from "./Updates.tsx";
import { Dialog } from "./Dialog.tsx";
import { QuitDialog } from "./QuitDialog.tsx";
import { Switcher } from "./Switcher.tsx";
import { badgeCount, message, Reactions } from "./notify.ts";
import { DEFAULT_PANELS, type Panels } from "./state.ts";
import { agentCli, canSplit, neighbor, paneOf, tabOf, tiledIds, zoomedPane } from "./tiles.ts";
import { GitHub } from "./GitHub.tsx";
import { PrivacyNote, PRIVACY, Telegram, type TelegramStatus } from "./Telegram.tsx";
import { Slack, SLACK_PRIVACY, type SlackStatus } from "./Slack.tsx";
import type { ChatChoice } from "./ChatMenu.tsx";
import { slotsFor, Tiles } from "./Tiles.tsx";
import { TopBar } from "./TopBar.tsx";
import { Extensions } from "./Extensions.tsx";
import "./app.css";

function paneTitle(tree: TreeNode[], pane: string): string {
  const found = paneOf(tree, pane);
  return found?.title || found?.occupant || found?.agent?.name || pane;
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
  const [rename, setRename] = useState<RenameTarget | null>(null);
  const [section, setSection] = useState(0);
  const [chat, setChat] = useState(() => localStorage.getItem("ptyra.chat.hidden") !== "yes");
  const [quote, setQuote] = useState<Quote>();
  const [github, setGithub] = useState(false);
  const [githubPane, setGithubPane] = useState<string | null>(null);
  const [telegram, setTelegram] = useState(false);
  const [telegramOpen, setTelegramOpen] = useState(false);
  const [slack, setSlack] = useState(false);
  const [slackOpen, setSlackOpen] = useState(false);
  const [extensionsRead, setExtensionsRead] = useState(false);
  const [chats, setChats] = useState<ChatChoice[]>();
  const [privacy, setPrivacy] = useState<{ pane: string; to: string } | null>(null);
  const [sizes, setSizes] = useState(() => [216, 288, 156].map((fallback,i) =>
    Number(localStorage.getItem("ptyra.size." + i)) || fallback));
  const [settings, setSettings] = useState(false);
  const [extensions, setExtensions] = useState(false);
  const [colors, setColors] = useState<Borders>(() => loadBorders());
  const palette = colors.profiles[colors.active].colors;
  useEffect(() => { setTerminalFont(colors.font); }, [colors.font]);
  const [done, setDone] = useState<Record<string, boolean>>({});
  const [narrow, setNarrow] = useState(window.innerWidth < 700);
  const [drawer, setDrawer] = useState(false);
  useEffect(() => {
    const resize = () => {
      setNarrow(window.innerWidth < 700);
      document.documentElement.style.setProperty("--phone-height", (window.visualViewport?.height ?? window.innerHeight) + "px");
    };
    resize();
    window.visualViewport?.addEventListener("resize", resize);
    window.addEventListener("resize", resize);
    return () => {
      window.removeEventListener("resize", resize);
      window.visualViewport?.removeEventListener("resize", resize);
    };
  }, []);
  const [panels, setPanels] = useState<Panels>(initial);
  const [screens, setScreens] = useState<Record<string, Screen>>({});
  const [tree, setTree] = useState<TreeNode[]>([]);
  const [asks, setAsks] = useState<Ask[]>([]);
  const [blocks, setBlocks] = useState<Block[]>([]);
  const [earlier, setEarlier] = useState<Block[]>([]);
  const [status, setStatus] = useState<Status>({ lease: null, server: "starting" });
  const [focused, setFocused] = useState<string | undefined>();
  const [shownBySlot, setShownBySlot] = useState<Record<string, string>>({});
  const [refused, setRefused] = useState<string | null>(null);
  const [split, setSplit] = useState<{ slot: string; direction: "right" | "below"; worktree: boolean } | null>(null);
  const [destinations, setDestinations] = useState<string[]>([]);
  const [splitError, setSplitError] = useState<string | null>(null);
  const [closeTabId, setCloseTabId] = useState<string | null>(null);
  const [quitting, setQuitting] = useState(false);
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
    if (status.server !== "running" || !source.borders) return;
    let live = true;
    source.borders().then((saved) => {
      if (!live) return;
      const next = loadBorders(saved);
      setColors(next);
      setTerminalFont(next.font);
    }).catch(() => { if (live) setNotice("Could not load border colors"); });
    return () => { live = false; };
  }, [source, status.server]);

  // The header's GitHub and phone buttons come and go with the extension that serves them.
  useEffect(() => {
    if (status.server !== "running" || !source.extensionEvents || !(source.github || source.telegram || source.slack)) return;
    let cursor: number | undefined;
    let live = true;
    const tick = async () => {
      try {
        const page = await source.extensionEvents!(cursor);
        const changed = cursor === undefined || !!page.events?.length;
        cursor = page.cursor;
        const rows = page.snapshot?.extensions ?? (changed ? (await source.extensions?.())?.extensions : undefined);
        if (live && rows) {
          setGithub(!!source.github && rows.some(row => row.claimed.includes("github.status")));
          setTelegram(!!source.telegram && rows.some(row => row.claimed.includes("telegram.status")));
          setSlack(!!source.slack && rows.some(row => row.claimed.includes("slack.status")));
          setExtensionsRead(true);
        }
      } catch { /* The status line already says when the server is gone. */ }
    };
    void tick();
    const timer = window.setInterval(() => void tick(), 2000);
    return () => {
      live = false;
      window.clearInterval(timer);
      setGithub(false);
      setTelegram(false);
      setSlack(false);
      setExtensionsRead(false);
    };
  }, [source, status.server]);

  // Pairing, Forget and a lost connection send no extension event, so the chats are read again.
  useEffect(() => {
    if (!extensionsRead) {
      setChats(undefined);
      return;
    }
    let live = true;
    const load = async () => {
      const [workspaces, bot] = await Promise.all([
        slack ? source.slack!<SlackStatus>("status").then(reply => reply.workspaces, () => []) : [],
        telegram && slack ? source.telegram!<TelegramStatus>("status").catch(() => undefined) : undefined,
      ]);
      const next: ChatChoice[] = workspaces.filter(row => row.state === "connected")
        .map(row => ({ to: "slack/" + row.id, name: row.name, menu: row.name + " (Slack)" }));
      if (telegram && (!next.length || bot?.state === "connected")) next.unshift({ to: "telegram", name: "Telegram", menu: "Telegram" });
      if (live) setChats(old => JSON.stringify(old) === JSON.stringify(next) ? old : next);
    };
    void load();
    const timer = slack ? window.setInterval(() => void load(), 5000) : undefined;
    return () => { live = false; window.clearInterval(timer); };
  }, [source, extensionsRead, telegram, slack, telegramOpen, slackOpen]);

  useEffect(() => {
    setPanels(initial);
  }, [initial.navigator, initial.history]);

  useEffect(() => {
    const last = new Map<string, string | undefined>();
    const timers = new Map<string, number>();
    const unsubscribe = source.subscribe((update) => {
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
        // The first snapshot includes saved history. Only flash for a new completion.
        const latest = new Map<string, Block | undefined>();
        if (owner) latest.set(owner, undefined);
        for (const block of next) {
          if (block.state === "finished" || block.state === "aborted" || block.state === "running")
            latest.set(block.pane, block);
          else if (!latest.has(block.pane)) latest.set(block.pane, undefined);
        }
        for (const [pane, block] of latest) {
          const key = block && block.id + ":" + block.state;
          if (last.has(pane) && last.get(pane) !== key) {
            window.clearTimeout(timers.get(pane));
            const success = block?.state === "finished" && block.exit === 0;
            setDone(old => ({ ...old, [pane]: success }));
            if (success) timers.set(pane, window.setTimeout(() => {
              setDone(old => ({ ...old, [pane]: false }));
            }, 4000));
          }
          last.set(pane, key);
        }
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
    return () => {
      unsubscribe();
      timers.forEach(timer => window.clearTimeout(timer));
    };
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

  // Open sessions before the terminal canvases send their initial size.
  useLayoutEffect(() => {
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
  const tabs = tree.flatMap(node => node.tabs).filter(tab => tab.panes.length > 0);
  const closingTab = tabs.find(tab => tab.id === closeTabId);
  const updates = useUpdates(source.updates, status.server === "running" ? tabs.length > 0 : status.server !== "starting",
    !!(asks.length || split || switcherOpen || confirmClose || closingTab || rename || settings || githubPane || telegramOpen || slackOpen || privacy || extensions || quitting));
  useEffect(() => {
    if (!closingTab) setCloseTabId(null);
  }, [closingTab]);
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
    setDrawer(false);
    if (blocked) {
      return;
    }
    const currentZoom = zoomedPane(tabOf(tree, focusedRef.current));
    const destZoom = zoomedPane(tabOf(tree, pane));
    if ((currentZoom || destZoom) && destZoom !== pane) {
      void source.zoom(pane);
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
  const askQuitRef = useRef(() => {});

  const closeTab = async () => {
    setCloseTabId(null);
    if (!closingTab || blocked || down) return;
    const index = tabs.indexOf(closingTab);
    const neighbor = tabs[index + 1] ?? tabs[index - 1];
    if (!neighbor) {
      setNotice("Cannot close the last tab.");
      return;
    }
    if (closingTab === tab) showPane(neighbor.panes[0].id);
    for (const pane of closingTab.panes) {
      try {
        await source.closePane(pane.id);
      } catch {
        setNotice("Could not close pane " + pane.id);
        return;
      }
    }
  };

  const openSplit = (slot: string, direction: "right" | "below", worktree = false) => {
    if (!canSplit(tabOf(treeRef.current, slot)?.tiles, slot, direction)) {
      return;
    }
    setSplitError(null);
    setNotice(null);
    setSplit({ slot, direction, worktree });
    void source.recentDestinations().then(setDestinations);
  };

  // A zoomed tab keeps its zoom and shows the new pane, as choosing a pane does.
  const showNew = async (from: string, pane: string) => {
    openedRef.current.add(pane);
    await source.openTile(pane);
    if (zoomedPane(tabOf(treeRef.current, from))) await source.zoom(pane);
    focusShown(pane);
  };

  const finishSplit = async (ssh?: string, branch?: string) => {
    if (!split) {
      return;
    }
    try {
      const pane = await source.split(split.slot, split.direction, ssh, branch);
      if (ssh) {
        const seen = treeRef.current.some((node) =>
          node.tabs.some((tab) => tab.panes.some((item) => item.id === pane)),
        );
        pendingSsh.current.set(pane, { dest: ssh, seen });
      }
      setSplit(null);
      setSplitError(null);
      await showNew(split.slot, pane);
    } catch (error) {
      setSplitError(branch ? "Cannot create worktree. Check the repository, branch and destination." : error instanceof Error ? error.message : String(error));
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

  const turnRemote = async (pane: string, to: string | null) => {
    try {
      await source.paneRemote?.(pane, to);
    } catch {
      setNotice(to ? "Could not turn chat on for this pane." : "Could not turn chat off for this pane.");
    }
  };
  const privacyKey = (to: string) => `ptyra.${to}.privacy`;
  const pickChat = (pane: string, to: string | null) => {
    const current = paneOf(treeRef.current, pane);
    if (!current || current.ssh) return;
    if (!to) {
      void turnRemote(pane, null);
      return;
    }
    if (localStorage.getItem(privacyKey(to)) !== "yes") {
      setPrivacy({ pane, to });
      return;
    }
    void turnRemote(pane, to);
  };
  const stopWhere = async (match: (remote: string) => boolean) => {
    const failed: string[] = [];
    for (const pane of treeRef.current.flatMap(node => node.tabs.flatMap(tab => tab.panes))) {
      if (!pane.remote || !match(pane.remote)) continue;
      try {
        await source.paneRemote?.(pane.id, null);
      } catch {
        failed.push(pane.title || pane.id);
      }
    }
    if (failed.length) throw new Error(`Chat is still on for ${failed.join(", ")}. Try again, or turn off the chat extension.`);
  };
  const stopChat = () => stopWhere(() => true);
  const forgetChat = (chat: string) => stopWhere(remote => remote === chat);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (quitting || updates.question || settings || extensions || rename || githubPane || telegramOpen || slackOpen || privacy || !event.metaKey) {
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
      if (quitting || updates.question || settings || extensions || rename || githubPane || telegramOpen || slackOpen || privacy) return;
      const slot = slotOf(focusedRef.current);
      if ((payload === "work-right" || payload === "work-down") && slot) {
        openSplit(slot, payload === "work-right" ? "right" : "below", true);
      } else if (payload === "split-right" && slot) {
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
  }, [source, tiles, shownBySlot, blocks, settings, extensions, rename, githubPane, telegramOpen, slackOpen, privacy, updates.question, quitting]);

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

  const badge = badgeCount(asks, tree, unseen);
  useEffect(() => {
    void source.setBadge?.(badge);
  }, [source, badge]);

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

  // A tile reports its own pane's blocks. Read each other pane's once, so its commands are offered too.
  const paneIds = tabs.flatMap(tab => tab.panes).map(pane => pane.id).join(" ");
  const readRef = useRef(new Set<string>());
  useEffect(() => {
    for (const id of paneIds.split(" ").filter(id => id && !readRef.current.has(id))) {
      readRef.current.add(id);
      source.searchBlocks(id, "").then(found => setEarlier(old => [...old, ...found]), () => readRef.current.delete(id));
    }
  }, [source, paneIds]);
  const commands = useMemo(() => pastCommands([...earlier, ...blocks]), [earlier, blocks]);

  const failures = unseen
    .filter(n => n.kind === "failed" && paneOf(tree, n.pane))
    .map(n => n.pane);
  // The program reading this pane's keys. An occupant is a separate process: its pane may be at a shell prompt.
  const agentIn = (id: string) => paneOf(tree, id)?.agent?.name
    ?? agentCli(blocks.find(b => b.pane === id && b.state === "running")?.command);
  const paneColors = new Map<string, string>();
  const running = new Set(blocks.filter(b => b.state === "running").map(b => b.pane));
  const attention = new Set([...failures, ...asks.map(ask => ask.pane)]);
  for (const tab of tabs) {
    const slots = tiledIds(tab);
    for (const pane of tab.panes) {
      const report = pane.occupant ? pane.state : pane.agent?.state;
      const needs = attention.has(pane.id) || report === "blocked" || report === "waiting";
      const unreportedAgent = !pane.agent && !pane.occupant && agentIn(pane.id);
      const busy = report === "working" || report === "background" || (report !== "idle" && !unreportedAgent && running.has(pane.id));
      const state = needs ? 3 : report === "done" ? 2 : busy ? 1 : done[pane.id] ? 2 : 0;
      const shownIndex = slots.findIndex(slot => shownBySlot[slot] === pane.id);
      const index = shownIndex >= 0 ? shownIndex : Math.max(0, slots.indexOf(pane.id));
      paneColors.set(pane.id, palette[index * 4 + state]);
    }
  }
  const openLayout = () => { setSection(1); setSettings(true); };
  const layout = narrow ? defaultLayout : colors.layout ?? defaultLayout;
  const panelOn = (name: (typeof layout)[number]) =>
    name === "Navigator" ? panels.navigator : name === "History" ? panels.history : name === "Chat" && chat;
  const visible = layout.map(name => !narrow && panelOn(name));
  const toggleSlot = (index: number) => {
    const name = layout[index];
    if (name === "Hidden") {
      openLayout();
      return;
    }
    if (name === "Navigator") {
      changePanels({ ...panels, navigator: !panels.navigator });
      return;
    }
    if (name === "History") {
      changePanels({ ...panels, history: !panels.history });
      return;
    }
    localStorage.setItem("ptyra.chat.hidden", chat ? "yes" : "no");
    setChat(!chat);
  };
  const runningIn = ({ id }: { id: string }) => {
    const name = agentIn(id) ?? blocks.find(b => b.pane === id && b.state === "running")?.command;
    return name && <p key={id}>{name} is running in {paneOf(tree, id)?.title ?? id}.</p>;
  };
  const openPanes = tabs.flatMap(tab => tab.panes);
  askQuitRef.current = () => {
    if (status.server === "running" && openPanes.some(runningIn)) setQuitting(true);
    else void source.quit?.(false);
  };
  useEffect(() => source.onQuit?.(() => askQuitRef.current()), [source]);
  const startIssue = async (pane: string, number: number) => {
    const slot = slotOf(pane);
    const direction = (["right", "below"] as const).find(way => slot && canSplit(tabOf(tree, slot)?.tiles, slot, way));
    if (slot !== pane) throw new Error("Open this pane in a tile of its own first.");
    if (!direction) throw new Error("This tab is full. Close a pane or use another tab.");
    const issue = await source.github!<{ branch: string; base: string; text: string }>("issue", { pane, number });
    let made: string;
    try {
      made = await source.split(pane, direction, undefined, issue.branch, issue.base);
    } catch {
      throw new Error("Could not create the worktree " + issue.branch + ". It may already exist.");
    }
    await showNew(pane, made);
    if (!narrow && layout.includes("Chat")) {
      localStorage.setItem("ptyra.chat.hidden", "no");
      setChat(true);
    }
    setQuote({ pane: made, text: issue.text, quiet: true });
  };
  const selectionActions = (from: string): SelectionAction[] => {
    const actions: SelectionAction[] = [];
    if (!narrow && layout.includes("Chat")) actions.push({ label: "Add to Chat", run: text => {
      focusShown(from);
      localStorage.setItem("ptyra.chat.hidden", "no");
      setChat(true);
      setQuote({ pane: from, text });
    } });
    const onScreen = slotsFor(tree, shown, shownBySlot).slots.map(slot => slot.shown);
    for (const id of [from, ...onScreen.filter(id => id !== from)]) {
      const name = agentIn(id);
      if (!name || status.lease || asks.some(ask => ask.pane === id)) continue;
      actions.push({ label: "Add to " + name + (id === from ? "" : " · " + (paneOf(tree, id)?.title || id)), run: text => {
        focusShown(id);
        // The space keeps the user's next words apart. Enter stays theirs to press.
        void source.paste(id, text + " ").catch(() => setNotice("Could not add the text to " + name));
      } });
    }
    return actions;
  };
  const title = paneOf(tree, shown)?.title;
  const focusedBlocks = useMemo(
    () => blocks.filter((block) => !shown || block.pane === shown),
    [blocks, shown],
  );

  return (
    <>
    <div className="app" style={{ "--border-4": palette[16], "--border-5": palette[17] } as React.CSSProperties} inert={!!closingTab || settings || extensions || !!rename || !!githubPane || telegramOpen || slackOpen || !!privacy}>
      <TopBar
        onRename={setRename}
        onSettings={() => { setSection(0); setSettings(true); }}
        onExtensions={() => setExtensions(true)}
        narrow={narrow}
        left={narrow ? drawer : visible[0]}
        right={visible[1]}
        bottom={visible[2]}
        tabs={tabs}
        onCloseTab={setCloseTabId}
        shown={shown}
        asks={asks}
        failures={failures}
        onShow={showPane}
        onCreateTab={() => {
          if (!blocked) {
            source.createTab().then(pane => showPaneRef.current(pane), () => setNotice("Could not open a new tab."));
          }
        }}
        onToggleLeft={() => narrow ? setDrawer(!drawer) : toggleSlot(0)}
        onToggleRight={() => toggleSlot(1)}
        onToggleBottom={() => toggleSlot(2)}
      />
      <div className="body" style={{
        gridTemplateColumns: (visible[0] ? "min(" + sizes[0] + "px, 26%) " : "") + "minmax(0,1fr)" + (visible[1] ? " min(" + sizes[1] + "px, 32%)" : ""),
        gridTemplateRows: "minmax(0,1fr)" + (visible[2] ? " min(" + sizes[2] + "px, 45%)" : ""),
        gridTemplateAreas: [0, ...(visible[2] ? [1] : [])].map(row =>
          '"' + [visible[0] && "left", row ? "bottom" : "terminal", visible[1] && "right"].filter(Boolean).join(" ") + '"').join(" "),
      }}>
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
              paneColors={paneColors}
              onRename={setRename}
              source={source}
              tree={tree}
              asks={asks}
              screens={screens}
              focused={shown}
              focusedRef={focusedRef}
              shownBySlot={shownBySlot}
              blocked={blocked}
              agentIn={agentIn}
              selectionActions={selectionActions}
              commands={commands}
              onError={setNotice}
              onFocus={(_slot, pane) => {
                focusedRef.current = pane;
                setFocused(pane);
                void source.focus(pane);
              }}
              onSplit={openSplit}
              onGitHub={github ? setGithubPane : undefined}
              onPhone={source.paneRemote ? pickChat : undefined}
              chats={chats}
              onZoom={zoomPane}
              onClose={requestClose}
              onAnswer={(pane, id, choice) => void source.answer(pane, id, choice)}
            />
          )}
        </div>
        {["Navigator", "Chat", "History"].map(name => {
          const i = layout.indexOf(name as typeof layout[number]);
          const position = ["left","right","bottom"][i];
          if (narrow && name === "Navigator" && drawer) return <div key={name} className="phone-drawer">
            <button type="button" aria-label="Close navigator" onClick={() => setDrawer(false)} />
            <Navigator paneColors={paneColors} onRename={setRename} tree={tree} shown={shown} asks={asks} failures={failures} onShow={showPane} />
          </div>;
          if (!visible[i] && name !== "Chat") return null;
          return <div key={name} className={"dock " + position} style={{ gridArea: position }} hidden={!visible[i]}>
            {name === "Navigator" ? <Navigator paneColors={paneColors} onRename={setRename} tree={tree} shown={shown} asks={asks} failures={failures} onShow={showPane} />
              : name === "History" ? <HistoryDrawer source={source} title={title} pane={shown} blocks={focusedBlocks} />
              : <Chat source={source} pane={shown} quote={quote} agent={!!shown && !!agentIn(shown)} title={title} accent={shown && paneColors.get(shown)} providers={colors.providers ?? []}
                  unavailable={blocked || down || !!status.lease || asks.some(a => a.pane === shown)}
                  configure={() => { setSection(2); setSettings(true); }} />}
            <div className="grip" role="separator" aria-label={"Resize " + name}
              onPointerUp={() => localStorage.setItem("ptyra.size." + i, String(sizes[i]))}
              onPointerDown={e => e.currentTarget.setPointerCapture(e.pointerId)}
              onPointerMove={e => {
                if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
                const rect = e.currentTarget.parentElement!.getBoundingClientRect();
                const size = i === 0 ? e.clientX - rect.left : i === 1 ? rect.right - e.clientX : rect.bottom - e.clientY;
                setSizes(old => old.map((v,k) => k === i ? Math.max(i === 2 ? 110 : 165, size) : v));
              }} />
          </div>;
        })}
      </div>
      <StatusLine status={status} notice={notice} />
      {split ? (
        <SplitDialog
          direction={split.direction}
          worktree={split.worktree}
          onWorktree={branch => void finishSplit(undefined, branch)}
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
          paneColors={paneColors}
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
    {closingTab && (
      <Dialog label={`Close tab ${closingTab.title}?`} testId="close-tab" onCancel={() => setCloseTabId(null)} onSubmit={closeTab}>
        <h2>Close tab {closingTab.title}?</h2>
        <p>{closingTab.panes.length === 1 ? "This ends its shell." : `This ends its ${closingTab.panes.length} shells.`}</p>
        {closingTab.panes.map(runningIn)}
        <div className="dialog-actions">
          <button type="button" className="btn g" autoFocus onClick={() => setCloseTabId(null)}>Cancel</button>
          <button type="submit" className="btn">Close tab</button>
        </div>
      </Dialog>
    )}
    {quitting && source.quit && <QuitDialog quit={source.quit} panes={openPanes} runningIn={runningIn} close={() => setQuitting(false)} />}
    {updates.question && source.updates && <UpdateDialog updates={source.updates} question={updates.question}
      panes={openPanes} runningIn={runningIn} close={updates.close} />}
    {rename && <RenameDialog target={rename} source={source} close={() => setRename(null)} />}
    {settings && (
      <BorderSettings onRelease={updates.offer} start={section} source={source} onLaunch={async pane => { await source.openTile(pane); focusShown(pane); }} colors={colors} preview={setColors} save={source.borders} close={() => setSettings(false)} />
    )}
    {githubPane && <GitHub key={githubPane} source={source} pane={githubPane} actions={selectionActions(githubPane)}
      onIssue={number => startIssue(githubPane, number)} close={() => setGithubPane(null)} />}
    {telegramOpen && source.telegram && <Telegram source={source} stop={stopChat} forget={() => forgetChat("telegram")} close={() => setTelegramOpen(false)} />}
    {slackOpen && source.slack && <Slack source={source} stop={stopChat} forget={forgetChat} close={() => setSlackOpen(false)} />}
    {privacy && <PrivacyNote note={privacy.to === "telegram" ? PRIVACY : SLACK_PRIVACY} close={() => setPrivacy(null)} accept={() => {
      const next = privacy;
      setPrivacy(null);
      localStorage.setItem(privacyKey(next.to), "yes");
      void turnRemote(next.pane, next.to);
    }} />}
    {extensions && <Extensions source={source} colors={colors} close={() => setExtensions(false)}
      onTelegram={source.telegram ? () => { setExtensions(false); setTelegramOpen(true); } : undefined}
      onSlack={source.slack ? () => { setExtensions(false); setSlackOpen(true); } : undefined} />}
    </>
  );
}
