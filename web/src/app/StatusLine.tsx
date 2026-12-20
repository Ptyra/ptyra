import type { Status } from "../source.ts";

export function StatusLine({ status, notice }: { status: Status; notice?: string | null }) {
  const lease = status.lease ? `lease: ${status.lease}` : "lease: free";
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
  const items = [lease, server];
  if (status.message) {
    items.push(status.message);
  }
  return (
    <footer className="status" data-testid="status-line">
      {items.join(" · ")}
      {notice ? <span className="notice"> · {notice}</span> : null}
    </footer>
  );
}
