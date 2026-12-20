import type { Ask, Block, TreeNode } from "../source.ts";
import { stateClass, visibleState } from "./state.ts";
import { displayAgent } from "./tiles.ts";

export function Navigator({
  tree,
  shown,
  asks,
  blocks,
  onShow,
}: {
  tree: TreeNode[];
  shown?: string;
  asks: Ask[];
  blocks: Block[];
  onShow: (pane: string) => void;
}) {
  const failed = blocks.filter((block) => block.exit !== null && block.exit !== 0);
  // A blocked occupant already has an open ask, counted under asks.
  const blocked = tree
    .flatMap((node) => node.tabs.flatMap((tab) => tab.panes))
    .filter((pane) => !pane.occupant && pane.agent?.state === "blocked");
  return (
    <aside className="side tree" data-testid="navigator">
      <div className="h">
        <span>Workspaces</span>
      </div>
      {tree.map((node) => (
        <div key={node.workspace} className="workspace">
          <div className="workspace-name">{node.workspace}</div>
          {node.tabs
            .filter((tab) => tab.panes.length > 0)
            .map((tab) => (
              <div key={tab.id} className="tab-block">
                <div className="tab-name">{tab.title}</div>
                {tab.panes.map((pane) => {
                  const agent = displayAgent(pane);
                  const state = visibleState(agent?.state);
                  const ask = asks.some((item) => item.pane === pane.id);
                  return (
                    <button
                      key={pane.id}
                      type="button"
                      className={pane.id === shown ? "pane on" : "pane"}
                      onClick={() => onShow(pane.id)}
                    >
                      <span className={`dot ${stateClass(agent?.state)}`} />
                      <span className="pane-label">
                        {agent?.name ?? pane.id}
                        {agent ? (
                          <span
                            className="agent-state"
                            data-testid={`agent-state-${agent.name}`}
                            data-state={state}
                          >
                            {state}
                          </span>
                        ) : null}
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
      {asks.length === 0 && failed.length === 0 && blocked.length === 0 ? (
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
              <span className="dot wait" />
              {pane.agent?.name} blocked · {pane.id}
            </button>
          ))}
          {asks.length > 0 ? (
            <div className="needs">
              <span className="dot wait" />
              {asks.length} {asks.length === 1 ? "ask" : "asks"}
            </div>
          ) : null}
          {failed.length > 0 ? (
            <div className="needs">
              <span className="dot fail" />
              {failed.length} failed {failed.length === 1 ? "block" : "blocks"}
            </div>
          ) : null}
        </>
      )}
    </aside>
  );
}
