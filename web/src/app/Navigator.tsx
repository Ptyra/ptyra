import type { RenameTarget } from "./RenameDialog.tsx";
import type { Ask, TreeNode } from "../source.ts";
import { stateClass, visibleState } from "./state.ts";
import { displayAgent } from "./tiles.ts";

export function Navigator({
  paneColors,
  onRename,
  tree,
  shown,
  asks,
  failures,
  onShow,
}: {
  paneColors?: ReadonlyMap<string, string>;
  onRename?: (target: RenameTarget) => void;
  tree: TreeNode[];
  shown?: string;
  asks: Ask[];
  failures: string[];
  onShow: (pane: string) => void;
}) {
  // A blocked occupant already has an open ask, counted under asks.
  const panes = tree.flatMap((node) => node.tabs.flatMap((tab) => tab.panes));
  const blocked = panes.filter((pane) => !pane.occupant && pane.agent?.state === "blocked");
  // Needs you names a pane the way the tree above it does.
  const name = (id: string) => {
    const pane = panes.find((item) => item.id === id);
    return pane ? pane.title ?? displayAgent(pane)?.name ?? id : id;
  };
  return (
    <aside className="side tree" data-testid="navigator">
      <div className="h">
        <span>Workspaces</span>
      </div>
      {tree.map((node) => (
        <div key={node.workspace} className="workspace">
          {onRename ? (
            <button type="button" className="workspace-name" title={`Rename workspace ${node.workspace}`}
              onClick={() => onRename({ kind: "workspace", id: node.workspace, title: node.name || node.workspace })}>
              <span>{node.name || node.workspace}</span>
              <svg aria-hidden="true" width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4">
                <path d="M2 14l3.5-.8L14 4.7 11.3 2 2.8 10.5zM9.5 3.8l2.7 2.7" />
              </svg>
            </button>
          ) : <div className="workspace-name">{node.name || node.workspace}</div>}
          {node.tabs
            .filter((tab) => tab.panes.length > 0)
            .map((tab) => (
              <div key={tab.id} className="tab-block">
                <div className="tab-name" title={onRename && "Double-click to rename tab"}
                  onDoubleClick={() => onRename?.({ kind: "tab", id: tab.id, title: tab.title })}>{tab.title}</div>
                {tab.panes.map((pane) => {
                  const agent = displayAgent(pane);
                  const state = visibleState(agent?.state);
                  const ask = asks.some((item) => item.pane === pane.id);
                  return (
                    <button
                      key={pane.id}
                      type="button"
                      className={pane.id === shown ? "pane on" : "pane"}
                      title={onRename && (pane.id + " · Double-click to rename pane")}
                      onDoubleClick={() => onRename?.({ kind: "pane", id: pane.id, title: pane.title ?? pane.id })}
                      onClick={() => onShow(pane.id)}
                    >
                      <span className={`dot ${stateClass(agent?.state)}`} style={{ backgroundColor: paneColors?.get(pane.id) }} />
                      <span className="pane-label">
                        <span className="pane-name">{pane.title ?? agent?.name ?? pane.id}</span>
                        {pane.branch && <span className="git-branch" title={pane.worktree}>{pane.branch}</span>}
                        {agent ? (
                          <span
                            className="agent-state"
                            data-testid={`agent-state-${agent.name}`}
                            data-state={state}
                          >
                            {pane.occupant || state !== "unknown" ? state : ""}
                          </span>
                        ) : null}
                        {pane.labels?.map((label) =>
                          label.url ? (
                            <a key={label.extension} className="pane-ext-label" href={label.url} target="_blank" rel="noreferrer" onClick={(event) => event.stopPropagation()}>
                              {label.text}
                            </a>
                          ) : (
                            <span key={label.extension} className="pane-ext-label">{label.text}</span>
                          ),
                        )}
                      </span>
                      {ask ? <span className="badge">ask</span> : null}
                    </button>
                  );
                })}
              </div>
            ))}
        </div>
      ))}
      <div className="h">
        <span>Needs you</span>
      </div>
      {asks.length === 0 && failures.length === 0 && blocked.length === 0 ? (
        <div className="needs empty">Nothing needs you</div>
      ) : (
        <>
          {blocked.map((pane) => (
            <button
              key={pane.id}
              type="button"
              className="needs"
              data-testid={`needs-${pane.id}`}
              onClick={() => onShow(pane.id)}
            >
              <span className="dot wait" style={{ backgroundColor: paneColors?.get(pane.id) }} />
              {pane.agent?.name} blocked{pane.title ? ` · ${pane.title}` : ""}
            </button>
          ))}
          {asks.map(ask => (
            <button key={ask.id} type="button" className="needs" onClick={() => onShow(ask.pane)}>
              <span className="dot wait" style={{ backgroundColor: paneColors?.get(ask.pane) }} />
              Ask · {name(ask.pane)}
            </button>
          ))}
          {failures.map(pane => (
            <button key={pane} type="button" className="needs" onClick={() => onShow(pane)}>
              <span className="dot fail" style={{ backgroundColor: paneColors?.get(pane) }} />
              Failed block · {name(pane)}
            </button>
          ))}
        </>
      )}
    </aside>
  );
}
