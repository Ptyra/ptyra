import { useEffect, useMemo, useState } from "react";
import { createRoot } from "react-dom/client";
import type { Ask, Block, Status, TreeNode } from "../source.ts";
import { AskBanner } from "../app/AskBanner.tsx";
import { HistoryDrawer } from "../app/HistoryDrawer.tsx";
import { Navigator } from "../app/Navigator.tsx";
import "../app/app.css";
import { createOrcaSource, type OrcaPlugin, type OrcaUpdate } from "./orca-source.ts";

function pluginOrWindow(plugin?: OrcaPlugin): OrcaPlugin {
  if (plugin) {
    return plugin;
  }
  const fromWindow = window.orca?.plugin;
  if (!fromWindow) {
    throw new Error("orca plugin is not available");
  }
  return fromWindow;
}

export function Panel({ plugin }: { plugin?: OrcaPlugin }) {
  const resolved = useMemo(() => pluginOrWindow(plugin), [plugin]);
  const source = useMemo(() => createOrcaSource(resolved), [resolved]);
  const [tree, setTree] = useState<TreeNode[]>([]);
  const [asks, setAsks] = useState<Ask[]>([]);
  const [blocks, setBlocks] = useState<Block[]>([]);
  const [status, setStatus] = useState<Status>({ lease: null, server: "starting" });
  const [shown, setShown] = useState<string | undefined>();
  const [trimmed, setTrimmed] = useState(false);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [openError, setOpenError] = useState<string | null>(null);

  useEffect(() => {
    return source.subscribe((update) => {
      const next = update as OrcaUpdate;
      if (next.tree) {
        setTree(next.tree);
      }
      if (next.asks) {
        setAsks(next.asks);
        setErrors((current) => {
          const kept: Record<string, string> = {};
          for (const ask of next.asks ?? []) {
            if (current[ask.id]) {
              kept[ask.id] = current[ask.id]!;
            }
          }
          return kept;
        });
      }
      if (next.blocks) {
        setBlocks(next.blocks);
      }
      if (next.status) {
        setStatus(next.status);
      }
      if (next.shown !== undefined) {
        setShown(next.shown);
      }
      if (next.trimmed !== undefined) {
        setTrimmed(next.trimmed);
      }
    });
  }, [source]);

  const answer = (id: string, choice: string) => {
    const pane = asks.find((ask) => ask.id === id)?.pane ?? "";
    void source
      .answer(pane, id, choice)
      .then(() => {
        setErrors((current) => {
          if (!(id in current)) {
            return current;
          }
          const next = { ...current };
          delete next[id];
          return next;
        });
      })
      .catch((error: unknown) => {
        const message = error instanceof Error ? error.message : String(error);
        setErrors((current) => ({ ...current, [id]: message }));
      });
  };

  const openApp = () => {
    setOpenError(null);
    void resolved.request("openApp", {}, { timeoutMs: 10_000 }).catch((error: unknown) => {
      setOpenError(error instanceof Error ? error.message : String(error));
    });
  };

  // Sections show only while running: otherwise they would hold the last server's
  // tree and history.
  const down = status.server === "down";
  const refused = status.server === "refused";

  return (
    <div className="orca-panel" data-testid="orca-panel">
      <div className="orca-status" data-testid="orca-status">
        {down ? (
          <>
            <span>ptyra is not running</span>
            <button type="button" className="btn" onClick={openApp}>
              Open ptyra
            </button>
          </>
        ) : refused ? (
          <span>{status.message ?? "attach refused"}</span>
        ) : status.server === "running" ? (
          <span>ptyra is running</span>
        ) : (
          <span>connecting</span>
        )}
        {openError ? <span className="orca-ask-error">{openError}</span> : null}
      </div>

      {status.server === "running" ? (
        <>
          <section className="orca-needs" data-testid="needs-you">
            <div className="h">
              <span>Open asks</span>
            </div>
            {asks.length === 0 ? (
              <div className="needs empty">No open asks</div>
            ) : (
              asks.map((ask) => (
                <div key={ask.id} className="orca-ask" data-ask-id={ask.id}>
                  <div className="orca-ask-pane">{ask.pane}</div>
                  <AskBanner ask={ask} onAnswer={answer} />
                  {errors[ask.id] ? <div className="orca-ask-error">{errors[ask.id]}</div> : null}
                </div>
              ))
            )}
          </section>

          <Navigator
            tree={tree}
            shown={shown}
            asks={asks}
            blocks={blocks}
            onShow={(pane) => {
              void source.show?.(pane);
            }}
          />

          <HistoryDrawer source={source} pane={shown} blocks={blocks} />
          {trimmed ? <div className="orca-trimmed">older blocks trimmed</div> : null}
        </>
      ) : null}

      <p className="orca-note">The live terminal is in the ptyra app.</p>
    </div>
  );
}

// Orca puts its theme on <html> as a light or dark class and keeps it current.
// Outside Orca, follow the OS preference once.
function ensureThemeClass(): void {
  const html = document.documentElement;
  if (!html.classList.contains("light") && !html.classList.contains("dark")) {
    const light = window.matchMedia?.("(prefers-color-scheme: light)").matches ?? false;
    html.classList.add(light ? "light" : "dark");
  }
}

const root = typeof document !== "undefined" ? document.getElementById("root") : null;
if (root && !root.dataset.mounted) {
  root.dataset.mounted = "1";
  ensureThemeClass();
  createRoot(root).render(<Panel />);
}
