import { useEffect, useMemo, useState } from "react";
import { CellCanvas } from "../cells/CellCanvas.tsx";
import type { Agent, Ask, Block, PtyraSource, Screen, Status, TreeNode } from "../source.ts";
import { AskBanner } from "./AskBanner.tsx";
import { HistoryDrawer } from "./HistoryDrawer.tsx";
import { Navigator } from "./Navigator.tsx";
import { StatusLine } from "./StatusLine.tsx";
import { DEFAULT_PANELS, type Panels } from "./state.ts";
import { TopBar } from "./TopBar.tsx";
import "./app.css";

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
  const [screen, setScreen] = useState<Screen | undefined>();
  const [tree, setTree] = useState<TreeNode[]>([]);
  const [asks, setAsks] = useState<Ask[]>([]);
  const [blocks, setBlocks] = useState<Block[]>([]);
  const [agents, setAgents] = useState<Agent[]>([]);
  const [status, setStatus] = useState<Status>({ lease: null, server: "starting" });
  const [shown, setShown] = useState<string | undefined>();
  const [refused, setRefused] = useState<string | null>(null);

  useEffect(() => {
    setPanels(initial);
  }, [initial.navigator, initial.history]);

  useEffect(() => {
    return source.subscribe((update) => {
      if (update.screen) {
        setScreen(update.screen);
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
      if (update.agents) {
        setAgents(update.agents);
      }
      if (update.status) {
        setStatus(update.status);
        if (update.status.server === "refused") {
          setRefused((seen) => seen ?? update.status?.message ?? "attach refused");
        }
      }
      if (update.shown) {
        setShown(update.shown);
      }
    });
  }, [source]);

  useEffect(() => {
    const onFocus = () => {
      void source.focus();
    };
    window.addEventListener("focus", onFocus);
    void source.focus();
    return () => window.removeEventListener("focus", onFocus);
  }, [source]);

  const shownAsk = useMemo(
    // Only the shown pane's ask: its buttons write into that pane. Another
    // pane's ask shows as a dot on its tab and in the navigator.
    () => asks.find((ask) => !shown || ask.pane === shown),
    [asks, shown],
  );

  const changePanels = (next: Panels) => {
    setPanels(next);
    onPanelsChange?.(next);
  };

  const blocked = status.server === "refused" || refused !== null;
  const down = status.server === "down" || status.server === "mismatch";

  return (
    <div className="app">
      <TopBar
        tree={tree}
        shown={shown}
        asks={asks}
        blocks={blocks}
        navigator={panels.navigator}
        history={panels.history}
        onShow={(pane) => {
          if (!blocked) {
            void source.show(pane);
          }
        }}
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
          <Navigator
            tree={tree}
            shown={shown}
            asks={asks}
            blocks={blocks}
            onShow={(pane) => {
              if (!blocked) {
                void source.show(pane);
              }
            }}
          />
        ) : null}
        <div className="center">
          {shownAsk ? <AskBanner ask={shownAsk} onAnswer={(id, choice) => void source.answer(id, choice)} /> : null}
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
            <CellCanvas source={source} />
          )}
          {panels.history ? <HistoryDrawer source={source} pane={shown} blocks={blocks} /> : null}
        </div>
      </div>
      <StatusLine status={status} />
      <span hidden data-agents={agents.map((agent) => `${agent.name}:${agent.state}`).join(",")} />
      <span hidden>{screen?.pane ?? ""}</span>
    </div>
  );
}
