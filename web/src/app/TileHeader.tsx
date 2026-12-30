import { useRef, useState } from "react";
import type { RenameTarget } from "./RenameDialog.tsx";
import type { TreePane } from "../source.ts";
import { displayAgent, paneWhere, SPLIT_FULL } from "./tiles.ts";
import { stateClass, visibleState } from "./state.ts";
import { CopyReply } from "./CopyReply.tsx";
import { ChatMenu, type ChatChoice } from "./ChatMenu.tsx";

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
  getReply,
  onPhone,
  chats,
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
  getReply?: () => Promise<string>;
  onPhone?: (to: string | null) => void;
  chats?: ChatChoice[];
  /** An agent CLI is running here. Shown only while nothing has reported. */
  silentAgent?: string;
}) {
  const agent = displayAgent(pane);
  const host = paneWhere(pane);
  const state = visibleState(agent?.state);
  const [menu, setMenu] = useState(false);
  const phone = useRef<HTMLButtonElement>(null);
  const chosen = pane?.remote ? chats?.find(chat => chat.to === pane.remote) : undefined;
  const gone = !!pane?.remote && !chosen;
  const many = (chats?.length ?? 0) > 1;
  const does = pane?.ssh ? "Chat from your phone is not available for an ssh pane."
    : (gone ? "This pane's chat is not connected. " : chosen ? `On in ${chosen.name}. ` : "")
      + (many ? "Choose a chat for this pane" : pane?.remote ? "Turn chat from your phone off" : "Turn chat from your phone on");
  const label = gone ? "not connected" : chosen?.name ?? "Off";
  const pick = (to: string | null) => {
    setMenu(false);
    onPhone?.(to);
  };
  const press = () => {
    if (!many && pane?.remote) {
      onPhone?.(null);
      return;
    }
    if (!many) {
      onPhone?.(chats?.[0]?.to ?? null);
      return;
    }
    setMenu(open => !open);
  };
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
      {pane?.reply && getReply && <CopyReply key={shown} text={getReply} />}
      {onGitHub && (
        <button type="button" className="tile-btn github-open" title="Pull request, checks and issues"
          onMouseDown={event => event.preventDefault()} onClick={onGitHub}>GitHub</button>
      )}
      {onPhone && chats && (chats.length > 0 || pane?.remote) && (
        <span className="phone-wrap">
          <button ref={phone} type="button" className={"tile-btn phone-open" + (pane?.remote ? " on" : "")}
            aria-label="Chat from phone" aria-pressed={!!pane?.remote} disabled={!!pane?.ssh}
            aria-haspopup={many ? "menu" : undefined} aria-expanded={many ? menu : undefined}
            aria-description={does} title={does}
            onMouseDown={event => event.preventDefault()} onClick={press}
            onKeyDown={event => {
              if (many && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
                event.preventDefault();
                setMenu(true);
              }
              if (event.key === "Escape" && menu) {
                event.preventDefault();
                setMenu(false);
              }
            }}>
            <svg aria-hidden="true" width="8" height="12" viewBox="0 0 8 12" fill="none" stroke="currentColor">
              <rect x="0.75" y="0.75" width="6.5" height="10.5" rx="1.5" /><path d="M3 9h2" />
            </svg><span className="phone-chat">{label}</span>{many ? " ▾" : ""}
          </button>
          {menu && many && <ChatMenu chats={chats} current={pane?.remote} anchor={phone.current} onPick={pick} onClose={() => setMenu(false)} />}
        </span>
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
