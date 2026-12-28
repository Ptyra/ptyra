import { useState, type ReactNode } from "react";
import { Dialog } from "./Dialog.tsx";

export function QuitDialog({ quit, panes, runningIn, close }: {
  quit: (stop: boolean | null) => Promise<void>; panes: { id: string }[];
  runningIn: (pane: { id: string }) => ReactNode; close: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const leave = async (stop: boolean) => {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      await quit(stop);
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };
  const cancel = () => {
    if (busy) return;
    void quit(null);
    close();
  };
  return <Dialog label="Quit ptyra?" testId="quit" onCancel={cancel} onSubmit={() => void leave(false)}>
    <h2>Quit ptyra?</h2>
    <p>{panes.length} {panes.length === 1 ? "shell is" : "shells are"} open. Stop everything ends every program in them. Panes reopen in their directories next time.</p>
    {panes.map(runningIn)}
    {error && <p role="alert" className="dialog-error">{error}</p>}
    <div className="dialog-actions">
      <button type="button" className="btn g" disabled={busy} onClick={cancel}>Cancel</button>
      <button type="button" className="btn g" disabled={busy} onClick={() => void leave(true)}>Stop everything</button>
      <button type="submit" className="btn" autoFocus disabled={busy}>Keep running</button>
    </div>
  </Dialog>;
}
