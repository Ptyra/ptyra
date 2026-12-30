import { useEffect, useRef, useState } from "react";
import type { PtyraSource } from "../source.ts";
import { Dialog } from "./Dialog.tsx";

export const PRIVACY = "Replies and commands from this pane will pass through Telegram. They can contain code or secrets, and bot chats are not end-to-end encrypted.";

export type TelegramStatus = {
  state: "off" | "pairing" | "connected" | "error";
  bot?: string;
  account?: string;
  code?: string;
  error?: string;
};

const said = (error: unknown) => {
  const text = error instanceof Error ? error.message : String(error);
  return text === "Unavailable" ? "The Telegram extension did not answer. Check that it is running, then try again." : text;
};

export function Telegram({ source, stop, forget: turnOff, close }: {
  source: PtyraSource; stop: () => Promise<void>; forget: () => Promise<void>; close: () => void;
}) {
  const [status, setStatus] = useState<TelegramStatus>();
  const [token, setToken] = useState("");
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
    source.telegram!<T>(action, params);

  async function load() {
    const next = await ask<TelegramStatus>("status");
    if (live.current) setStatus(next);
  }
  useEffect(() => { void work("Reading Telegram…", load); }, [source]);
  useEffect(() => {
    if (status?.state !== "pairing") return;
    const timer = window.setInterval(() => { void load().catch(() => {}); }, 250);
    return () => window.clearInterval(timer);
  }, [source, status?.state]);

  const connect = () => work("Connecting…", async () => {
    const secret = token;
    setToken("");
    const reply = await ask<{ bot: string; code: string }>("connect", { bot_token: secret });
    if (!live.current) return;
    setStatus({ state: "pairing", bot: reply.bot, code: reply.code });
    await load();
  });
  const forget = () => work("Disconnecting…", async () => {
    await turnOff();
    await ask("forget");
    await load();
  });
  const halt = () => work("Turning chat off…", async () => {
    await stop();
    if (live.current) setStopped(true);
  });

  const pairing = status?.state === "pairing";
  const connected = status?.state === "connected";
  const asking = !status || status.state === "off" || status.state === "error";

  return (
    <Dialog label="Telegram" testId="telegram" onCancel={close} onSubmit={() => { if (asking && token.trim()) void connect(); }}>
      <h2>Telegram{status?.bot ? <small>{status.bot}</small> : null}</h2>
      <div className="telegram-body">
        {asking && <p>Paste the token from Telegram's BotFather. It is stored in the Keychain or Secret Service, never in a file or the log.</p>}
        <p>Turn on two-step verification for the Telegram account. Whoever controls that account controls the panes that are on.</p>
        <p>Replies and commands from panes that are on pass through Telegram. They can contain code or secrets, and bot chats are not end-to-end encrypted.</p>
        {asking && (
          <label>Bot token
            <input className="search" type="password" autoComplete="off" spellCheck={false} autoCapitalize="off" autoFocus
              value={token} disabled={!!busy} onChange={e => setToken(e.target.value)} />
          </label>
        )}
        {pairing && <>
          <p>Send this code to the bot. It works once and expires after 10 minutes.</p>
          <p className="telegram-code" tabIndex={0}>{status?.code}</p>
        </>}
        {connected && <p role="status">Connected as {status?.account}.</p>}
        {status?.error && <p role="alert" className="dialog-error">{status.error}</p>}
        {stopped && <p role="status">Chat is off in every pane.</p>}
        {busy && <p role="status">{busy}</p>}
        {error && <p role="alert" className="dialog-error">{error}</p>}
      </div>
      <div className="dialog-actions">
        <button type="button" className="btn g" disabled={!!busy} onClick={() => void halt()}>Stop chat access</button>
        {status && status.state !== "off" && <button type="button" className="btn g" disabled={!!busy} onClick={() => void forget()}>Forget</button>}
        <button type="button" className="btn g" autoFocus={!asking} onClick={close}>Close</button>
        {asking && <button type="submit" className="btn" disabled={!!busy || !token.trim()}>Connect</button>}
      </div>
    </Dialog>
  );
}

export function PrivacyNote({ note = PRIVACY, accept, close }: { note?: string; accept: () => void; close: () => void }) {
  return (
    <Dialog label="Chat from your phone" testId="telegram-privacy" onCancel={close} onSubmit={accept}>
      <h2>Chat from your phone</h2>
      <p>{note}</p>
      <div className="dialog-actions">
        <button type="button" className="btn g" autoFocus onClick={close}>Cancel</button>
        <button type="submit" className="btn">Turn on</button>
      </div>
    </Dialog>
  );
}
