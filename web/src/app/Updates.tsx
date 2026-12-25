import { useEffect, useRef, useState, type ReactNode } from "react";
import type { Release, Updates, UpdateStatus } from "../source.ts";
import { Dialog } from "./Dialog.tsx";

type Question = { status: UpdateStatus; release?: Release };
export type Offer = (status: UpdateStatus, release: Release) => void;

export function useUpdates(updates: Updates | undefined, ready: boolean, blocked: boolean) {
  const [pending, setPending] = useState<Question>();
  const [question, show] = useState<Question>();
  const [checked, setChecked] = useState(false);
  const [typing, setTyping] = useState(false);
  const offered = useRef(false);
  const offer: Offer = (status, release) => {
    offered.current = true;
    setPending({ status, release });
  };

  useEffect(() => {
    if (!updates) return;
    let idle: number;
    function key(event: Event) {
      if (!(event.target instanceof Element && event.target.closest(".pane-input"))) return;
      setTyping(true);
      window.clearTimeout(idle);
      idle = window.setTimeout(() => setTyping(false), 3000);
    }
    window.addEventListener("keydown", key, true);
    const timer = window.setTimeout(async () => {
      try {
        const status = await updates.status();
        const release = status.autoCheck && !offered.current && await updates.check();
        if (release) offer(status, release);
      } catch {
        // Only a manual check reports errors.
      } finally {
        setChecked(true);
      }
    }, 3000);
    return () => {
      window.clearTimeout(timer);
      window.clearTimeout(idle);
      window.removeEventListener("keydown", key, true);
    };
  }, [updates]);

  useEffect(() => {
    if (!updates || !ready || !checked || offered.current) return;
    void updates.status().then(status => {
      if (!offered.current && status.canRestart && status.server && status.server !== status.app) {
        offered.current = true;
        setPending({ status });
      }
    }).catch(() => {});
  }, [updates, ready, checked]);

  useEffect(() => {
    if (!pending || !ready || blocked || typing || question) return;
    show(pending);
    setPending(undefined);
  }, [pending, ready, blocked, typing, question]);
  return { question, offer, close: () => show(undefined) };
}

export function UpdateDialog({ updates, question: { status, release }, panes, runningIn, close }: {
  updates: Updates; question: Question; panes: { id: string }[];
  runningIn: (pane: { id: string }) => ReactNode; close: () => void;
}) {
  const [progress, setProgress] = useState("");
  const [error, setError] = useState("");
  const title = release ? `ptyra ${release.version} is available` : "Restart ptyra's server?";
  const later = () => { if (!progress) close(); };
  async function submit() {
    if (progress) return;
    if (release && !status.canInstall) {
      window.open(release.notes, "_blank", "noopener");
      close();
      return;
    }
    setError("");
    setProgress(release ? "Downloading..." : "Restarting...");
    try {
      if (release) await updates.install(release.version, setProgress);
      else await updates.restartServer();
      close();
    } catch (e) {
      setError(String(e));
      setProgress("");
    }
  }
  return <Dialog label={title} testId="update" onCancel={later} onSubmit={submit}>
    <h2>{title}</h2>
    {release ? <a href={release.notes} target="_blank" rel="noreferrer" tabIndex={0}>Release notes</a>
      : <p>The server is still version {status.server}. The app is {status.app}.</p>}
    {release && <p>{status.canInstall ? "Installing restarts ptyra and its server." : "Download opens the release page. Install the package manually."}</p>}
    <p>Restarting the server ends {panes.length} {panes.length === 1 ? "shell" : "shells"}. Panes reopen in their directories.</p>
    {panes.map(runningIn)}
    {progress && <p role="status">{progress}</p>}
    {error && <p role="alert" className="dialog-error">{error}</p>}
    <div className="dialog-actions">
      <button type="button" className="btn g" autoFocus disabled={!!progress} onClick={later}>Later</button>
      <button type="submit" className="btn" disabled={!!progress}>{release ? status.canInstall ? "Install" : "Download" : "Restart"}</button>
    </div>
  </Dialog>;
}

export function UpdateSettings({ updates, onRelease }: { updates: Updates; onRelease?: Offer }) {
  const [status, setStatus] = useState<UpdateStatus>();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  useEffect(() => { void updates.status().then(setStatus, e => setMessage(String(e))); }, [updates]);
  async function run(enabled?: boolean) {
    if (!status) return;
    setBusy(true);
    setMessage("");
    try {
      if (enabled !== undefined) {
        await updates.setAutoCheck(enabled);
        setStatus({ ...status, autoCheck: enabled });
      } else {
        setMessage("Checking...");
        const release = await updates.check();
        setMessage(release ? `ptyra ${release.version} is available. Close Settings to review it.` : "ptyra is up to date.");
        if (release) onRelease?.(status, release);
      }
    } catch (e) {
      setMessage(String(e));
    } finally {
      setBusy(false);
    }
  }
  return <div className="update-settings">
    {status && <>
      <p>App version {status.app}</p>
      <p>Server version {status.server ?? "unknown"}</p>
      <label><input type="checkbox" checked={status.autoCheck} disabled={busy}
        onChange={e => void run(e.target.checked)} />Check for updates when ptyra opens</label>
      <button type="button" className="btn" disabled={busy} onClick={() => void run()}>Check now</button>
    </>}
    <p role="status">{message}</p>
  </div>;
}
