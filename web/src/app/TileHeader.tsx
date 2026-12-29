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
  onPhone,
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
  onPhone?: () => void;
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
      {pane?.from_chat && <small className="from-phone" title="The last message here came from your phone">from phone</small>}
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
      {onPhone && (
        <button type="button" className={"tile-btn phone-open" + (pane?.remote ? " on" : "")}
          aria-label="Chat from phone" aria-pressed={!!pane?.remote} disabled={!!pane?.ssh}
          aria-description={pane?.ssh ? "Chat from your phone is not available for an ssh pane." : undefined}
          title={pane?.ssh ? "Chat from your phone is not available for an ssh pane." : pane?.remote ? "Turn chat from your phone off" : "Turn chat from your phone on"}
          onMouseDown={event => event.preventDefault()} onClick={onPhone}>
          <svg aria-hidden="true" width="8" height="12" viewBox="0 0 8 12" fill="none" stroke="currentColor">
            <rect x="0.75" y="0.75" width="6.5" height="10.5" rx="1.5" /><path d="M3 9h2" />
          </svg>{pane?.remote ? "On" : "Off"}
        </button>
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
