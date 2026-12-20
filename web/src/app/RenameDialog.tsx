import { useState } from "react";
import type { PtyraSource } from "../source.ts";
import { Dialog } from "./Dialog.tsx";

export type RenameTarget = { kind: "workspace" | "tab" | "pane"; id: string; title: string };

export function RenameDialog({ target, source, close }: {
  target: RenameTarget;
  source: PtyraSource;
  close: () => void;
}) {
  const [name, setName] = useState(target.title);
  const [error, setError] = useState(false);
  const [saving, setSaving] = useState(false);
  const label = "Rename " + target.kind;
  async function submit() {
    if (!name.trim() || saving) return;
    setSaving(true);
    try {
      if (!source.rename) throw new Error();
      await source.rename(target.kind, target.id, name.trim());
      close();
    } catch {
      setError(true);
      setSaving(false);
    }
  }
  return (
    <Dialog label={label} testId="rename" onCancel={() => !saving && close()} onSubmit={submit}>
      <h2>{label}</h2>
      <input className="search" aria-label="Name" autoFocus onFocus={e => e.target.select()}
        value={name} onChange={e => setName(e.target.value)} disabled={saving} />
      {error && <p role="alert" className="dialog-error">Could not rename {target.id}. Check the connection and try again.</p>}
      <div className="dialog-actions">
        <button type="button" className="btn g" disabled={saving} onClick={close}>Cancel</button>
        <button type="submit" className="btn" disabled={saving || !name.trim()}>Rename</button>
      </div>
    </Dialog>
  );
}
