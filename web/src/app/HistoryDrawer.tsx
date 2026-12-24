import { useEffect, useLayoutEffect, useRef, useState } from "react";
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

function caretCommand(command: string): string {
  let out = "";
  for (const ch of command) {
    const code = ch.codePointAt(0)!;
    if (code < 32) {
      out += `^${String.fromCharCode(code + 64)}`;
    } else if (code === 127) {
      out += "^?";
    } else {
      out += ch;
    }
  }
  return out;
}

export function HistoryDrawer({
  source,
  pane,
  title,
  blocks,
}: {
  source: PtyraSource;
  pane?: string;
  title?: string;
  blocks: Block[];
}) {
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<Block[] | null>(null);
  // The `input` block is the prompt being typed: it is not history yet. A prompt that was
  // aborted before anything started (the shell exited or the server stopped) never ran.
  const neverRan = (block: Block) =>
    block.state === "aborted" && !block.command && block.durationMs === null;
  const rows = (found ?? blocks).filter(
    (block) => block.state !== "input" && !neverRan(block) && (!pane || block.pane === pane),
  );

  // Follow the newest command, unless the user has scrolled up to read older ones.
  const list = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const toNewest = () => {
    if (follow.current && list.current) list.current.scrollTop = list.current.scrollHeight;
  };
  useLayoutEffect(() => {
    follow.current = true;
  }, [pane, query]);
  useLayoutEffect(toNewest);
  useEffect(() => {
    if (!list.current || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(toNewest);
    observer.observe(list.current);
    return () => observer.disconnect();
  }, []);

  return (
    <section className="drawer" data-testid="history">
      <div className="h">
        <span>
          History
          {pane ? (
            <>
              {" · "}
              <span className="id" title={pane}>{title ?? pane}</span>
            </>
          ) : null}
        </span>
        <input
          className="search"
          placeholder="Search history"
          autoComplete="off"
          autoCorrect="off"
          autoCapitalize="off"
          spellCheck={false}
          value={query}
          onChange={(event) => {
            const next = event.target.value;
            setQuery(next);
            if (!next) {
              setFound(null);
              return;
            }
            void source.searchBlocks(pane ?? "", next).then(setFound);
          }}
        />
      </div>
      <div
        className="history-rows"
        ref={list}
        onScroll={({ currentTarget: node }) => {
          follow.current = node.scrollHeight - node.scrollTop - node.clientHeight < 8;
        }}
      >
        {rows.map((block) => {
          const failed = block.exit !== null && block.exit !== 0;
          return (
            <div key={block.id} className="row">
              {block.command ? (
                <span className="cmd">{caretCommand(block.command)}</span>
              ) : (
                // A block whose command text never arrived: say so, not a blank.
                <span className="cmd none">no command</span>
              )}
              <span className={failed ? "meta err" : "meta"}>
                {block.exit === null ? block.state : `exit ${block.exit}`}
                {block.durationMs !== null ? ` · ${duration(block.durationMs)}` : ""}
                {` · ${block.via}`}
                {block.principal && block.principal !== block.via ? ` · ${block.principal}` : ""}
              </span>
            </div>
          );
        })}
      </div>
    </section>
  );
}
