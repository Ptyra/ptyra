# Agent reports (M44) design

## Why

The user runs Claude Code and Codex in up to four tiles (M42), local or over ssh to Tailscale hosts, and wants each tile to say whether its agent is working, waiting on them, or done. Those agents are started by hand at a prompt, so they are not occupants and never call `occupant.report_state`. PRD principle 3 forbade guessing their state from hooks. The user amended it on 2026-12-19: a hook may report, and the report counts as the agent saying so, when it carries its pane's report token.

## Approaches

1. **OSC on the pane's own terminal, with a per-start token (chosen).** `ptyra report` (or a portable `printf` line) writes `ESC ] 7701 ; token ; name ; state BEL` to `/dev/tty`. One path for local and ssh panes, because the bytes ride the pane's own PTY. The token stops a file someone `cat`s from forging state.
2. **Control socket call from the hook.** Works locally through `PTYRA_SOCKET`, but a remote host cannot reach the local socket, so ssh panes would need a second path. Rejected.
3. **Make hook agents occupants.** Occupant names are unique across live occupants and clear when a process exits. A hook is a short process and two tiles both run `claude`. Rejected.

## Decisions

- Token: `PTYRA_REPORT`, fresh random per shell start, env only, left set so the agent inherits it. The ssh bootstrap exports it. Same-user processes can read it, which is inside PRD principle 9.
- Sequence: OSC 7701, fields `token ; name ; state`, BEL or ST, max 256 bytes. Stripped from output before the emulator and `pty_out` whatever the token, across read boundaries, beside the Kitty APC splitter (crates/ptyra/src/kitty.rs is the model).
- States: `working`, `idle`, `blocked`, `done`, `clear`. `name` uses the occupant pattern.
- Pane field: `agent: {name, state} | null`, beside `progress` in the tree, `pane.list`, and `view.frame`. Change is an `occupants` event.
- Clears: `clear`, the shell's next `A`, process exit, pane close.
- No effect on waits, asks, the lease, or focus. Reported `blocked` does not freeze submits.
- Display: the desktop tile header and navigator, and the Orca panel, show occupant state if the pane has an occupant, else the reported agent, else nothing.
- `ptyra report <name> <state>`: silent exit 0 with no token or no tty.
- `ptyra hooks claude|codex`: prints JSON/TOML for the user to paste. ptyra never edits agent settings.
  - Claude Code: `UserPromptSubmit`, `PreToolUse` and `PostToolUse` -> working, `PermissionRequest` and `Notification` matched to `permission_prompt,elicitation_dialog,elicitation_url_dialog` -> blocked (not `idle_prompt`), `Stop` -> done, `SessionEnd` -> clear.
  - Codex: its hook events where present (the builder reads the current Codex docs), and at least `notify` on turn complete -> done.

## Order

1. Server: token, splitter, `agent` field, clears, `ptyra report`, `ptyra hooks`, tests/agent_report.rs. Can run beside M42.
2. Display: desk-core and web read `agent`; Orca worker carries it. After M42 Task 4 lands the tile header.
3. Real run: Claude Code in a scratch pane with the printed hooks, screenshots.

## Left to the builder

Where the splitter lives, the token format (hex is fine), and the exact Codex mapping.
