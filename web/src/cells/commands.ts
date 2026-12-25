import type { Block } from "../source.ts";

/** What ran: the shell's own line when it reported one, since Tab, an arrow, or typing ahead leaves the typed text partial. */
const line = (block: Block) => block.reported || block.command;

/** Commands that ran, newest first, once each. */
export function pastCommands(blocks: Block[]): string[] {
  const ran = blocks
    // 127: the shell found no such program, so it is a typing mistake. A leading space asks shells not to remember.
    .filter((block) => ["running", "finished", "aborted"].includes(block.state) && block.exit !== 127
      && !block.command.startsWith(" ") && /^[^\s\p{Cc}][^\p{Cc}]*$/u.test(line(block)))
    .sort((a, b) => Number(b.id) - Number(a.id));
  return [...new Set(ran.map((block) => line(block).trimEnd()))];
}

/** Up to six past commands for what is typed: those starting with it, then those containing it. */
export function matchCommands(commands: string[], typed: string): string[] {
  const query = typed.toLowerCase();
  if (query.trim().length < 2) {
    return [];
  }
  const hits = commands.filter((command) => command !== typed.trimEnd() && command.toLowerCase().includes(query));
  const starts = (command: string) => command.toLowerCase().startsWith(query);
  return [...hits.filter(starts), ...hits.filter((command) => !starts(command))].slice(0, 6);
}
