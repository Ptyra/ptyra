import { copyText } from "./CopyReply.tsx";
import { useEffect, useMemo, useState, type CSSProperties } from "react";
import type { Borders, ExtensionRow, PtyraSource } from "../source.ts";
import { Dialog } from "./Dialog.tsx";

const serving = typeof window !== "undefined" && !("__TAURI_INTERNALS__" in window);

// The desktop app rejects with a string.
const said = (caught: unknown) => (caught instanceof Error ? caught.message : String(caught));

export function Extensions({
  source,
  colors,
  close,
  onTelegram,
  onSlack,
}: {
  source: PtyraSource;
  colors: Borders;
  close: () => void;
  onTelegram?: () => void;
  onSlack?: () => void;
}) {
  const profile = colors.profiles[colors.active];
  const [rows, setRows] = useState<ExtensionRow[]>([]);
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const [link, setLink] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Kept apart from `error`, which the next listing clears.
  const [failed, setFailed] = useState<{ name: string; text: string } | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  async function refresh() {
    try {
      const listed = await source.extensions?.();
      setRows(listed?.extensions ?? []);
      setError(null);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : "Could not list extensions");
    }
  }

  useEffect(() => {
    let cursor: number | undefined;
    let stopped = false;
    async function tick() {
      try {
        if (source.extensionEvents) {
          const page = await source.extensionEvents(cursor);
          if (stopped) return;
          const changed = cursor === undefined || (page.events?.length ?? 0) > 0;
          cursor = page.cursor;
          if (page.snapshot?.extensions) setRows(page.snapshot.extensions);
          else if (changed) await refresh();
          setError(null);
          return;
        }
        await refresh();
      } catch (caught) {
        if (!stopped) setError(caught instanceof Error ? caught.message : "Could not list extensions");
      }
    }
    void tick();
    const timer = window.setInterval(() => void tick(), 250);
    return () => {
      stopped = true;
      window.clearInterval(timer);
    };
  }, [source]);

  const shown = useMemo(() => {
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    return rows.filter((row) =>
      words.every((word) => `${row.name} ${row.description} ${row.kind} ${row.state}`.toLowerCase().includes(word)),
    );
  }, [rows, query]);

  async function act(action: "install" | "uninstall" | "enable" | "disable" | "reload", row: ExtensionRow) {
    if ((action === "disable" || action === "uninstall") && serving && row.name === "browser") {
      if (!window.confirm("This page is served by the browser extension. It will disconnect.")) {
        return;
      }
    }
    setFailed(null);
    setBusy(row.name);
    try {
      await source.extension?.(action, row.name);
      await refresh();
    } catch (caught) {
      setFailed({ name: row.name, text: `Could not ${action} ${row.name}: ${said(caught)}` });
    } finally {
      setBusy(null);
    }
  }

  async function openView(row: ExtensionRow) {
    setFailed(null);
    try {
      const started = await source.openExtension?.(row.name);
      setLink(started ?? null);
    } catch (caught) {
      setFailed({ name: row.name, text: `Could not open ${row.name}: ${said(caught)}` });
    }
  }

  const detail = rows.find((row) => row.name === open);

  return (
    <Dialog
      label="Extensions"
      testId="extensions"
      onCancel={close}
      onSubmit={close}
      style={{
        "--border-4": profile.colors[16],
        "--border-5": profile.colors[17],
        "--accent": profile.colors[0],
      } as CSSProperties}
    >
      <h2>Extensions</h2>
      <input
        className="search"
        aria-label="Search extensions"
        placeholder="Search extensions"
        value={query}
        onChange={(event) => setQuery(event.target.value)}
      />
      {error && <p className="dialog-error">{error}</p>}
      <div className="extension-list">
        {shown.length === 0 && !error && <p className="extension-empty">No extensions</p>}
        {shown.map((row) => (
          <div key={row.name} className="extension-row" data-testid={`extension-${row.name}`}>
            <button type="button" className="extension-name" onClick={() => setOpen(open === row.name ? null : row.name)}>
              <strong>{row.name}</strong>
              <span>{row.version}</span>
              <span className="extension-state">{row.state}</span>
            </button>
            <p>{row.description}</p>
            {busy === row.name && <p role="status">Working…</p>}
            {failed?.name === row.name && <p role="alert" className="dialog-error">{failed.text}</p>}
            <div className="dialog-actions">
              {!row.installed && (
                <button type="button" className="btn" disabled={!!busy} onClick={() => void act("install", row)}>Install</button>
              )}
              {row.installed && row.state === "update available" && (
                <button type="button" className="btn" disabled={!!busy} onClick={() => void act("install", row)}>Update</button>
              )}
              {row.installed && !row.enabled && (
                <button type="button" className="btn" disabled={!!busy} onClick={() => void act("enable", row)}>Enable</button>
              )}
              {row.installed && row.enabled && (
                <button type="button" className="btn g" disabled={!!busy} onClick={() => void act("disable", row)}>Disable</button>
              )}
              {row.installed && row.enabled && (
                <button type="button" className="btn g" disabled={!!busy} onClick={() => void act("reload", row)}>Reload</button>
              )}
              {row.installed && (
                <button type="button" className="btn g" disabled={!!busy} onClick={() => void act("uninstall", row)}>Uninstall</button>
              )}
              {row.installed && row.enabled && row.kind === "view" && !serving && (
                <button type="button" className="btn" disabled={!!busy} onClick={() => void openView(row)}>Open</button>
              )}
              {row.name === "telegram" && row.installed && row.enabled && onTelegram && (
                <button type="button" className="btn" onClick={onTelegram}>Set up</button>
              )}
              {row.name === "slack" && row.installed && row.enabled && onSlack && (
                <button type="button" className="btn" onClick={onSlack}>Set up</button>
              )}
            </div>
          </div>
        ))}
      </div>
      {detail && (
        <div className="extension-detail" data-testid="extension-detail">
          <p>Methods: {detail.claimed.length ? detail.claimed.join(", ") : "none claimed"}</p>
          <pre>{detail.log || "No log yet."}</pre>
        </div>
      )}
      {link && (
        <p className="extension-link">
          <a href={link.trim().split(" ").at(-1)}>{link.trim()}</a>
          <button type="button" className="btn" onClick={() => copyText(link.trim().split(" ").at(-1) ?? "")}>
            Copy
          </button>
        </p>
      )}
      <div className="dialog-actions">
        <button type="submit" className="btn">Close</button>
      </div>
    </Dialog>
  );
}
