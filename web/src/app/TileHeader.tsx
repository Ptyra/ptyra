import type { RenameTarget } from "./RenameDialog.tsx";
import type { TreePane } from "../source.ts";
import { displayAgent, paneWhere, SPLIT_FULL } from "./tiles.ts";
import { stateClass, visibleState } from "./state.ts";

export function TileHeader({
  onRename,
  pane,
  shown,
  canRight,
  canBelow,
  zoomed,
  onSplit,
  onZoom,
  onClose,
  onTerminalKey,
  onGitHub,
  silentAgent,
}: {
  onRename: (target: RenameTarget) => void;
  pane: TreePane | undefined;
  shown: string;
  canRight: boolean;
  canBelow: boolean;
  zoomed: boolean;
  onSplit: (direction: "right" | "below") => void;
  onZoom: () => void;
  onTerminalKey: (key: string) => void;
  onClose: () => void;
  onGitHub?: () => void;
  /** An agent CLI is running here. Shown only while nothing has reported. */
  silentAgent?: string;
}) {
  const agent = displayAgent(pane);
  const host = paneWhere(pane);
  const state = visibleState(agent?.state);
  return (
    <div className="tile-header" data-testid={`tile-header-${shown}`}>
      <button type="button" className="tile-id" title={"Rename pane " + shown}
        aria-label={"Rename pane " + shown}
        onClick={() => onRename({ kind: "pane", id: shown, title: pane?.title ?? shown })}>
        {pane?.title ?? shown}
      </button>
      {pane?.branch && <span className="git-branch" title={pane.worktree}>{pane.branch}</span>}
      {host ? <span className="tile-host" title={host}>{host}</span> : null}
      {agent ? (
        <span
          className={`agent-state ${stateClass(agent.state)}`}
          data-testid={`tile-agent-${shown}`}
          data-state={state}
        >
          {/* A reported agent is unknown once its question is answered: nothing is worth naming. */}
          {pane?.occupant || state !== "unknown" ? agent.name + " " + state : agent.name}
        </span>
      ) : silentAgent ? (
        <a key={silentAgent} className="agent-state agent-silent" href="https://ptyra.com/docs/agents" target="_blank" rel="noreferrer"
          title={`${silentAgent} has not told ptyra what it is doing, so this pane only shows that it is running. Open the setup page.`}>
          {silentAgent}: no status
        </a>
      ) : null}
      {pane?.labels?.map((label) =>
        label.url ? (
          <a key={label.extension} className="pane-ext-label" href={label.url} target="_blank" rel="noreferrer">
            {label.text}
          </a>
        ) : (
          <span key={label.extension} className="pane-ext-label">{label.text}</span>
        ),
      )}
      <span className="spacer" />
      <button type="button" className="interrupt" aria-label="Interrupt (Ctrl+C)"
        onMouseDown={event => event.preventDefault()} onClick={() => onTerminalKey("\x03")}>Ctrl+C</button>
      <button type="button" className="interrupt" aria-label="Return"
        onMouseDown={event => event.preventDefault()} onClick={() => onTerminalKey("\r")}>Return</button>
      {onGitHub && (
        <button type="button" className="tile-btn github-open" title="Pull request, checks and issues"
          onMouseDown={event => event.preventDefault()} onClick={onGitHub}>GitHub</button>
      )}
      <button
        type="button"
        className="tile-btn"
        title={canRight ? "Split right" : SPLIT_FULL}
        aria-label="Split right"
        disabled={!canRight}
        onClick={() => onSplit("right")}
      >
        <span className="wide">Split </span>right
      </button>
      <button
        type="button"
        className="tile-btn"
        title={canBelow ? "Split down" : SPLIT_FULL}
        aria-label="Split down"
        disabled={!canBelow}
        onClick={() => onSplit("below")}
      >
        <span className="wide">Split </span>down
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
