import { useState } from "react";
import type { Block, PtyraSource } from "../source.ts";

function duration(ms: number | null): string {
  if (ms === null) {
    return "";
  }
  if (ms < 1000) {
    return `${ms}ms`;
  }
  return `${(ms / 1000).toFixed(1)}s`;
}

export function HistoryDrawer({
  source,
  pane,
  blocks,
}: {
  source: PtyraSource;
  pane?: string;
  blocks: Block[];
}) {
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<Block[] | null>(null);
  // The `input` block is the prompt being typed: it is not history yet.
  const rows = (found ?? blocks).filter(
    (block) => block.state !== "input" && (!pane || block.pane === pane),
  );

  return (
    <section className="drawer" data-testid="history">
      <div className="h">
        <span>History{pane ? ` · ${pane}` : ""}</span>
        <input
          className="search"
          placeholder="Search history"
          value={query}
          onChange={(event) => {
            const next = event.target.value;
            setQuery(next);
            if (!next) {
              setFound(null);
              return;
            }
            void source.searchBlocks(next).then(setFound);
          }}
        />
      </div>
      <div className="history-rows">
        {rows.map((block) => {
          const failed = block.exit !== null && block.exit !== 0;
          return (
            <div key={block.id} className="row">
              <span className="cmd">{block.command}</span>
              <span className={failed ? "meta err" : "meta"}>
                {block.exit === null ? block.state : `exit ${block.exit}`}
                {block.durationMs !== null ? ` · ${duration(block.durationMs)}` : ""}
                {` · ${block.via}`}
                {block.principal ? ` · ${block.principal}` : ""}
              </span>
            </div>
          );
        })}
      </div>
    </section>
  );
}
