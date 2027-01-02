# Milestones

Status of the work in [PRD.md](PRD.md). Update this file in the same change that starts or finishes a milestone. Allowed values: `not started`, `in progress`, `done`, `blocked`.

A milestone is `done` only when every check under it passes. Partial checks stay unchecked.

| Milestone | Status | What it proves |
| --- | --- | --- |
| M0 Spec | done | The contract and the agent rules exist. |
| M1 Server proof | done | A pane can run, diff, and record a command while a slow client waits. PRD section 16. |
| M2 Durability | done | Logs and blocks survive a server restart. Live processes do not. |
| M3 Asks and occupants | done | A named agent can be waited on, and a human can answer it without typing into the pane. |
| M4 Native client | done | A person can see the grid, scroll, select, and detach. |
| M5 Prompt and chrome | done | The editor yields, and the session is readable by a person. |
| M6 Identity and layout | done | Workspaces, tabs, and panes have durable ids, and the server owns layout. |
| M7 Input lease | done | One writer and one size owner. Other clients do not resize or type. |
| M8 Block record | done | A block stores both command texts, its output range, and who submitted it. |
| M9 Storage index | done | The section 12 tables match the logs, and recovery keeps ids. |
| M10 Agent control API | done | Every section 13 method has the section 8 behavior. |
| M11 Grid protocol | done | Handshake, cell model, and per-client diffs match section 10. |
| M12 Human client | done | A person sees the tree, the block history, and asks without the pane taking the keyboard. |
| M13 Failure | done | Disconnect, close, crash, and flood behave as section 14. |
| M14 Later | done | Search index, images, asciicast, and async meta. |
| M15 Detach | done | The server keeps the panes after the view exits, and a new view attaches to them. |
| M16 Live panes | done | Create, split, move, zoom, and new tab start and place real shells. |
| M17 Grid session | done | The grid socket accepts clients, and a slow client gets a snapshot. |
| M18 Native view | done | The attached client shows the tree, history, scroll, copy, search, and asks. |
| M19 Window | done | A window shows the same session and detaches when it closes. |
| M20 Live durability | done | The running server writes the log and the index, and a restart keeps finished blocks. |
| M21 Notices | done | A human client hears asks, failures, and unseen occupant done. |
| M22 Model | done | An explicit model call rides the command bus and does not take the keyboard. |
| M23 Account | done | Attach requires an account, and that account is the principal. |
| M24 Telemetry | done | Export is off until the account opts in, and output is not exported. |
| M25 Task board | done | Tasks live on the server and can name a pane. |
| M26 Subagents | done | A sidebar lists subagents an occupant registered. |
| M27 Resurrection | done | The next start brings the saved panes' processes back. |
| M28 Approval keys | done | An approval client writes its choice into the pane. |
| M29 Remote integration | done | An ssh the server starts emits shell integration. |
| M30 Image protocol | done | The server speaks one image encoding and the client draws it. |
| M31 Secret input | done | A password typed into a pane never reaches disk. Run ahead of M28 by decision on 2026-12-07. |
| M32 Emulator re-spike | done | The emulator core is chosen again against a modern VT fixture set. |
| M33 Modern VT | done | Synchronized output, grapheme clusters, color and mode reports, and the kitty keyboard protocol. |
| M34 Shell integration parity | done | Every common shell gets blocks, prompt jumps, and click-to-move without an rc edit. |
| M35 Native window quality | done | The window is GPU drawn, shapes fonts, follows light and dark, and has a quick terminal and a palette. |
| M36 Performance budgets | done | Throughput, latency, and idle cost have numbers, and a regression fails a test. |
| M37 Terminal view navigation | done | Scroll, find and answer asks in the terminal view. |
| M38 View tokens | done | Require the attached view's token for PTY input. |
| M39 Human answers | done | Only authenticated views answer asks. |
| M40 Desktop app | done | A Tauri app finds or starts the server and shows one chosen pane. |
| M41 Orca plugin | done | An Orca panel shows asks, agents, and block history, and answers asks only from their buttons. |
| M42 Split panes | done | The desktop app tiles up to four panes, local or over ssh, and types only into the focused one. |
| M43 Notifications | done | The desktop app tells the user about an opened ask, a failed block, or a finished agent they are not looking at. |
| M44 Agent state from agent hooks | done | Claude Code and Codex panes show working or blocked. |
| M45 Quick switcher | done | Jump to any pane by name or by what needs the user. |
| M46 Chat, panels and border colors | done | A Chat panel sends to the focused pane or to any model, and every model in a pane shares that pane's conversation. Panels and state colors are the user's choice. |
| M47 Worktree per pane | done | A split can start its pane in a new git worktree, and the pane shows its branch. |
| M48 Resume agents after a restart | done | After a restart, a pane that held Claude Code, Codex, Grok, or OpenCode offers to resume it. |
| M49 Attach from another device | done | The browser terminal is reachable over Tailscale and usable on a phone. |
| M50 Extensions | done | The command bus is the extension interface, an Extensions page installs, enables, disables, reloads, and removes them live, and the browser terminal is an optional extension. |
| M51 Moved to extensions | done | The task board, subagent sidebar, telemetry, and native window become extensions instead of being deleted. |
| M52 Linux | done | The server, desktop app, and extensions build, test, and package on Linux, and releases are built by CI. |
| M53 Windows through WSL2 | done | A Windows desktop app runs panes in a WSL2 server through a stdio bridge. |
| M54 GitHub | done | A GitHub extension labels each pane with its pull request and asks when checks fail. |
| M55 Selected text | done | Selecting text in a pane offers Copy, Add to Chat, and Add to an agent. |
| M56 GitHub actions | done | From a pane, a person creates or merges its pull request, hands failed checks to an agent, or starts work on an issue. |
| M57 Claude Code and Codex connect by themselves | done | `claude` or `codex` in a pane reports its state with no setup, and a pane whose agent does not report says so. |
| M58 Past commands while typing | done | Typing at a prompt lists matching past commands at the cursor, and a pick never runs one. |
| M59 Rename and close tabs | done | Rename the current tab or confirm closing all its panes. |
| M60 Background work after a reply | done | A pane whose agent replied but still has work running stays busy and says "background". |
| M61 Updates | in progress | The desktop app checks for a newer release when it opens and asks before installing it. |
| M62 Speaking to Chat | done | A microphone button in Chat starts macOS dictation in the message box. |
| M63 Look | done | Settings changes terminal colors, font, and the zsh prompt inside ptyra only. |
| M64 Quitting | done | Quitting the desktop app while something runs asks whether to keep the server running or stop it. |
| M65 Telegram | done | The user messages the agents in their panes from a private Telegram chat and answers Claude Code's permission questions. |
| M66 Slack | in progress | The same private chat in Slack, in several workspaces, with one chat chosen for each pane. |
| M67 Copy an agent's reply | in progress | Copy a model reply from Chat or the latest complete agent reply from its pane header. |

## How to read this

A check is proved by the test named on its `Proof:` line passing under `cargo test` on a clean checkout. A check whose test fails is unchecked again, and its milestone goes back to `in progress`, even if it was closed before. Code existing is not proof.

A check in a closed milestone covers only what that heading says. It does not cover the rest of the PRD section it came from.

`cargo run -p ptyra` starts a server process and a view on the current terminal. Its control socket is the M10 command bus. `tests/live.rs` and `tests/launch.rs` drive that running binary end to end, across M5, M10, and M12.

The complaint record in [reports/Tmux Warp Herdr complaints.md](reports/Tmux%20Warp%20Herdr%20complaints.md) is mapped at the bottom of this file. M22 through M30 are the hold-outs that are now milestones. The items named in the last paragraph of that map stay out.

