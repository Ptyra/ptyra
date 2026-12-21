import { useState } from "react";
import { Dialog } from "./Dialog.tsx";

export type Setup = (distro: string | null, install: boolean) => Promise<string[] | null>;

export function WslSetup({ initial, setup, ready, error }: {
  initial: string[];
  setup: Setup;
  ready: () => void;
  error?: string;
}) {
  const [names, setNames] = useState(initial);
  const [selected, setSelected] = useState(initial[0] ?? "");
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState("");
  const [problem, setProblem] = useState(error);
  async function run(name: string | null) {
    if (busy) return;
    setProblem(undefined);
    setBusy(!name ? "Looking for distributions…" : confirm ? "Installing Ptyra…" : "Connecting…");
    try {
      const result = await setup(name, !!name && confirm);
      if (result === null) return ready();
      if (name) {
        setConfirm(true);
      } else {
        setNames(result);
        setSelected(result[0] ?? "");
        setConfirm(false);
      }
    } catch (e) {
      setProblem(String(e));
    } finally {
      setBusy("");
    }
  }
  return (
    <Dialog label="Connect to WSL2" testId="wsl-setup" style={{ width: 420, maxWidth: "90vw", padding: 22, gap: 14 }}
      onCancel={() => { if (!busy) setConfirm(false); }} onSubmit={() => void run(selected || null)}>
      <strong>Connect to WSL2</strong>
      {!names.length ? (
        <p>No WSL2 distribution found. Run <code>wsl --install</code> in an administrator PowerShell window, finish Linux setup, then refresh.</p>
      ) : confirm ? (
        <p>Install or update Ptyra in <strong>{selected}</strong>? This runs apt as root inside this distribution and installs the bundled Debian package and its dependencies.</p>
      ) : (
        <>
          <p>Choose where to run your shells, agents and worktrees. Ptyra will remember this choice.</p>
          <label>Distribution
            <select className="search" value={selected} disabled={!!busy} autoFocus
              onChange={e => setSelected(e.target.value)}>
              {names.map(name => <option key={name}>{name}</option>)}
            </select>
          </label>
        </>
      )}
      {problem && <p role="alert" className="dialog-error">{problem}</p>}
      {busy && <p role="status">{busy}</p>}
      <div className="dialog-actions">
        {confirm ? <button type="button" disabled={!!busy} onClick={() => setConfirm(false)}>Back</button>
          : names.length > 0 && <button type="button" disabled={!!busy} onClick={() => void run(null)}>Refresh</button>}
        <button type="submit" disabled={!!busy}>{confirm ? "Install Ptyra" : selected ? "Connect" : "Refresh"}</button>
      </div>
    </Dialog>
  );
}
