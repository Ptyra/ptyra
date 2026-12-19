import type { Status } from "../source.ts";

export function StatusLine({ status }: { status: Status }) {
  const lease = status.lease ? `lease: ${status.lease}` : "lease: you";
  const server =
    status.server === "running"
      ? "server running · shells survive closing the app"
      : status.server === "starting"
        ? "server starting"
        : status.server === "down"
          ? "server down"
          : status.server === "refused"
            ? "attach refused"
            : "protocol mismatch";
  return (
    <footer className="status" data-testid="status-line">
      <span>{lease}</span>
      <span>{server}</span>
      {status.message ? <span>{status.message}</span> : null}
    </footer>
  );
}
