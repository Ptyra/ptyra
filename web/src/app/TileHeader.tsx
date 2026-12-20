import type { TreePane } from "../source.ts";
import { displayAgent, paneWhere, SPLIT_FULL } from "./tiles.ts";
import { stateClass, visibleState } from "./state.ts";

export function TileHeader({
  pane,
  shown,
  canRight,
  canBelow,
  zoomed,
  onSplit,
  onZoom,
  onClose,
}: {
  pane: TreePane | undefined;
  shown: string;
  canRight: boolean;
  canBelow: boolean;
  zoomed: boolean;
  onSplit: (direction: "right" | "below") => void;
  onZoom: () => void;
  onClose: () => void;
}) {
  const agent = displayAgent(pane);
  const host = paneWhere(pane);
  const state = visibleState(agent?.state);
  return (
    <div className="tile-header" data-testid={`tile-header-${shown}`}>
      <span className="tile-id">{shown}</span>
      {host ? <span className="tile-host">{host}</span> : null}
      {agent ? (
        <span
          className={`agent-state ${stateClass(agent.state)}`}
          data-testid={`tile-agent-${shown}`}
          data-state={state}
        >
          {agent.name} {state}
        </span>
      ) : null}
      <span className="spacer" />
      <button
        type="button"
        className="tile-btn"
        title={canRight ? "Split right" : SPLIT_FULL}
        disabled={!canRight}
        onClick={() => onSplit("right")}
      >
        Split right
      </button>
      <button
        type="button"
        className="tile-btn"
        title={canBelow ? "Split down" : SPLIT_FULL}
        disabled={!canBelow}
        onClick={() => onSplit("below")}
      >
        Split down
      </button>
      <button type="button" className="tile-btn" title={zoomed ? "Unzoom" : "Zoom"} onClick={onZoom}>
        {zoomed ? "Unzoom" : "Zoom"}
      </button>
      <button type="button" className="tile-btn" title="Close pane" onClick={onClose}>
        Close
      </button>
    </div>
  );
}
