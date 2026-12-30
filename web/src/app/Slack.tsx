import { useEffect, useRef, useState } from "react";
import type { PtyraSource } from "../source.ts";
import { Dialog } from "./Dialog.tsx";

export const SLACK_PRIVACY = "Replies and commands from this pane will pass through Slack. They can contain code or secrets, and the workspace's owners may be able to read or export them. For a work account, check your employer's rules first.";

export type SlackWorkspace = {
  id: string;
  name: string;
  state: "off" | "pairing" | "connected" | "error";
  bot?: string;
  account?: string;
  code?: string;
  error?: string;
};

export type SlackStatus = { link: string; workspaces: SlackWorkspace[] };

const said = (error: unknown) => {
  const text = error instanceof Error ? error.message : String(error);
  return text === "Unavailable" ? "The Slack extension did not answer. Check that it is running, then try again." : text;
};

export function Slack({ source, stop, forget, close }: {
  source: PtyraSource; stop: () => Promise<void>; forget: (chat: string) => Promise<void>; close: () => void;
}) {
  const [status, setStatus] = useState<SlackStatus>();
  const [adding, setAdding] = useState(false);
  const [appToken, setAppToken] = useState("");
  const [botToken, setBotToken] = useState("");
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [stopped, setStopped] = useState(false);
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => { live.current = false; };
  }, []);

  async function work(label: string, job: () => Promise<void>) {
    if (busy) return;
    setBusy(label);
    setError("");
    setStopped(false);
    try {
      await job();
    } catch (caught) {
      if (live.current) setError(said(caught));
    } finally {
      if (live.current) setBusy("");
    }
  }
  const ask = <T,>(action: "status" | "connect" | "forget", params: Record<string, unknown> = {}) =>
    source.slack!<T>(action, params);

  async function load() {
    const next = await ask<SlackStatus>("status");
    if (live.current) setStatus(next);
  }
  useEffect(() => { void work("Reading Slack…", load); }, [source]);
  const pairing = !!status?.workspaces.some(row => row.state === "pairing");
  useEffect(() => {
    if (!pairing) return;
    const timer = window.setInterval(() => { void load().catch(() => {}); }, 250);
    return () => window.clearInterval(timer);
  }, [source, pairing]);

  const asking = adding || !status?.workspaces.length;
  const ready = appToken.trim() && botToken.trim();
  const connect = () => work("Connecting…", async () => {
    const app = appToken;
    const bot = botToken;
    setAppToken("");
    setBotToken("");
    await ask("connect", { app_token: app, bot_token: bot });
    if (!live.current) return;
    setAdding(false);
    await load();
  });
  const drop = (id: string) => work("Disconnecting…", async () => {
    await forget("slack/" + id);
    await ask("forget", { id });
    await load();
  });
  const halt = () => work("Turning chat off…", async () => {
    await stop();
    if (live.current) setStopped(true);
  });

  return (
    <Dialog label="Slack" testId="slack" onCancel={close} onSubmit={() => { if (asking && ready) void connect(); }}>
      <h2>Slack</h2>
      <div className="telegram-body">
        <p>Replies and commands from panes that are on pass through Slack. They can contain code or secrets, and the workspace's owners may be able to read or export them. For a work account, check your employer's rules first.</p>
        {status?.workspaces.map(row => (
          <div key={row.id} className="slack-workspace">
            <p><strong>{row.name}</strong>{row.bot ? <small> {row.bot}</small> : null}</p>
            {row.state === "pairing" && <>
              <p>Send this code to the bot. It works once and expires after 10 minutes.</p>
              <p className="telegram-code" tabIndex={0}>{row.code}</p>
            </>}
            {row.state === "connected" && <p role="status">Connected as {row.account}.</p>}
            {row.error && <p role="alert" className="dialog-error">{row.error}</p>}
            <button type="button" className="btn g" disabled={!!busy} onClick={() => void drop(row.id)}>Forget</button>
          </div>
        ))}
        {asking && <>
          <ol className="slack-steps">
            <li>Open the link. Slack opens with the app already filled in.</li>
            <li>Pick the workspace, create the app and install it. A company workspace may ask an admin first.</li>
            <li>Under Basic Information, make an app-level token with the connections:write scope.</li>
            <li>Under OAuth &amp; Permissions, copy the bot token. Paste both tokens here.</li>
          </ol>
          {status?.link && <p><a href={status.link} target="_blank" rel="noreferrer">Create the Slack app</a></p>}
          <label>App-level token
            <input className="search" type="password" autoComplete="off" spellCheck={false} autoCapitalize="off" autoFocus
              value={appToken} disabled={!!busy} onChange={e => setAppToken(e.target.value)} />
          </label>
          <label>Bot token
            <input className="search" type="password" autoComplete="off" spellCheck={false} autoCapitalize="off"
              value={botToken} disabled={!!busy} onChange={e => setBotToken(e.target.value)} />
          </label>
        </>}
        {stopped && <p role="status">Chat is off in every pane.</p>}
        {busy && <p role="status">{busy}</p>}
        {error && <p role="alert" className="dialog-error">{error}</p>}
      </div>
      <div className="dialog-actions">
        <button type="button" className="btn g" disabled={!!busy} onClick={() => void halt()}>Stop chat access</button>
        {!!status?.workspaces.length && !asking && (
          <button type="button" className="btn g" disabled={!!busy} onClick={() => setAdding(true)}>Add a workspace</button>
        )}
        <button type="button" className="btn g" autoFocus={!asking} onClick={close}>Close</button>
        {asking && <button type="submit" className="btn" disabled={!!busy || !ready}>Connect</button>}
      </div>
    </Dialog>
  );
}