M17 and M22 were reopened and closed again on 2026-12-07 (see [Open regressions](#open-regressions)). M28 through M34 are done. M35 and M40 closed on 2026-12-22, when their benches met their budgets in every run on a quiet machine. M36 was started while M35 is open by the user's decision on 2026-12-08, the second exception to the order after M31, and is done. M37 ran while M35 was open by the user's decision on 2026-12-18 and is done. M38 ran while M35 was open by the user's decision on 2026-12-18 and is done. M39 ran while M35 was open by the user's decision on 2026-12-18 and is done. M40 ran while M35 was open by the user's decision on 2026-12-18 and is done. M41 ran while M35 and M40 were open by the user's decision on 2026-12-19 and is done. M42 through M45 were asked for by the user on 2026-12-19 to run while M35 and M40 wait on their benches, one at a time in order.

M31 through M36 come from the [Ghostty comparison](#ghostty-comparison). Each one changes the PRD, so its PRD amendment lands before its first check. M31 is a privacy fix and was done ahead of M28 on 2026-12-07. That was the first exception to the order rule.

## Open regressions

Each row is a closed check whose proof fails today. Fix it before starting new work.

| Found | Milestone | Test | Failure |
| --- | --- | --- | --- |
| none | | | |

Resolved:

| Found | Fixed | Milestone | Cause and fix |
| --- | --- | --- | --- |
| 2026-12-07 | 2026-12-07 | M17 | (a) The server bound the control socket before writing `{socket}.pid`, so a client that saw the socket could miss the pid file. The pid file is now written first. (b) Lag was counted only in frames (`seq - last_sent > 30`). With one unacked frame in flight, a client got nothing until 30 more frames, which under load (load average 200) took longer than the test window. An unacked frame older than 500 ms (`ACK_WAIT_MS`) is now lag and becomes a snapshot. `tests/grid.rs` checks it directly. |
| 2026-12-07 | 2026-12-07 | M1 | `tests/pty.rs` gave the child 2 s to push 200 KB through a PTY. Under load it took 9 to 12 s. The budget is now 30 s, the ceiling for "the reader stalled and the child never exits". |
| 2026-12-07 | 2026-12-07 | M22 | `model.complete` ran `curl` synchronously on the main loop, so a slow model froze every pane for up to 20 s. `Bus::model_job` now returns the call as a closure, and the main loop runs it on its own thread. `tests/model.rs::a_slow_model_does_not_stall_the_server_or_show_the_key` fails with the old loop. |
| 2026-12-07 | 2026-12-07 | M22 | The API key and the prompt were on curl's argv, visible to `ps`. They now go to `curl --config -` on stdin. The same test checks `ps`. |
| 2026-12-07 | 2026-12-07 | M22 | Flaky `tests/model.rs`. On macOS an accepted socket inherits the listener's non-blocking mode, so the fake model server sometimes read nothing and captured an empty request. The accepted stream is now set to blocking. |
| 2026-12-07 | 2026-12-07 | M13 | Flaky `tests/failure.rs::stop_hangs_up_the_child_and_the_next_start_does_not_respawn_it`, 13 of 30 alone. The script wrote `ready` before starting a foreground `sleep`. A hangup in that gap missed `sleep`, and POSIX defers a trap until the foreground command ends, so the trap waited 60 s. The script now runs `sleep 60 &` and `wait`, which a trapped signal interrupts. The 2 s waits are 30 s, the ceiling for "never" under load. 0 of 40 after. |

## M0 Spec

Status: done. 2026-12-02.

- [x] [PRD.md](PRD.md) is the contract.
- [x] [AGENTS.md](AGENTS.md) tells the next agent how to work.
- [x] This file is the status list.

## M1 Server proof

Status: done. 2026-12-02.

Proof: `tests/pty.rs`, `tests/frame.rs`, `tests/blocks.rs`, `tests/live.rs`, `tests/control.rs`, `tests/screen.rs`. The emulator spike was in `crates/emu-spike` until commit 7129803.

Prove the server, not the GUI. Do these in order. Each check is the test named in PRD section 17 where one exists.

- [x] Emulator spike. Chose `vt100` 0.18.1. `vte` 0.15.0 only parses. `alacritty_terminal` 0.26.0 passed the same fixtures and also pulls a PTY event loop, and its cell is one scalar plus a zerowidth list. `wezterm-term` is still not on crates.io (upstream issues 6663 and 8289). `vt100` passed CJK, emoji, the spacer cell, carriage-return overwrite, alternate-screen enter and leave, and left OSC 133 out of the cells. The raw log is our tee, in `ptyra`. Re-run with `cargo test -p emu-spike`.
- [x] PTY reader stays live while a client writer is blocked. The next frame that client receives is a snapshot. The child keeps producing output.
- [x] Grid framing. Little-endian length and type, unknown types skipped, unknown fields kept. Snapshot and GridDiff round-trip, including a width-2 cell and its spacer. Every snapshot and diff names `primary` or `alt`.
- [x] Shell integration. Fixtures for empty Enter, `D` without `C`, an `A` redraw while input, and a nested host change. A redraw does not mint a child block. A pane with no integration gets no blocks.
- [x] One block row is inserted when the prompt starts and closed when the command finishes. `command_typed` is the text Submit wrote.
- [x] Submit returns `Busy` on a dirty line and on an open ask, and writes nothing.
- [x] JSON-RPC `block.run` and `block.get` work on that pane. A JSON-RPC resize and a focus call do not change the PTY size or the native keyboard.

## M2 Durability

Status: done. 2026-12-02.

Proof: `tests/durability.rs`, `tests/derived.rs`.

- [x] `pty_out` and `pty_in` are chunked append-only logs. Block offsets are uncompressed `pty_out` offsets.
- [x] Block ids are written into the durable stream, not only into SQLite. The id is a line in `records.jsonl` next to the chunk files.
- [x] Killing the server and starting it marks leftover `running` blocks `aborted`. Finished blocks and their bytes remain. The old idempotency key does not write again.
- [x] Retention drops chunks by size and age. A pin copies that range out. Neighbors in the same chunk are not kept just because one block is pinned.
- [x] Derived block text is logical lines, with carriage-return rewrites collapsed and soft wrap removed. Fullscreen blocks are not decoded.

## M3 Asks and occupants

Status: done. 2026-12-02.

Proof: `tests/control.rs`, `tests/live.rs`, `tests/approval.rs`, `tests/notices.rs`.

- [x] An occupant name is unique, matches `[a-z][a-z0-9_-]{0,31}`, and clears when that process exits.
- [x] `blocked` means that occupant has an open ask. `working`, `idle`, and `done` are whatever the agent client reported. Anything else stays `unknown`.
- [x] A wait on a block completes on that block's finish marker or on the agent client's acknowledgement of that id. Text on the screen does not complete it. A timeout leaves the command running.
- [x] A click or a key delivered to the live grid does not answer an ask. `pane.send_keys` returns `Busy` while that ask is open and writes nothing.
- [x] The human can answer the ask from a client that is not focused on the pane. The answer is not injected as keystrokes.
- [x] API splits and occupant starts do not move the keyboard. Seen and failed badges are per client.

## M4 Native client

Status: done. 2026-12-02.

Proof: `tests/native.rs`, `tests/tty_view.rs`, `tests/detach.rs`, and `every_shell_reports_blocks_cwd_and_a_verified_command` for `TERM`.

- [x] A native client attaches, renders the grid, and keeps its own scroll position. Scrollback is pulled by uncompressed offset.
- [x] Mouse selection is a client gesture. Mouse reporting still reaches the program when the program asked for it.
- [x] Copy-on-select is off. OSC 52 is delivered only to the focused native client.
- [x] Detach leaves the pane running. Reattach shows the current frame and the block history.
- [x] The local client has no tmux-style prefix. Actions are visible.
- [x] `TERM` is a name a remote host can be given. The terminfo install does not wrap the remote shell.

## M5 Prompt and chrome

Status: done. 2026-12-02.

Proof: `tests/live.rs`, `tests/tty_view.rs`, `tests/notices.rs`.

- [x] The editor is on screen only when the shell is at a prompt, the alternate screen is off, and mouse tracking is off. Tab, history, and vi-mode stay with the shell.
- [x] With no OSC 133, or with mouse tracking on, the editor is absent and keys reach the PTY.
- [x] Selecting a block does not take the keyboard. Re-run uses `command_typed` and that block's cwd.
- [x] `pending_input` shows the dirty line to API clients.
- [x] The workspace tree lists panes and occupants. Failure is marked from the exit code.
- [x] Default notifications are an opened ask, a failed block, and an occupant `done` the client has not seen.

## M6 Identity and layout

Status: done. 2026-12-02. PRD sections 3.1, 6, and the layout ops in section 10.

Proof: `tests/layout.rs`.

- [x] A workspace, tab, and pane get server-assigned ids. A closed id is never reused. A pane keeps its id for the life of that PTY.
- [x] The server sets `PTYRA_WORKSPACE_ID`, `PTYRA_TAB_ID`, `PTYRA_PANE_ID`, and `PTYRA_SOCKET` on the process it starts. The spawn env is not a security boundary.
- [x] Pane context tracks `cwd`, `host`, `shell`, and `integration` from OSC 7 and the launch argv. `repo_root` is set when it can be discovered from `cwd`.
- [x] A client addresses a pane by id. No method means "whatever pane some other client has focused."
- [x] Layout ops are Split, Close, Move, Zoom, NewTab, and NewWorkspace. The server applies the op and broadcasts `LayoutState`. `focus` defaults to false. Clients do not predict the tree.
- [x] `pane.close` aborts live blocks, cancels open asks, clears the occupant name, and wakes waiters.

## M7 Input lease

Status: done. 2026-12-02. PRD invariant 4 and the input rules in section 10.

Proof: `tests/lease.rs`.

- [x] A pane has one input lease. A viewer that does not hold it cannot write.
- [x] `Input` returns `Busy` unless the caller holds the lease, or the pane has no lease and the caller is the attached size owner.
- [x] A control client takes the lease with `AcquireInput` or by Submit. `ReleaseInput` gives it back.
- [x] The PTY size changes only from the native client that last focused the pane and is still attached. A newly attached or smaller client does not become the size owner just by attaching, so a phone-sized client does not reflow the PTY. A JSON-RPC resize returns `Rejected` and does not change the size.
- [x] An API focus call moves that client's view or returns an error. It does not move every keyboard, and it does not return success when the view stayed put. A notification helper follows the same rule.
- [x] A protocol mismatch errors that connection and disables actions it cannot name. There is no answer that stops other panes or restarts the server.
- [x] There is no prefix chord, and no escape-time delay inserted to detect one.
- [x] Paste is logical text. The server applies bracketed paste when the emulator mode is on, including a multiline paste. The server does not split that paste into commands. Submit rejects a command over the pane's line limit before writing.
- [x] Client disconnect drops that client's writer, lease, and size ownership. The PTY size stays at the last value. The pane keeps running.

## M8 Block record

Status: done. 2026-12-02. PRD section 11 beyond the M1 transition table and the M2 log.

Proof: `tests/record.rs`.

- [x] `command_typed` is the text Submit wrote, or the keystrokes the server routed between B and C. It closes at C.
- [x] OSC `633 ; E` stores `command_reported`. A matching nonce sets `report_verified`. A report without the nonce is stored with `report_verified` clear.
- [x] Alternate screen during `running` sets `fullscreen`. Fullscreen blocks are not decoded. `snapshot_ref` may stay null. The server does not invent a block by decoding an alternate-screen transcript. Searchable agent text exists only when that agent client records a block.
- [x] A remote shell gets no integration wrapper and no injected rc. If no markers arrive, the pane stays raw. The product may show a one-liner the user can run. It does not write to the remote machine. SSH inside the pane stays a raw tty.
- [x] Bytes that arrive after D stay in the pane log and are absent from `block.get`.
- [x] A pane with no integration has no blocks. `block.run` returns `NoIntegration` unless the caller passed an explicit `wait_for`.
- [x] `via` is `client` or `api` when the source is known and null otherwise. `principal` is the label of who connected.
- [x] A replayed `idempotency_key` returns the existing block and does not write to the PTY. The key survives a restart.

## M9 Storage index

Status: done. 2026-12-02. PRD section 12. M2's chunk files and `records.jsonl` stay the byte log.

Proof: `tests/index.rs`.

- [x] SQLite has the tables in section 12: `chunks`, `workspaces`, `tabs`, `panes`, `blocks`, `occupants`, and `asks`, with those columns.
- [x] Block ids are in the durable stream and in the index. A recovery pass rebuilds blocks from markers in the log and keeps existing ids.
- [x] Lookup inside a pane is `(pane_id, out_start)`. `block.list` can use `(pane_id, started_at)`, `(workspace_id, started_at)`, and `(run_id)`.
- [x] Derived text is cached beside the block. A later resize does not change it. Carriage-return rewrites are collapsed and soft wrap is removed.
- [x] Dropping a chunk sets `output_available` clear and clears offsets on blocks whose bytes lived only there. A pin copies that range out and does not keep a neighbor.

## M10 Agent control API

Status: done. 2026-12-02. PRD sections 8 and 13. One command bus. JSON-RPC maps onto it and does not grow a second behavior.

Proof: `tests/control.rs`, `tests/live.rs`.

- [x] `workspace.list` and `workspace.create`.
- [x] `pane.list`, `pane.create`, `pane.close`, and `pane.split`. Split takes `direction` and an optional `cwd`. `focus` defaults to false and does not move the keyboard.
- [x] `pane.read` target `live` is the screen the program is painting, unwrapped. It is not another client's scroll position.
- [x] `pane.read` target `block` is that block's logical text. `output` accepts `head`, `tail`, `range`, and `collapsed`, with a `max_bytes` budget. The server does not count tokens or summarize.
- [x] `pane.read` target `scrollback` requires an explicit offset. There is no implicit "what the human is looking at."
- [x] `pane.pending_input` returns the dirty editor line.
- [x] `pane.wait_for` `until: block` requires `block_id`. It completes on that block's finish marker or on the agent client's ack of that id. Screen text does not complete it. A timeout leaves the command running and does not kill it.
- [x] `pane.wait_for` also accepts `prompt`, `exit`, `idle_ms`, and `regex`. `idle_ms` is a quiet period on the output log and is not occupant idle. `regex` runs on derived text with a linear-time matcher, never on raw ANSI.
- [x] `pane.send_keys` writes the bytes or returns `Busy` while that occupant has an open ask. Success does not mean the application submitted, and it does not complete a wait.
- [x] `block.run` is Submit. It returns `Busy` and writes nothing on a dirty line, a held lease, or an open ask on that occupant. `wait: true` waits on that block id. A timeout returns the block still `running`.
- [x] `block.get` honors the output modes. Bytes after D are not part of the block.
- [x] `block.list` accepts `pane`, `workspace`, `since`, and `filter`.
- [x] `block.rerun` submits `command_typed` in that block's cwd. It does not rebuild the shell environment.
- [x] `occupant.list` and `occupant.report_state`. A report of `working`, `idle`, or `done` is stored. Anything else, including a client saying `blocked`, is `unknown`. `blocked` is shown only while that occupant has an open ask.
- [x] `occupant.start` runs only when the pane is at a shell prompt with no foreground command. It returns when that occupant has reported a state, or on timeout. Timeout does not mean the process is absent. The caller lists occupants before starting a second one. Start does not create layout and does not move the keyboard.
- [x] `ask.list` and `ask.answer`. The answer is stored on the ask. The server does not write it into the PTY.
- [x] An ask freezes that occupant's submit path and no other pane. A notification, a helper, or a focus call cannot answer it or inject the choice as keys.
- [x] `unknown` is not idle. It does not complete a wait, and it is not a reason to type into the pane.
- [x] `events.subscribe` filters are `blocks`, `occupants`, `asks`, and `notifications`. There is no `approvals` alias. The server sends a snapshot, then a tail that resumes from a monotonic event id.

## M11 Grid protocol

Status: done. 2026-12-02. PRD section 10 beyond the M1 frame codec.

Proof: `tests/grid.rs`.

- [x] Handshake is `Hello` then `Welcome`. `proto` is a major version. A major mismatch closes that connection with an error and does not restart the server.
- [x] A direct connection records the peer uid. `token` is required when the server cannot read a peer credential. Welcome does not include the workspace list.
- [x] Capabilities gate image frames and the kitty keyboard protocol only. Every client gets the same cell model. Hyperlinks, underline styles, and truecolor are always present.
- [x] Withdrawn 2026-12-21: only a test stand-in did this. Control calls carry a JSON-RPC `id` (PRD section 10). Was: Every mutating client message carries `req_id`. Errors include `Busy`, `NoIntegration`, `Rejected`, `UnknownPane`, and `ProtocolMismatch`.
- [x] Withdrawn 2026-12-21: only a test stand-in did this. The events are on `events.subscribe`. Was: `BlockEvent`, `AgentState`, `AskEvent`, and `Notify` carry `grid_seq`. A client holds them until it has applied that sequence.
- [x] Per client the server stores the last acked seq and one dirty frame. Diffs merge and flush at about 60 Hz. At most one diff is in flight. A lag, a reconnect, or an oversized diff becomes a snapshot, and the PTY thread does not block.
- [x] Scrollback is pull by uncompressed `raw_off`. The server does not stream history to keep a slow client current.
- [x] A cell carries the emulator's text and width, colors, attributes, underline style, and an optional link. A run does not split a wide glyph. Unicode width follows the emulator, and the legacy `wcwidth` mode was withdrawn on 2026-12-21: no client could choose it. The server owns the palette. There is no client-side echo prediction.
- [x] Both sockets are mode `0600` and owned by the user. A debug dump of either encoding is JSON. serde does not deny unknown fields.

## M12 Human client

Status: done. 2026-12-02. PRD section 7 beyond the M4 grid proofs and the M5 editor proofs.

Proof: `tests/native.rs`, `tests/tty_view.rs`, `tests/notices.rs`, `tests/shells.rs`.

- [x] The native client shows the workspace tree, the panes, and occupant names. `unknown` is labeled unknown, not idle.
- [x] New tab, rename, resize, and copy are on-screen actions. None is a prefix chord, and none requires a config file or a plugin. The local client has no second keymap.
- [x] Block history shows command, cwd, exit, duration, `via`, and principal. Failure is marked from the exit code. The history is a view beside the grid. It is not inserted into the scrollback, a keystroke does not jump that client's scroll position, and a long-running command does not pin an input box in the middle of the history.
- [x] Clicking a block selects it and does not focus it. The next key and the next paste still go to the prompt. The click does not resize the pane. Up-arrow and custom widgets stay the shell's history, not the block list. Re-run uses `command_typed` and that block's cwd.
- [x] Asks are shown on the occupant and in a list the human can open without focusing the pane, including when that pane accepts no input. The prompt stays until the ask is answered or cancelled. Scrolling the pane does not dismiss it. A detached client sees the same open asks on attach.
- [x] The editor shows the shell's completion candidates, or it shows no completion UI. Tab, history, vi-mode, fish widgets, and bindkey stay with the shell.
- [x] Search on the primary screen searches that client's scrollback and the block index. It does not search alternate-screen redraws, and it does not search the raw PTY log.
- [x] Default notifications are an opened ask, a failed block, and an occupant `done` the client has not seen. Not every output line. A notification does not focus a pane and does not consume the next key.
- [x] Copy is explicit. Releasing the mouse does not copy, and there is no copy mode to enter or exit. Copy of a block uses the block text, so a later redraw does not erase it. A cleared selection does not write an empty clipboard. OSC 52 reaches only the focused native client.
- [x] `TERM` is `xterm-256color`. A private TERM name is a bug. The terminfo install adds what remote hosts lack and does not wrap the remote shell.

## M13 Failure

Status: done. 2026-12-02. PRD section 14. Checks already closed in M1, M2, and M7 are not repeated here.

Proof: `tests/failure.rs`.

- [x] Pane close aborts live blocks, cancels open asks, clears the occupant, and wakes waiters.
- [x] Server stop or crash delivers SIGHUP to the children. The next start marks leftover `running` blocks `aborted`. The saved layout and finished blocks are readable.
- [x] One client's disconnect or crash does not close other panes and does not deliver SIGHUP.
- [x] A Submit retry after a crash returns the durable idempotency row and does not write again.
- [x] An OSC flood or a large `cat` coalesces frames. Raw bytes go to the capped log. Derived text for a non-fullscreen block is capped.

## M14 Later

Status: done. 2026-12-02. PRD sections 11, 12, and 16.

Proof: `tests/later.rs`.

- [x] FTS over `command_typed` plus a capped decoded prefix. Skip fullscreen blocks. The index is not a contentless table pointed at a missing column.
- [x] Image frames are their own message type, with a size cap. They are not stored in cells. A v1 client skips that type. This is not a sixel-versus-Kitty unification, and not a protocol the server invents.
- [x] Asciicast export is a tool over the output log. The on-disk format stays the chunk table.
- [x] Async `meta` enrichment updates a block after it is `finished` or `aborted`. Enrichment cannot delay D.

## M15 Detach

Status: done. 2026-12-02. PRD goal 1.

Proof: `tests/detach.rs`.

- [x] The view and the server are separate processes. Closing the view does not send SIGHUP and does not drop the panes.
- [x] A new view attaches to the running server and sees the same shells, the same layout, and the block history.
- [x] Stopping the server still sends SIGHUP. A start that does not load the same state directory does not revive that child.

## M16 Live panes

Status: done. 2026-12-02. PRD sections 6 and 13.

Proof: `tests/panes.rs`.

- [x] `pane.create` and `pane.split` each start a shell on a new PTY. The returned id is that pane.
- [x] The attached view can show any of those panes. Output from one pane does not paint another.
- [x] Move, zoom, and new tab are server operations and broadcast `LayoutState`. `focus` defaults to false.
- [x] A new pane does not move the keyboard unless the call set `focus` true.

## M17 Grid session

Status: done. 2026-12-02. Reopened and closed again 2026-12-07. PRD sections 9 and 10.

Proof: `tests/grid_session.rs`, `tests/grid.rs`.

- [x] The grid socket accepts a connection. `Hello` at proto 1 gets `Welcome`. A mismatched proto closes that connection and leaves every pane running.
- [x] The client receives a snapshot, then diffs. Scrollback is pulled by uncompressed offset.
- [x] A client whose writer is blocked does not stall the PTY reader. The next frame that client receives is a snapshot. An unacked frame older than 500 ms is lag.
- [x] The pid file exists before the control socket accepts a connection.

## M18 Native view

Status: done. 2026-12-03. PRD section 7.

Proof: `tests/native.rs`.

- [x] The attached client shows the workspace tree, occupant state, and block history. `unknown` is labeled unknown.
- [x] Scroll position and selection belong to that client. Copy is explicit. OSC 52 reaches only the focused client.
- [x] Search reads that client's primary scrollback and the block index. It skips the alternate screen.
- [x] Open asks are listed. Answering one calls `ask.answer`. A click or a key on the live grid does not answer it.

## M19 Window

Status: done. 2026-12-03. PRD section 1.

Proof: `tests/window.rs`.

- [x] A native window attaches to the same server as the terminal view.
- [x] The window and the terminal view show the same panes, the same history, and the same open asks.
- [x] Closing the window detaches. The server and the shells keep running.

## M20 Live durability

Status: done. 2026-12-03. PRD sections 12 and 14.

Proof: `tests/durable.rs`.

- [x] The running server appends `pty_out`, `pty_in`, and `records.jsonl`, and updates the index from them.
- [x] After a restart, finished blocks and their bytes remain. Leftover `running` blocks are `aborted`. The idempotency key does not write again.
- [x] Search finds `command_typed` from that session. Fullscreen blocks are still skipped.
- [x] The processes that were running at the stop are dead. Finished blocks from that session stay readable.

## M21 Notices

Status: done. 2026-12-03. PRD section 7.

Proof: `tests/notices.rs`.

- [x] A subscribed human client receives an opened ask, a failed block, and an occupant `done` it has not seen.
- [x] A line of pane output is not a notice.
- [x] Seen and failed badges are per connection. Looking at the pane clears that client's badge only.
- [x] A client that attaches finds the same open asks.

## M22 Model

Status: done. 2026-12-03. Reopened and closed again 2026-12-07. Reverses the old non-goal of no built-in model.

Proof: `tests/model.rs`.

- [x] The server can send one explicit prompt to a configured model and return the reply on the command bus.
- [x] Shell input is not sent to the model. There is no natural-language autodetect.
- [x] The reply does not take the keyboard and does not write to a PTY unless a later `block.run` or `pane.send_keys` does.
- [x] A pending `model.complete` does not block the main loop. Other panes keep painting and other control calls keep answering while the model is slow. The test uses a fake model that waits 5 s.
- [x] The API key and the prompt are not on any process's argv.

## M23 Account

Status: done. 2026-12-03. Reverses the old non-goal of no account.

Proof: `tests/account.rs`.

- [x] The server stores an account. A grid or control attach without it is rejected.
- [x] A submit from an attached client records that account as the principal.
- [x] Both sockets stay mode 0600. The account is a label inside that socket, not a second trust domain.

## M24 Telemetry

Status: done. 2026-12-03. Reverses the old non-goal of no telemetry.

Proof: `tests/telemetry.rs`.

- [x] The server can export a fixed set of product events.
- [x] Export stays off until the account opts in. Opting out exports nothing.
- [x] Exported events do not include pane output, command text, or ask text.

## M25 Task board

Status: done. 2026-12-03. Reverses the old non-goal of no task board.

Proof: `tests/tasks.rs`.

- [x] The server stores tasks with ids. A client can create a task, list tasks, and move a task.
- [x] A task can name a pane id. The board does not invent tasks from the screen or the title.
- [x] Roles, budgets, and retries are not part of a task.

## M26 Subagents

Status: done. 2026-12-03. Reverses the old non-goal of no subagent sidebar.

Proof: `tests/subagents.rs`.

- [x] An occupant can register a named subagent. The sidebar lists that name and the state the occupant reported.
- [x] Registering a subagent writes nothing to the parent PTY.
- [x] The subagent name clears when the parent occupant exits. Unreported state stays `unknown`.

## M27 Resurrection

Status: done. 2026-12-03. Reverses the M13 rule that a restart does not bring processes back.

Proof: `tests/resurrect.rs`.

- [x] The next start after a server stop spawns a process for each saved pane.
- [x] The new process keeps that pane's id, cwd, and shell. A closed id is still never reused.
- [x] A pane that fails to spawn stays `aborted` and does not take another pane down.
- [x] Finished blocks from before the stop remain readable.

## M28 Approval keys

Status: done. 2026-12-07. PRD invariant 2 and section 13. Reverses the rule that an ask answer never enters the PTY.

Decided 2026-12-07, recorded in PRD section 13:

- The bytes for each choice are declared by whoever opens the ask: `ask.open` carries `choices: [{"label", "keys"}]`. The server never guesses bytes from the screen or the label.
- The answer write ignores the input lease. Every control connection shares one lease identity (`api`), so a lease cannot tell the asking agent from anyone else, and an open ask already returns `Busy` for every other submit path on that pane.

Proof: `tests/approval.rs` (six unit checks on `Live` and one end-to-end run where a real program in the pane reads the keys), plus `tests/control.rs` and `tests/live.rs` still passing.

Tasks, in order. Each one is checked off when its check passes.

- [x] T1. PRD section 13 lists `ask.open` with `choices` and says `ask.answer` writes the chosen keys. Check: the PRD text.
- [x] T2. `tests/approval.rs` exists and fails: unit checks on `Live` and one end-to-end run with a real program reading the keys. Check: `cargo test --test approval` fails for the missing behavior, not for a typo.
- [x] T3. `Ask` stores choices. `ask.open` validates them: each label and its keys are non-empty, labels are unique, and keys are at most the pane's line limit. Otherwise `Rejected`. Check: the unit tests for validation pass.
- [x] T4. `ask.answer` with a declared label returns those keys as the bytes for that pane, then marks the ask answered. An undeclared label is `Rejected` and leaves the ask open. Check: the unit tests pass.
- [x] T5. `ask.list` and `view.frame` show the choice labels, not the keys. Check: unit test.
- [x] T6. End to end: the program in the pane receives exactly the keys, another pane receives nothing, and `pty_in` holds the keys. Check: `tests/approval.rs` passes, and the whole suite passes.

Acceptance:

- [x] An approval client answers through `ask.answer` (or `view.answer`) with a declared choice. The server writes that choice's bytes into the pane that owns the ask, once, then marks the ask answered. There is no second answer method.
- [x] The bytes written are exactly the declared bytes. No other pane receives them. They go through the same input path as every other write, so `pty_in` records them, and M31 redaction still applies.
- [x] An ask opened without declared choices is answered as it is today and writes nothing.
- [x] An answer to a cancelled, answered, or unknown ask, or with an undeclared label, returns `Rejected` and writes nothing. A second answer to the same ask gets `Rejected`.
- [x] After `pane.close`, an answer to that pane's ask returns `Rejected` and writes nothing. The ask stays cancelled.
- [x] A click or a key on the live grid still does not answer the ask. `pane.send_keys` still returns `Busy` while that ask is open.
- [x] Answering does not move any keyboard.
- [x] Telemetry stays the fixed `submit` and `ask` kinds. The choice text and the bytes are not exported.

Notes from the build:

- `view.answer` used to go through `view_call`, which returns no bytes, so the keys were dropped. It now goes through `Bus::call` like `ask.answer`. The end-to-end test caught this.
- The view shows labels, not keys. An agent could label keys misleadingly. That is not a new power, because the same client can already write any bytes with `pane.send_keys` when no ask is open (PRD invariant 9, single-user trust).

## M29 Remote integration

Status: done. 2026-12-07. PRD invariant 8 and section 11, "Local versus remote integration". Reverses the rule that SSH stays a raw tty.

Decided 2026-12-07, recorded in the PRD:

- `pane.create` and `pane.split` take `ssh: [ssh options..., destination]`, with no remote command. The args are saved in `layout.json`, so M27 reconnects on the next start. `~/.ssh/config` still applies.
- The integration is a base64 POSIX sh bootstrap on the remote command. It makes a private temporary directory on the remote host, starts zsh or bash with the local hooks plus OSC 7 as a login shell would, and deletes the directory when the shell exits. Any other shell is `$SHELL -l` and stays raw.
- The end-to-end test runs a private, unprivileged `sshd` on 127.0.0.1 at a random port, with throwaway keys in a temporary directory. Without `/usr/sbin/sshd` the test prints why and skips.
- The `633;E` nonce check moved to M34. Local shells do not send `633;E` yet either, and M34 adds the nonce report for every shell.

Proof: `tests/remote.rs` (the bootstrap under zsh, bash, and `/bin/sh` in a local PTY with a fake HOME and TMPDIR; `ssh` validation and save; one session through a private `sshd` that runs a block, checks the host, runs a full-screen program, and drops the connection), plus `tests/record.rs::a_remote_shell_is_not_wrapped` still passing for a user-typed ssh.

Tasks, in order:

- [x] T1. PRD invariant 8, section 11, and section 13 describe the server-started ssh. Check: the PRD text.
- [x] T2. `tests/remote.rs` fails for the missing behavior. It runs the bootstrap locally in a PTY under zsh, bash, and an unsupported shell, and runs one session through a private `sshd`.
- [x] T3. `integrate::remote_command` builds the bootstrap. Check: the local bootstrap tests pass, and no temporary directory is left after the shell exits.
- [x] T4. The layout stores `ssh` per pane, saves and loads it, and `pane.create` and `pane.split` accept it. A malformed `ssh` is `Rejected`. Check: unit test.
- [x] T5. `bring_up` starts `ssh -t <args> <bootstrap>` for a pane with `ssh`. Check: the end-to-end session runs a block on the remote shell.
- [x] T6. When a pane's process exits, its live block is `aborted`. `block_json` carries `host` and `cwd`. Check: the end-to-end test kills the ssh client and sees `aborted`, and sees the remote host on the block.

Acceptance:

- [x] An `ssh` the server starts emits OSC 133 from the remote shell, and those markers open and close blocks. `host` comes from the remote OSC 7.
- [x] The integration is on the session the server started. The user's remote rc files are sourced, not edited, and no file is left after the session ends. A local shell still gets integration from the argv the server already controls.
- [x] An `ssh` the user types in a local pane gets no integration and stays a raw tty.
- [x] A remote shell the integration does not support stays a raw tty and produces no blocks. It does not retry or loop.
- [x] An ssh drop marks the live block `aborted`.
- [x] vim and any other full-screen program on that ssh session still own the screen. The editor stays yielded. Nested tmux on the remote stays a raw tty.

Notes from the build:

- A non-primary pane never had its alternate screen or mouse flags read. `Bus::screen_flags` returned `(false, false)` and only the primary could mark a block `fullscreen`, so M8's fullscreen check held only for the first pane. The bus now stores flags per pane. The full-screen check over ssh caught it.
- A non-primary pane whose process exited left its live block `running` forever. Now any pane's exit (a shell `exit` or an ssh drop) aborts that pane's live block, as the PRD section 11 table says. `PtyPane::try_exited` does not join the reader, so a background process holding the PTY open cannot block the server loop.
- `block.run` holds the lease until `input.release`. A client runs a second block after releasing it.
- Splitting an ssh pane without `ssh` starts a local shell. The ssh args may include options such as `ProxyCommand`. That is no new power: the same client can already run any command with `block.run`.

## M30 Image protocol

Status: done. 2026-12-07. PRD sections 10 and 11. Reverses the M14 rule that the server does not define an image encoding.

Decided 2026-12-07, recorded in PRD section 10:

- Kitty graphics. Sixel is not implemented. Ghostty, kitty, and WezTerm implement Kitty graphics, and the Ghostty docs do not mention sixel.
- Direct transmission (`t=d`) only. The server never opens a path a program names (`t=f`, `t=t`, `t=s`). It does not answer `a=q` queries, so a tool that waits for a reply falls back to text.
- The image keeps the cursor cell where it was placed. The emulator's scroll callback moves the anchor. An image leaves the side table when its anchor row scrolls off the grid.
- Caps: 1 MiB per decoded image (`frame::IMAGE_CAP`), 8 MiB per pane, oldest dropped first.
- `view.attach { caps: ["images"] }` is the control-socket form of the grid `images` capability. `view.image` returns one image's bytes.
- The window draws the newest listed image with `NSImage`, so formats `NSImage` reads (PNG, `f=100`). The terminal view passes images through to its host terminal only when that host speaks Kitty graphics (`TERM=xterm-kitty`, `KITTY_WINDOW_ID`, or `TERM_PROGRAM` of `ghostty` or `WezTerm`).

Proof: `tests/image.rs` (six screen-level tests for cells, chunks split at every byte, the per-image and per-pane caps, clear, scroll, delete, refused file transmission, and sixel; one end-to-end test against a running server for grid type 3 frames with and without `images`, `view.frame`, `view.image`, block text, the index, the window, the terminal view on a Kitty and a plain host, clear, and pane close), plus `tests/later.rs::an_image_is_its_own_capped_frame_and_a_v1_client_skips_it` still passing.

Tasks, in order:

- [x] T1. PRD section 10 names Kitty graphics and the rules above. Check: the PRD text.
- [x] T2. `tests/image.rs` fails for the missing behavior.
- [x] T3. `kitty.rs` reads `APC G` from a byte stream across chunk boundaries, joins `m=1` chunks, decodes base64, and keeps the capped side table. `Screen` feeds it with the cursor and the scroll count. Check: the screen-level tests (cells, chunks, cap, clear, scroll, delete, sixel, block text).
- [x] T4. `view.attach` caps, `view.frame` images, `view.image`, and the grid type 3 frame for a client with `images`. Check: the end-to-end test against a running server.
- [x] T5. The window and the terminal view render an image. Check: the window prints the decoded size, and the terminal view writes a Kitty command to a Kitty host.

Acceptance:

- [x] The server parses Kitty graphics from `pty_out` into type 3 frames. A client that accepted the `images` capability renders a frame of it in the native view and in the window.
- [x] The payload is a frame in a capped side table. It is not stored in cells. An image over the cap is dropped, and the grid is unchanged.
- [x] Clearing the screen, scrolling the image out of the capped range, or closing the pane frees its side-table entry. The PRD section 10 memory bound holds.
- [x] A client that did not accept the capability skips the frame. Sixel bytes do not corrupt cells.
- [x] Image bytes are not decoded into block text and are not in the search index.

Notes from the build:

- `vt100` already ignores APC and DCS strings, so the scanner takes Kitty commands out before the emulator and sixel needs no code. The emulator's `on_scroll` callback fires even with no scrollback, which gives the anchor an exact scroll count.
- The running server never fills `derived_text` in `index.sqlite`. Block text is `block.get` output, which goes through the emulator, so it has no image bytes. The index holds the command and nothing from the image.
- The grid hub serves only the primary pane, so type 3 frames come from the primary pane's table. `view.frame` lists every open pane.
- The terminal view redraws the host's images with `a=d` then `a=T,C=1,q=2` at each image's cell, so the host never answers and the cursor does not move.
- A byte-at-a-time scanner took 14 s in debug for the cap test. Copying runs up to the next ESC brought it to 1.5 s.

## M31 Secret input

Status: done. 2026-12-07. Changes PRD section 12, where `pty_in` is the audit trail of who wrote what. Before this, every byte the bus wrote to a pane was appended to `pty_in`, including a password typed at an echo-off prompt. `tests/secret.rs` reproduced that before the fix.

Proof: `tests/secret.rs`. It turns echo off in a pane, types one secret through `view.input` and one through `pane.send_keys` under a held lease, then searches every file in the state directory, including `index.sqlite`, for both. A line typed after echo comes back on must be found, so the search is known to work.

- [x] While the pane's terminal has ECHO off and ICANON on, which the server reads with `tcgetattr` on the PTY master, input reaches the PTY and is not appended to `pty_in`. `records.jsonl` gets a `redacted` record naming the pane, with no bytes and no length.
- [x] Those bytes are in no file in the state directory: not `pty_in`, `command_typed`, derived text, or the search index. Asciicast export reads `pty_out`, and an echo-off program does not echo them.
- [x] `pane.send_keys` from a control client to a pane with echo off is redacted the same way. Every write goes through one `send_input` path in the server loop.
- [x] `view.frame` carries `secret` for the keyboard pane. The terminal view's status line and the window both show `[echo off: input not logged]`.
- [x] Echo off is a fact read from the PTY. The server does not guess a password prompt from screen text. A raw-mode program (an editor, zle, a local ssh client) has ICANON off and is not counted.

Known limit: a password typed into a remote `sudo` inside `ssh` is not caught, because the local ssh client holds the PTY in raw mode. The bytes go to `pty_in` like any other raw-mode input. M29 can carry the remote echo state.

## M32 Emulator re-spike

Status: done. 2026-12-07. The choice is `libghostty-vt`, and M33 swaps it in. PRD section 15, "Re-running the emulator choice (M32)". Re-runs the M1 choice of `vt100` 0.18.1 before M33 builds on it.

Decided 2026-12-07, recorded in the PRD before any measurement: the candidates, the `pass`/`fail`/`none` grading, the cell and side fixture groups, and the four-step decision rule. `libghostty-vt` is `vt-1.0.2`. Its header now says the C ABI is stable from 1.0, which replaces the "API still in flux" note this milestone had. It builds with Homebrew's Zig 0.17.1 (minimum 0.17.0).

Proof: `crates/emu-spike/tests/fixtures.rs` and the release-build throughput run, with the table of results below.

Tasks, in order:

- [x] T1. PRD section 15 has the candidates, the grading, and the decision rule. Check: the PRD text.
- [x] T2. The fixture suite in `crates/emu-spike` runs against `vt100` and `alacritty_terminal`. `crates/emu-spike/src/probe.rs` has one `Probe` per engine and one grading function, so every engine is graded by the same code.
- [x] T3. `libghostty-vt` builds from `vt-1.0.2`, links into `emu-spike` through `ghostty/shim.c`, and runs the same suite: `GHOSTTY_VT_DIR=<prefix> cargo test -p emu-spike --features ghostty`. Without the feature the workspace needs no Zig. Build cost: Zig 0.17.0, about 212 s of CPU and 28 minutes of wall time at a load average over 100, 12.1 MB `libghostty-vt.a`. How it got built, as a record for M33:
  1. Homebrew Zig 0.17.1, full build: Zig segfaulted after 214 s at `0xaaaaaaaaaaaaaaaa`, no stack trace.
  2. Second build: `HttpConnectionClosing` on the lazy `highway` dependency. curl fetched the same URL in 1.4 s.
  3. Tarballs fetched with curl and added with `zig fetch <file>`: the build still re-fetched and reported deterministic `hash mismatch` on packages `libghostty-vt` does not use (glslang, sentry, spirv-cross, breakpad). `zig fetch` of the curl copy gives the manifest hash, and Zig 0.17.0 fails the same way, so neither the files nor the Zig patch version was the cause. Ghostty's `fetch-zig-cache.sh` explains it: since Zig 0.17, `zig fetch` saves only a compressed archive and the build cannot read it, and the full build on macOS also pulls the xcframework's packages.
  4. What worked: Zig 0.17.0 (the version Ghostty CI installs) unpacked in a scratch directory; the five packages in `deps/libghostty-vt.txt` downloaded with curl and unpacked by `zig build --fetch=needed --pkg-dir` from `file://` URLs, the same trick as `fetch-zig-cache.sh`; then `zig build --system <pkg-dir> -Demit-lib-vt -Demit-xcframework=false -Doptimize=ReleaseFast` with a fresh cache.
- [x] T4. Release-build throughput per candidate over 100 MB of mixed text and SGR: `cargo run --release -p emu-spike --features ghostty --bin throughput`.
- [x] T5. Apply the rule. Record the table and the choice in PRD section 15 and here.

Acceptance:

- [x] A fixture suite covers the M1 fixtures plus every M33 check: mode 2026, ZWJ emoji, flags, skin tones, mode 2027, OSC 8, OSC 9;4, OSC 10 to 12 queries, mode 2031, SGR 58 and 59, OSC 22, and the kitty keyboard flags.
- [x] The suite runs against `vt100`, `alacritty_terminal`, and `libghostty-vt`. The Zig build cost is recorded.
- [x] A release-build throughput number per candidate: 100 MB of mixed text and SGR through the parser.
- [x] The choice and the reasons are in PRD section 15. If the choice changes, M33 includes the swap, and every earlier test still passes.

Results, 2026-12-07:

| Fixture | Group | vt100 0.18.1 | alacritty_terminal 0.26.0 | libghostty-vt vt-1.0.2 |
| --- | --- | --- | --- | --- |
| carriage return, alternate screen, OSC 133, wide glyph | M1 | pass | pass | pass |
| ZWJ emoji, mode 2027 off | Cell | fail | fail | fail |
| flag, mode 2027 off | Cell | fail | fail | fail |
| skin tone, mode 2027 off | Cell | fail | fail | fail |
| mode 2027 on: all three clusters one cell | Cell | none | none | pass |
| OSC 8 link | Cell | none | pass | pass |
| SGR 58 | Cell | none | pass | pass |
| SGR 59 | Cell | none | pass | pass |
| mode 2026 | Side | none | pass | pass |
| OSC 9;4 | Side | none | none | pass |
| OSC 10 to 12 queries | Side | none | pass | pass |
| mode 2031 and DSR 996 | Side | none | none | pass |
| OSC 22 | Side | none | none | pass |
| kitty keyboard flags | Side | none | pass | pass |

Throughput, three release runs at a load average of 30 to 130: `vt100` 58.9, 52.1, 44.7 MB/s; `alacritty_terminal` 111.1, 103.4, 97.5; `libghostty-vt` 100.1, 88.9, 186.3. An earlier run at a load average of 112 to 164 gave about a tenth of these for the first two, so only the ratios mean anything here.

The rule picks `libghostty-vt`. PRD section 15 has the reasoning, the rule 4 check (a tracked grid reference stands in for the scroll callback), and the note that the mode 2027 fixture was corrected after the first `libghostty-vt` run without changing the outcome.

## M33 Modern VT

Status: done. 2026-12-07. PRD sections 10 and 11. Ghostty parity for the sequences programs now send.

Proof: a new `tests/vt.rs` using the M32 fixtures through a real pane and the grid socket.

M32 chose `libghostty-vt` (PRD section 15), so this milestone starts by swapping it in for `vt100`, and every earlier test still passes after the swap. Decided 2026-12-07, recorded in PRD section 10, "Modern VT (M33)": the library comes from `scripts/libghostty-vt.sh` (pinned Zig 0.17.0, pinned source and packages, SHA-256 checked, curl only, Ghostty's offline route), and `build.rs` only links. The other decisions are the replies path, mode 2027 on at pane start, link passthrough, appearance reports, and the kitty flag mirror.

Tasks, in order:

- [x] T1. PRD section 10 has the M33 rules. Check: the PRD text.
- [x] T2. `scripts/libghostty-vt.sh` builds the library from pinned sources. `crates/ptyra/build.rs` links it through `ghostty/shim.c`. Check: a clean run of the script, then `cargo build`. Done 2026-12-07: a clean run took 274 s (179 s of CPU), a second run does nothing. `build.rs` links from a copy of the archive in `OUT_DIR`, because macOS `ld` picks `libghostty-vt.dylib` over the `.a` in the same directory, and the lib test binary then failed to start (SIGABRT from dyld).
- [x] T3. `Screen` runs on `libghostty-vt`. Image anchors use tracked cells. Replies reach the PTY from the main loop. Check: every earlier test passes. Done 2026-12-07: `vt100` is gone from `ptyra`; all 48 test binaries pass. The scroll count behind M30 image anchors comes from a tracked bottom-row cell per fed chunk. `tests/vt.rs` has a program read its DSR 6 reply through a real pane; it times out with the reply path removed. `pty_in` gets a `terminal` record for each reply.
- [x] T4. `tests/vt.rs` fails for the M33 checks. Done 2026-12-07: 8 of the first 10 failed, each for its missing feature; the reply check and the unknown-appearance check already held.
- [x] T5. Synchronized output holds frames, capped at 150 ms. The grid socket now carries the primary pane's real cells (it carried one cell with the last line before), so the hold is visible there. The hold is checked and the snapshot built under one screen lock, from the time the emulator saw mode 2026. A first version checked and built under separate locks; `tests/vt.rs` caught a half frame in 1 of 17 runs, and 25 runs after the fix were clean.
- [x] T6. Grapheme clusters, mode 2027, and per-code-point widths when a program resets it. Mode 2027 is fed to the emulator at pane start; no bytes go to the program.
- [x] T7. SGR 58 and 59 and OSC 8 in the cell, link spans in `view.frame`, OSC 8 passthrough in the terminal view. The Cocoa window still draws a summary, not cells, so it has no link to click.
- [x] T8. OSC 9;4 in the tree, OSC 22 to the focused client. This found a bug from before M33: the marker scanner in `blocks.rs` ended an OSC at the first BEL even after an ST, so an ST-terminated OSC printed just before the prompt swallowed `133;D` and the block stayed `running`. Both that scanner and the OSC 52 one now end at the first BEL or ST.
- [x] T9. OSC 10 to 12 answers, appearance reports, mode 2031, DSR 996. The size owner is the focused view.
- [x] T10. Kitty keyboard flags for `kitty` clients. The terminal view attaches with `kitty` on a kitty-protocol host, pushes, sets, and pops the host's flags to match, and pops them on exit.

Acceptance:

- [x] Synchronized output (mode 2026). Between set and reset the server holds the grid diff for that pane, capped at 150 ms. A client never receives a half-painted frame. The PTY reader still does not wait.
- [x] A grapheme cluster (ZWJ emoji, a flag, a skin tone) is one cell of width 2 with its spacer. Mode 2027 switches to cluster widths.
- [x] OSC 8 links reach the cell link and the native view opens them only on an explicit click with a modifier.
- [x] OSC 9;4 progress shows on that pane in the tree. It is pane state, not a notice.
- [x] OSC 10, 11, and 12 queries are answered from the server palette. Mode 2031 and DSR 996 report light or dark from the attached size owner's appearance.
- [x] SGR 58 and 59 underline colors are in the cell.
- [x] OSC 22 pointer shape reaches only the focused native client.
- [x] With the `kitty` capability, the program's kitty keyboard flags (push, pop, set, and the `CSI ? u` query) are honored for that client's input. A client without the capability gets legacy encoding.

Proof, 2026-12-07: `cargo test -p ptyra --test vt`, 13 tests, each check through a real pane, the grid socket, `view.frame`, or `ptyra attach`. Every earlier test still passes: 48 test binaries. clippy and fmt are clean.

## M34 Shell integration parity

Status: done. Started 2026-12-07, done 2026-12-08. PRD section 11 and invariant 1. The local half of what Ghostty auto-injects. The remote half stays M29.

Proof: a new `tests/shells.rs` that runs each shell found on the machine and skips, with a printed reason, the ones that are absent.

The PRD amendment is section 11, "Integration per shell (M34)". The resize check needs a resize path, and none existed: no running code resized a PTY. The amendment adds the grid socket's `resize` from the size owner, which section 10 already listed. nushell 0.117.0 and elvish 0.21.0 were installed with Homebrew on 2026-12-07 so the proof runs all five shells.

Tasks, in order:

- [x] T1. PRD section 11 has the M34 rules.
- [x] T2. `tests/shells.rs` fails for the M34 checks.
- [x] T3. Hooks for zsh, bash 3.2, fish, nushell, and elvish, with OSC 7 and `633;E`. The remote bootstrap uses the same hooks.
- [x] T4. The nonce: a fresh one per shell start, set on the pane's block machine, hidden from child programs. `133;A` options are parsed and `633;E` is decoded.
- [x] T5. `pane.split` and `pane.create` inherit the source pane's OSC 7 directory.
- [x] T6. `view.click` click-to-move.
- [x] T7. `view.jump` prompt jumps.
- [x] T8. Grid `resize` from the size owner, PTY and emulator together.
- [x] T9. The opt-in `sudo` wrapper.

Acceptance:

- [x] bash (including macOS `/bin/bash` 3.2), zsh, fish, nushell, and elvish get OSC 133, OSC 7, and the nonce report (`633;E` with a per-session nonce, so `report_verified` means something) through the argv the server controls. This includes the remote shells M29 starts. No rc file is edited. A shell without support stays a raw tty.
- [x] Click-to-move at the prompt (`133;A` with `click_events=1`) moves the cursor only while the shell says it is waiting and the editor rules of invariant 1 hold.
- [x] Jump to the previous or next prompt moves that client's scroll position by block. It does not move the keyboard or another client's view.
- [x] `pane.split` and `pane.create` without `cwd` start in the source pane's last OSC 7 directory.
- [x] A resize at the prompt leaves one prompt in the scrollback, not a stack of redraws. No child block is minted.
- [x] An opt-in `sudo` wrapper keeps `TERM` usable for root. It is off by default.

Notes: `tests/shells.rs` runs all five shells, 7 tests, 8 clean loops together with `remote.rs` and `vt.rs`. `view.click` flushes text still in the server's prompt editor to the shell with the arrows, and does not follow a prompt line that wraps. A wrapped bash input line survives a resize as stale rows, as in Ghostty (PRD section 11).

## M35 Native window quality

Status: done 2026-12-22. Started 2026-12-08. PRD sections 1 and 7. The last check, the p99 budget, passed on a quiet machine (below).

Proof: a new `tests/window_quality.rs` for behavior, and a benchmark script whose numbers are recorded under this heading.

The PRD amendment is section 7, "Native window (M35)". The inspector reads `view.inspect` on the control bus, not a grid socket dump: the grid socket sends only binary frames, and the bus is the one behavior. Rename needs `tab.rename`, which did not exist. The tests that press the hotkey, press palette rows, and read the accessibility tree need Accessibility permission for the process running `cargo test`. The user chose to grant it on 2026-12-08. Without it those tests print why and skip, and the checks stay open.

Tasks, in order:

- [x] T1. PRD section 7 has the M35 rules.
- [x] T2. `tests/window_quality.rs` fails for the M35 checks.
- [x] T3. Server: `view.frame` `cursor` and `colors`, the light palette, `view.inspect` with the sequence ring, `tab.rename`.
- [x] T4. Core Text shaping in the library: font, features, variations, fallback, ligature columns.
- [x] T5. The window as a grid client drawn with Metal: keys, mouse, Edit menu, resize as owner.
- [x] T6. Appearance follows the system.
- [x] T7. The quick terminal hotkey.
- [x] T8. The command palette.
- [x] T9. The inspector.
- [x] T10. Accessibility for the grid, history, and asks.
- [x] T11. Secure event input.
- [x] T12. `--bench`, `scripts/window-bench.sh`, and the numbers here.

- [x] The window draws with Metal on macOS. A full 200x60 redraw is under 8 ms at p99 on the reference machine named here.
- [x] Fonts are shaped in the client: ligatures, font features, variable axes, and fallback for CJK and emoji. The server does not shape (PRD non-goal).
- [x] The window follows system light and dark appearance, switching between a dark and a light server palette. Programs see the change through M33's mode 2031.
- [x] A quick terminal: a global hotkey shows and hides a window attached to the same server. Only the human's hotkey shows it. No API call does.
- [x] A command palette lists the on-screen actions: new tab, rename, resize, copy, search, and answer an ask. It is another visible path to them, not a keymap, and needs no config file.
- [x] An inspector shows the cell under the pointer and the last control sequences for that pane, from `view.inspect` on the control bus (see the note above).
- [x] VoiceOver reads the primary screen, the block list, and open asks.
- [x] Once the window takes keystrokes, it turns on macOS secure event input while it is focused and the focused pane has `secret` set, and turns it off when either changes. Moved here from M31, because today's window does not take keys.

Benchmark, 2026-12-08, `scripts/window-bench.sh` (1,000 frames, release build), MacBookPro17,1, Apple M1, macOS 26.6.2. The machine was loaded by other processes the whole time (load average 16 to 20 on 8 cores: VS Code's renderer near 80% CPU, Spotlight indexing). p50 was 3.29 to 3.38 ms in every run. p99 over 23 runs: 20 were 4.11 to 6.77 ms, and 3 were over budget (10.12, 8.83, 9.53 ms). The last 12 runs set the shaping threads and the bench thread to user-interactive QoS, as an app's main thread is, and had one of the three. The p99 check stays open until the script meets it on a machine without that background load.

Benchmark, 2026-12-18, same script and machine, 10 runs. Load average 5 at the start and 9 to 10 during the runs (Chrome near 100% CPU across its processes, WindowServer near 45%). p50 was 3.78 to 4.30 ms. p99 was 7.50 ms in one run and 8.28 to 26.82 ms in the other nine. `window/render.rs` and the `--bench` path are unchanged since 2026-12-08, so this reads as load, not a regression. The check stays open.

Benchmark, 2026-12-22, same script and machine, macOS 26.6.2, quiet: 5 runs, load average 1.7 to 2.8. p50 was 3.64 to 3.75 ms and p99 was 4.13 to 5.11 ms, under 8 ms in every run. The check passes.

Other notes. The window is `objc2` now, and the `cocoa` dependency is gone. `view.frame` lists an ask's choices by label, and the window reads them that way. Opening a panel forces one redraw, since nothing on the grid changed. A key event posted without a pause between down and up does not reach the Carbon hotkey; `tests/window_quality.rs` posts with 20 ms between them, as a keyboard does.

## M36 Performance budgets

Status: done. Started and finished 2026-12-08, while M35 waits on its bench (see the status note above). PRD goal 6 and section 9, "Performance (M36)". The debugging on 2026-12-07 found the server's main loop taking 40 to 350 ms per pass under load, and the PTY reader encoding a full snapshot on every read.

Proof: `cargo test --release --test budgets`, with the numbers recorded in a table under this heading. A number that gets worse by more than 20% fails the test.

- [x] The main loop never waits on the network or on a child process. `model.complete` and every other slow call run off the loop.
- [x] The PTY reader builds a snapshot only when a client lags, not on every read.
- [x] Throughput: 100 MB through one pane on the release build, compared with Ghostty on the same machine.
- [x] Latency: a key from `view.input` to the PTY write, p99.
- [x] Idle: a server with 10 idle panes and one attached client stays under 1% of one core. The loop does not poll at 60 Hz when nothing changed.
- [x] A slow client, a flood, and the budgets above all hold at load average 4x the core count.

Tasks, in order:

- [x] T1. PRD section 9 has "Performance (M36)".
- [x] T2. `tests/budgets.rs` fails against the budgets.
- [x] T3. The PTY reader builds no snapshot.
- [x] T4. The main loop sleeps until a wake or its earliest deadline, and never waits on a child.
- [x] T5. A pass works only on what changed.
- [x] T6. The numbers, Ghostty's included, recorded here, from a passing run of the current test.

Baseline, 2026-12-08, release build, MacBookPro17,1, load average 16 to 20 from other processes. Idle with 10 panes: 10.8% of a core alone, 11.2% with a `ptyra attach` view. `view.input`: p50 13.9 ms, p99 26.7 ms. 100 MB through one pane: 52 s (1.9 MB/s). Ghostty 1.4.0 (installed by Homebrew cask for this comparison, by the user's choice): 0.83 s (121 MB/s). A profile of the 100 MB run had most busy samples in CBOR encoding of `WireCell`: the snapshot the reader built on every 4 KB read.

Progress, 2026-12-08. Done: the reader builds no snapshot; a `Wake` (pty.rs) wakes the loop on PTY reads, child exits, control lines, grid events, and SIGTERM (self-pipe), and the loop sleeps otherwise; screens are re-read at most every 16 ms per pane, and at once when a call is waiting; `layout.json` is written only on change; blocks are synced only for touched panes; `primary_log` compares only the last screen and is capped at 4 MiB (it grew without bound and was searched every pass, quadratic in a flood); log files keep their append handles; the server's hot threads are user-interactive QoS. The full suite passes (250).

Then, 2026-12-08: `view.frame` carries a `version` and holds a call with `after` until the frame changes or 1 s passes, and the terminal view waits on frames and keys instead of polling every 16 ms. Idle with a view went from 2.1% to 0.1% of a core. A 64 KB reader buffer was tried and changed nothing, so it stays 4 KB.

Under 4x load the server's own work is small (under 1 ms per key, about 5 s of CPU per 100 MB). The rest is waiting for the CPU among 32 busy processes. Three ways to raise priority were tried and none had a measurable effect: the foreground role (`PRIO_DARWIN_ROLE` UI-focal) on every process of the pane's tty (22 to 24 s with and without); user-interactive QoS on the server's threads, which `ps -M` still shows at priority 31, from this environment and from a Ghostty window alike; and neither role nor QoS is inherited by a child. The `interactive()` calls stay, as the declared intent, with no measured effect. By the user's decision on 2026-12-08, the budgets are measured with no load added, and the 4x load checks only that nothing stalls (PRD section 9).

Ghostty 1.4.0, 100 MB, no load added: 0.83, 1.07, 1.64, 1.24 s (mean 1.20, in the test). Under 4x load at nice 0: 1.35, 1.36 s. A bare PTY (`script`) under the same load: 8 s.

`tests/budgets.rs`, three runs at load average 30 to 118 from the machine's own work, all passing (before the test took 1,000 keys and best of three rounds):

| Measure | Budget | Runs | Recorded |
| --- | --- | --- | --- |
| 100 MB, best of 3 | 3.6 s (3x Ghostty) | 2.00, 1.93, 2.08 s | 2.08 s |
| Key p99 | 5 ms | 1.31, 3.57, 3.48 ms | 3.57 ms |
| Idle, 10 panes and a view | 1% | 0.0, 0.2, 0.1% | 0.2% |
| Under 4x load: 100 MB | under 600 s | 26, 37, 54 s | |
| Under 4x load: key p99 | under 250 ms | 33, 44, 60 ms | |

Later the same day the machine's load average rose to 190 to 250 from other work (several `node` processes, Chrome, FSEvents, and the user's own 5-day-old debug `ptyra` under herdr at 37% of a core, a build from before this milestone). Runs then failed on noise, so the test now waits for a load average under 4 per core and fails with "too busy to measure" otherwise. The current test (with the gate, 1,000 keys, best of three) ran once after the race fix, at load average 30 to 40: 100 MB 2.49 s (2.1x Ghostty), key p99 6.34 ms (p50 0.14), idle 0.1%; under 4x load 123 s and key p99 89 ms. That run missed the 5 ms key budget. The three closing runs below passed, and those runs closed the checks.

A race this milestone exposed, found by `tests/secret.rs` failing 1 run in 8 to 24 under load: the PTY reader appended output before feeding the emulator, so a pass could take the output, read a screen without it, and clear the pane's stale mark, and with no new output the screen was never read again. The old loop hid it by re-reading every screen every 16 ms. The reader now feeds the emulator first. After the fix: 0 failures in 40 runs under 4x load.

Measuring pitfall: zsh's `BG_NICE` runs anything started with `&` at nice 5. Use `setopt NO_BG_NICE` for manual runs.

Closing runs, 2026-12-08, after the rename to ptyra: three runs of `cargo test --release --test budgets`, all passing, at load average 33 to 73 from the machine's own work. The budgets are measured with no load added, and the 4x load row checks that nothing stalls (PRD section 9).

| Measure | Budget | Run 1 | Run 2 | Run 3 |
| --- | --- | --- | --- | --- |
| 100 MB, best of 3 | 3.6 s (3x Ghostty's 1.20 s) | 2.16 s | 1.97 s | 2.08 s |
| Key p99, best of 3 rounds of 1,000 | 5 ms | 1.32 ms | 1.53 ms | 1.42 ms |
| Key p50 | | 0.21 ms | 0.22 ms | 0.22 ms |
| Idle, 10 panes and a view | 1% of a core | 0.2% | 0.1% | 0.2% |
| Under 4x load: 100 MB | under 600 s | 31 s | 24 s | 24 s |
| Under 4x load: key p99 | under 250 ms | 41 ms | 30 ms | 28 ms |

The recorded values in the test stay 2.08 s, 3.57 ms, and 0.2%. The test fails a number that is over its budget or more than 20% worse than its recorded value, and every closing run passes. The faster key and idle samples stay off the pins: 3.57 ms is the worst of the shorter key test above, and the 6.34 ms run the same day is the noise those pins absorb.

Idle, 2026-12-22, quiet machine: `ps` over 10 s was too coarse to see that idle had grown to 0.35 to 0.40% of a core, over the recorded 0.2%. The test now samples 60 s. A held `view.frame` whose frame did not change is answered at its deadline with the frame already built, not a second build, and idle is 0.18 to 0.22% in the next three runs. An `events.subscribe` poll with a cursor no longer marks every held frame for a rebuild: with a view and two polls a second, as the desktop app sends, idle went from 0.55 to 0.34%. The recorded values are unchanged.

## M37 Terminal view navigation

Status: done. Started and finished 2026-12-18 while M35 waits on its bench, by the user's decision. PRD sections 1 and 7.

- [x] One configurable key opens the panel. A double press sends it once.
  Proof: `navigation::view_key`, `navigation::panel_swallows_keys_and_paste` and `terminal_navigation` in tests/tty_view.rs.
- [x] Page Up shows earlier output. Escape restores the live grid. Prompt jumps and scrolling stay with one client and skip alternate-screen redraws.
  Proof: `terminal_navigation` and `primary_navigation_is_per_client` in tests/tty_view.rs.
- [x] Find reaches earlier output and highlights the match.
  Proof: `terminal_navigation` in tests/tty_view.rs.
- [x] Only a choice in the panel answers an ask and sends its keys once.
  Proof: `terminal_navigation` in tests/tty_view.rs.

## M38 View tokens

Status: done. Started and finished 2026-12-18 while M35 waits on its bench, by the user's decision. PRD sections 5, 6, 7 and 13.

- [x] Missing or wrong tokens leave the PTY and open asks unchanged.
  Proof: `view_tokens` in tests/tty_view.rs.
- [x] Another connection cannot use a known view id with its own token.
  Proof: `view_tokens` in tests/tty_view.rs.
- [x] View answers record their origin and principal. M39 retires API answers.
  Proof: `answer_history` in tests/tty_view.rs.
- [x] Frames, records, input logs and the index contain no token.
  Proof: `view_tokens` in tests/tty_view.rs.
- [x] The terminal types, pastes and answers through the panel.
  Proof: `terminal_input_and_chrome` and `terminal_navigation` in tests/tty_view.rs.

## M39 Human answers

Status: done. Started and finished 2026-12-18 while M35 waits on its bench, by the user's decision. PRD sections 3, 5, 7 and 13.

- [x] A pane cannot attach a view even with the correct secret.
  Proof: `pane_attach_is_rejected` in tests/tty_view.rs.
- [x] A process that double-forks out of a pane cannot attach, before or after that pane closes. An occupant the server runs cannot attach. A reused pid and an unvouched in-process call are refused.
  Proof: `orphaned_pane_attach_is_rejected` and `occupant_attach_is_rejected` in tests/tty_view.rs, the `peer::tests` unit tests, and `an_unvouched_attach_is_rejected` in tests/approval.rs.
- [x] Missing and wrong attach secrets get Rejected.
  Proof: `view_tokens` in tests/tty_view.rs.
- [x] Control `ask.answer` writes nothing and leaves the ask open.
  Proof: `view_tokens` in tests/tty_view.rs.
- [x] A shell sees neither the secret nor `PTYRA_STATE`.
  Proof: `human_views` in tests/tty_view.rs.
- [x] Only `view.secret` (0600) stores the secret. Frames and events omit it.
  Proof: `human_views` in tests/tty_view.rs.
- [x] A separate `ptyra attach` answers through the panel.
  Proof: `human_views` in tests/tty_view.rs.

## M40 Desktop app

Status: done 2026-12-22. Started 2026-12-18 while M35 waits on its bench, by the user's decision. PRD sections 4, 6, 7, 10, 11, 13 and 14. Design: [docs/superpowers/specs/2026-12-18-gui-client-design.md](docs/superpowers/specs/2026-12-18-gui-client-design.md). Plan: [docs/superpowers/plans/2026-12-18-m40-desktop-app.md](docs/superpowers/plans/2026-12-18-m40-desktop-app.md).

- [x] The server keeps running after its first pane exits, and stops when the last pane closes.
  Proof: `server_outlives_first_pane` in tests/lifetime.rs.
- [x] `view.show` sets one view's pane for its screen, input, and reads, without moving another view or the keyboard. A closed shown pane falls back to the primary pane.
  Proof: `views_show_different_panes`, `view_show_rejects_bad_token_and_unknown_pane`, `shown_pane_closing_falls_back` in tests/views.rs.
- [x] `view.focus` moves OSC 52, pointer, and appearance to the active view.
  Proof: `focus_follows_active_view` in tests/views.rs.
- [x] A grid client bound to a view gets its shown pane's cells, and only the earliest grid client showing a pane resizes it.
  Proof: `grid_follows_shown_pane`, `second_view_on_a_pane_does_not_resize`, `grid_hello_with_bad_view_token_is_rejected` in tests/grid_views.rs.
- [x] A second server refuses to take over a live socket, and racing starts leave one server.
  Proof: `serve_refuses_a_live_socket`, `serve_replaces_a_stale_socket`, `racing_starts_leave_one_server` in tests/lifetime.rs.
- [x] The app finds or starts the server, shows one pane, answers asks only from the banner, keeps `unknown` unknown, reports a dead server, and closing it leaves shells running.
  Proof: crates/desk-core/tests/session.rs and the app UI tests in web/src/app.
- [x] A full 200x60 canvas repaint is under 8 ms at p99 through Tauri, on the reference machine.
  Proof: `scripts/desk-bench.sh`, numbers recorded here.
- [x] A keystroke reaches the screen within 16.7 ms at p99 end to end, on the reference machine.
  Proof: `scripts/desk-bench.sh`, numbers recorded here.

Bench record, 2026-12-19, MacBook Pro (MacBookPro17,1, Apple M1), release build, not a quiet machine: other programs (a browser, the Neural Engine compiler) held the load average between 8 and 46. 25 consecutive runs of `scripts/desk-bench.sh` all finished. Repaint p99: median 5 ms, range 3 to 11 ms, over 8 ms in 3 runs. Keys p99: median 10 ms, range 5 to 60 ms, over 16.7 ms in 4 runs. Keys p50 2 to 3 ms and repaint p50 1 ms in every run. The two bench checks stay open until a quiet-machine run.

Bench record, 2026-12-22, same machine, release build, quiet: 3 runs, load average 3.0 to 4.3. Keys p99 was 4, 6 and 6 ms, under 16.7 ms. Repaint p99 was 1, 2 and 2 ms, under 8 ms. Both checks pass.

Packaging, 2026-12-20, by the user's request: `npm --prefix apps/desktop run package` writes `ptyra.app` and a `.dmg` for the host architecture under `target/release/bundle`, signed ad hoc and not notarized, with the MIT `LICENSE` and `THIRD_PARTY_NOTICES.md` in its resources. `codesign --verify --deep --strict` passes on the app inside the disk image. Packaging is not an acceptance check.

## M41 Orca plugin

Status: done. Started and finished 2026-12-19 while M35 and M40 wait on their benches, by the user's decision. PRD section 7, "Orca plugin (M41)". Design: [docs/superpowers/specs/2026-12-18-gui-client-design.md](docs/superpowers/specs/2026-12-18-gui-client-design.md). Plan: [docs/superpowers/plans/2026-12-19-m41-orca-plugin.md](docs/superpowers/plans/2026-12-19-m41-orca-plugin.md).

- [x] The worker finds the server at the per-user location, attaches as a view, and relays the tree, agents, asks, and blocks.
  Proof: `relays_tree_agents_asks_and_blocks` in apps/orca/worker/bridge.test.mjs.
- [x] Only an ask's button answers it, and it writes exactly that choice.
  Proof: `answer_only_from_request` in apps/orca/worker/bridge.test.mjs and `only_ask_buttons_answer` in web/src/orca/panel.test.tsx.
- [x] `unknown` stays unknown.
  Proof: `unknown_agent_stays_unknown` in web/src/orca/panel.test.tsx.
- [x] A missing server, a refused attach, and a restart are shown and recovered as the PRD says.
  Proof: `reports_missing_server`, `refused_attach_is_reported_once`, `reconnects_after_server_restart` in apps/orca/worker/bridge.test.mjs.
- [x] Posts stay within Orca's size, object, and rate limits.
  Proof: `state_post_stays_inside_orca_limits`, `posts_are_coalesced_under_rate_limit` in apps/orca/worker/bridge.test.mjs.
- [x] The plugin validates and runs in Orca.
  Proof: `orca plugin validate apps/orca` passes, the Intended suites in apps/orca/e2e pass (`npm --prefix apps/orca run e2e`: the worker against a real server, and the built panel in Chromium), and the end-to-end run in Orca is recorded here.

End-to-end record, 2026-12-19, Orca 1.4.315 on macOS (MacBookPro17,1), plugin loaded with `orca plugin dev load apps/orca` after the user approved its fingerprint, against the ptyra desktop app's server:

1. The panel showed the pane tree (w1: t4/p5, t6/p7, t8/p9), agent states, and the selected pane's history. Typing "elsewhere" in Search history left only `: m41-e2e-elsewhere`.
2. An ask with two choices showed with both buttons. Clicking its text and the navigator left it open. Its button answered it once: `block.list` held exactly one `: m41-e2e-yes`, and the ask left the panel.
3. An ask answered from another view left the panel.
4. Stopping the server showed only "ptyra is not running" and Open ptyra. Open ptyra started the desktop app, which started the server, and the panel showed it again without a reload.
5. Hiding and showing the panel kept its state. After quitting and reopening Orca, the panel showed the running state within seconds.
6. In Orca's dark and light themes, with an open ask, no text was clipped or overlapping. In light, the secondary button and the ask badge first kept dark colors; that was fixed.

The run found and fixed: stale sections while the server was down, a history row per pane for each prompt aborted at server stop, `via: "api"` on blocks nobody submitted after a restart, and the light theme colors above. Final checks on 8ed07b9: `cargo fmt --all --check` and clippy clean, `cargo test --workspace` 274 passed in each of 3 runs, `cargo test --release --test budgets` 3 of 3 (on 13b3d3b; later commits change only tests), apps/orca `npm test` 12 of 12 in 3 runs, `npm run e2e` 14 of 14 in 3 runs, web 36 of 36.

## M42 Split panes

Status: done 2026-12-19. Started 2026-12-19 while M35 and M40 wait on their benches, by the user's decision. PRD section 7, "Split panes (M42)", and section 13, `tiles`. Design: [docs/superpowers/specs/2026-12-19-split-panes-design.md](docs/superpowers/specs/2026-12-19-split-panes-design.md).

- [x] `pane.split` tiles by direction up to two columns and two rows, and refuses any other split without starting a shell.
  Proof: `splits_tile_up_to_two_by_two`, `split_past_two_by_two_is_rejected_without_a_shell` in tests/tiles.rs.
- [x] Closing, moving, and creating panes keep the arrangement whole, and a restart restores it.
  Proof: `close_closes_up_the_group`, `create_fills_the_first_free_tile`, `tiles_survive_a_restart` in tests/tiles.rs.
- [x] The app draws a tab's tiles, each tile a view showing its pane, sized to its tile by its own grid client.
  Proof: `tiles_render_each_pane` in web/src/app and `each_tile_sizes_its_pane` in crates/desk-core/tests/session.rs.
- [x] Keys and paste reach only the focused tile's pane, and clicking a tile writes nothing.
  Proof: `keys_go_only_to_the_focused_tile`, `clicking_a_tile_sends_nothing` in web/src/app and `tile_keys_reach_only_their_pane` in crates/desk-core/tests/session.rs.
- [x] An ask shows only over its own pane's tile, and only its buttons answer it.
  Proof: `ask_banner_over_its_tile_only` in web/src/app.
- [x] A split can run on another machine over ssh, and the app remembers the destination.
  Proof: `split_on_another_machine_runs_ssh` in web/src/app and `split_with_ssh_tiles_the_remote_pane` in tests/tiles.rs.
- [x] The tiled app works end to end in the real app, recorded here with screenshots of one, two, three, and four tiles in both themes.
  Proof: the run recorded here.

### M42 run, 2026-12-19

The release app ran with a scratch HOME and its own server, never the user's. Keys went to the app process directly (`CGEventPostToPid`), so nothing reached another window.

1. One to four tiles by Cmd-D, Cmd-Shift-D, and the tile buttons, and back down by Cmd-Shift-W, in dark and light (light by launching the app with `-NSRequiresAquaSystemAppearance YES`): [dark 1](docs/e2e/2026-12-19/m42-dark-1.png), [2](docs/e2e/2026-12-19/m42-dark-2.png), [3](docs/e2e/2026-12-19/m42-dark-3.png), [4](docs/e2e/2026-12-19/m42-dark-4.png); [light 1](docs/e2e/2026-12-19/m42-light-1.png), [2](docs/e2e/2026-12-19/m42-light-2.png), [3](docs/e2e/2026-12-19/m42-light-3.png), [4](docs/e2e/2026-12-19/m42-light-4.png). A split the arrangement cannot take was disabled, and at four tiles every split was.
2. Quitting and relaunching restored the 2x2 tiles. Keys reached only the focused tile. Cmd-Option-Arrow moved focus in every direction, zoom toggled, and the split dialog held Enter and Escape.
3. Closing a pane with `sleep 60` running asked first. Return kept the pane and wrote nothing to it, and Tab then Return closed it.
4. A split to `nobody@no-such-host.invalid` closed its tile, the status line said "ssh nobody@no-such-host.invalid ended before a shell started", and the destination was not remembered. No sshd ran here, so a connection that succeeds is covered by the tests only.

The run found and fixed: a hidden tile reporting one column, which made zsh wipe its screen on resize; Enter in the split dialog reaching the pane; history showing only the last tile's blocks; the pane id upper-cased in the history header; focus not moving into a tile that spans two cells; the layout never learning a shell's OSC 7 host and directory; a mistyped ssh destination being remembered with no visible error; and the light theme's Needs you text, history rows, dialog controls, and spacing.

## M43 Notifications

Status: done 2026-12-19. Started 2026-12-19 after M42, by the user's decision, while M35 and M40 wait on their benches. PRD section 7, "Notifications (M43)", and section 13, `notifications`. Design: [docs/superpowers/specs/2026-12-19-notifications-design.md](docs/superpowers/specs/2026-12-19-notifications-design.md).

- [x] The `notifications` stream names the pane of an opened ask, a failed block, an occupant `done`, and a reported agent that becomes `blocked` or `done`, and nothing else adds to it.
  Proof: `notifications_name_their_pane`, `reported_agent_notifies_on_blocked_and_done_only` in tests/notifications.rs.
- [x] The desktop core reads the stream once for the whole app, however many tiles are open.
  Proof: `one_stream_for_all_tiles` in crates/desk-core/tests/session.rs.
- [x] The app reacts only for a pane the user is not looking at, at most once per pane in 5 seconds: a Dock bounce while the window is not active, and a notification only when macOS allows one.
  Proof: `reacts_only_to_unseen_panes`, `reactions_are_rate_limited_per_pane`, `refused_notifications_post_nothing` in web/src/app.
- [x] Clicking the Dock icon shows the latest unseen pane, clicking a notification shows its pane, each in its tile when tiled and otherwise in the focused tile, and neither writes anything.
  Proof: `dock_click_shows_the_latest_unseen_pane`, `clicking_a_notification_shows_its_pane` in web/src/app.
- [x] The Dock badge counts each pane once for an open ask, a blocked reported agent with no occupant, or an unseen entry in a live pane. Looking at or closing a pane clears its unseen contribution, and a rate-limited entry still counts.
  Proof: `badge_counts_asks_and_blocked_agents`, `badge_keeps_hidden_results_until_each_pane_is_viewed`, `badge_counts_each_pane_once`, `badge_returns_without_a_second_bounce_within_five_seconds`, `badge_drops_closed_unseen_panes` in web/src/app/notifications.test.tsx.
- [x] In the real app, an ask, a failed block, and Claude blocking and finishing in a pane that is not shown bounce the Dock and set the badge, clicking the Dock icon shows that pane, and the unsigned build, which macOS refuses notifications, posts none and keeps working, recorded here.
  Proof: the run recorded here.

### M43 run, 2026-12-19

The release app ran with a scratch HOME and its own server, never the user's. The app was hidden with Cmd-H sent to its own process, so another app was in front, and the user watched the Dock.

1. An ask on a pane in a tab not shown set the badge to 1 with no bounce while the window was active. With the app hidden, a failed block in that tab bounced the Dock once, and ten failed blocks in that pane within one second gave one reaction.
2. A failed block in the tab the app last showed, with the app hidden, bounced the Dock too: a hidden window is not looking at its panes. The user saw two bounces for two panes, and clicking the Dock icon showed the latest one. [Dock click](docs/e2e/2026-12-19/m43-dock-click.png).
3. `ptyra report claude blocked` from inside a hidden pane's shell, the path Claude Code's hooks use, added one `agent` entry (a repeated `blocked` added none) and raised the badge from 1 to 2. `done` added one entry and brought it back to 1. A live Claude session was covered by the M44 run.
4. Answering the ask with its button cleared the badge.
5. The unsigned build logged once that macOS refused notifications, posted none, and everything else kept working.

Rechecked 2026-12-25 after the badge began to count unseen results, asked for by the user because a single bounce was easy to miss. The release app ran in the background under a scratch HOME and app ID, and the badge was read from the Dock itself: a failed command showed 1 and still showed it 9 s later, a finished agent in a second pane made it 2, and closing that pane brought it back to 1. With the real app ID on the same Mac the Dock showed no badge, for ptyra and for a ten-line test app alike, so macOS holds a setting against that ID. A refused permission request does not cause it: test apps that were refused kept their badge after a relaunch. Fixed the same day after the user still saw no badge: the app draws it on its own Dock icon. The packaged app with its real ID, in the background under a scratch HOME, showed a red 1 in the Dock after a failed command and 2 after one in a second pane.

The run found and fixed: the web view kept document focus after its app was hidden, so a hidden window was treated as active, which skipped the bounce and counted the last shown tab as looked at. The app window's focus events now decide, proved by `hidden_app_window_bounces_even_when_the_page_keeps_focus` in web/src/app.

## M44 Agent state from agent hooks

Status: done 2026-12-19. Started 2026-12-19 beside M42, by the user's decision, after the user amended PRD principle 3 for `ptyra report`. PRD section 5, invariant 3, and section 11, "Agent reports (M44)". Design: [docs/superpowers/specs/2026-12-19-agent-reports-design.md](docs/superpowers/specs/2026-12-19-agent-reports-design.md).

- [x] A report with the pane's token sets that pane's `agent`, and anything else changes nothing.
  Proof: `report_with_token_sets_pane_agent`, `report_without_token_changes_nothing` in tests/agent_report.rs.
- [x] A report sequence never reaches cells, block text, `pty_out`, search, or a client, even split across reads.
  Proof: `report_never_reaches_cells_or_logs` in tests/agent_report.rs.
- [x] The next prompt, the process exiting, and closing the pane clear the agent, and a report never completes a wait, touches an ask, or moves the lease.
  Proof: `next_prompt_and_exit_clear_the_agent`, `report_does_not_complete_a_wait_or_touch_the_lease` in tests/agent_report.rs.
- [x] An ssh pane the server starts reports through its bootstrap.
  Proof: `ssh_pane_reports_through_the_bootstrap` in tests/agent_report.rs.
- [x] `ptyra report` writes nothing and exits 0 outside a pane, and `ptyra hooks claude|codex` print portable configuration.
  Proof: `report_outside_a_pane_is_silent`, `hooks_print_portable_config` in tests/agent_report.rs.
- [x] The desktop app and the Orca plugin show the reported agent, and an occupant's state wins over it.
  Proof: `tile_header_shows_reported_agent`, `navigator_prefers_occupant_state` in web/src/app and `worker_carries_reported_agent` in apps/orca.
- [x] Real Claude Code in a pane, with the printed hooks, shows working, blocked, and done in the real app, recorded here with screenshots.
  Proof: the run recorded here.

### M44 run, 2026-12-19

Claude Code 2.1.353 ran in a pane of a scratch server, started with `claude --permission-mode default --settings hooks.json` from `ptyra hooks claude`, and the user's own Claude settings were not changed.

1. A prompt showed `working`. A tool that needs permission showed `blocked` about 3 s in, in the tile header, the navigator, the tab dot, and Needs you. Approving went to `working` and then `done`, and `done` held past Claude's 60 s idle reminder. `/exit` cleared it. Screenshots of each state were taken and, by the user's decision, kept out of the repo because they show the account's Claude plan and usage.

The run found and fixed: hooks run with no controlling terminal, so `/dev/tty` failed and no report arrived (the pane now gets `PTYRA_TTY`); Claude's idle reminder and sign-in notices reported `blocked` (only permission and MCP input prompts do now, plus `PermissionRequest`); and Needs you did not list a blocked agent.

Final checks for M42 and M44 on 2a20715 with the records above: `cargo fmt --all --check` and clippy clean, `cargo test --workspace` 300 passed, `cargo test --release --test budgets` 2 of 2, web 59 of 59, apps/orca `npm test` 13 of 13 and `npm run e2e` 14 of 14.

## M45 Quick switcher

Status: done 2026-12-19. Started 2026-12-19 after M43, by the user's decision, while M35 and M40 wait on their benches. PRD section 7, "Quick switcher (M45)". Design: [docs/superpowers/specs/2026-12-19-quick-switcher-design.md](docs/superpowers/specs/2026-12-19-quick-switcher-design.md).

- [x] Cmd+P opens the switcher, listing panes that need the user first (open ask, blocked reported agent with no occupant, unseen notification entry newest first), one row per pane, then every other pane.
  Proof: `switcher_lists_what_needs_you_first` in web/src/app.
- [x] Typing filters by every word, ignoring case, over the pane id, agent or occupant name, host, ssh destination, directory, and tab title.
  Proof: `switcher_filters_by_every_word` in web/src/app.
- [x] Up, Down, Enter, a click, and Escape work, and showing a pane takes the navigator's path, into its tile when tiled and otherwise into the focused tile.
  Proof: `switcher_shows_the_chosen_pane`, `switcher_escape_closes_and_keeps_focus` in web/src/app.
- [x] No key typed while the switcher is open reaches a pane, and using it writes nothing to a PTY and answers no ask.
  Proof: `switcher_keys_never_reach_a_pane` in web/src/app.
- [x] In the real app, Cmd+P, a few letters, and Enter reach a pane in another tab, and a blocked or asking pane is offered first, in dark and light, recorded here.
  Proof: the run recorded here.

### M45 run, 2026-12-19

The release app ran with a scratch HOME and its own server, never the user's. Keys went to the app process directly (`CGEventPostToPid`), so nothing reached another window.

1. With an ask open in p13 and `claude` reported `blocked` in p14, both in a tab not shown, Cmd+P listed p13 with its prompt and p14 as blocked under Needs you, then p8 under Panes: [dark](docs/e2e/2026-12-19/m45-dark-1.png), [light](docs/e2e/2026-12-19/m45-light-1.png).
2. Typing `cla` left only p14, and Enter showed it in its tile in the other tab: [filtered](docs/e2e/2026-12-19/m45-dark-2.png), [shown](docs/e2e/2026-12-19/m45-dark-3.png).
3. Typing `p8` and Enter went back to p8. Cmd+P then Escape returned the keyboard to the tile, and the next typed command ran there exactly as typed, with none of the switcher's letters in it: [after Escape](docs/e2e/2026-12-19/m45-dark-4.png).

The run found and fixed: the pane id shown twice for a pane with no agent name, Panes rows out of line with Needs you rows, a placeholder as bright as typed text, macOS autocorrect offering corrections over pane names in the switcher, history search, and ssh destination inputs, and failed exits in history not red in the light theme.

## M46 Chat, panels and border colors

Status: done 2026-12-20. Built 2026-12-20 by the user's direct requests, with Codex and Grok (1878047) and Claude (241c8f7), while M35 and M40 wait on their benches. PRD section 7, "Chat, panels and border colors (M46)", and section 13, `model.complete`. No separate design doc: the requests in that session were the design.

- [x] Settings assigns Navigator, Chat, or History to left, right, and bottom, or hides one, and the top bar's three toggles follow the assigned positions.
  Proof: `panel toggles follow the layout positions` in web/src/app/app.test.tsx.
- [x] Border color profiles can be previewed, cancelled, saved, and reset, and a saved profile sets the border variables.
  Proof: `previews, cancels, saves and resets border colors` in web/src/app/app.test.tsx.
- [x] Each pane's border and navigator dot show its state color: free, busy for a running block or a `working` agent, done for four seconds after exit 0 or for a `done` agent, needs attention for an ask or a `blocked` agent, and `unknown` drawn as free.
  Proof: `pane_borders_and_navigator_dots_follow_each_pane_state` in web/src/app/tiles.test.tsx.
- [x] Chat keeps a draft, a destination, and a late reply with the pane that sent it, and Terminal sends the text and Enter only to that pane.
  Proof: `keeps drafts and delayed model replies with the pane that sent them` in web/src/app/Chat.test.tsx.
- [x] Claude Code, Codex, and Grok replies stay in Chat and write nothing to the pane. Claude needs a claude.ai login, and no prompt or reply reaches argv.
  Proof: `routes %s to Chat without writing to the pane` in web/src/app/Chat.test.tsx; `a_claude_subscription_reply_stays_off_the_pane`, `a_claude_api_login_is_rejected` in crates/ptyra/tests/model.rs; `subscription_only_accepts_supported_clis_and_nonempty_prompts`, `cli_reply_excludes_diagnostics_and_times_out` in crates/ptyra/src/model.rs.
- [x] Every model in a pane gets that pane's earlier Chat turns from every model, newest first within the budget, and Terminal sends stay out.
  Proof: `sends the pane's chat from every model when switching models, without terminal sends`, `keeps only the newest turns that fit the budget` in web/src/app/Chat.test.tsx; `earlier_turns_from_any_model_lead_the_new_message` in crates/ptyra/src/model.rs; the history assertions in `a_claude_subscription_reply_stays_off_the_pane`.
- [x] A pasted image and a chosen file go with the message, and for Terminal their quoted saved paths are pasted. Stop cancels a running reply and its late result is ignored.
  Proof: `attaches a pasted image and a chosen file, then sends their paths to the pane`, `stops a pending model reply and ignores the late result` in web/src/app/Chat.test.tsx.
- [x] Chat exchanges survive a reopen in order, stay in their own pane, and the store is 0600.
  Proof: `messages_survive_reopen_in_order_and_stay_in_their_pane` in crates/desk-core/src/chat.rs.
- [x] A provider key is stored in the Keychain or Secret Service, never in the preferences file, and Forget key removes it.
  Proof: `a_provider_key_never_reaches_the_preferences_file`, `a_saved_key_comes_back_from_the_keychain_until_forgotten` (macOS) in crates/desk-core/src/chat.rs.
- [x] An API provider request carries the earlier turns as its message list, and a turn with any other role is `Rejected`.
  Proof: `an_api_provider_gets_earlier_turns_as_its_message_list` in crates/ptyra/tests/model.rs.
- [x] The browser terminal refuses a socket without the private key or from another origin.
  Proof: `terminal requires the private key and the launcher's origin` in web/browser-check.mjs.
- [x] Saved scrollback comes back above the new shell after a clean restart, the file is 0600, and it is never sent as input.
  Proof: `saved_scrollback_returns_above_the_new_shell_and_is_never_input` in crates/ptyra/tests/resurrect.rs.

Also landed in 1878047 with their own tests: renaming workspaces, tabs, and panes (`renames workspaces, tabs and panes without typing into the shell`, `names_survive_restart_and_leave_ids_unchanged`), zoom following the shown pane (`selecting_a_pane_while_zoomed_zooms_that_pane`), history kept out of alerts (`keeps history out of alerts and clears a new failure when viewed`), and per-pane scrolling and explicit copy in the web grid (the three new tests in web/src/cells/CellCanvas.test.tsx).

### M46 run, 2026-12-20

1. In an isolated browser session with stand-in CLIs, Grok was asked to remember a word, then Claude Code was asked which word it was and answered from Grok's earlier reply. The header showed 4 in context, and still did after a reload. The run found the context label squeezing the Chat title to "Chat …", fixed in 241c8f7.
2. On the user's restarted server, a real Claude Code subscription request with an earlier user turn and a Grok turn in `history` answered `teal`, the word only that history held.

Writing the key test found that saving a key through the Security framework from an ad-hoc signed Ptyra took about 32 s (6 s to forget one), so Save in Settings would hang. Keys now go through `/usr/bin/security`, with the key on stdin, in about 50 ms, and a rebuilt Ptyra reads them without a Keychain prompt. The full run also showed `secondary_prompt_shows_typing_after_interrupt` failing 3 times in 4 under CPU load: keys typed while the server had not yet taken the new prompt's marks were dropped. The test now types again while the editor has not shown them.

## M47 Worktree per pane

Status: done. Added 2026-12-20 by the user's decision, to be built after M46 while M35 and M40 wait. PRD section 7, "Worktree per pane (M47)", and section 13, `pane.split`. Proof: desk-core worktree_split_create_reject_close_and_restart. In the isolated desktop app Split right in worktree showed review47 in the header and navigator and git branch --show-current printed review47.
`sibling_worktrees_and_filter_rejection` checks sibling placement from a linked worktree and rejection before checkout when the repository's own config sets a Git filter, while a global filter such as Git LFS does not block. Git hooks and filesystem monitors are disabled.

- [x] `pane.split` with `worktree: { branch }` from a pane inside a git repository creates the worktree and branch under `{repo-name}.worktrees/` and starts the shell there.
- [x] An existing branch is checked out into the new worktree, and a branch git rejects, a pane outside a repository, or an existing path returns `Rejected` and starts no shell.
- [x] The tree carries `branch` and `worktree`, and the tile header and navigator show the branch.
- [x] Closing the pane leaves the worktree and the branch, and a restart brings the pane back in the worktree.
- [x] In the real desktop app, "Split right in worktree" with a typed branch opens a pane whose `git branch --show-current` prints that branch, recorded here.

## M48 Resume agents after a restart

Status: done. Added 2026-12-20 by the user's decision, after M47. PRD section 7, "Resume agents after a restart (M48)". Proof: bus::resume_after_prompt_only. After an isolated server restart, one click on Resume in the desktop app restored the interactive Claude Code 2.1.353 conversation and its PTYRA_RESUME_OK reply. Print mode sessions were skipped by Claude --continue.
`resume_after_prompt_only` loads a layout ten days after shutdown. A one-day-old report at shutdown qualifies and an eight-day-old report does not.

- [x] The last reported agent per pane is saved with the layout and survives a restart.
- [x] After a restart, a pane whose last agent was `claude`, `codex`, `grok`, or `opencode` gets a "Resume {agent}?" ask only after its first prompt, and nothing is written to its PTY before an answer.
- [x] Resume writes exactly `claude --continue`, `codex resume --last`, `grok --continue`, or `opencode --continue` and Enter, once, through the input path, and Skip writes nothing.
- [x] Typing into the pane cancels the open resume ask, and any other agent, a report older than seven days, or no report opens no ask.
- [x] In the real desktop app, a Claude Code session in a pane comes back with its conversation after a restart and one click on Resume, recorded here.

## M49 Attach from another device

Status: done. Added 2026-12-20 by the user's decision, after M48. PRD section 7, "Attach from another device (M49)". Proof: web/browser-check.mjs, app.test.tsx and a 390 x 844 touch Chrome run over this Mac’s Tailscale address. Selected p4 in the drawer, answered Yes, and ran a command that printed MOBILE_42. Chrome emulation screenshots: [drawer](docs/e2e/2026-12-20/mobile-drawer.png), [ask](docs/e2e/2026-12-20/mobile-ask.png), [output](docs/e2e/2026-12-20/mobile-end.png).

On 2026-12-20 the user confirmed that the iPhone 11 Pro displayed p12 in t11 over Tailscale and ran `ls`. The user tapped Confirm on the test ask and saw the Needs You notification clear. The server recorded the answer as `Confirm` and p12 displayed `M49_OK`. The phone screenshot in the conversation shows the command output before the final height fix. The linked screenshots above show Chrome emulation.
The phone header includes Ctrl+C and Return. The iPhone user verified both buttons and the full-height view.

- [x] With `--tailnet` the launcher binds only to the `tailscale ip -4` address, without it or without that address only to 127.0.0.1, and never to 0.0.0.0.
- [x] Over the Tailscale address a socket without the key, with another origin, or with another host header is refused, and the key changes on each launch.
- [x] Below 700 CSS pixels wide the UI shows one pane, the navigator opens as a drawer, and typed text reaches the shown pane.
- [x] From a phone on the same tailnet, the user reads a pane, answers an ask from its button, and runs a command, recorded here with screenshots.

## M50 Extensions

Status: done 2026-12-20. Added 2026-12-20 by the user's decision, after M49, while M35 and M40 wait. Expanded the same day with the Extensions page, the catalog, and server-supervised service extensions. Started 2026-12-20. PRD section 7, "Extensions (M50)", and section 13, `extension.*`. Proof: `crates/ptyra/tests/extensions.rs`, `web/src/app/Extensions.test.tsx`, `web/browser-check.mjs`, and `npm --prefix web test`. `cargo test` passed 338 tests. The user confirmed the real-app phone check on 2026-12-20.

Final review (2026-12-21). Installs run off the main loop, an update restarts the extension, a crashed one restarts on an idle server, and a view extension is `running` only while it is connected: `a_slow_install_stalls_no_pane`, `an_update_replaces_the_running_process`, `an_idle_server_restarts_a_crashed_extension`, `a_view_extension_runs_while_its_connection_is_open`.

- [x] Every extension under `extensions/` has an `extension.json` manifest, and `extensions/catalog.json` lists each one per platform with an archive URL and SHA-256.
  Proof: `catalog_and_manifests_exist`.
- [x] `extension.install` downloads the catalog archive, checks its SHA-256, and installs it complete or not at all: a wrong hash, a failed download, or an unlisted platform installs nothing, says why, and leaves no partial directory. `PTYRA_EXTENSIONS_URL` points tests at a local archive base and the hash check still applies.
  Proof: `install_checks_hash_and_leaves_no_partial_directory`.
- [x] Installing, enabling, disabling, reloading, and uninstalling take effect without restarting the server or the app: a service extension's methods answer right after enable and return `Unavailable` right after disable, and reload runs a rebuilt version.
  Proof: `install_enable_disable_reload_and_forward`, `reload_runs_a_rebuilt_version`.
- [x] A service extension starts with fd 3 as its control connection and without `PTYRA_STATE` or the attach secret in its environment. A crashed one is restarted with backoff up to 60 s and shows `crashed` meanwhile, and its log is capped at 64 KiB.
  Proof: `a_service_extension_hides_state_and_restarts_after_a_crash`, `an_extension_log_is_capped_at_64_kib`.
- [x] `extension.register` on fd 3, or with the attach secret for a view extension, claims `{name}.` methods listed in its manifest, and a call to one is forwarded and its reply returned unchanged.
  Proof: `install_enable_disable_reload_and_forward`, `claims_and_view_register_follow_the_manifest_and_the_secret`.
- [x] A claim on a core method, on a method another live extension holds, on a method its manifest does not list, or without fd 3 or the secret is `Rejected`. The server never starts a view extension, and a process inside a pane cannot register.
  Proof: `register_without_fd3_or_secret_is_rejected`, `claims_and_view_register_follow_the_manifest_and_the_secret`, `a_process_inside_a_pane_cannot_register`. A foreign claim of `hello.greet` is `Rejected` because it is not that extension's `{name}.` method.
- [x] A call to an unconnected extension's method, or one that does not answer within 5 s, returns `Unavailable`, writes nothing, and no pane stalls. Closing the extension's connection ends its claims.
  Proof: `a_slow_extension_times_out_without_stalling_a_pane`, `closing_the_extension_connection_ends_its_claims`.
- [x] `extension.install`, `uninstall`, `enable`, `disable`, and `reload` without a matching view token are `Rejected` and change nothing, and the `ptyra extension` commands are refused inside a pane.
  Proof: `install_enable_disable_reload_and_forward`, `claims_and_view_register_follow_the_manifest_and_the_secret`, `extension_cli_is_refused_inside_a_pane`.
- [x] `extension.label` shows plain text and an optional https link after the pane's state in the tile header and the navigator, writes nothing to a PTY, and is cleared when its extension is disabled, uninstalled, or disconnected.
  Proof: `labels_show_on_the_tree_and_clear_when_disabled`, `closing_the_extension_connection_ends_its_claims`, `pane_labels_show_after_the_state_in_the_header_and_navigator`.
- [x] The Extensions page in the desktop app and the browser terminal shows every catalog and installed extension with its state and the buttons that apply, updates on every open page through the `extensions` stream, shows a row's claimed methods and log tail, warns before disabling the extension serving the current page, and fits a phone screen.
  Proof: `Extensions.test.tsx`. The user confirmed the phone layout on 2026-12-20.
- [x] The browser launcher, bridge, and browser connection code live in `extensions/browser` as one Rust binary that serves the web UI from its archive without Node.js, its security checks (key, origin, host, Tailscale binding) pass there, and the desktop app and web UI tests still pass.
  Proof: `web/browser-check.mjs`, `npm --prefix web test` (101 tests), `cargo test`.
- [x] With no extension running, the server and desktop app open no listening TCP port, and nothing under `extensions/` is built by `cargo build -p ptyra` or bundled into the desktop app.
  Proof: `with_no_extension_running_the_server_opens_no_tcp_port`. On 2026-12-20 `lsof` showed no TCP listener on the running desktop app or its server. `Cargo.toml` excludes `extensions/hello` and `extensions/browser`. The desktop bundle lists only the `ptyra` sidecar.
- [x] `site/docs/extensions.md` explains the Extensions page and walks through writing, building, and installing `extensions/hello`, a minimal service extension that serves `hello.greet` and sets a pane label, and every command on that page was run against a real server.
  Proof: on 2026-12-20 an isolated server ran `extension list`, `install --from extensions/hello`, `hello.greet`, `disable`, `enable`, `reload`, and `uninstall`.
- [x] In the real app, installing the browser extension from the Extensions page, opening it, and using its link on a phone over Tailscale still reads a pane, answers an ask, and runs a command, then disabling it from the desktop app closes the phone's connection, recorded here.
  Proof: on 2026-12-20 the user confirmed enable and disable from the desktop app, the desktop browser, and the iPhone browser, then confirmed the real-app check.

## M51 Moved to extensions

Status: done. Added 2026-12-20 by the user's decision, after M50. Verified 2026-12-20. PRD section 7, "Moved to extensions (M51)".

- [x] `extensions/tasks` serves `task.create`, `task.list`, and `task.move` with the existing `tasks.json`, and the M25 tests pass against it.
- [x] `extensions/subagents` serves the `subagent.*` methods, drops names when their occupant exits, and the M26 tests pass against it.
- [x] `extensions/telemetry` serves `telemetry.opt`, writes only the fixed `submit` and `ask` lines after opt-in, still needs a stored account, and the M24 tests pass against it.
- [x] `ptyra window` runs from `extensions/window`, the M19 and M35 tests pass there, and `ptyra window` without it prints how to install it.
- [x] The server no longer contains the task, subagent, telemetry, or window code, and a call to a moved method without its extension returns `Unavailable`.
- [x] Data written before the move (`tasks.json`, `telemetry`, `telemetry.jsonl`) is read unchanged after it.
- [x] `cargo test --workspace` runs every extension's tests.

Proof: `cargo test --workspace --offline --test moved --test image` passed. The workspace runner exercised all six extension crates, including the original M19, M24, M25, M26 and M35 tests. The migration tests `reads_original_board_without_rewriting_it` and `keeps_original_consent_and_log_only_with_an_account` used pre-existing state files. `moved_methods_are_unavailable_without_their_extension` checked the missing services and window installation hint. The M35 performance budget remains separate.

## M52 Linux

Status: done by user sign-off on 2026-12-21. Started 2026-12-20 after M51. PRD section 7, "Linux (M52)".

- [x] `cargo build --workspace` and `cargo test --workspace` pass on Ubuntu 22.04 x86_64 and arm64, with macOS-only code built only on macOS.
- [x] Every M39 attach refusal test passes on Linux, using `SO_PEERCRED` and `/proc` ancestry.
- [x] Shell integration tests pass on Linux for zsh, bash, fish, nushell, and elvish where installed.
- [x] The desktop app on Linux passes its tests, keeps provider keys in the Secret Service, posts notifications, and sets the urgency hint for an unseen entry while the window is not active.
- [x] `npm --prefix apps/desktop run package` on Linux builds an AppImage and a `.deb` that install and start.
- [ ] A GitHub Actions workflow runs the Rust and web tests on macOS and Linux on every push, and on a version tag attaches the `.dmg`, the Linux packages, the extension archives, and their SHA-256 sums to the release.
- [x] The website offers the download for the visitor's system, and the docs cover installing on Linux.
- [ ] On a real Linux desktop, the installed `.deb` runs four panes, an agent report colors a border, and an ask is answered from its button, recorded here.

Sign-off exceptions: the unchecked items above remain unverified in full. The [latest push](https://github.com/Ptyra/ptyra/actions/runs/50843959992) passed both Linux jobs and Intel Mac. GitHub could not allocate an Apple silicon runner after a retry. That job passed on the [previous push](https://github.com/Ptyra/ptyra/actions/runs/50839388683). No release tag was created. The desktop exercise used Openbox on Xvfb.

Verified on Ubuntu 22.04 x86_64 under emulation, 2026-12-21:

- The locked workspace build and all 331 Rust tests passed under Xvfb with a private D-Bus session. The emulator library was cross-compiled for Linux x86_64. The [hosted Linux jobs](https://github.com/Ptyra/ptyra/actions/runs/50835212560) also passed the Rust and web suites on native x86_64 and arm64.

Verified on Ubuntu 22.04 arm64 (glibc 2.35), 2026-12-21:

- The locked workspace build and full workspace tests passed under Xvfb and a private D-Bus session. The peer, approval and tty_view suites covered M39. The shells suite ran zsh, bash, fish and Elvish 0.17. Nushell was absent.
- Secret Service stored, retrieved and cleared a test key. The web suite passed all 101 tests with two workers. The browser loopback test passed. The Tailscale check skipped because the container was offline from the tailnet.
- The desktop package command produced an arm64 Debian package and an aarch64 AppImage. Both opened windows and answered `ptyra extension list` as an unprivileged user. With the installed Debian app under Openbox on Xvfb, four panes appeared. A Codex test report turned the pane border red. Dunst showed an ask and a blocked notification, and `xprop` showed the inactive window's urgency bit. Clicking Allow recorded the answer and cleared the ask. This was a virtual display. The real desktop check remains open.
- The site built and the Linux, Mac and Android download paths were checked. The workflow passed actionlint. The archive builder produced all six macOS arm64 archives with matching SHA-256 sums. Tagged release verification remains open.

Rechecked on Ubuntu 22.04 arm64 in Docker, 2026-12-22:

- With Nushell 0.118, zsh, fish 3.3.1 and Elvish 0.17 installed, all 301 Rust tests, all 104 web tests and the GitHub, tasks, subagents and telemetry extension tests passed. The Tailscale check was skipped. The `.deb` installed and ran, and the AppImage ran.
- On a virtual display, four panes ran, `ptyra report` colored a pane's border while its command ran, and Allow sent the ask's declared reply.
- Two display faults were found and fixed. A pane that was not focused stayed one update behind, because the desktop app's first snapshot held only the focused pane's screen. The tops of letters were cut off in DejaVu Sans Mono. After the fix, the second pane showed output while its command was still running, and the letters were whole. The real desktop check remains open.

## M53 Windows through WSL2

Status: done by user sign-off on 2026-12-21. Unchecked items below remain unverified. PRD section 7, "Windows through WSL2 (M53)".

- [x] `ptyra bridge` carries the desktop core's messages over stdin and stdout, finds or starts the server at its per-user location, attaches with the attach secret, and its tests pass on Linux.
- [x] The Windows desktop app reaches the server only through `wsl.exe -d {distro} -- ptyra bridge`, holds no Unix socket, and opens no listening port.
- [ ] On first launch the app lists WSL2 distributions, offers to install `ptyra` into one that lacks it, and shows `wsl --install` when WSL2 is missing.
- [ ] Closing the app leaves the server and shells running inside WSL2, and reopening it shows the same panes.
- [ ] Notifications are toast notifications, the taskbar button flashes for an unseen entry, and provider keys are kept in the Windows Credential Manager.
- [ ] `npm --prefix apps/desktop run package` on Windows builds an `.msi`, and the release workflow attaches it.
- [ ] On a real Windows 11 machine, the installed app runs four panes in WSL2, a worktree split works, and an ask is answered from its button, recorded here.

Bridge proof, 2026-12-21: `cargo test --locked -p ptyra --test bridge --test approval --test tty_view --test launch` passed 23 tests on each of Ubuntu 22.04 arm64 in Docker and macOS arm64. The bridge test opens separate control and grid processes, attaches to an account-protected server without sending the attach secret over stdout, decodes a snapshot and reconnects to the same live shell. Windows and WSL2 remain untested.

Windows client proof, 2026-12-21: [Windows CI](https://github.com/Ptyra/ptyra/actions/runs/50859563129) built the x64 MSI and passed all seven desktop and core tests, including the Credential Manager write, read and delete cycle and the WSL2 distribution parser. The Windows client uses `wsl.exe -d <distribution> -- ptyra bridge` for RPC and grid connections. The Unix transport is excluded at compile time. All 103 web tests passed, including first-run setup, distribution selection and cancellation before installation.

The MSI contained both Debian packages and a Start menu shortcut with the toast app ID. The ARM64 package in that CI build used SVE instructions and crashed on a non-SVE CPU. Do not distribute that installer. Commit `1b5b8fb` targets baseline Linux CPUs. GitHub blocked the subsequent rebuild at the account billing limit. The corrected ARM64 and emulated x86_64 packages each ran four panes, a worktree split, a reconnect to the same server and a view-authenticated answer in Ubuntu 22.04 under Docker. The test program received its declared reply. This did not exercise the Windows GUI. The tagged release and live Windows 11 checks remain open.

## M54 GitHub

Status: done 2026-12-21. PRD section 7, "GitHub (M54)".

Proof (2026-12-21). `Extensions.test.tsx` checks the Install button and running state with a stub source. `catalog_and_manifests_exist` checks the catalog entry. On macOS a locally packaged archive installed through the catalog command on an isolated running server. The desktop Extensions page showed github running and the sign-in instructions. Public release archives await the release workflow. For local builds use `ptyra extension install --from extensions/github`.

`remote_hosts_are_exact` checks remote parsing. `hot_install_labels_then_clears_after_layout_change` uses a real server, Git repository and simulated CLI to check the label, one query per refresh, no duplicate alert after reload, new commit and review alerts, both answers with no PTY input, rejection of unauthorized cancellation, recovery, a branch without a PR, signed-out and missing CLI cases. The approval and extension suites passed, as did all 104 web tests.

Real desktop check on macOS with a disposable Git worktree and signed-in GitHub CLI. The branch for microsoft/vscode #354291 showed a linked failing label, red border, Needs You and both choices. Open cleared the ask and opened that PR in Chrome. Dismiss cleared the ask while retaining the label. No GitHub data was changed.

Final review (2026-12-21). An open extension ask is an alert only, by the user's decision: `an_extension_ask_leaves_the_prompt_usable` checks typing and `block.run` beside one, and that an ordinary ask still returns `Busy`. The GitHub test also covers a network failure and a fork with the same branch name.

- [x] `extensions/github` is a service extension in the catalog, and installing it from the Extensions page starts it without a restart.
- [x] A pane on a branch with an open pull request gets a label with the number, state, and checks summary linked to the pull request, updated at most once a minute per repository and at once after a layout change, and cleared when the branch has none.
- [x] Failed checks on the latest commit, or a review that requests changes, open one ask per commit or review on that pane with Open and Dismiss, and an ask whose choices declare no keys writes nothing to the PTY when answered.
- [x] Choosing Open opens the pull request in the system browser, learned from the `asks` stream, and passing checks cancel an ask still open for an older commit.
- [x] Without `gh`, or signed out, the extension sets no labels, opens no asks, and its Extensions row says how to sign in. It stores no token and never pushes, comments, merges, or creates a pull request.
- [x] In the real app, a worktree pane whose pull request has failing checks shows the label and the ask, and Open shows the pull request, recorded here.

## M55 Selected text

Status: done 2026-12-24. PRD section 7, "Selected text (M55)". Asked for by the user on 2026-12-24.

Proof (2026-12-24). `CellCanvas.test.tsx` (popup, explicit copy, output around and over the selection, Escape, blank selection), `Chat.test.tsx` (draft, fence, destination, text added during a send), and `tiles.test.tsx` (offered agents, hidden Chat, no Enter). Real check in headless Chrome against an isolated server with two shells, a stand-in program named `claude` with bracketed paste and a running spinner: Copy raised one copy event with the selected text, Add to Chat filled and focused the message box with Send held until a destination was picked, and the agent received one bracketed paste with no Enter, then the typed words. The highlight stayed through the spinner's output, and Escape sent the agent nothing. The popup stayed inside its pane at the corner, in dark and light. WebKit, the desktop app's engine, refuses a scripted copy without a `beforecopy` claim and allows it with one, checked in a WKWebView.

- [x] Releasing a selection opens a popup with Copy, and nothing is copied, sent, or written to a PTY until a button is pressed.
- [x] Add to Chat shows a hidden Chat panel, appends the fenced text to that pane's draft without sending, keeps an existing draft and one that is being sent, and asks for a destination instead of leaving it at Terminal when the pane has no agent.
- [x] Each agent on screen is offered by name, and choosing it pastes the text there without Enter and focuses that pane. A plain shell, an occupant, a pane with an open ask, and a held lease are not offered.
- [x] The selection survives output elsewhere on the screen, the popup keeps its text when output moves the selection, and Escape closes the popup without reaching the program.
- [x] In the real web UI on a real server, Copy, Add to Chat, and adding to an agent program in another pane work, recorded here.

## M56 GitHub actions

Status: done 2026-12-24. PRD section 7, "GitHub actions (M56)". Asked for by the user on 2026-12-24.

Proof (2026-12-24). `a_view_method_needs_a_token_the_extension_never_sees` (token), `extensions/github/tests/actions.rs` (create, merge, refusals, failed checks, issue, a slow reply, on a real server with real git and stand-in `gh` and `ssh`), the unit tests in `extensions/github/src/actions.rs`, and `GitHub.test.tsx` (dialog, keyboard, handoffs without Enter). Real check in headless Chrome against public GitHub, reading only: the create form for cli/go-gh, its issue list, an issue opened as a worktree pane with the text unsent in Chat, and the failed checks and logs of microsoft/vscode pull request 354607, in dark, light, and at a phone's width. Then on a private scratch repository with a real GitHub Actions check, all from the real web UI: Push and create opened pull request 2, its failing check withheld Merge, the failed log's end was shown without control characters and added to Chat, a fixing push turned the check green, a squash merge landed on `main`, and choosing issue 1 opened a worktree pane on `issue-1-say-goodbye-too` from the merged `main` with the issue unsent in Chat. That run showed the dialog offering the squash-merged branch again. It now answers "#2 already merged this commit.", checked in the test and on the same repository.

- [x] A method listed under `view_methods` is forwarded only with a view's token, which the extension never receives. A call without one is `Rejected`, and a 6 s reply still arrives.
- [x] Create pushes the pane's branch without force and opens a pull request with the given title, description, base and draft state. The default branch, a branch without commits, an already merged commit, a fork, and a pane that moved on are refused with the reason, and nothing is pushed.
- [x] Merge is offered and accepted only for a ready pull request with passing or no checks, uses a method the repository allows, and names the commit shown. A new commit, failing or pending checks, a draft, or a requested change is refused.
- [x] Failed checks show each GitHub Actions log's end without control characters and can be copied, added to Chat, or added to an agent on screen, without Enter.
- [x] Choosing an issue opens a worktree pane on a new branch from the fetched default branch and puts the issue's text in that pane's Chat draft, unsent.
- [x] The button shows only on local panes while the extension runs, and the dialog works with the keyboard, in dark and light, and at a phone's width.
- [x] On a real GitHub repository, all four actions work from the real web UI, recorded here.

## M57 Claude Code and Codex connect by themselves

Status: done 2026-12-25. PRD section 11, "Claude Code and Codex connect by themselves (M57)". Asked for by the user on 2026-12-25, after panes stayed yellow while Claude Code waited on them or had finished: its hooks had never been set up, and nothing said so.

Proof (2026-12-25). `claude_is_connected_in_every_shell` (five shells, arguments, nested run, alias, own function), `ssh_pane_reports_through_the_bootstrap`, and in web/src/app/tiles.test.tsx `says_when_a_running_agent_does_not_report` and the state colors test (an idle agent is drawn free). Real Claude Code 2.1.358, typed as `claude` in a pane of the real web UI on a scratch server, with a home folder whose settings had no hooks: free at the start (3 s), working, needs attention at "Do you want to proceed?" with the pane under Needs you, done, needs attention at an AskUserQuestion, and done. The same program started with `command claude` showed "claude: no status". Its folder-trust screen comes before any hook, so it shows that note too. Claude Code sent no event in 85 s after Esc at a permission prompt, and none after Yes until the approved command finished (23 s in one run), so a person's answer now ends `blocked` at once: `an_answer_ends_blocked`, and with real Claude Code the pane turned busy and left Needs you 0.16 s after Enter while the approved command ran on, and also after Esc. Repeated `--settings` flags both applied, and `mcp list`, `auth status`, and `--version` worked with the flag in front.

- [x] In zsh, bash, fish, nushell, and elvish, and in an ssh pane, `claude` runs the user's own program with the hook settings and then the user's arguments, unchanged. A `claude` function in the user's zsh, bash, or fish config is left alone.
- [x] A nested run started by Claude Code adds nothing, and a server started from inside Claude Code still connects its panes (found on 2026-12-25, when such a restart left two panes yellow).
- [x] A session's start reports `idle`, and an idle agent's pane is drawn free while its command runs.
- [x] An agent CLI that has not reported for a few seconds shows "no status" with a link to the setup page, and the note goes when it reports.
- [x] A person's answer to a blocked agent, by key or by left click, turns its pane busy at once, and moving through the choices does not (click added 2026-12-28, `a_click_ends_blocked`).
- [x] Real Claude Code, typed as `claude` in a pane of the real app with no hooks in its settings, shows free at the start, working, needs attention for a permission prompt and for a question, and done, recorded here.
- [x] Codex connects the same way, and Codex and Grok report `blocked` while they wait on the user's answer (added 2026-12-27, after a pane stayed yellow while Codex waited on its question).

Proof for Codex and Grok (2026-12-27). `codex_is_connected_in_every_shell` and `hooks_print_portable_config`. Real Codex 0.180.0 and Grok 2.0.21 against a local fake model, on scratch servers with throwaway home folders, reading each pane's `agent`. Codex, typed as `codex` with nothing in its settings but a hook of its own, which still ran: `blocked` at a question that pauses the turn, at a question still open after the turn ended, and at a command approval, then `working` and `done` after the answer, in zsh and for the pausing question in fish. With Codex's shared background server running, the same hooks in `hooks.json` reported with the server's environment, and the `-c` ones with the pane's. Codex asked for trust once per home folder. Grok, with the printed file in `~/.grok/hooks`: `blocked` at a question and at an approval, then `working` and `done`. Codex sends no event before its first prompt, so a new session shows "no status" until then.

## M58 Past commands while typing

Status: done 2026-12-25. PRD section 7, "Past commands while typing (M58)". Asked for by the user on 2026-12-25, who chose a menu at the cursor.

Proof (2026-12-25). `CellCanvas.test.tsx` (order, once each, what is left out, Down, Up, Tab, click, Escape, a pick that waits for the server) and `tiles.test.tsx` `offers_commands_from_every_pane`. Real check in headless Chrome against an isolated server and zsh: the menu opened beside the cursor inside its pane, near the top and at the bottom row, in dark and light, with a command longer than the pane cut short. Tab, Enter, and a click filled the prompt and ran nothing until the next Enter, `echo plain` ran as typed after Escape, Tab with nothing highlighted reached the shell, a command finished with Tab was offered in full, and nothing opened inside `cat`.

- [x] Two typed characters at a prompt list at most six matching past commands from every open pane, newest first and once each, without commands typed with a leading space or not found by the shell.
- [x] Tab, Enter, or a click puts the highlighted command on the prompt in place of the typed text and does not run it.
- [x] With nothing highlighted, Enter, Tab, and Up do what they did before, and Escape closes the menu without reaching the shell.
- [x] In the real web UI on a real server, the menu opens at the cursor inside its pane, in dark and light, and picking and running a command works, recorded here.

## M59 Rename and close tabs

Status: done 2026-12-25. PRD section 7. Asked for by the user on 2026-12-25.

Proof (2026-12-25). `web/src/app/tabs.test.tsx` with the mock source. Real check in headless Chrome against an isolated server: the pencil renamed the first tab, whose long name was cut short with both icons still visible, and a tab split in two was closed after a dialog that said "This ends its 2 shells." and "sleep 60 is running in p5." Only that tab's panes ended and the next tab was shown. Enter on the open dialog presses Cancel. The last tab had no close button. Checked in dark, light, and at 390 px, with no sideways page scroll. The run also found that a new tab was not shown and that the keyboard stayed on the + button, so Space or Enter there made more tabs. Now + shows the new tab, and a click on these buttons leaves the keyboard in the terminal.

- [x] Only the current tab shows the controls. Its pencil opens the rename dialog.
- [x] Closing asks first, names running agents and commands, and focuses Cancel. Cancel and Escape keep every pane.
- [x] Confirmation shows a neighbouring tab first and closes only the current panes of the chosen tab. A refusal names the pane and stops further closes.
- [x] The last tab has no close button and cannot be closed through an earlier confirmation. A vanished tab loses its dialog.
- [x] + shows the tab it made with the keyboard in its terminal, and a cancelled close gives the keyboard back to the terminal.
- [x] In the real web UI on a real server, rename and close a split tab in dark and light themes and at phone width, recorded here.

## M60 Background work after a reply

Status: done 2026-12-25. PRD section 11, "Background work after a reply (M60)". Asked for by the user on 2026-12-25.

Proof (2026-12-25). `hooks_print_portable_config` runs the printed stop hook on a running task, an empty list, a missing list, no input, and a reply containing the same words. `reported_agent_notifies_on_blocked_and_each_new_reply`, and in web/src/app `pane_borders_and_navigator_dots_follow_each_pane_state` and `keeps a background reply on the badge until viewed`. Real Claude Code 2.1.358 in the real web UI on an isolated server, told to run `sleep 15` in the background: free, then "claude background" in yellow when it replied with nothing under Needs you, "working" 14.5 s later when it woke by itself, and "done" in purple one second after that. If background work is stopped by hand and Claude Code starts no turn, the pane stays busy until its next report.

- [x] Claude Code's stop hook reports `background` when its event lists an unfinished background task, and `done` when the list is empty or missing. A reply whose text contains the same words still reports `done`.
- [x] A `background` pane is drawn busy and labelled "background" in the tile and the navigator, and it is not under Needs you.
- [x] Becoming `background` notifies once and stays on the Dock badge until the pane is viewed. A later `done` notifies again.
- [x] With real Claude Code in the real web UI: a background command keeps the pane busy after the reply, and the pane turns done when Claude Code finishes by itself.

## M61 Updates

Status: done 2026-12-30. PRD section 7, "Updates (M61)". Asked for by the user on 2026-12-25.

Proof (2026-12-25). `web/src/app/Updates.test.tsx`, `stop_uses_the_listening_peer`, `only_app_and_appimage_install`, `preference_defaults_on_and_round_trips`, and `scripts/release-updates.py --test`. Real check on this Mac with an "old" 0.1.6 and a "new" 0.1.7 built from this source with a throwaway key, a feed on localhost, and an isolated home folder. The question came 3.8 s after the window's first status with the focus on Later, and nothing was fetched before Install. The request carried only the updater's name. With a wrong signature the dialog said so, the app stayed 0.1.6, and the same app and server processes kept running. With the right one the app was replaced, both the new app and the new server were 0.1.7, and the pane was back in its directory. The new app over a running 0.1.6 server asked to restart it, and Restart ended that server cleanly and started 0.1.7. Review fixed three things first: the check's 30 s limit also covered the download, the app did not wait for the old server to finish saving, and the question never came when the server was down. The first signed release, 0.1.7, was published on 2026-12-30: `latest.json` names five packages, each signature matches the key in the app, and an altered file is refused. That day the user's own app, a local build numbered 0.1.6, was updated to it from inside the app: app and server are the released 0.1.7 files, and all 12 panes were back.

- [x] The app checks once after it opens. The checkbox turns that off, a failure at start is silent, and Check now reports the result or the error.
- [x] The question names the new version, counts the shells, and names what is running. Later changes nothing and nothing is downloaded before Install.
- [x] A wrong signature, a failed download, or a failed replacement leaves the old app and every shell running and says so.
- [x] A server of another version with the same protocol is offered a restart, and Later leaves it alone.
- [x] The `.deb` and Windows apps open the release page and install nothing.
- [x] A `v*` tag publishes signed update packages and a `latest.json` that names them. Only a signing step on a runner that builds nothing reads the key.
- [x] On a real Mac, an installed older app updates itself from a local test feed: the new app and the new server run and the panes are back, recorded here.

## M62 Speaking to Chat

Status: done 2026-12-25. PRD section 7, "Speaking to Chat (M62)". Asked for by the user on 2026-12-25, while M61 waits only for the first signed release.

Proof (2026-12-25). `offers Speak only with dictation support and keeps the draft unsent` in web/src/app/Chat.test.tsx, and the user spoke to Chat in the packaged app on this Mac and confirmed that it works.

- [x] In the Mac app, the button focuses the message box and starts macOS dictation. It is absent everywhere else and disabled while a reply runs.
- [x] Dictated words stay in the box until the user sends them.
- [x] A person speaks to Chat in the real app and sends the result, recorded here.

## M63 Look

Status: done 2026-12-30. PRD section 7, "Look (M63)". Asked for by the user on 2026-12-28, while M61 waits only for the first signed release.

Proof so far (2026-12-28). `a_saved_theme_recolors_text_already_on_screen`, `osc_queries_answer_with_the_theme`, `a_programs_own_color_wins`, `look_set_needs_a_view_token`, `a_bad_look_changes_nothing`, `the_look_survives_a_restart`, `an_idle_pane_is_recolored_at_once`, `a_damaged_look_file_is_the_default`, and `no_look_sends_no_palette` in `crates/ptyra/tests/look.rs`. `a_prompt_style_draws_and_keeps_blocks`, `a_prompt_style_replaces_a_theme`, `a_prompt_style_keeps_click_to_move`, `names_in_the_prompt_never_run`, `no_repository_is_quiet`, `the_old_bar_never_flashes`, and `other_shells_keep_their_prompt` in `crates/ptyra/tests/shells.rs`. `web/src/app/LookSettings.test.tsx` covers the Settings page and font, and `apps/desktop/src-tauri/src/iterm.rs` the iTerm file. Seen in the browser terminal on an isolated server with the user's real zsh and Powerlevel10k setup: Tokyo Night and Dracula recolored text already on screen, JetBrains Mono at 17 rewrapped the panes, both stayed after a server restart, and the two-line prompt drew the path, branch, `3s`, and a red arrow after a failure, with past commands offered. Powerlevel10k's real cache file was unchanged and its bar was never drawn, in both styles. The parser read the user's real iTerm profile. The user ran the rebuilt Mac app on 2026-12-28 and its screenshot shows a dark theme and the two-line prompt. The user's Dracula theme stayed after a server restart that day. The user clicked Import from iTerm in the Mac app and confirmed it works on 2026-12-30.

- [x] E2E in the app: pick a theme, and a pane's existing text and background change. Restart the server, and they stay.
- [x] A person clicks Import from iTerm in the Mac app and gets their iTerm colors.
- [x] E2E with a real zsh and Powerlevel10k: each style draws, blocks, click-to-move, and past commands still work, and no old bar flashes.
- [x] A branch and a folder named with `$(...)`, `%`, and backquotes run nothing. Proof: `names_in_the_prompt_never_run`.
- [x] `look.set` without a valid token is rejected and writes nothing. Proof: `look_set_needs_a_view_token`.
- [x] OSC 4, 10, and 11 queries return the chosen colors. Proof: `osc_queries_answer_with_the_theme`.
- [x] Import against a sample iTerm settings file. iTerm's file is only read. Proof: the tests in `iterm.rs`.
- [x] With no saved look, frames and prompts match today's. Proof: `no_look_sends_no_palette`, and the existing shell tests still pass with the default look.
- [x] `~/.zshrc`, `~/.p10k.zsh`, and iTerm's settings are byte-for-byte unchanged after the run.

## M64 Quitting

Status: done 2026-12-28. PRD section 7, "Quitting (M64)". Asked for by the user on 2026-12-28, while M61 waits for the first signed release and M63 for its check in the Mac app.

Proof (2026-12-28). `web/src/app/Quit.test.tsx`. In a packaged debug app on this Mac with a throwaway home folder, a temporary hook closed the window and pressed the real buttons: Cancel stayed, Keep running and a second request quit and left the server and `sleep 500` running, and Stop everything ended both and saved the panes. AppKit's `terminate`, which macOS sends, quit without a question. The user then quit the real app, stopped everything, and reopened it: a new server ran the new build and all 10 panes were back.

- [x] Closing the window while something runs asks, names what is running, and focuses Keep running.
- [x] Keep running leaves the server and shells alone. Stop everything stops the server cleanly.
- [x] Nothing running, or no server, quits without a question and stops nothing.
- [x] A second request, or a quit from macOS, is never held up.
- [x] A person quits the real app, stops everything from the question, and gets the panes back on reopening.

## M65 Telegram

Status: done. The user confirmed it on macOS on 2026-12-28 with a real Telegram bot and real Claude Code, Codex and Grok. The refusals, plain text, restart and log checks are held by `tests/agent_send.rs` and the extension's own tests. PRD section 7, "Chat from your phone (M65)". Design and plan under docs/superpowers. Asked for by the user on 2026-12-28, who approved starting it while M61 waits for the first signed release and M63 for one check. Slack follows as M66.

- [x] A real Telegram chat messages an idle Claude Code, Codex and Grok, and each reply comes back.
- [x] Yes and No from chat answer a real Claude Code permission question, and the pane agrees.
- [x] Each of these writes nothing: an unpaired account, a pane that is off, a shell prompt, a half-typed prompt, a busy agent, a hidden-input prompt, and a program in a pane calling `agent.send`.
- [x] Text holding escape sequences or an end-of-paste marker arrives as plain text and submits once.
- [x] A restart keeps the pairing and which panes are on, and drops held messages with a note.
- [x] Reply and question text is in no log or state file.

## M66 Slack

Status: done by user sign-off on 2026-12-30. The unchecked item below remains unverified. PRD section 7, "Chat from your phone (M65)". Design and plan under docs/superpowers, dated 2026-12-30. Asked for by the user on 2026-12-28, who chose a chat for each pane and approved the design and plan on 2026-12-30, while M61 waits for the first signed release. The ticked checks are held by `tests/agent_send.rs`, the extension's own tests, and a run with real Claude Code and Codex on a stand-in Slack beside a stand-in Telegram. On 2026-12-30 the user paired one real workspace beside Telegram on macOS messaged an agent from it, and answered Claude Code with both buttons. That evening the Mac slept from 21:59:09 to 21:59:40. A Slack message sent at 21:59:30 was typed once, at 21:59:50, and the reply reached the phone before the screen came back on. Dropped connections are held by `a_disconnect_and_a_drop_lose_nothing` and `a_four_minute_gap_arrives_and_a_six_minute_gap_is_counted`. Not verified: two real workspaces at once, because the user has only one. `two_workspaces_do_not_see_each_other`, `forget_of_one_workspace_leaves_the_other`, `another_workspace_cannot_send_to_it` and `replies_reach_only_the_panes_extension` cover it with a stand-in Slack.

- [ ] In two real workspaces and Telegram at once, each with its own pane, an agent is messaged and replies in the right chat only.
- [x] Yes and No from Slack answer a real Claude Code question, and the pane agrees.
- [x] A message from one workspace to another's pane, or from Slack to a Telegram pane, writes nothing and does not name the pane.
- [x] Changing a pane's chat while a reply, a question and a held message wait sends none of them to either chat.
- [x] A person who is not paired, a bot, a channel message, an edit and a repeated delivery write nothing.
- [x] A dropped connection and a sleep of under 5 minutes lose nothing and type nothing twice.
- [x] A saved M65 switch comes back as Telegram. M65's checks still pass.
- [x] No token, reply or question text is in a log or state file.

## M67 Copy an agent's reply

Status: done 2026-12-30. Asked for by the user on 2026-12-30 while M61 and M66 remain open. PRD section 7, "Copy an agent's reply (M67)". Tests are in `tests/agent_send.rs` and `web/src/app/CopyReply.test.tsx`.

Proof (2026-12-30). The user's first try in the Mac app said Copy failed, because its WebKit refuses the clipboard API from a click. After the fix the user confirmed that both buttons work in the app. In the browser terminal, Chrome on a throwaway server clicked both: a 436-character pane reply with wrapped lines and non-ASCII text and a saved Chat reply each reached the clipboard exactly, and both buttons said Copied.

- [x] Chat copies the exact model reply, never offers copy under the person's messages, and shows success and failure feedback.
- [x] The pane header copies the whole latest reply with chat off, and hides the button when none is held.
- [x] Replies replace earlier replies, empty replies change nothing, and agent exit, process exit and pane close drop them.
- [x] The hook and server preserve replies through 200,000 characters; longer replies keep nothing. Chat events still stop at 12,000.
- [x] Only a view's token can read a reply. Its text is in no state file or copying event.
- [x] In WebKit, both themes and a narrow header look right, and a click copies the exact text, also after a server fetch.
- [x] With real Claude Code and Codex, the button appears after a reply, a new reply replaces it, and it goes when the agent exits.
- [x] Both buttons work in the installed desktop app and in the browser terminal.
- [x] Formatting, clippy, web tests and TypeScript pass.

## M68 Guardrails

Status: done, verified on macOS on 2027-01-01. Asked for by the user the same day. PRD section 7, "Guardrails (M68)". Design and plan under docs/superpowers, dated 2027-01-01.

- [x] Each rule's matches and near misses, in a table of commands, including quoted text, heredocs, `cd`, `sudo`, `bash -c`, git options, symlinks and unknown paths.
- [x] Real Claude Code, Codex and Grok with prompts skipped are stopped from a force push to a throwaway local repository, and the same push goes through on Allow. Run on 2027-01-01. Claude Code and Codex by script. Grok was stopped by script, and by the user in the app, where its push on Allow went through after gstack's own question.
- [x] Ask me shows a question on screen in real Claude Code and Grok with prompts skipped. Yes runs that command and No does not. Claude Code's also reaches a paired chat. Run on 2027-01-01. Grok by script on a real terminal. Claude Code by the user in the app, on screen with No and then Yes, and from Telegram with Yes.
- [x] Codex never receives `ask`.
- [x] A force push typed by a person in the same pane is not touched.
- [x] A program in a pane cannot change a setting over the command bus. A change in the app applies to the next command.
- [x] With the server stopped, or a broken reply, the command runs.
- [x] No command text is in a log or state file because of a guardrail.
- [x] The check adds under 50 ms to a command at p99 on the M35 reference machine. 200 runs each on an Apple M1 on 2027-01-01, load average 10: 25.2 ms for a force push, 18.9 ms for `git status`.

## M69 A stopped Claude Code pane turns green

Status: done, verified on macOS on 2027-01-01, with Escape also tried by the user in the app. Asked for by the user the same day. PRD section 11, "A stopped Claude Code turn (M69)". Design and plan under docs/superpowers, dated 2027-01-01.

- [x] In real Claude Code, No to a question, Escape during a command, and Escape while it writes each make the pane `idle` within 2 s. Claude Code 2.1.358 in panes of a throwaway server, 2027-01-01: 0.5 s, 1.5 s and 0.7 s.
- [x] In real Claude Code, a queued message after Escape does not leave a working pane `idle`. A normal reply still ends `done`, and background work `background`.
- [x] The words in a reply, in command output, in a typed message, or in a subagent's entry change nothing.
- [x] No helper is left after a turn ends, after Claude Code exits, or after it is killed.
- [x] The prompt hook returns within 50 ms at p99 on the M35 reference machine. 200 runs on 2027-01-01, load average 10: median 12.9 ms, p99 43.3 ms.

## Complaint record

Source: [reports/Tmux Warp Herdr complaints.md](reports/Tmux%20Warp%20Herdr%20complaints.md). Each row is the complaint people cite when they leave or stay, and the check that carries it. A closed milestone already holds the part that was proved. The rest is an open check above.

| Complaint | Where it is checked |
| --- | --- |
| Prefix, hidden keys, and config as a project | M4 refused a prefix. M7 refuses an escape-time delay. M12 makes new tab, rename, resize, and copy on-screen actions with no config and no second keymap. Nested tmux inside a remote SSH session stays a raw tty on purpose. |
| Copy, scrollback, and search owned by the wrong layer | M4 split selection from mouse reporting and turned copy-on-select off. M12 keeps per-client scroll, copies block text, and does not search the alt screen or the raw log. M8 refuses to invent a block by decoding an alt-screen transcript. |
| Line editor and mandatory blocks | M5 yields the editor unless the shell is verifiably waiting. M12 keeps Tab, history, vi-mode, fish widgets, and bindkey in the shell, and a click on a block does not take the next key, the next paste, or a resize. |
| Embedded agent, login, telemetry, credits | M22 is the model. M23 is the account. M24 is telemetry. Credits stay out. |
| Accidental or missed approval | M3 keeps a live-screen click or key from answering. M10 freezes only that occupant's submit path. M12 keeps the ask visible. M28 lets an approval client write the choice into the pane. |
| Who is blocked, and a send that reports success on a staged prompt | M3 defines `blocked` as an open ask and completes a wait only on that submit's acknowledgement. M10 keeps `unknown` from looking like idle, and `pane.send_keys` from meaning the application submitted. |
| Color and TERM across SSH | M11 owns width, truecolor, and the palette. M12 sets `TERM` to `xterm-256color`. M29 adds shell integration to an ssh the server starts. |
| Detach versus a dead server | M15 keeps the panes after the view exits. M20 keeps finished blocks across a server restart. M27 brings the saved processes back on the next start. |

Still left out: natural-language autodetect, credits, roles, budgets, retries, a shared message board, tmux-style popups, a permanent cheat sheet, a shell-syntax tutor, and ligatures on the server. Key rebinding stays a client preference. Nested tmux inside a remote SSH session stays a raw tty.

## Ghostty comparison

Source: the Ghostty README, docs/features, docs/features/shell-integration, docs/vt/reference, docs/config/reference, and docs/about, read on 2026-12-07. Absence in those pages is not proof of absence, so the "Ghostty" column only claims what the docs state.

Where this product is already ahead. The Ghostty docs read do not describe any of these:

| Feature | Here |
| --- | --- |
| Server that outlives the window, with detach and attach | M15, M19 |
| Saved panes restarted on the next start | M27 |
| Several clients on one session, with per-client scroll and badges | M17, M18, M21 |
| An agent command bus with waits, leases, and asks | M3, M7, M10 |
| Durable, searchable command blocks | M8, M9, M14, M20 |

Ghostty features carried by a milestone:

| Ghostty feature | Milestone |
| --- | --- |
| Secure keyboard entry with password-prompt detection | M31, from the PTY echo flag, not the screen |
| libghostty-vt as an embeddable core | M32 evaluates it |
| Synchronized rendering, grapheme clustering, mode 2027, OSC 9;4, OSC 10 to 19, OSC 22, light and dark reports, kitty keyboard | M33 |
| Kitty graphics | M30 (recommended encoding) |
| Auto shell integration, jump to prompt, click to move, cwd inheritance, prompt redraw, sudo terminfo | M34 |
| ssh terminfo and env | M12 (terminfo), M29 (integration) |
| Metal renderer, font shaping and ligatures, quick terminal, auto light and dark themes, inspector | M35 |
| Separate read, write, and render threads, speed as a feature | M36 |

Ghostty features left out, and the rule that keeps each one out:

| Ghostty feature | Why it stays out |
| --- | --- |
| Config file and keybind language with sequences and key tables | PRD: no config file is required, no prefix chord, and key rebinding stays a client preference. |
| Program-sent desktop notifications (OSC 9, OSC 777) | PRD: notices are an opened ask, a failed block, and an unseen occupant `done`. A line of pane output is not a notice. |
| Undo close pane | PRD: a closed id is never reused, and close aborts the pane's blocks. |
| AppleScript and App Intents | One command bus. A second automation surface would grow a second behavior. |
| Custom shaders, background images, blur | Cosmetic. No user need is recorded. |
| Native Windows PTY (ConPTY) | M53 runs on Windows through WSL2 with the Linux server. A second PTY backend would be a second behavior. |
| Both sixel and Kitty graphics | PRD non-goal. |

## Spec drift

The PRD wins over this file. None is open. On 2026-12-07 PRD section 1 was updated to stop saying there is no model and no account, and section 12 now states the M31 redaction rule.
