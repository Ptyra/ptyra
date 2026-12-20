import { useState } from "react";
import { Dialog } from "./Dialog.tsx";

export function SplitDialog({
  direction, worktree, onWorktree,
  destinations,
  error,
  onCancel,
  onLocal,
  onRemote,
}: {
  worktree: boolean;
  onWorktree: (branch: string) => void;
  direction: "right" | "below";
  destinations: string[];
  error: string | null;
  onCancel: () => void;
  onLocal: () => void;
  onRemote: (dest: string) => void;
}) {
  const [where, setWhere] = useState<"local" | "remote" | "git">(worktree ? "git" : "local");
  const [dest, setDest] = useState(destinations[0] ?? "");
  const [branch, setBranch] = useState("");
  const submit = () => {
    if (where === "git") {
      if (branch.trim()) onWorktree(branch.trim());
      return;
    }
    if (where === "local") {
      onLocal();
      return;
    }
    const next = dest.trim();
    if (next) {
      onRemote(next);
    }
  };
  return (
    <Dialog
      label={direction === "right" ? "Split right" : "Split down"}
      testId="split-dialog"
      onCancel={onCancel}
      onSubmit={submit}
    >
      <p>{direction === "right" ? "Split right" : "Split down"}</p>
      <label>
        <input
          type="radio"
          name="split-where"
          checked={where === "local"}
          onChange={() => setWhere("local")}
        />
        This Mac
      </label>
      <label>
        <input
          type="radio"
          name="split-where"
          checked={where === "remote"}
          onChange={() => setWhere("remote")}
        />
        Another machine
      </label>
      <label>
        <input type="radio" name="split-where" checked={where === "git"} onChange={() => setWhere("git")} />
        Split {direction === "right" ? "right" : "down"} in worktree
      </label>
      {where === "git" && <input className="search" aria-label="Branch name" placeholder="Branch name" autoFocus
        value={branch} onChange={e => setBranch(e.target.value)} />}
      {where === "remote" ? (
        <>
          <input
            className="search"
            data-testid="ssh-destination"
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
            placeholder="user@host"
            autoFocus
            value={dest}
            onChange={(event) => setDest(event.target.value)}
          />
          {destinations.length > 0 ? (
            <div className="recent-dests">
              {destinations.map((item) => (
                <button key={item} type="button" className="btn g" onClick={() => setDest(item)}>
                  {item}
                </button>
              ))}
            </div>
          ) : null}
        </>
      ) : null}
      {error ? (
        <p className="dialog-error" data-testid="split-error">
          {error}
        </p>
      ) : null}
      <div className="dialog-actions">
        <button type="button" className="btn g" onClick={onCancel}>
          Cancel
        </button>
        <button type="submit" className="btn" disabled={where === "git" && !branch.trim()} autoFocus={!worktree}>
          Split
        </button>
      </div>
    </Dialog>
  );
}
