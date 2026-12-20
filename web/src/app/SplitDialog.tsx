import { useState } from "react";
import { Dialog } from "./Dialog.tsx";

export function SplitDialog({
  direction,
  destinations,
  error,
  onCancel,
  onLocal,
  onRemote,
}: {
  direction: "right" | "below";
  destinations: string[];
  error: string | null;
  onCancel: () => void;
  onLocal: () => void;
  onRemote: (dest: string) => void;
}) {
  const [where, setWhere] = useState<"local" | "remote">("local");
  const [dest, setDest] = useState(destinations[0] ?? "");
  const submit = () => {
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
        <button type="submit" className="btn" autoFocus>
          Split
        </button>
      </div>
    </Dialog>
  );
}
