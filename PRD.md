# PRD: ptyra, a terminal for humans and agents

Status: in effect. Built milestone by milestone. [MILESTONES.md](MILESTONES.md) says which milestones are done.
Date: 2026-12-02.

This document is the product and protocol contract. It merges the first protocol and block-model sketch, the review of that sketch, the shared human/agent behavior, and the complaint record in [reports/Tmux Warp Herdr complaints.md](reports/Tmux%20Warp%20Herdr%20complaints.md). Where those sources disagreed, this file wins.

A builder should be able to implement milestone 1 from sections 6 through 12 without inventing a second product.

## 1. What this is

A local server owns the PTYs and the terminal emulator. Native clients (a TUI and a GUI) and control clients (scripts, agents, MCP) attach to the same workspaces. Clients are disposable. The session stays up while the server stays up.

The product takes three things that already work and refuses the three failures next to them.

- From tmux: the server owns the panes, and a person can detach. tmux's prefix, its private mouse mode, and its private scrollback stay out of the local client. One key opens the terminal view's panel (section 7).
- From Warp: a command is a block with an exit status, and a real editor can own the prompt. The editor steps aside unless the shell is verifiably waiting. The model is one explicit call (M22) and the account is a label inside the socket (M23). There is no natural-language autodetect, no credits, and no remote shell injector before M29.
- From Herdr: an agent is a named occupant of a pane. An ask is an object the human answers. The keyboard does not move to the agent. Occupant state comes from the agent client, because reading "blocked" off the glass is the bug Herdr still has open.

Humans and agents are two clients of one command bus. They share workspaces, panes, blocks, asks, and occupant names.

## 2. People

- A person who lives in a terminal and runs several long-lived panes, including over a laptop that sleeps.
- A person who runs coding agents in those panes and needs to see who is waiting, answer a question, and read what ran.
- An agent or script on the same machine that must run a command, read a bounded result, and wait for a specific submit without scraping the screen or stealing focus.

Remote collaborators and multi-user hosts are out of scope. v1 is one Unix user.

## 3. Goals

1. Detach and reattach without losing the shell, the layout, or the block history, for as long as the server process lives.
2. At a verified shell prompt, the human and `block.run` submit through the same server operation. The stored command is the bytes the server wrote.
3. When vim, ssh, or an agent TUI owns the screen, the pane is a raw tty. Selection, scroll, and find in the native client keep working for the primary screen and for shell blocks.
4. An agent can list panes, run one command, read its output in bounded text, and wait on that command's id. A timeout or a visible prompt is not success.
5. A question from an agent freezes that occupant's submit path until a human answers it from an authenticated view. A click on the live screen cannot answer it.
6. A slow or SSH-forwarded client never stalls the PTY reader.
7. History that a human searches, and that an agent reads, is the block. The raw PTY byte log is a capped debug trace.

## 4. Non-goals

These stay out of the product. A built-in model, an account, telemetry, a task board, a subagent sidebar, process resurrection, approvals that write into the pane, remote shell integration, and one image protocol are milestones M22 through M30 in [MILESTONES.md](MILESTONES.md).

- Natural-language autodetect and credits.
- Roles, budgets, retries, a shared message board, tmux-style popups, and a permanent cheat sheet.
- Teaching shell syntax, or replacing the shell's line editor, history, vi-mode, or custom widgets.
- Ligatures computed on the server, and implementing both sixel and Kitty.
- Per-agent access control beyond the single-user socket. Redaction of secrets in the log.
- Client-side echo prediction.

## 5. Invariants

Break any one of these and the product collapses back into tmux, Warp, or Herdr.

1. **Editor yield.** The prompt editor is on screen only when shell integration says the shell is at a prompt, the alternate screen is off, and the foreground program has not enabled mouse tracking. Missing OSC 133, an SSH session without integration, vim, and an agent TUI are a raw tty. Tab, history navigation, vi-mode, and custom widgets stay inside the shell. The editor shows the shell's completion candidates or it shows no completion UI. Selecting a past block moves the selection and leaves the keyboard on the prompt.
2. **Asks sit beside the tty.** An ask freezes that occupant's submit path and no other pane. An extension's ask (`extension.ask`) is only an alert and freezes nothing. It does not move the human's keyboard. A click or key delivered to the live screen is never mapped onto an answer. Notification helpers follow the same rule. Only a human view can answer. M28 lets that view write its choice into that pane. The live grid still cannot answer. One exception, for a reported agent and never for an ask: the user's own paired chat may message it and answer its permission question, on a pane a person turned on at a view (section 7, "Chat from your phone (M65)").
3. **State comes from the client that owns it.** `blocked` means that occupant has an open ask. `working`, `idle`, and `done` mean the agent client said so. An agent that is not an occupant may report its own state from its hooks with its pane's report token (section 11, "Agent reports (M44)"), and that report is the agent saying so. Anything inferred from titles, the grid, or a hook without that token is `unknown`. `unknown` must not render as idle and must not complete a wait. A wait completes when shell integration or the agent client acknowledges that submit. Bytes sitting on the screen are not acknowledgement.
4. **One size owner, one keyboard.** The PTY size changes only from the pane's size owner: the earliest attached grid client showing that pane (section 10, Resize). The focused view is a separate role: the view that most recently called `view.focus`, or the first view attached if none has. It receives OSC 52 and OSC 22 and its appearance answers mode 2031 and DSR 996, but it does not resize the PTY. Other clients, including every JSON-RPC client, do not resize the PTY. An API focus call moves the calling client's view or returns an error. It does not move every client's keyboard, and it does not return success while the view stayed put. A client whose protocol is too new disables the actions it cannot perform. It is not offered a path that restarts the server.
5. **The PTY reader never waits on a client write.** Each client has a writer task and one dirty frame. A full queue or an oversized diff becomes a snapshot. The child keeps running.
6. **Durability matches process lifetime.** Detach keeps the session. Server death ends live PTYs. On startup, `running` blocks are marked `aborted` at the last durable output offset. Historical ids survive. Live panes do not. M27 is the milestone that brings saved processes back.
7. **Blocks are the record.** Search, copy, and agent reads of command output use block text with a retention bound. The PTY byte log is capped, pinnable by copy-out, and is not the user-facing history. It will contain secrets if a program prints them. v1 does not promise redaction.
8. **An ssh the user types stays a raw tty.** No remote shell extension, no edited rc, no Warpify-style wrapper on it. Local shells are started by the server, so local integration is on the argv the server already controls. Since M29, an ssh the server itself starts (`pane.create` or `pane.split` with `ssh`) carries integration on its remote command, and nothing is left on the remote host after it exits.
9. **Single-user trust.** Both sockets are mode `0600` and owned by the user. Every principal the server records is a label inside that trust domain, not an isolation boundary. A view token stops one socket client from acting as another client's view, and the attach secret stops an agent using the documented socket API from posing as a view or answering its own ask. A process running as the same Unix user can deliberately read the mode 0600 secret file. `view.attach` refuses the server's own descendants (occupants included), every pane process this server started and its descendants, and any process still on a live pane's terminal or in the session of any pane this server started, closed panes included. A same-user process that both leaves the pane process tree and starts a new session (`setsid`) can still attach. Per-agent access control remains out of scope.
10. **Copy-on-select defaults off.** OSC 52 from a pane is delivered only to the focused native client.

## 6. Concepts

| Name | Meaning |
| --- | --- |
| Workspace | A named set of tabs. Optional root path, shown when a pane's cwd diverges. This is the "session" in the first sketch. |
| Tab | An ordered group of panes inside a workspace. |
| Pane | One PTY, one emulator, one output log, one input log. |
| Size owner | Per pane: the earliest attached grid client showing that pane. A grid client bound to a view shows that view's pane, and an unbound one shows the primary pane. The only client whose resize changes that pane's PTY. |
| Shown pane | The pane one view displays and types into, set by `view.show` (M40). Unset, it is the primary pane for the screen and the keyboard pane for input. It never moves another view or the keyboard. |
| Primary pane | The first open pane by creation order. When it ends, the next open pane becomes primary. |
| Input lease | The right to write to that PTY. One holder. Viewers do not send keys. |
| Occupant | A named agent process in a pane. The name clears when that process exits. Unique among live occupants. Pattern: `[a-z][a-z0-9_-]{0,31}`. |
| Block | One foreground command. Offsets into the output log. Rebuildable from the log plus the side records written at start. |
| Ask | A question with options, outside the PTY byte stream. |
| Submit | The server operation that writes a command and a newline to a pane at a clean prompt and opens a block. The editor and `block.run` both call it. |
| Principal | Who submitted, as a label inside the single-user trust domain (invariant 9), not a credential. It is the stored account label when one is set. Otherwise it is `native` for input from a view and `api` for a control-socket submit. A block records the submitter's `via` and principal, and an earlier different author of the same line in `routed_by`. |

Closed workspace, tab, pane, and block ids are never reused. A pane keeps its id for the life of that PTY. Occupant names are not pane ids.

Spawn environment, set by the server and not a security boundary:

```
PTYRA_WORKSPACE_ID
PTYRA_TAB_ID
PTYRA_PANE_ID
PTYRA_SOCKET          # JSON-RPC socket
```

Server-tracked pane context, updated from OSC 7 and the local launch argv: `cwd`, `repo_root` when discoverable from `cwd`, `host`, `shell`, `integration` (bool).

## 7. What a person sees

**View tokens (M38).** `view.attach` returns an id and a token. The view keeps the token in memory for input, clicks, answers and appearance changes. This proves which view sent input without assigning permissions to agents. Guardrails (M68) are advice to an agent's own hook, not a permission system.

**Terminal view (M37).** The terminal view reserves one key (Ctrl-] by default). It opens a panel. There is no prefix keymap. Press it twice to send it once. Escape or the same key closes the panel and returns to the live grid. While open, the panel takes the keyboard. Scroll, prompt jumps and find use this client's primary screen history and block commands. The panel lists open asks without focusing their panes. Only picking a declared choice there calls `view.answer`. After a successful answer, the panel shows any remaining asks or returns to the live screen. A key on the live grid never answers an ask.

The native client shows the workspace tree, panes, and occupant names with a state that obeys invariant 3. `unknown` is labeled unknown.

**At a verified prompt.** An editor is bound to the prompt line. Submit sends the line through Submit. A dirty line is visible to API clients as `pending_input`. The shell's own history keys keep working because the editor has yielded them. Once a line is submitted, the prompt is no longer waiting: keys typed before the shell starts the command go to the PTY as type-ahead, as in any terminal. Keys the editor still holds when the shell starts a command are written to the PTY then, not dropped.

**Anywhere else.** The pane is the emulator grid. Mouse selection is a client gesture. Mouse reporting still goes to the program when the program asked for it: in the desktop app and the browser terminal a click or a drag then goes to the program, and Shift with it selects text instead. Those are different paths, which is the bug tmux cannot fix from inside the xterm mouse mode. Scroll position is per client. Search in the primary screen searches that client's scrollback and the block index. Search does not search alternate-screen redraws.

The terminal view uses `view.frame.paint` for colored rows when present and falls back to `text`. It shows the newest history rows in order and clips each row to the host width.

**Blocks.** Rendered as a history view on the primary screen: command, cwd, exit, duration, via (`client` or `api`), principal. Failure is marked from the exit code. Clicking a block selects it and does not focus it. Re-run calls Submit with `command_typed` and the block's cwd. It does not reconstruct the shell's environment.

**Asks.** Shown on the occupant and in a list the human can open without focusing the pane. Answering sends `view.answer`. Only a declared choice writes keys.

**Focus and badges.** API splits, occupant starts, and notifications do not move the keyboard. "Done" and "failed" are per client. Looking at the pane clears that client's badge only.

**Notifications.** Default subscription for a human client: ask opened, block failed, occupant `done` while unseen. Not every line. Not a bell flood. A detached client finds the same open asks on attach.

**Clipboard.** Copy is explicit. OSC 52 is forwarded only to the focused native client.

### Desktop app (M40)

A separate Tauri app for people who would rather click than type, on macOS, on Linux (M52), and on Windows through WSL2 (M53). It finds the server at its per-user location or starts one there (section 13, "Desktop app (M40)"), and closing it leaves the server and every shell running. A top bar holds tabs with state dots, a new-tab button, and three toggles that show or hide the left, right, and bottom panels, remembered between launches. Each toggle follows the panel assigned to that position in Settings. The left navigator is the tree of workspaces, tabs, and panes with each occupant's state, plus counts of open asks and failed blocks. Clicking a pane shows it: the center draws that pane's cells and takes its keys and paste through `view.show` and `view.input`. Since M42 the center tiles up to four panes ("Split panes (M42)" below). An open ask for a shown pane is a banner above that pane, with one button per declared choice, and only those buttons answer it. With the navigator hidden, the banner and a dot on the tab still show an open ask. The bottom drawer is that pane's block history with search. `unknown` is drawn as unknown. The window's activation calls `view.focus`, and while it is active and the shown pane has `secret` set, macOS secure event input is on. The app's Rust core holds the sockets, the attach secret, and the view token. Its web UI reaches the core only through Tauri's in-process messages, and the app opens no listening port. A full 200x60 repaint is under 8 ms and a keystroke reaches the screen within 16.7 ms, both at p99 on the reference machine.

### Split panes (M42)

A tab in the desktop app shows one to four panes at once, in at most two columns and two rows. The server owns each tab's arrangement (section 13, `tiles`), and the app draws it with even halves. Each tile is its own view with its own grid connection, so every per-view rule holds per tile: keys and paste go to the shown pane, the earliest grid client showing a pane sizes it, and secret input follows the view. Exactly one tile is focused. Keys and paste go only to it, and clicking a tile focuses it without writing to any PTY. The focused tile's view is the one the window's activation focuses. Each tile has a header with the pane id, its ssh destination or directory, and its agent state (`unknown` stays unknown), plus buttons to split right, split down, zoom, and close. Closing a pane whose block is running asks first. An open ask is a banner over its own pane's tile only. The history drawer and status line follow the focused tile. Clicking a tiled pane in the navigator focuses its tile, and clicking an untiled pane shows it in the focused tile, which changes only that tile's view. While a tab is zoomed, showing another pane, or splitting to make one, zooms that pane and keeps the zoomed layout. Unzoom restores every pane in the tab. A split runs a local shell or, with an ssh destination such as a Tailscale host name, `pane.split` with `ssh` (M29). The app remembers a destination once a shell there reports its host. When an ssh pane ends before that, its tile closes and the status line says the ssh ended before a shell started, and the destination is not remembered. Menu accelerators split right (Cmd-D), split down (Cmd-Shift-D), move focus between tiles (Cmd-Option-Arrow), zoom (Cmd-Shift-Enter), and close (Cmd-Shift-W), and never reach a PTY. A split the arrangement cannot take is disabled and says why. The terminal view and the native window still show one pane.

The current tab has a pencil to rename it. Double-clicking a tab or pressing F2 on it also opens the rename dialog. Closing a tab always asks for confirmation and shows how many shells will end and any known running agents or commands. The app shows the next tab, or the previous one if there is no next tab, then calls `pane.close` for each open pane of the chosen tab. The last tab with panes cannot be closed this way. The + button shows the tab it makes.

### Notifications (M43)

The server keeps one `notifications` stream for every client (section 13), and each entry names its pane. Five things go in it: an opened ask, a block that finished with a non-zero exit, an occupant that reports `done`, and a reported agent (section 11, "Agent reports (M44)") whose state becomes `blocked`, `done`, or `background`. A reported `working`, `idle`, or `clear`, pane output, a bell, and a title change go in nothing. A report that repeats the pane's current state adds nothing.

The desktop app reads that stream once, however many tiles it shows, and reacts to an entry only when the user is not looking at that pane: the window is not the active one, or the pane is not on screen in the shown tab. Every such entry replaces the previous unseen entry for that pane until the user looks at it. Only the Dock bounce and notification banner are limited to once per pane in 5 seconds. The Dock icon bounces once when the window is inactive. Clicking the Dock icon while entries are unseen shows the pane of the latest one. When macOS allows the app to post notifications, which the user may first have to turn on in System Settings, a reaction also posts one. Its title is the pane's agent or occupant name, or the pane id, and its text is the ask's prompt, the failed command and its exit, or the new state. Clicking it brings the window forward and shows that pane. Showing a pane, from the Dock or a notification, puts it in its tile when it is tiled in some tab and otherwise in the focused tile. When macOS refuses notifications, the app posts none and nothing else changes. A reaction never writes to a PTY, never answers an ask, and never moves another client's focus. The Dock badge counts each pane once if it has an open ask, has no occupant and a reported agent that is `blocked`, or is in the current tree and has an unseen entry. An open ask counts even before its pane appears in the tree. The badge clears at zero. On macOS the app draws the badge on its own Dock icon, because macOS can hide the system badge of an app and gives no reason, so the badge needs no permission. The app asks macOS for permission once. Turning notifications off is macOS's own setting.

### Quick switcher (M45)

In the desktop app, Cmd+P (the menu item "Go to Pane...") opens a switcher over the panes. It lists first the panes that need the user: an open ask, a pane with no occupant whose reported agent is `blocked`, and a pane with an unseen notification entry (M43), newest first, one row per pane. Then it lists every other pane. A row shows the pane's agent or occupant name or its id, its ssh destination or directory, and its tab. Typing filters the rows: every word typed must appear, ignoring case, in the pane id, the agent or occupant name, the host, the ssh destination, the directory, or the tab title. Up and Down move the selection, Enter or a click shows that pane the way the navigator does, and Escape closes the switcher. While it is open no key reaches a pane, and opening or using it writes nothing to a PTY and answers no ask. The terminal view, `ptyra window`, and the Orca panel have no switcher.

### Chat, panels and border colors (M46)

The desktop app and the browser terminal have three panel positions, left, right, and bottom. Settings assigns Navigator, Chat, or History to each, or hides it. The default is Navigator left, Chat right, History bottom. The top bar's three toggles show or hide whatever sits at each position, and the inner edges resize the panels.

Border colors come from named profiles in Settings. A profile gives the navigator and the history panel one color each, and each of the four tile positions four colors, one per state: free, busy (a `working` agent or occupant, a `background` agent, or a running block unless its agent reports `idle` or it runs a recognized agent with no report and no occupant), done (a block that finished with exit 0, for four seconds, or a `done` agent or occupant until its next state), and needs attention (an open ask, an unseen failure, or an agent or occupant in `blocked` or `waiting`). The default profile is a blue navigator, orange history, and green, yellow, purple, and red for the four states. A tile's border, the focused tile's header divider, its navigator dot, and Chat's accent all use the pane's current state color. Profiles are stored with the app's preferences, and an unknown state is drawn as free, never as a reported state.

Chat follows the focused pane. Its destination is Terminal, a subscription (Claude Code, ChatGPT through Codex, Grok), or a model from a provider added in Settings. Terminal pastes the text and Enter into that pane through the normal input path. A subscription runs that vendor's own signed-in CLI once per message, from an empty temporary directory, with its tools, hooks, memory, and session saving off, and the prompt on stdin. A provider is an OpenAI-compatible base URL (HTTPS, or HTTP on loopback) with model ids, and its key is kept in the macOS Keychain or the Linux Secret Service, never in the preferences file. Every model destination receives that pane's earlier Chat turns, from any model, newest first up to 32,000 characters, ahead of the new message. Text sent to the terminal is not part of that context, shell output is never sent unless the user selects it and adds it ("Selected text (M55)" below), and a reply is never written to a PTY. Pasted images and attached files go with the message. For Terminal they are saved owner-only under the state directory and their quoted paths are pasted. The stop button cancels a running request. Completed exchanges are stored per pane in `{state}/chat.sqlite` (0600) and come back after a restart.

The browser terminal is the same web UI served by `npm --prefix web run browser`. The launcher listens only on 127.0.0.1 on a free port and prints a private link whose fragment holds a random key. A WebSocket upgrade must carry that key as its subprotocol and the launcher's own origin, and each accepted socket runs one `ptyra-browser` process that holds the sockets, the attach secret, and the view token the way the desktop app's Rust core does. Stopping the launcher leaves the server and every shell running.

On a clean shutdown the server saves recent primary-screen rows and their colors for each open pane in `{state}/scrollback.json` (0600), trimmed to a bound. The next start places those rows above the new shell's output as scrollback. They are never written to a PTY or sent as input. A crash or force quit loses output since the last clean shutdown.

### Copy an agent's reply (M67)

Chat shows a Copy reply icon under each model reply, never under a person's message. It copies the exact message text. A pane header shows the same button before GitHub only while the server holds its agent's latest finished reply. It copies the raw markdown without terminal wrapping. Both buttons are visible without hover, keyboard reachable, and show a check mark and Copied for about 1.5 seconds, or Copy failed. A narrow header keeps its other buttons visible.

A reply proved with the pane's `PTYRA_REPORT` is held in memory even when chat is off. Up to 200,000 characters are kept whole. A longer reply drops the previous one and keeps nothing. An empty reply changes nothing. Closing the pane, its process exiting, or clearing its agent drops the reply. The text is never saved or added to an event for copying. Chat delivery stays unchanged and takes at most 12,000 characters. An off pane still emits no chat event and returns a null id. The tree carries only `reply: true` while text is held and omits it otherwise. A change wakes `view.frame` and changes its version. `pane.reply { client, token, pane }` needs a view's token and returns `{ text }`, or `NoReply`. An older server without the marker shows no button.

### Speaking to Chat (M62)

On a Mac, the desktop app's Chat has a microphone button beside Attach. It puts the keyboard in the message box and starts macOS's own dictation there, the same one as Edit, Start Dictation. The words appear in the box as the user speaks, and nothing is sent until the user presses Send or Enter. macOS shows when it is listening and ends it, asks for its own permissions, and picks the language and whether speech stays on the Mac. ptyra never opens the microphone, records nothing, and sends no audio anywhere. The button is disabled while a reply is running. The Linux and Windows apps and the browser terminal do not show it: Windows has Win+H, and a phone's keyboard has its own microphone.

### Quitting (M64)

Quitting the desktop app from its menu, with Cmd+Q, or by closing its window asks what happens to the server when a pane has an agent or a command running. The question counts the open shells and names what is running. Keep running, which has the focus, quits and leaves the server and every shell running. Stop everything stops the server the way a normal stop does (SIGTERM) and quits, so the next start reopens the panes in their directories and offers to resume agents (M48). If the server cannot be stopped, the app stays open and says why. Cancel and Escape stay in the app. With nothing running, or no running server, the app quits without asking and stops nothing.

A second request to quit before the answer quits and leaves the server running, so a window that cannot draw the question never traps the user. A quit from macOS itself (logging out, restarting, the Dock menu) is not held up by the question and leaves the server to macOS. On Windows, where the server runs inside WSL2, closing the window quits as before. Only a person's click stops the server. It is not on the command bus.

### Chat from your phone (M65)

The Telegram and Slack extensions let the user talk to the agents in their open panes from a private chat. A message reaches the agent already running in the pane, so the pane stays the one conversation. Chat never starts a pane and never reaches a shell.

**The switch.** Each pane has a chat switch, off at first, that only a person at a view can change (`pane.remote { pane, to }` with a view's token). `to` names the one chat the pane talks to, `telegram` or `slack/<team id>`, or is null for off (M66). The part before `/` is the extension, which must be enabled and allowed to send. No other chat can message the pane, answer its questions, or receive its text. A restart keeps the switch, a new pane never inherits it, and a pane started with `ssh` cannot turn it on. A switch saved as on before M66 is `telegram`. The tree carries it as `remote`, and carries `from_chat` while the last message sent in that pane came from chat, which the header shows.

**Who may send.** `agent.send`, `agent.decide` and the `agents` event stream answer only on the fd 3 connection of an enabled extension whose manifest has `"agent_send": true`. A program in a pane, another client, or another extension gets `Rejected`. `agent.send` and `agent.decide` carry `to`, the chat the message came from. An extension can name only its own chats, and the server refuses a chat that is not the pane's, so one Slack workspace cannot reach another's pane. The event stream gives an extension only the events of its own chats.

**When a message is typed.** `agent.send` writes only when the pane's switch names that chat, the pane's agent last reported `idle` or `done` and its command still runs, nobody else holds the lease, no ask is open, the program has not turned echo off to hide input, and the person has typed nothing in the pane since their last Enter. Keys that answer a `blocked` agent do not count as typing. A program other than the shell must be reading the terminal, checked at that moment, and it must be the same process, by id and start time, as when the agent last reported. In a group of processes that is the oldest one that is not a shell. A killed agent reports nothing, so this keeps a message from a second shell it leaves in front, or from a script that ran it and then became a shell. The one gap is a script that starts a helper in the background before the agent, when the helper outlives a killed agent and the script then becomes a shell. The server checks and pastes in one step. The text is at most 8,000 characters, loses every control character but newline and tab, and may not start with `!` or `/`, which agents run as shell or session commands. It is written as one bracketed paste, and Enter follows 0.3 s later, because Claude Code can drop an Enter that arrives with the paste. Enter is skipped when the agent has left or started something else by then, so it never reaches a shell. A second message in that gap gets `Busy`. `pty_in` marks both `chat`. A refused message writes nothing and names the reason.

**Replies and questions.** While the switch is on, the hooks of an agent in a local pane hand its final reply to the server, and Claude Code's also hands over a permission question and waits up to 10 minutes for a decision. The hook proves its pane with `PTYRA_REPORT`. The server passes the text only to such an extension, keeps it in memory only, and never logs it. The pane shows Claude Code's question all the while, and the first answer, from the pane or from chat, is the one that counts. A decision belongs to one question, allows only that call, and adds no rule. It makes a `blocked` report `unknown` at once, as an answer in the pane does. A question shows the whole call, not only its command. A question closes when the agent reports anything later, exits, or the switch goes off. Each reply and question belongs to the chat the pane had when it was made. Turning the switch off or to another chat closes the question and drops that pane's text that has not reached the chat yet. Codex shows nothing while its hook runs and Grok has no such hook, so their questions are alerts without buttons. With the switch off or no server, hooks add no wait and send nothing.

**The Telegram extension** answers one private chat, paired by a one-time code shown in the app. Everyone else gets no reply. It polls and opens no port. The bot token is in the Keychain or Secret Service. A message names its pane by title or id, or replies to one of that pane's messages, and is never sent to a guess. One message per pane waits while the agent is busy. Setup says that replies and commands pass through Telegram and that bot chats are not end-to-end encrypted.

**The Slack extension (M66)** does the same in a direct message with the user's own Slack app, in any number of workspaces, each paired by its own code. It connects out by Socket Mode and opens no port. It acts only on direct messages and button presses from the paired person in that workspace, handles each message once, and never types one older than 5 minutes. The two tokens of each workspace are in the Keychain or Secret Service. A chat lists only its own panes and says nothing about any other. A question is shown whole, with hidden characters made visible, or has no Yes button. Setup says that a workspace's owners may be able to read or export what passes through it.

### Look (M63)

Settings has a Look section that changes terminal colors, font, and the zsh prompt inside ptyra only. iTerm, `~/.zshrc`, and `~/.p10k.zsh` stay as they are. With nothing saved, ptyra looks as it did before this milestone.

The server stores colors and prompt in `{state}/look.json` (0600), written through a temporary file and a rename. The default look is `{"colors": null, "prompt": {"style": "shell", "items": ["path", "branch", "duration"]}}`. `colors` is null, meaning today's colors, or `{name, foreground, background, cursor, ansi}` with 16 `#rrggbb` colors and a name of 1 to 40 characters. `style` is `shell`, `simple`, or `two-line`. `items` is a subset of `path`, `branch`, `time`, and `duration` without repeats; the prompt always draws them in that order. Unknown extra fields are ignored. A missing, damaged, or invalid file loads the default.

`look.get {}` returns the saved look. `look.set { client, token, look }` needs a view's token, like `view.answer`, so a program in a pane cannot call it. A missing or mismatched token gets `Rejected`. A bad color, unknown style, unknown item, or repeated item gets `Invalid look`. Both change nothing. A successful set saves the look, returns it, and recolors every open pane at once, including text already on screen. New and restarted panes get the look too.

The theme sets the emulator's default foreground, background, cursor, and the first 16 palette entries. Entries 16 to 255 stay the emulator's built-in colors. OSC 4, 10, 11, and 12 then answer with those defaults, and a color a program set itself still wins until the program resets it. Appearance reports do not overwrite a theme's foreground, background, or cursor. Colors a program set as exact RGB do not change.

The font and size stay with the app's preferences, beside the border colors. They are not on the bus.

The prompt style applies to local zsh panes opened after Save. Open panes keep theirs. bash, fish, nushell, elvish, and ssh panes keep their own prompt. When the style is not `shell`, a new local zsh gets `PTYRA_PROMPT`, for example `two-line:path,branch,duration`. The hooks read it and unset it, so a child does not see it. Before the user's `.zshrc`, that shell sets `POWERLEVEL9K_INSTANT_PROMPT` off for itself only, not exported, and does not delete or rewrite `~/.cache/p10k-instant-prompt-*`. After `.zshrc`, the hooks call `prompt_powerlevel9k_teardown` if it exists, then set `PROMPT` and `RPROMPT` in a precmd that runs after every other theme hook and before the 133 marks.

`simple` is the items, then `❯ `, on one line. `two-line` is the items on one line, then `❯ `. Items are two spaces apart. Path is color 4, branch 5, time and duration 8. The arrow is 2, or 1 after a failed command. Time is when the prompt appeared, `%D{%H:%M}`. Duration appears after a command of 3 seconds or more, as `47s`, `2m 47s`, or `1h 2m`. The branch is `git symbolic-ref --quiet --short HEAD`, else `git rev-parse --short HEAD`, with errors hidden and no `git status`. A folder that is not a repository, a detached HEAD, or a missing `git` prints no error in the prompt. The branch and duration go in `psvar` and print with `%Nv`, and the path prints with `%~`, so a folder or branch named with `$(...)`, `%`, or backquotes is shown as text and never run.

### Guardrails (M68)

An agent in a local pane can be stopped before it runs a risky shell command. Guardrails catch mistakes. They do not contain an agent, and they never touch a command a person types. Each rule is set to Block, Ask me or Allow, and is on with its default when nothing is saved.

| Id | Settings label | Default | Matches |
|---|---|---|---|
| `disk` | Erase a disk | Block | `mkfs*`, `newfs*`, `diskutil` erase, partition and zero commands, `dd of=` or a redirect to a disk under `/dev` |
| `delete` | Delete files outside the project folder | Ask me | `rm`, `rmdir`, `unlink`, `shred`, and `find` with `-delete` or `-exec rm`, on a path outside the project, or on the project folder or its `.git` itself |
| `push` | Force push | Ask me | `git push` with `--force`, `-f`, `--force-with-lease`, `--mirror`, or a `+` refspec |
| `discard` | Throw away uncommitted work | Ask me | `git reset --hard`, `git clean -f`, `git checkout -f` or `checkout -- <path>`, `git restore` of the working tree, `git switch --discard-changes`, `git stash drop` and `clear` |

- The project folder is the git root of the folder the agent's call names, or that folder when there is no repository. The home folder and those above it are never a project.
- Temporary folders (`$TMPDIR`, `/tmp`, `/private/tmp`) count as inside, but not the temporary folder itself.
- Symlinks in a path's parent folders are resolved before comparing.
- A path ptyra cannot work out, such as `rm -rf $DIR`, counts as outside. It can work out `$HOME`, `$PWD`, `$TMPDIR`, `$(pwd)`, `$(mktemp -d)`, and a variable the same command set to something it can work out.
- A command is split at `;`, `&&`, `||`, `|`, `&` and new lines, outside quotes. Each part is checked, also inside `if`, loops, `{ }` and `( )`. A `cd` changes the folder for the parts after it, and one inside `( )` only until the closing bracket.
- `sudo`, `env`, `command`, `exec`, `nohup`, `nice`, `time`, `timeout`, `xargs`, `rtk`, leading assignments and a full path such as `/bin/rm` are looked through. So are `sh -c`, `bash -c`, `zsh -c`, `eval`, and git's own options such as `-C`.
- Text that is not run matches nothing: `echo "rm -rf /"`, a commit message that names a command, and the body of a heredoc being written to a file. A heredoc fed to a shell is checked.
- When several rules match, the strictest setting wins: Block, then Ask me, then Allow.

1. Each agent's `PreToolUse` hook for its shell tool also runs `ptyra hook <agent> guard`.
2. That program checks the command itself. The command never goes to the server, so it cannot be logged there, and a slow disk cannot hold up a pane.
3. Only when a rule matches, it asks the server for the settings with `guard.get`.
4. The hook prints the agent's answer, or nothing for `allow`. Nothing means no opinion: the agent's own permissions still apply, and ptyra never approves anything.

| Setting | Claude Code, Grok | Codex |
|---|---|---|
| Block | deny | deny |
| Ask me | ask | deny |
| Allow | nothing | nothing |

The reason names ptyra, the rule and where to change it, and tells the agent not to work around it: "ptyra blocked this: Force push. Ask the user to run it or change Settings, Guardrails. Do not try another way." For Codex on Ask me it adds that Codex cannot ask here.

An `ask` appears as the agent's own question. In Claude Code it turns the pane red and, where chat is on, goes to the phone as any permission question does.

If the server is missing, slow (1 s) or returns an error, the hook prints nothing and the command runs. A ptyra problem never stops an agent.

Neither the command nor the decision is logged.

Settings, Guardrails: four rows, each with Block, Ask me and Allow. Under them:

> These catch mistakes. They do not contain an agent: a command inside a script is not seen. Codex cannot ask, so Ask me blocks there. Codex has no guardrails until you trust ptyra's hooks. Grok needs its hooks saved again.

- `guard.get` reads the settings. `guard.set { client, token, guards }` changes them and needs a view's token, as `look.set` does, so a program in a pane gets `Rejected`.
- They are saved in `{PTYRA_STATE}/guards.json`, mode 0600. The server reads the file only when it starts. A change in the app applies to the next command, with no restart.
- A missing file means the defaults. A broken file or an unknown value means the default for that rule, never Allow.
- An agent running as the user can edit that file. The next server start would then use it.

Not checked:

- Scripts, `make` targets, and programs that delete files themselves.
- A command ptyra cannot read: over 64 KB, nested too deep, or with an unclosed quote. It runs, because most are long files being written.
- Panes started with `ssh`, whose hooks have no ptyra to ask.
- Claude Code or Codex started by another agent, or by full path, which gets no ptyra hooks.
- OpenCode.
- File edits and other tools. Only the shell tool is checked.

### Selected text (M55)

In the desktop app and the browser terminal, releasing the mouse on a selection opens a small popup beside it. Copy-on-select stays off: selecting alone copies nothing and sends nothing. The popup offers:

- **Copy** puts the text on the clipboard.
- **Add to Chat** shows the Chat panel and puts the text, fenced, in that pane's draft with the keyboard in the message box. It never sends. While that pane has no agent, a destination still at Terminal is cleared, also when the agent exits before the user sends, so the user picks who to ask and the text cannot run as a command by accident. The choice is absent when Settings hides Chat and on a phone-width screen, which has no Chat.
- **Add to** an agent, for each agent on screen, starting with the selected pane's own. It pastes the text into that agent's pane through the normal input path, without Enter, and focuses it. An agent is a reported agent or a known agent CLI that is the pane's running command. An occupant is not offered: it is a separate process, and its pane may be at a shell prompt. That last case only names a paste target. It never sets or implies a state. A pane with an open ask, or any pane while a control client holds the lease, is not offered.

Output that leaves the selected text in place leaves the selection too. Output that moves it removes the highlight, and the open popup keeps the text that was selected. Escape closes the popup and does not reach the program. A click elsewhere closes it, and so does typing, which still goes to the program.

### Past commands while typing (M58)

In the desktop app and the browser terminal, typing at a prompt opens a small menu at the cursor with up to six past commands that match, newest first, those that start with the typed text before those that contain it. Letter case does not matter. It opens from two characters, and only while the prompt editor holds the text: not in a program, not after Tab or an arrow hands the line to the shell, not in a scrolled-back pane, and not on a phone, whose text goes straight to the shell.

The commands are ptyra's own blocks from every open pane, each as the shell reported it when that report is verified (section 11), else as typed. The shell's history file is not read. A command that started with a space, held a control character, or named a program the shell did not find (exit 127) is left out.

Down enters the menu, and Up and Down move in it. With a command highlighted, Tab or Enter replaces the typed text with it, and a click does the same for any row. Picking never runs a command. With nothing highlighted every key keeps its meaning, so Enter runs exactly what was typed, Tab completes, and Up is the shell's history. Escape closes the menu until the prompt is empty again and does not reach the shell.

### Worktree per pane (M47)

A split can start its pane in a new git worktree. `pane.split` (and `pane.create`) with `worktree: { branch }` runs `git worktree add` from the source pane's last OSC 7 directory, which must be inside a git repository, creating `branch` from that repository's current HEAD when it does not exist. Ptyra disables Git hooks and filesystem monitors for these calls and rejects a repository whose own config (not the user's global or system config) sets any `filter.*`. The main checkout determines the destination even when splitting from a linked worktree. The worktree goes under `{repo}/../{repo-name}.worktrees/{branch}` and the new shell starts there. A branch name git rejects, a directory that is not a repository, or an existing path returns `Rejected` and starts no shell. The tree carries each pane's `branch` and `worktree` path, and the tile header and the navigator show the branch. Closing the pane never deletes the worktree or the branch: the user removes them with git. A restart brings the pane back in the same directory like any saved pane. The desktop app's split menu offers "Split right in worktree" and "Split down in worktree", which ask for a branch name. ptyra does not diff. Merging and opening pull requests belong to the GitHub extension (M56).

### Resume agents after a restart (M48)

The server remembers, for each pane, the last agent that reported its state there (M44), and saves that name with the layout. When a restart brings a pane back and that agent was `claude`, `codex`, `grok`, or `opencode`, the server opens an ask on the pane: "Resume {agent}?" with the choices Resume and Skip. Resume declares the keys of that agent's own resume command (`claude --continue`, `codex resume --last`, `grok --continue`, or `opencode --continue`, then Enter). An agent is resumed only if it reported its state with `ptyra report` (M44), so OpenCode needs a plugin that calls `ptyra report opencode <state>`, the way Claude Code and Codex use their hooks, and Skip declares no keys. As with every ask, only `view.answer` writes, the keys go once through the normal input path, and nothing is typed before the user answers. The ask is opened only after the shell reports its first prompt, and an ask left open is cancelled when the user types into the pane. Any other agent name, or a pane whose last report was more than seven days before the shutdown, gets no ask. A pane with no report stays as it is.

### Attach from another device (M49)

The browser launcher can be reached from the user's other devices over Tailscale. `npm --prefix web run browser -- --tailnet` binds to this machine's Tailscale IPv4 address (100.64.0.0/10), found with `tailscale ip -4`, instead of 127.0.0.1, and prints a link with that address. Without the flag, or without a Tailscale address, it binds to loopback exactly as before. Every existing check stays: the random key in the link's fragment, the key as the WebSocket subprotocol, and the launcher's own origin and host. The key is new for each launch, and the launcher prints a warning that the link grants shell access. On a screen narrower than 700 CSS pixels the web UI shows one pane at a time with the navigator as a drawer, and the on-screen keyboard's text reaches the shown pane through paste, so a phone can read a pane, answer an ask, and type a command. Below 700 CSS pixels, each pane shows Ctrl+C and Return buttons that send `\x03` and `\r` through the normal input path. The launcher never listens on any other interface and never on 0.0.0.0.

### Extensions (M50)

The command bus is the extension interface. An extension is a separate program that talks to the server only through the control and grid sockets, under the same rules as any client. The server never loads an extension's code into its own process. Extensions live under `extensions/{name}` in this repository, each with its own README, build, tests, and an `extension.json` manifest: `name`, `version`, `description`, `kind` (`service` or `view`), `run` (an argv relative to the extension's directory), `methods` (the method names it may claim), and `platforms`. `cargo build -p ptyra` does not build them and the desktop app does not bundle them.

**Kinds.** A `service` extension serves methods or watches events and is started and stopped by the server. A `view` extension shows panes to a person, like the browser terminal or the native window, and must attach as a view, which invariant 9 forbids to the server's own descendants. So the server never starts a view extension: the desktop app, or `ptyra extension run {name}` from a terminal outside every pane, starts it.

**Install.** The catalog is `extensions/catalog.json`, shipped inside the app and the `ptyra` binary for that release: each available extension's name, version, description, kind, platforms, and, per platform, an HTTPS archive URL and its SHA-256. An archive holds native binaries and static files only, so installing needs no compiler, Node.js, or other runtime. Installing downloads the archive with curl, checks the SHA-256 against the catalog, unpacks it into a staging directory under `{state}/extensions`, and renames it to `{state}/extensions/{name}` only when it is complete. Downloading, unpacking, and building run beside the main loop, so no pane waits for them. Installing over a running `service` extension, as Update does, replaces its process. A wrong hash, a failed download, or a platform the catalog does not list installs nothing and says why. `PTYRA_EXTENSIONS_URL` replaces the archive base for tests and mirrors, and the hash check still applies. Uninstalling stops the extension and deletes `{state}/extensions/{name}`, and data the extension wrote elsewhere in `{state}` stays. Installs from anywhere other than the catalog are out of scope, except `ptyra extension install --from {dir}` for developing an extension, which runs the manifest's `build` command in that directory and installs the result.

**Enable, disable, reload.** `{state}/extensions.json` records each installed extension's version and whether it is enabled. An extension is enabled when installed. The server starts every enabled `service` extension after it starts listening, and starts or stops one as soon as it is enabled or disabled, so no restart of the server or the app is needed. It starts the process with its working directory set to the extension's directory, with neither `PTYRA_STATE` nor the attach secret in its environment, and with one end of a connected socket pair as fd 3 (`PTYRA_EXTENSION_FD=3`). That connection is the extension's control connection: it may call any control method and may claim only the methods its manifest lists. It is not a view. Stopping sends SIGTERM and SIGKILL 2 s later. A process that exits on its own is restarted after 1 s, doubling to at most 60 s, and its state is `crashed` meanwhile. One that ran for at least 60 s starts over at 1 s. The last 64 KiB of its stdout and stderr are kept in `{state}/extensions/{name}.log`. Reload stops it, reads the manifest again, and starts it, so a new version or a fixed build takes effect at once. A disabled `view` extension cannot be started and a running one keeps running until it exits.

**Methods.** An extension claims methods with `extension.register { name, methods }` on its fd 3 connection, or, for a `view` extension, on a control connection that also sends the attach secret (M39). Every claimed method must start with `{name}.` or be one of the method names a moved feature already used (M51), and must be listed in its manifest. A claim on a core method, on a method another live extension holds, on a method its manifest does not list, or without fd 3 or the secret is `Rejected` and claims nothing. The server forwards a call to a claimed method, with its params, to the extension's connection as `{"extension_call":{id, method, params}}`, and returns the extension's `{"extension_reply":{id, result}}` or `{"extension_reply":{id, error}}` to the caller unchanged. A call to a method whose extension is not connected returns `Unavailable` and writes nothing. When the connection closes, its claims end. Forwarding runs beside the main loop with a 5 s timeout, after which the caller gets `Unavailable`, so a slow extension stalls no pane.

**Pane labels.** An extension may set one short label per pane with `extension.label { pane, text, url? }`: plain text up to 60 characters and an optional `https` URL. The tree carries each pane's labels with the extension's name, and the tile header and the navigator show them after the pane's state. Clicking a label with a URL opens it in the system browser, and nothing else happens: a label never writes to a PTY, never answers an ask, and never changes a pane's state. Empty text clears it. Disabling, uninstalling, or disconnecting the extension clears its labels.

**The Extensions page.** The desktop app and the browser terminal have an Extensions page, opened from a button in the top bar beside Settings. It lists the catalog and the installed extensions with a search box. Each row shows the name, version, description, kind, and state (`not installed`, `disabled`, `starting`, `running`, `crashed`, `not running` for an enabled `view` extension nobody has opened, or `update available` when the catalog has a newer version than the installed one), and the buttons that apply: Install, Uninstall, Enable, Disable, Reload, and Update. A `view` extension that is enabled has Open in the desktop app, which starts it; for the browser terminal that shows its private link with a copy button. Opening a row shows the methods it has claimed and the tail of its log. Every change shows on every open Extensions page at once through the `extensions` event stream. Disabling or uninstalling the extension that serves the current page, such as the browser terminal from inside it, first warns that the page will disconnect. The page never writes to a PTY. On a phone the page is a full-screen list.

**Who may change extensions.** `extension.install`, `extension.uninstall`, `extension.enable`, `extension.disable`, and `extension.reload` need a view's `client` and `token` (M38), like `view.answer`, so only a person at a view can change which programs run, and an agent inside a pane cannot. A missing or mismatched token gets `Rejected` and changes nothing. `extension.list` needs no token. The `ptyra extension` commands attach as a view to make a change, so they work from a terminal outside ptyra and are refused inside a pane.

The browser terminal (M46, M49) is the first extension, `extensions/browser`, a `view` extension. Its launcher becomes part of the Rust `ptyra-browser` binary, which serves the built web UI from its own archive, so it needs no Node.js. The shared web UI stays in `web/` because the desktop app uses it, and the phone layout stays with it. The desktop app does not include the browser launcher. Without the extension running, ptyra opens no listening TCP port. The Orca plugin (M41) is an extension in this sense even though it lives in its own repository and is installed through Orca.

### Moved to extensions (M51)

Features that most users do not need move to extensions instead of being deleted. Each keeps its behavior, its stored data, and its method names, so an existing caller works unchanged once the extension runs. The server stops carrying its code.

- Task board (M25): `extensions/tasks` serves `task.create`, `task.list`, and `task.move`, and keeps `{state}/tasks.json` in the same format.
- Subagent sidebar (M26): `extensions/subagents` serves `subagent.register`, `subagent.report`, and `subagent.list`. It learns that an occupant exited from `events.subscribe`, and drops that occupant's names as before.
- Telemetry (M24): `extensions/telemetry` serves `telemetry.opt` and appends the fixed `submit` and `ask` lines to `{state}/telemetry.jsonl` from `events.subscribe`. The core emits no telemetry of its own.
- Native window (M19, M35): `ptyra window` moves to `extensions/window` as its own binary. `ptyra window` without the extension prints how to install it.

The account (M23) stays in the core, because it gates who may attach and an extension cannot be the gate for the sockets it uses. The model call (M22, M46) stays, because Chat uses it. A moved feature's tests move with it and run in its extension's test command, and the workspace test target runs every extension's tests so a moved feature cannot rot.

### Linux (M52)

The server, the CLI, the desktop app, and every extension whose manifest lists Linux build and run on Linux x86_64 and arm64 (glibc 2.35 or later, the oldest supported Ubuntu LTS). macOS-only code (AppKit, secure event input, the Dock) builds only on macOS. The server finds its peer with `SO_PEERCRED` and walks ancestry through `/proc`, so every M39 attach refusal holds on Linux. The desktop app uses the system WebView (WebKitGTK), keeps provider keys in the Secret Service, posts notifications through the desktop's notification service, and asks for attention with the window manager's urgency hint where macOS bounces the Dock. It has no badge count. `npm --prefix apps/desktop run package` on Linux builds an AppImage and a `.deb`. A GitHub Actions workflow runs the Rust and web tests on Linux for every push, and on macOS too for a version tag or a run started by hand. On a version tag it builds the macOS `.dmg`, the Linux packages, and the extension archives for every platform, and attaches them to the GitHub release with their SHA-256 sums. The website's download button offers the build for the visitor's system.

### Windows through WSL2 (M53)

Ptyra runs on Windows by running the Linux server and shells inside WSL2. There is no native Windows PTY (ConPTY) server. The Windows desktop app is the same Tauri app built for Windows, with the same web UI. It reaches the server inside a WSL2 distribution through `wsl.exe -d {distro} -- ptyra bridge`, a process whose stdin and stdout carry the same messages the app's Rust core sends over the sockets on macOS, so the app's core holds no Unix socket and opens no listening port. `ptyra bridge` finds or starts the server inside WSL2 at its per-user location, and attaches as a view with the attach secret, which never leaves WSL2. On first launch the app lists the installed distributions, and if none has `ptyra`, it offers to install the Linux `.deb` into the chosen one, and shows `wsl --install` when WSL2 itself is missing. Shells, agents, worktrees, and extensions run inside WSL2. Closing the app leaves the server and shells running inside WSL2 until WSL2 shuts the distribution down. Notifications are Windows toast notifications, the taskbar button flashes where macOS bounces the Dock, and keys are kept in the Windows Credential Manager. `npm --prefix apps/desktop run package` on Windows builds an `.msi`.

### GitHub (M54)

`extensions/github` is a `service` extension that shows each pane's pull request. It uses the user's own signed-in `gh` CLI and stores no token. For each open pane whose directory is in a git repository with a GitHub remote, it reads the current branch and, at most once a minute per repository and at once after a layout change, the open pull request for that branch with its checks and review state. A pull request from a fork whose branch happens to have the same name counts only when its head commit is the one checked out. When GitHub cannot be reached, the last label and its asks stay. It sets the pane's label (M50) to the number, the state, and a summary such as `#128 open · checks failing` or `#128 merged`, linked to the pull request, and clears the label when the branch has none. When a pull request's checks fail on its latest commit, or a review requests changes, it opens an ask on that pane, once per commit or review: "Checks failed on #128 (fix-auth). Open the pull request?" with the choices Open and Dismiss. Neither choice declares keys, so answering writes nothing to the PTY. The extension watches the `asks` stream and opens the pull request in the system browser when Open is chosen. When the checks pass again, it cancels an ask still open for an older commit. Without `gh`, or when `gh` is not signed in, it sets no labels, opens no asks, and its row on the Extensions page says how to sign in. By itself it never pushes, comments, merges, or creates a pull request. A person can do some of that from the pane ("GitHub actions (M56)" below).

A registered extension uses `extension.ask` for choices that never type keys. The server assigns the ask id and sends it through the same notification and ask streams as `ask.open`. Only a human view can answer it. The owner may withdraw an open ask with `extension.cancel`. Stopping the extension withdraws its remaining asks. It is an alert: while it is open the pane still takes typing, `block.run`, and `pane.send_keys` as if it were not there. The server still requires keys on each choice of an ordinary `ask.open`.

### GitHub actions (M56)

While the GitHub extension runs, each local pane's header has a GitHub button. It opens a dialog for that pane's branch, in the desktop app and the browser terminal. Every action below happens only when a person presses its button there. M54's rule still holds for everything else: the extension takes no action by itself.

- **Create a pull request.** On a branch with no open pull request, the dialog offers a title, a description, a base branch, and a draft box, filled in from the branch's commits. Create pushes that branch, without force, and opens the pull request. Uncommitted changes are counted and left alone. The default branch, a branch with no commits of its own, a commit that a pull request already merged, and a fork are refused with the reason.
- **Merge.** For an open pull request the dialog shows its checks and review. Merge is offered only when it is not a draft, its checks passed or it has none, and GitHub reports it ready to merge. The person picks one of the methods the repository allows. The merge names the exact commit and base branch that were shown, so a push or a change of base in between makes it fail rather than merge unseen work. It never overrides a branch rule and deletes no branch. Commits in the pane that GitHub does not have are pointed out.
- **Send failed checks to an agent.** The dialog lists the failed checks and the end of each GitHub Actions log, at most three logs and 8,000 characters, with control characters removed. It offers the same choices as selected text (M55): Copy, Add to Chat, and Add to each agent on screen. Nothing presses Enter.
- **Start from an issue.** The dialog lists the repository's 50 most recently updated open issues with a filter. Choosing one fetches the default branch and splits the pane with a new worktree (M47) on `issue-{number}-{title}`, started from that default branch and not from the pane's own commit. The issue's text goes to the new pane's Chat draft, unsent.

`pane.split` and `pane.create` accept `worktree: { branch, base }`, where `base` names an existing remote-tracking branch such as `origin/main`. It applies only when the branch is new, and sets no upstream.

**Only a person can act.** A manifest may list some of its methods under `view_methods`. The server forwards such a call only with a view's `client` and `token` (M38), like `view.answer`, and removes both before forwarding, so an agent in a pane gets `Rejected` and the extension never sees a token. These calls may take 60 s instead of 5. All of this extension's methods are view methods: `github.status`, `github.create`, `github.merge`, `github.failures`, `github.issues`, and `github.issue`. Create and merge also carry the branch and commit the dialog showed, and are refused if the pane has moved on. An agent can still run `gh` itself with the user's login. This rule covers what ptyra does on the user's behalf.

A push runs the repository's own Git hooks, as `git push` in the pane would, and is refused when the remote pushes anywhere but the repository shown. Nothing else runs hooks, and opening the dialog runs no program that the repository's own config names: with a filter there, uncommitted changes are not counted. Titles, descriptions, logs, and issue text come from other people, so they are shown as text and never run.

### Updates (M61)

A few seconds after it opens, the desktop app asks GitHub once whether a newer release exists, by reading `latest.json` from the project's latest release. The request carries nothing about the user, the machine's name, or the panes. A checkbox under Settings, Updates, turns the check at start off, and Check now asks at once. That page shows the app's version and the running server's. A failed check at start says nothing. A failed Check now says why. The browser terminal has no update check, and the server never makes one.

When a newer version exists the app asks: "ptyra {version} is available", with Install and Later, focus on Later, and a link to the release notes. Nothing is downloaded before Install. Later asks again the next time the app opens. The question never covers an open ask or takes the keyboard from a pane in the middle of typing: it waits for the user to stop.

An update is finished only when the server runs it too, and restarting the server ends every shell. So the question says that, counts the shells, and names the agents and commands running now, read when the dialog opens. Install downloads the package, checks its signature against the public key built into the app, replaces the app, stops the server the way a normal stop does (SIGTERM), and opens the new app, which starts the new server. Panes come back in their directories and agents get their resume offer (M48). A failed download, a bad signature, or a failed replacement changes nothing: the old app and every shell keep running, and the dialog says what failed.

The app installs by itself on macOS and from an AppImage. From the `.deb` package and on Windows, where the server is a package inside WSL2, the button is Download and opens the release page.

If the app opens and finds a running server of another version that still speaks its protocol, as after a new `.dmg` was dragged in by hand, it asks once per start to restart the server, with the same list and Restart and Later. Without that question the old server would keep running unseen. On Windows it does not ask.

Only a person's click in the app starts an install or a server restart. Neither is on the command bus, and no client, agent, or extension can ask for one. The endpoint and the public key are fixed when the app is built. No setting, environment variable, or file changes them. The private key is a GitHub Actions secret that only the signing step of a `v*` release reads, on a runner that builds nothing. No build needs it.

### Orca plugin (M41)

A plugin for Orca, the agent IDE, that shows the user's ptyra server inside Orca. It is a `trusted-worker` and one `html` panel. The worker finds the server only at the desktop app's per-user control socket (section 13, "Desktop app (M40)"), never starts one, and attaches as a view with the attach secret. The worker is a child of Orca, outside every pane, so M39 allows it. The panel shows the pane tree, each agent's state (`unknown` is shown as unknown), every open ask with one button per declared choice, and the selected pane's block history with search. Only an ask's own button answers it, through `view.answer`, and it writes exactly that choice's keys. The panel has no live terminal screen: it points to the desktop app for that. A missing server is shown as not running, with a button that opens the desktop app. A refused attach is shown with the server's message and is not retried. When the server comes back, the panel shows it again without a reload. The worker posts to the panel inside Orca's limits: each post at most 256 KiB and 10,000 objects, and at most 50 posts in any 10 seconds. It drops the oldest blocks first and says the list was trimmed.

### Native window (M35)

`ptyra window` is a grid client and a control client of one server, on macOS. It draws the primary pane's cells from the grid socket with Metal, into one `CAMetalLayer`: cell backgrounds, then glyphs from an atlas, then underlines and strikes, then the cursor. `view.frame` gains `cursor: {row, col, visible}` and `colors: {fg, bg}`, the server's default colors as `#rrggbb`. `cursor` also has `shape`: `block`, `bar`, or `underline`, as the program last chose with DECSCUSR, and `block` until it does. The desktop app and the browser terminal draw that shape. The shape does not blink.

Keys. While the window is key it takes keystrokes and sends each one to `view.input`, the same path as the terminal view, so the lease and the editor rules of invariant 1 hold. Text comes through the system text input path, so an input method works. The Edit menu's Copy and Paste are the platform menu, not a keymap: Copy calls `view.copy` and puts the text on the pasteboard, and Paste sends the pasteboard text to `view.input`. A click on a cell calls `view.click` and a drag calls `view.select`. The window draws the grid socket's live screen, so it has no scroll wheel: `view.scroll` moves only a control client's own view. When the window is the size owner (M34), resizing it sends the grid `resize` for the rows and columns that fit.

Fonts. The window shapes text with Core Text. The server never shapes. `PTYRA_FONT` names a family (default: the system monospaced font), `PTYRA_FONT_SIZE` the size in points (default 13), `PTYRA_FONT_FEATURES` a comma list of OpenType features (`calt`, `ss01=1`, `-liga` for off), and `PTYRA_FONT_VARIATIONS` a comma list of axes (`wght=600`). A row is shaped in runs of one style. Each glyph is placed at its cluster's cell column, so a ligature over n cells starts at its first cell. Core Text's fallback cascade supplies CJK and emoji glyphs, and color glyphs keep their colors.

Appearance. The window reports the system appearance with `view.attach { secret, appearance }` and again with `view.appearance` each time it changes. The server's default colors follow the focused view's appearance: dark is foreground `#d8d8d8` on `#1c1c1c`, light is `#1c1c1c` on `#f7f7f7`. Unknown is dark. Programs see the change through M33's DSR 996 and mode 2031, and through OSC 10 and 11 queries.

Quick terminal. The window registers one global hotkey, control and backtick, with the system hotkey service, which needs no Accessibility permission. It shows and hides a floating panel titled Quick Terminal across the top 40% of the screen, with the same pane. No bus method shows it.

Command palette. A button beside the grid and a View menu item, both named Commands, with no key equivalent, open a panel listing the on-screen actions: New Tab (`tab.create`), Rename Tab (`tab.rename`), Resize to Window (the grid `resize`), Copy (`view.copy`), Search (`view.search`), and one Answer row per declared choice of each open ask (`view.answer`). A filter field narrows the list. `tab.rename { tab, title }` stores the tab's title, which `pane.list` (`tab_title`) and the `view.frame` `layout` tree show. Choosing a row closes the palette and gives the keyboard back to the grid.

Inspector. A button beside the grid and a View menu item, both named Inspector, show, without taking the keyboard, the cell under the pointer and the pane's last 32 control sequences. `view.inspect { client, row, col }` returns `{cell, sequences}` from the server's screen. A sequence is its escaped text, and an OSC, DCS, or APC body over 64 bytes is cut with its length noted.

Accessibility. The grid view is a text area whose value is the primary screen's text and whose insertion point is the cursor. Beside it, the block history and the open asks are standard controls: each history row is a text element, each ask is a text element with one button per declared choice, and pressing that button calls `view.answer`. VoiceOver reads them without help from the server.

Secure input. While the window is key and `view.frame` says the keyboard pane has `secret` set (M31), the window turns on macOS secure event input. It turns it off when either stops being true, and when it closes.

Performance. `ptyra window --bench` draws 1,000 full redraws of a 200x60 grid of changing text and colors into an offscreen texture of the window's size, waits for the GPU after each, and prints p50 and p99 in milliseconds. `scripts/window-bench.sh` runs it on a release build. The reference machine is a MacBook Pro (MacBookPro17,1, Apple M1) on macOS 26.6.2. The budget is p99 under 8 ms.

## 8. What an agent does

The agent speaks JSON-RPC on its socket. It does not implement grid diffs unless it is also a native renderer.

It addresses occupants by name and panes by id. It never addresses "the focused pane" of some other client.

`block.run` is Submit. It acquires the input lease only when the pane is at a clean prompt. A dirty line, a held lease, or an open ask on that occupant returns `Busy` and writes nothing. A replayed `idempotency_key` returns the existing block and does not touch the PTY. No shell integration returns `NoIntegration` unless the caller also passed an explicit `wait_for`. `wait: true` waits on that block id. Timeout returns the block still `running` and does not kill it. `pane.close` aborts the block and wakes waiters.

`pane.send_keys` is the raw escape hatch. Success means the bytes were written. It does not mean the application submitted, and it does not complete a wait. It fails with `Busy` while that occupant has an open ask.

`pane.read` has three targets:

- `live`: the screen the program is painting now, unwrapped. Never another client's scroll position.
- `block`: one block's text. Logical lines, carriage-return rewrites collapsed, soft wrap removed.
- `scrollback`: only if the caller passes an explicit offset. There is no implicit "what the human is looking at."

`output` on a block read accepts `head`, `tail`, `range`, or `collapsed` (progress lines collapsed, then head and tail) and a `max_bytes`. The budget is bytes. The server does not count model tokens and does not summarize with a model. A read decodes at most 256 KiB of a block: past that, its first and last 128 KiB. A block ends at its finish marker, so the next prompt is not part of its output.

Background writes after OSC 133 D stay in the pane log and are absent from `block.get`. Callers learn that from the block record (`output` ends at D) and can read the pane log separately.

## 9. Architecture

```
native client  --length-prefixed frames-->  command bus  <--JSON-RPC--  agents, scripts, MCP
                                              |     |
                                           emulator  append-only logs
                                              |
                                             PTY
```

One in-process command bus. Two listeners. The encodings must not grow separate behavior.

- Grid socket: the hot path. The client's hello, acks, and resizes and the server's Welcome are one JSON object per line. Every server frame after Welcome is a length-prefixed CBOR frame (section 10).
- Control socket: JSON-RPC 2.0, newline-delimited, debuggable with `socat`.

Rust types are the schema. serde must not deny unknown fields. A debug flag dumps either encoding as JSON. Protobuf is deferred until an outside client must generate code without depending on this crate. v1 has no such client.

The server and the native clients we ship are Rust. The emulator is `libghostty-vt` through its C ABI, chosen by M32 (section 15). Agents, scripts, and MCP servers stay in whatever language already speaks JSON-RPC.

Headless panes are fully emulated. Agents have no GUI, and block text is derived from the emulator.

### Performance (M36)

The main loop sleeps until something happens: PTY output, a child's exit, a control line, a grid client's hello, ack, resize, or disconnect, or a stop signal. Each of those wakes it. Otherwise it wakes only for the earliest deadline it holds: a held wait's timeout or `idle_ms`, a grid client's 16 ms frame pacing while more than one paint is coalesced or ack wait, and the 150 ms cap of an open mode 2026 update. A single paint, such as a keystroke echo, flushes at once. With none of those, it does not wake. It never waits on the network or on a child process: a child's exit arrives from that child's own waiting thread, and `model.complete` runs beside the loop.

A pass does work only for what changed. A pane with no new output is not re-read, and `layout.json` is written only when the layout changed.

The PTY reader feeds the emulator, appends the output, and wakes the loop. It does not build a snapshot. A snapshot is built when a client lags, from the screen as it is then.

`view.frame` carries `version`, a digest of the frame: two frames with the same version are the same frame. `view.frame { client, after }` with `after` equal to the current version is held until the frame changes, or for at most 1 s, then answered with the frame as it is. Without `after` it answers at once. The terminal view waits this way for frames and reads keys on its own thread, so an idle view costs the server nothing between changes.

`cargo test --release --test budgets` measures, on the reference machine of M35, with no load added:

- Throughput: 100 MB of text with colors and wide characters through one pane, from `block.run` to its finish marker, the best of three runs. The budget is 3 times Ghostty's time for the same file on the same machine.
- Latency: `view.input` of one key, from the call to its reply, which the server sends after the PTY write. p99 of 1,000 keys, the best of three rounds. The budget is 5 ms.
- Idle: a server with 10 panes at their prompts and one `ptyra attach` view, in percent of one core over 60 s. The budget is 1%.

The recorded numbers are in MILESTONES.md under M36. A number more than 20% worse than its recorded value fails the test. Idle was recorded at 0.1% resolution, so up to 0.1% more is not counted as worse. The test first waits, up to 10 minutes, for the machine's load average to fall under 4 per core, and fails if it does not: a number measured on a machine busier than that says nothing about the server.

Then, with 4 busy processes per core added and a grid client that never reads, nothing stalls: the 100 MB print finishes within 600 s, and key p99 stays under 250 ms. These are ceilings against a stall, not budgets. Under that load the pane's program waits its turn for the CPU, and the server cannot raise it: a foreground role and thread QoS were both tried and are not inherited by a child (MILESTONES.md, M36).

## 10. Protocol

### Framing

Server frames are little-endian `u32 length` of the following bytes, then `u16 type`, then the payload (CBOR, except the raw Scrollback frame). Maximum frame size 16 MiB. The handshake and everything the client sends on the grid socket are newline-delimited JSON. An unknown type is skipped. An unknown field inside a known type is ignored. `proto` in the handshake is a major version only. Features travel as capabilities. A major mismatch closes the connection with an error. It does not restart the server.

### Handshake

```
C→S Hello   { proto, principal?, token?, caps, view?, view_token? }
S→C Welcome { proto, server_version, connection_id, caps_accepted }
```

`token` is required when the server cannot read a peer credential (SSH forward, `socat`). Direct connections record the peer uid. When the server has a stored account, `principal` must be that label. Otherwise the hello is `Rejected`. `view` and `view_token` bind the grid client to a view from `view.attach` (M40). A pair that does not match a live view is `Rejected`. A bound client receives its view's shown pane, and a hello without `view` receives the primary pane.

Capabilities gate expensive or input-side features only: image frames on or off, kitty keyboard protocol on or off. Every client receives the same cell model. Hyperlinks, underline styles, and truecolor are always present. Ligatures are font shaping in the client and are not a capability.

Welcome does not include the workspace list. That is a follow-up request.

### Correlation

Control calls are JSON-RPC 2.0 (section 13), and each reply carries its request's `id`. An error is a JSON-RPC error whose message is one of `Busy`, `NoIntegration`, `Rejected`, `UnknownPane`, `ProtocolMismatch`, or `Timeout`. Grid traffic uses pane sequence numbers and acks and is not request/response.

Blocks, occupants, asks, notifications, and layout are not grid frames. A client reads them with `events.subscribe` or `view.frame`. `events.subscribe { filter }` returns the matching state and a `cursor`, and `events.subscribe { filter, since }` returns the events after that cursor, each with a monotonic id. One `view.frame` reply carries that client's tree, history, asks, and notices with the screen they belong to, so a block cannot paint "exit 0" over a screen that is still a frame behind.

### Client to server

On the grid socket the client sends one JSON object per line:

```
{ proto, principal?, token?, caps }   # Hello, the first line
{ ack: seq }                           # that frame is applied
{ resize: { rows, cols } }             # size owner only; others change nothing
{ raw_off, max_bytes }                 # pull scrollback
```

Every other action is a control call on the control socket. A view uses these (section 13 lists each one):

| Action | Call |
| --- | --- |
| Attach as a view | `view.attach { secret, caps?, appearance? }` returns `id` and `token` |
| Keys and paste | `view.input { client, token, keys \| paste }` |
| Click at the prompt | `view.click { client, token, row, col }` |
| Wheel over a program | `view.wheel { client, token, row, col, lines }` |
| Click or drag in a program | `view.mouse { client, token, row, col, action, button, ctrl?, alt? }` |
| Read the screen, tree, history, asks, notices | `view.frame { client, after? }` |
| Scroll, select, copy, search, jump, inspect a cell | `view.scroll`, `view.select`, `view.copy`, `view.search`, `view.jump`, `view.inspect` |
| Answer an ask | `view.answer { client, token, id, choice }` |
| Report light or dark | `view.appearance { client, token, appearance }` |
| Clear its failed badge and done notices | `view.look { client }` |
| Layout | `pane.create`, `pane.split`, `pane.close`, `pane.move`, `pane.zoom`, `tab.create`, `tab.rename`, `pane.rename`, `workspace.create`, `workspace.rename` |

Layout calls apply on the server, which broadcasts the layout. Clients do not predict layout. Last writer wins. Closing a pane aborts its running blocks and wakes its waiters. `focus` defaults to false.

`Paste` is logical text. A view sends it as `view.input { paste }`, separate from `keys`. The server applies bracketed paste when the emulator mode is on. Clients do not wrap paste themselves. In the desktop app and the browser terminal, a paste that holds files and no text, such as a screenshot, saves each file the way Chat does and pastes the quoted paths, without Enter. A control client's `input.paste` needs the input lease and is refused at the prompt. `block.run` rejects commands over the pane's canonical line limit before writing.

The human at the keyboard writes when nobody holds the pane's input lease. A control client takes the lease with `input.acquire` or through `block.run`, and while it holds it other writers get `Busy`.

### Server to client

```
Welcome          { proto, server_version, connection_id, caps_accepted }   # JSON line
type 1 Snapshot  { pane, seq, buffer: primary|alt, rows, palette }
type 2 GridDiff  { pane, seq, base_seq, buffer, rows: [{ y, cells }] }
type 3 Image     { pane, seq, id, row, col, format, width, height, bytes }  # `images` cap only
type 7 Scrollback  u64 raw_off, then the raw output bytes from that offset  # not CBOR. raw_off is later than asked when older bytes are gone
```

Types 1 to 3 are CBOR. `buffer` is mandatory on `Snapshot` and `GridDiff`. A diff that does not name primary versus alternate will paint vim over the shell.

### Sync

Borrowed from mosh's state model, on a reliable ordered stream. Sequence numbers exist for coalescing and resync. They are not a retransmission protocol. There is no client-side echo prediction.

- The server stores the emulator frame per pane. It does not store a diff journal.
- Per client it stores the last acked seq and one dirty frame.
- Diffs are merged and flushed at about 60 Hz per client.
- `base_seq` is the last seq that client acked. At most one diff is in flight.
- If the client lags, reconnects, or the pending diff is larger than a snapshot, the server sends `Snapshot` and drops the dirty frame.
- The PTY thread updates the frame and a dirty bit. A per-client writer does a bounded try-send. A full queue sets `needs_snapshot`.
- Memory is one grid per pane, the newest 4 to 8 MiB of its output for block reads and again for scrollback pulls, plus one dirty frame per client, plus a capped image side table when images exist. Image payloads are never stored in cells.

Scrollback is pull. Clients request a range. The server never streams history to keep a slow client current.

### Cell model

One cell is whatever the emulator placed in one column. `text` may contain several code points. `width` is the emulator's width. The client must not re-segment with UAX #29.

```
Cell {
  text: string,                  # inline in v1; interning waits on a measurement
  width: 0 | 1 | 2,              # 0 is the spacer of a wide glyph
  fg, bg: Default | Indexed(u8) | Rgb(u8,u8,u8),
  attrs: bold|dim|italic|strike|blink|inverse|hidden,
  underline: None|Single|Double|Curly|Dotted|Dashed + color,
  link: string | absent         # inline URI in v1
}
```

Row diffs are run-length spans of identical style, including underline and link. A run never splits a wide glyph. The column after a width-2 cell is a width-0 spacer, so column indexes match `cols`.

The server owns the palette (OSC 4/10/11) and sends it with the snapshot. While a saved theme is set (M63), that palette has 259 entries, each `(r, g, b, 255)`: the 256 colors, then the current foreground, background, and cursor. With no theme the field stays empty, as before. A palette change is sent as a snapshot, because a diff has no palette field. Two clients of one pane render the same colors.

Unicode width follows the emulator. A private `TERM` that remote hosts do not have is a bug. The local emulator is correct on purpose, and the terminfo entry is installed the way `kitten ssh` installs one. That install must not become a remote shell wrapper.

### Modern VT (M33)

The emulator is `libghostty-vt` `vt-1.0.2` (section 15). `scripts/libghostty-vt.sh` builds it from pinned, checksummed sources with a pinned Zig, into `vendor/libghostty-vt/install`. The server build links from there, or from `GHOSTTY_VT_DIR`, and fails with a message naming the script when neither exists. The build never downloads anything itself.

- Grid frames. A grid socket frame carries the cells of the pane that client shows (the primary pane, or a bound view's shown pane, M40): text, width, foreground, bold, underline style and color, and link.
- Replies. The emulator answers what a program asks a terminal (cursor position, mode reports, device attributes, color queries). The server writes each reply to that pane's PTY from the main loop, never from the PTY reader. A reply is the terminal's own input: it ignores the lease, it is not a submit, and `pty_in` gets a `terminal` record with its offset and length.
- Synchronized output. While a pane has mode 2026 set, the server holds that pane's grid frames for up to 150 ms. The reset or the deadline releases one frame. The PTY reader still does not wait.
- Grapheme clusters. Each pane's emulator starts with mode 2027 on, as Ghostty does, so a cluster (ZWJ emoji, a flag, a skin tone) is one width-2 cell and its spacer. No bytes go to the program for this. A program that resets 2027 gets per-code-point widths.
- Links. OSC 8 sets the cell `link`. `view.frame` lists the link spans of the text it sends as `links: [{row, start, end, url}]`, in character offsets of that row. The terminal view writes them back as OSC 8, without control characters, so the host terminal opens a link only on its own modifier click. In the native view a plain click opens nothing. Nothing opens a link by itself.
- Progress. OSC 9;4 is pane state, shown on that pane in the tree as `progress: {state, value}` or `null`. It is not a notice.
- Colors and appearance. OSC 10, 11, and 12 queries are answered from the server palette. A client reports its appearance with `view.attach { secret, appearance }` or `view.appearance { client, token, appearance }`, `light` or `dark`. Mode 2031 and DSR 996 report the appearance of the focused view. With no report, DSR 996 gets no answer, as `unknown` gets no guess elsewhere.
- Underline color. SGR 58 and 59 set and reset the cell underline color.
- Pointer shape. OSC 22 is sent only in the focused native client's `view.frame`, as `pointer`. Other clients get `null`.
- Kitty keyboard. A client that attached with `caps: ["kitty"]` sees the keyboard pane's flags in `view.frame` as `kitty_flags` and encodes its input with them. Other clients get `null`. The terminal view pushes the same flags to a host that speaks the protocol. A client without the capability sends legacy encoding, which the protocol accepts.

Images are message type 3. v1 clients skip that type. They are not cells.

Since M30 the one image encoding is the Kitty graphics protocol. Sixel is not implemented. Its bytes, like any other DCS string, change no cells. The server reads Kitty `APC G` commands from `pty_out` with direct transmission (`t=d`) only. It does not open a file, a temporary file, or shared memory a program names, and it does not answer queries. A transmitted image goes into a per-pane side table with the cursor cell where it was placed. One image over 1 MiB decoded is dropped and the grid is unchanged. A pane's table holds at most 8 MiB and drops its oldest image to fit a new one. An image leaves the table when its anchor row scrolls off the grid, on `CSI 2 J`, `CSI 3 J`, or `ESC c`, on a Kitty delete, and when the pane closes. Image bytes never reach cells, block text, or the search index.

A grid client that accepted `images` gets one type 3 frame per new image of the pane it views: `{ pane, seq, id, row, col, format, width, height, bytes }`. A `view.attach` client passes `caps: ["images"]` to accept them. Its `view.frame` then lists each open pane's images without bytes (`pane`, `id`, `seq`, `row`, `col`, `format`, `width`, `height`, `len`) and names the pane its `text` shows as `text_pane`. `view.image { client, id, pane? }` returns the bytes base64 encoded. A client that did not accept `images` sees no image and gets `Rejected` from `view.image`.

## 11. Shell integration and blocks

### Sequences

OSC 133 and OSC 633 are aliases.

| Sequence | Meaning |
| --- | --- |
| `133 ; A` or `633 ; A` | Prompt start |
| `133 ; B` or `633 ; B` | Command entry starts |
| `133 ; C` or `633 ; C` | Command running, output starts |
| `133 ; D [; exit]` or `633 ; D [; exit]` | Foreground command finished |
| `633 ; E ; cmd [; nonce]` | Shell-reported command line |
| `7 ; url` | cwd and host (`file://host/path`) |

The nonce on `633 ; E`, when the integration was given one, sets `report_verified`. A reported command without a matching nonce is still stored as `command_reported` with `report_verified = 0`.

`command_typed` includes routed text followed by the submitted line, without trailing CR or LF, or the keys routed between B and C when there is no Submit. The submitter owns `via` and `principal`, and nullable `routed_by` records the earlier {via, principal} only when it differs. `command_reported` is what the shell claimed. Aliases, functions, and `sudo` make these differ. Both are stored.

### Transition table

States: `absent`, `prompt`, `input`, `running`, `finished`, `aborted`.

| Event | From | Result |
| --- | --- | --- |
| First `A`, or `A` after `finished` or `aborted` | `absent`, `finished`, `aborted` | New block, state `prompt`. Id assigned and the row inserted before the block finishes. |
| `A` while `input` or `running`, same host and shell identity | `input`, `running` | Redraw. Same block. This is p10k, starship, and PS2. |
| `A` while `running`, host or shell identity changed | `running` | Child block. `parent_id` set. Identity comes from OSC 7 or the integration's shell id, not from the arrival of `A` alone. |
| `B` | `prompt` or `input` | `input`. A second `B` stays in `input`. |
| `C` | `input` | `running`. `command_typed` closed. |
| `D` with or without an exit code | `running`, or `input` with no `C` | `finished`. Missing code stays null. |
| Shell exit, SIGHUP, SIGKILL, ssh drop, pane close, server shutdown | any live state | `aborted`. |

No integration means the pane stays `absent`. The server does not invent blocks.

Alternate screen during `running` sets `fullscreen`. Fullscreen blocks skip derived text. A later `snapshot_ref` may hold the final screen. v1 can leave it null.

Output that arrives after `D` is appended to the pane log and attached to no block.

Git status, env deltas, and similar enrichment are async. They update `meta` after the block is already `finished` or `aborted`. Failure of enrichment does not delay `D`.

### Local versus remote integration

The server starts the local shell. Integration is a wrapper or an env on that argv. The user's rc files are not edited.

A remote shell the user starts by typing `ssh` is detected. If no markers arrive, the pane stays raw. The product may show a one-liner the user can run. It does not write to the remote machine.

### Integration per shell (M34)

The server injects integration through the argv and env it controls, never by editing an rc file. Each shell sources the user's own startup files as it would without integration, unless `PTYRA_SKIP_USER_RC` is set.

| Shell | Injection |
| --- | --- |
| zsh | `ZDOTDIR` points at the server's startup files, which source the user's. |
| bash, including macOS `/bin/bash` 3.2 | `--rcfile` with a file that sources `~/.bashrc`. The command line comes from a `DEBUG` trap, so it needs no bash 4 feature. If the user's files already set a `DEBUG` trap, bash reports no `C` or `E`, and `D` still finishes the block from `input`. |
| fish | `--init-command` sources the hooks after the user's config. |
| nushell | `--execute` sources the hooks after the user's config. Nushell's own `osc133` and `osc7` are turned on, and its `osc633` is turned off because it reports the command line after `D`. |
| elvish | `-rc` with a file that evaluates the user's `rc.elv` and adds its names to the REPL. |

Any other shell starts with `-i` and stays a raw tty.

Every integrated shell sends `133;A` before the prompt, `133;B` after it, `633;E` and `133;C` before a command runs, `133;D;<exit>` after it, and OSC 7 at each prompt. zsh puts `A` and `B` inside the prompt string, so a prompt redrawn after a resize sends `A` again. bash prints `A` once before each prompt and marks each prompt line inside the prompt string with `133;P`, as Ghostty does, because `A` starts a fresh line and bash redraws only the last prompt line, from the middle of a row. `A` carries `click_events=1`. bash's `A` also carries `redraw=last`.

`633;E;<cmd>;<nonce>` escapes `\` as `\\`, `;` as `\x3b`, and a newline as `\x0a`. The server decodes them. Each shell start gets a fresh random nonce in `PTYRA_NONCE`. The hooks keep it in a shell variable and remove it from the environment, so programs the shell runs do not inherit it. An ssh the server starts carries the nonce inside its bootstrap, so a program on the remote host that can read the process table could read it there.

Wheel. `view.wheel { client, row, col, lines }` turns the wheel over the shown pane's program. A program that took the mouse gets one wheel report per line, in the tracking mode and format it set. A program on the alternate screen that did not, with mode 1007 on (the default), gets one up or down arrow per line. Otherwise, or while another client holds the lease, it writes nothing. `view.frame` has `wheel: true` when the program takes the wheel, and a client then sends the wheel there instead of scrolling its own history.

Mouse. `view.mouse { client, row, col, action, button, ctrl?, alt? }` presses, drags (`move`), or releases a button over the shown pane's program. The program gets a report only for the events its tracking mode asks for, in the format it set. Otherwise, or while another client holds the lease, it writes nothing. `view.frame` has `mouse: true` while the program has the mouse, and the desktop app and the browser terminal then send left, middle and right clicks and drags there. With Shift they select text instead. A click that moves the keyboard to another pane only does that. Movement with no button down is not sent.

Click-to-move. `view.click { client, row, col }` on the text pane moves the cursor at the prompt by writing left or right arrow keys, as many as the columns between the cursor and the click on the cursor's row. It writes only while the pane's block is `prompt` or `input`, its last `A` carried `click_events=1`, the alternate screen is off, the program has not taken the mouse, and no other client holds the lease. Otherwise it writes nothing and returns `moved: 0`. A click on another row writes nothing.

Prompt jumps. `view.jump { client, to: "previous" | "next" }` sets that client's `scroll` to the output offset where the previous or next block's prompt began, counted from its current `scroll`. It does not write to the PTY, move the keyboard, or change another client's scroll.

Working directory. `pane.split` and `pane.create` without `cwd` start in the source pane's last OSC 7 directory: the split pane, or for `pane.create` the keyboard pane. With no OSC 7 yet, they start where they did before.

Resize. A grid client sends `{"resize": {"rows": r, "cols": c}}` for the pane it shows. That pane's size owner is the earliest attached grid client showing it (M40). Another client's resize changes nothing, and that client draws the pane at the server's size. The server resizes the PTY and the emulator together. The emulator clears the prompt rows the shell will redraw, so a resize at the prompt leaves one prompt and mints no block. A bash input line that wraps at the old or the new width leaves its upper rows behind, because bash redraws only the cursor's row. Ghostty has the same limit.

`sudo`. With `PTYRA_SUDO=1` in the server's environment, zsh, bash, and fish define a `sudo` wrapper that keeps `TERM` (and `TERMINFO` when set) for root. It is off by default.

An ssh the server starts (M29) runs `ssh -t <args> <bootstrap>`. `args` are the ssh options and the destination from `pane.create` or `pane.split`, with no remote command. The bootstrap is a POSIX sh script, sent base64 encoded so any remote login shell can pass it to `sh`. On the remote host it makes a private temporary directory, starts zsh or bash with the same hooks as a local shell plus OSC 7, and deletes the directory when the shell exits. It sources the user's remote rc files, as a login shell would, and never edits them. Any other remote shell is started as `$SHELL -l` and stays raw. When the ssh process exits, the pane's live block is `aborted`.

### Agent reports (M44)

An agent the user starts at a pane's prompt, such as Claude Code or Codex, is not an occupant. It reports its own state from its own hooks. Each shell start gets a fresh random report token in `PTYRA_REPORT`, through the environment only. Unlike `PTYRA_NONCE`, the hooks leave it set, so programs the shell runs inherit it. An ssh the server starts exports the same token inside its bootstrap. Each shell start also gets `PTYRA_TTY`, the path of the pane's terminal, and the ssh bootstrap sets it to the remote terminal. Agents run their hooks without a controlling terminal, where `/dev/tty` cannot be opened, so a report is written to `PTYRA_TTY`, or to `/dev/tty` without it.

A report is `ESC ] 7701 ; <token> ; <name> ; <state>` ended by BEL or ST, written to the pane's terminal. `name` follows the occupant pattern. `state` is `working`, `idle`, `blocked`, `done`, `background`, or `clear`. The server takes every such sequence out of the output before the emulator and before `pty_out`, whatever its token, including one split across reads, so it never reaches cells, block text, scrollback, the raw log, search, or a client. A sequence longer than 256 bytes is dropped. With the pane's current token, a report sets that pane's `agent` to `{name, state}`, and `clear` sets it to `null`. A wrong or missing token, an unknown state, or a bad name changes nothing. A pane's `agent` also returns to `null` when its shell reports the next prompt (`A`), when its process exits, and when it closes. `agent` is pane state in the tree, `pane.list`, and `view.frame`, beside `progress`, and each change is an `occupants` event.

A report never completes a wait, never opens, answers, or cancels an ask, never takes or frees the input lease, and never moves focus. A reported `blocked` means the agent says it waits on the human. It does not freeze submits, as an open ask does. The desktop app and the Orca plugin show a pane's occupant state when it has an occupant, and otherwise its reported agent. A pane with neither shows no agent, and an occupant that has not reported stays `unknown`. The desktop app lists a pane with no occupant whose reported agent is `blocked` under Needs you, and a click there shows that pane.

`ptyra report <name> <state>` writes that sequence to `PTYRA_TTY` (or `/dev/tty`) with `PTYRA_REPORT`. With `PTYRA_REPORT` unset or no terminal it writes nothing and exits 0, so a hook never fails its agent. `ptyra hooks claude`, `ptyra hooks codex`, and `ptyra hooks grok` print hook configuration for that agent as portable `printf` lines, so a remote host needs no ptyra binary. Claude Code reports `working` on a submitted prompt, before a tool runs, and after it runs, `blocked` when it asks permission for a tool or an MCP server asks for input (not on its idle reminder or a sign-in notice), `done` when it stops (`background` when it stops with background work still running, M60), and `clear` when its session ends. Codex and Grok report the same states at the same points, `idle` when a session starts or the user interrupts, and `blocked` also when they ask the user a question. A Codex question can outlive its turn (`request_user_input_async`). Its stop hook then reports `blocked`, not `done`, while the end of the session's transcript shows that question with no user message after it. ptyra never writes that configuration into an agent's settings. The user adds it, as with shell rc files, except for Claude Code and Codex, which ptyra connects itself (M57). Beside those lines, the hooks of Claude Code, Codex, and Grok run `$PTYRA_HOOK hook <agent> <reply|question|alert>` when `PTYRA_HOOK` is set (M65). Only local panes have it, and it names the server's own binary. With no server, a wrong token, or chat off for the pane, that command prints nothing and exits 0.

### Background work after a reply (M60)

An agent can end its reply while work it started still runs, such as a shell command it will come back to. Its report is then `background`, not `done`: the reply is there to read, but the agent is not finished. Claude Code's `Stop` event carries the list of its unfinished background tasks, so its hook reads that event and reports `background` when the list has an entry and `done` when it is empty or missing. The hook looks only at that field. Text in a reply that looks like it changes nothing. When the work ends Claude Code starts a turn by itself, which reports `working` and then `done` or `background` again. The hook stays one portable shell line with no other program than `cat`.

A `background` pane is drawn busy and its label says "background". Becoming `background` is still a new reply, so it goes in the `notifications` stream and counts on the Dock badge until the pane is viewed, exactly as `done` does. That is on purpose: a dev server left running keeps the pane busy, and its replies must not be missed. ptyra does not guess which commands will end. Scheduled prompts are not running work and do not count. Only a reported agent has this state. An occupant does not, and Codex, OpenCode, and Grok keep reporting `done`.

### A stopped Claude Code turn (M69)

Claude Code runs no hook when a person answers No to its question or stops it with Escape. Its session record gets a line for both at once. So its `UserPromptSubmit` hook also runs `$PTYRA_HOOK hook claude watch`, which starts a helper in the background and returns. The helper reads what is added to the record named by the event's `transcript_path`, four times a second, and reports `idle` with the pane's token when a turn was stopped.

A turn was stopped when a `user` entry of the session itself, not of a subagent, has a list as its content whose first text starts with `[Request interrupted by user`, and no later `user` or `assistant` entry has followed by the next read. The same words in a reply, in a command's output, or in a typed message change nothing. The helper ends when it has reported, when the record shows the end of a turn, or when Claude Code exits. It logs and sends nothing from the record.

Escape before Claude Code has produced anything leaves no line, so the pane keeps its state until the next message. An ssh pane has no helper. If the record's format changes, the pane keeps its state.

### Claude Code and Codex connect by themselves (M57)

Each integrated shell the server starts, and the zsh or bash of an ssh it starts, defines a `claude` function that runs the user's own `claude` with `--settings` and the configuration `ptyra hooks claude` prints, followed by the user's arguments. The configuration is in the environment as `PTYRA_CLAUDE_SETTINGS`. Claude Code adds it to the user's settings, and to a `--settings` the user passes, for that run only. No settings file is read or written. A `claude` function the user's own zsh, bash, or fish config defines is left alone, and `command claude` skips ptyra's. In zsh and bash the function adds nothing when Claude Code itself runs `claude`, so a nested run does not report over the outer one. A server that was itself started from inside Claude Code drops that session's variables (`CLAUDECODE`, `CLAUDE_CODE_*`, and the few beside them), so its panes start clean and their `claude` still connects.

A `codex` function does the same with Codex's `-c` option and `PTYRA_CODEX_CONFIG`, which holds the configuration `ptyra hooks codex` prints. Codex asks the user to trust the hooks the first time, and again when they change. ptyra never answers or skips that. The option also keeps Codex off its shared background server, whose hooks run with the server's environment and so cannot name the pane. In zsh and bash the function adds nothing when Codex itself runs `codex`. Grok takes no hooks for one run, so the user adds them.

Claude Code also reports `idle` when a session starts. It has no event for a person answering its question: after Yes it is silent until the approved tool finishes, and after No or Esc until the next prompt. So when a view sends an answering key, a paste, or a left click the program receives to a pane whose agent is `blocked`, that report is stale and the state becomes `unknown` at once. An answering key is any key except an escape sequence such as an arrow, Tab, Space, and Backspace. A click is a press and a release on one cell, wherever it lands, because ptyra does not read the choices off the screen. A drag, another button, and the wheel are not answers. The pane is then drawn busy, because its command is still running, and leaves the panes that need the user. A question in several steps shows this after its first answer. `pane.send_keys` and `block.run` do not change the state. The app shows a reported agent in this state by its name alone.

A pane whose running command is an agent CLI that has not reported for a few seconds says so in its header, such as "claude: no status", with a link to the setup page. It describes the connection, never the agent's state.

## 12. Storage

The output log is authoritative for bytes. The blocks table is an index. A recovery pass may rebuild blocks from markers in the log, and it must keep existing ids. Ids are therefore written into a side record in the same durable stream as the chunk, not only into SQLite.

Two streams per pane, same chunk format: `pty_out` and `pty_in`. Block offsets refer to `pty_out`. The input stream is the audit trail of who wrote what. While a pane's program has echo off with canonical input on, as a password prompt does, input still reaches the PTY, and `pty_in` gets only a `redacted` record naming the pane. The bytes and their length stay off disk (M31). Echo off is read from the PTY with `tcgetattr`, never guessed from the screen.

```sql
CREATE TABLE chunks (
  pane_id     TEXT NOT NULL,
  stream      TEXT NOT NULL,          -- pty_out | pty_in
  chunk_no    INTEGER NOT NULL,
  ts_ms       INTEGER NOT NULL,
  file_off    INTEGER NOT NULL,
  raw_off     INTEGER NOT NULL,       -- uncompressed offset in that stream
  raw_len     INTEGER NOT NULL,
  codec       TEXT NOT NULL,
  PRIMARY KEY (pane_id, stream, chunk_no)
);

CREATE TABLE workspaces (
  id          TEXT PRIMARY KEY,       -- ULID
  name        TEXT NOT NULL,
  root        TEXT,
  created_at  INTEGER NOT NULL
);

CREATE TABLE tabs (
  id           TEXT PRIMARY KEY,
  workspace_id TEXT NOT NULL,
  title        TEXT,
  position     INTEGER NOT NULL
);

CREATE TABLE panes (
  id           TEXT PRIMARY KEY,
  workspace_id TEXT NOT NULL,
  tab_id       TEXT NOT NULL,
  cwd          TEXT,
  repo_root    TEXT,
  host         TEXT,
  shell        TEXT,
  integration  INTEGER NOT NULL DEFAULT 0,
  alt_screen   INTEGER NOT NULL DEFAULT 0,
  created_at   INTEGER NOT NULL,
  ended_at     INTEGER
);

CREATE TABLE blocks (
  id               TEXT PRIMARY KEY,  -- ULID, server-assigned at A
  workspace_id     TEXT NOT NULL,
  pane_id          TEXT NOT NULL,
  parent_id        TEXT,
  state            TEXT NOT NULL,     -- prompt|input|running|finished|aborted
  command_typed    TEXT,
  routed_by        TEXT,
  command_reported TEXT,
  report_verified  INTEGER NOT NULL DEFAULT 0,
  cwd              TEXT,
  shell            TEXT,
  host             TEXT,
  user_name        TEXT,
  started_at       INTEGER,
  ended_at         INTEGER,
  exit_code        INTEGER,
  via              TEXT,              -- client | api | NULL when no source was recorded
  principal        TEXT,
  run_id           TEXT,
  idempotency_key  TEXT UNIQUE,
  out_start        INTEGER,           -- uncompressed pty_out offset
  out_end          INTEGER,
  fullscreen       INTEGER NOT NULL DEFAULT 0,
  truncated        INTEGER NOT NULL DEFAULT 0,
  output_available INTEGER NOT NULL DEFAULT 1,
  snapshot_ref     TEXT,
  meta             TEXT
);

CREATE TABLE occupants (
  name        TEXT PRIMARY KEY,
  pane_id     TEXT NOT NULL,
  kind        TEXT,
  state       TEXT NOT NULL,          -- working|idle|done|blocked|unknown
  principal   TEXT,
  updated_at  INTEGER NOT NULL
);

CREATE TABLE asks (
  id            TEXT PRIMARY KEY,
  pane_id       TEXT NOT NULL,
  occupant_name TEXT,
  block_id      TEXT,
  prompt        TEXT NOT NULL,
  options_json  TEXT NOT NULL,
  state         TEXT NOT NULL,        -- open|answered|cancelled
  answer        TEXT,
  created_at    INTEGER NOT NULL,
  answered_at   INTEGER
);
```

Lookup order inside a pane is `(pane_id, out_start)`, not ULID order. Indexes for `block.list`: `(pane_id, started_at)`, `(workspace_id, started_at)`, `(run_id)`.

`out` byte length is `out_end - out_start`. There is no second column.

Derived text is cached beside the block when produced. It is logical lines from the emulator with carriage-return rewrites collapsed and soft wrap removed, so a resize does not change what search returns. Fullscreen blocks are not decoded. v1 search can scan this cache. FTS5 is a later index over `command_typed` plus a capped decoded prefix, and it must not use a contentless table pointed at a column that does not exist.

Retention is a size cap: `pty_out` keeps the newest 256 MiB across panes. Dropping a chunk sets `output_available = 0` and clears offsets on blocks whose bytes lived only there. A pin copies that byte range into a retained object, then the ring may drop the original chunk. A pin does not pin neighboring blocks by sharing a chunk.

Export to asciicast is a tool over the output log. The on-disk format is the chunk table, not asciicast JSON.

## 13. Control API

JSON-RPC 2.0 on the control socket. Methods map one-to-one onto the command bus.

**Human answers (M39).** At startup the server writes 128 fresh random bits in hex to `{PTYRA_STATE}/view.secret` (0600). Views locate it beside the resolved socket `.pid` file. Pane environments omit the secret and `PTYRA_STATE`. Only this file stores the secret. `view.attach` requires `secret` and rejects a missing or wrong value with `Rejected`. After checking the secret, the server rejects an unknown peer or ancestry, a descendant of the server or of any pane shell it started, a peer in the session of the server or of any pane it started (closed panes included), and a peer on a live pane's controlling terminal. The peer is pinned by its start time when the connection is accepted, and each parent must have started no later than its child, so a reused pid counts as unknown. A same-user process that leaves the pane tree and calls `setsid` can still use the file. A call from inside the server with no peer refuses `view.attach`. Clean shutdown removes the secret. On success it returns `id` and `token` (128 random bits from the OS, in hex). Send both as `client` and `token` for `view.input` (keys or paste), `view.click`, `view.wheel`, `view.mouse`, `view.answer` and `view.appearance` (which can send a mode 2031 report). A missing or mismatched token gets `Rejected` without changing state or writing bytes. Other view calls need no token. No view call resizes a PTY. Tokens stay out of logs, frames, events and errors. `ask.answer` on the control socket always returns `Rejected` and writes nothing.

**Desktop app (M40).** A view may pick its own pane, and the server lives as long as any pane does.

- `view.show { client, token, pane }` returns `{ pane }` and sets that view's shown pane. A missing or mismatched token gets `Rejected`, and a pane that is not open gets `UnknownPane`, without changing state. The shown pane drives that view's `view.frame` screen fields (`text`, `paint`, `text_pane`, `cursor`, `links`, `kitty_flags`, `secret`, `pointer`), its `view.input` and `view.click`, and its `view.scroll`, `view.select`, `view.copy`, `view.search`, `view.jump`, and `view.inspect`. `view.frame` carries `shown`. When the shown pane stops being open, the view falls back to the primary pane, and its next frame carries a `pane_gone` notice naming the old pane. No key is sent to a closed pane.
- `view.focus { client, token }` returns `{ focused: true }` and makes that view the only focused view. A view attached while another is focused is not focused.
- The server stops when its last open pane ends, or on SIGTERM. Any other pane ending, including the first, leaves the server and the other panes running, and the primary pane moves to the next open pane with a `layout` event `{ kind: "primary", pane }`. The terminal view exits when the pane it shows ends.
- A server refuses to take over a live socket. Before binding a socket path, it connects to it. If a server answers, the new one prints that a server is already running at that path and exits 1, leaving the file alone. A socket nobody answers is replaced.
- Each tab has `tiles`, its arrangement of at most four open panes (M42): `{ dir: "right"|"below", groups: [[pane, pane?], [pane, pane?]?] }`. `right` lays the groups out as columns and `below` as rows, and a group's second pane is split the other way. `view.frame` and `pane.list` carry it, and `layout.json` keeps it across a restart, without panes whose start failed. `pane.split { pane, direction }` with `direction` `right` or `below` tiles the new pane: in a tab with one tiled pane it sets `dir` and adds a group, along `dir` only while the tab has one group, and across `dir` only while the split pane's group has one pane, after the split pane. Any other split returns `Rejected`, starts no shell, and writes nothing. Closing or moving a tiled pane closes up its group, an empty group goes away, and a lone group's panes take `dir`. `pane.create` and `pane.move` into a tab with room tile the pane in the first free slot: right of a lone pane, then below the first group's pane, then below the second group's pane. A tab may hold more panes than it tiles. Those are untiled and listed in the tree only. `pane.zoom` on a tab's zoomed pane unzooms the tab. Each layout pane lists `host`, the host of its last OSC 7, and `ssh`, the destination it was started with or `null`.
- The desktop app keeps its server at a fixed per-user location: on macOS `~/Library/Application Support/ptyra/` for the sockets and state, on Linux `$XDG_RUNTIME_DIR/ptyra/` for the sockets and `$XDG_STATE_HOME/ptyra/` (default `~/.local/state/ptyra/`) for state. It starts the server with `PTYRA_SOCKET`, `PTYRA_GRID_DIR`, and `PTYRA_STATE` pointing there. The terminal view's defaults are unchanged.

```
workspace.list
workspace.create
workspace.rename      { workspace, title }

pane.list
pane.create           { worktree?: { branch }, cwd?, focus?, ssh?: [ssh options..., destination] }
pane.close
pane.split            { pane?, direction, cwd?, focus: false, ssh?, worktree?: { branch } }
pane.read             { pane, target: live|block|scrollback, block_id?, raw_off?, max_bytes, mode? }
pane.pending_input    { pane }
pane.wait_for         { pane, until: exit|idle_ms|regex|prompt|block, block_id?, timeout }
pane.send_keys        { pane, keys }
pane.move             { pane, tab, focus? }
pane.zoom             { pane, focus? }

tab.create            { workspace? }
tab.rename            { tab, title }
pane.rename           { pane, title }

input.acquire         { pane }
input.release         { pane }
input.paste           { pane, text }           # lease holder, not at the prompt

block.run             { pane, command, wait?, timeout?, idempotency_key? }
block.get             { id, output: { mode: head|tail|range|collapsed, max_bytes } }
block.list            { pane?, workspace?, since?, filter? }
block.rerun           { id, pane? }
block.ack             { id }                   # acknowledges a wait; does not finish the command
block.record          { pane?, text }          # agent text as a block, writes nothing

occupant.list
occupant.report_state { name, state }          # from the agent client
occupant.start        { pane?, name, command, timeout? }   # local process; does not create layout

subagent.register     { occupant, name }
subagent.report       { occupant, name, state }
subagent.list

task.create           { title, pane? }
task.list
task.move             { id, column: open|done }

telemetry.opt         { in: true|false }       # needs a stored account
model.complete        { prompt } or { chat: { base, model, prompt, key?, id?, files?, history? } } or { chat: { subscription: "claude" | "codex" | "grok", prompt, id?, files?, history? } }
                      history: [{ role: "user" | "assistant", text }], earlier Chat turns sent ahead of the prompt
model.cancel          { id }
extension.register    { secret?, name, methods: [string] }   # M50, secret unless on fd 3
extension.list                                              # catalog, installed, enabled, state, claimed methods
extension.install     { client, token, name }               # view token required, as are the four below
extension.uninstall   { client, token, name }
extension.enable      { client, token, name }
extension.disable     { client, token, name }
extension.reload      { client, token, name }
extension.label       { pane, text, url? }                  # from an extension connection only
pane.remote           { pane, to, client, token }           # a view's token (M65)
pane.reply            { pane, client, token }               # { text } or NoReply; view token (M67)
agent.send            { pane, text, to }                    # extension with agent_send only (M65)
agent.decide          { id, allow, to }                     # extension with agent_send only
agent.event           { token, kind, tool?, text }          # an agent's hook; kind reply, question or alert
agent.decision        { token, id }                         # null, allow, deny or closed
extension.ask         { pane, prompt, choices: [string] }    # registered extension, labels only
extension.cancel      { pane, id }                          # only an open ask owned by this extension

ask.open              { prompt, occupant?, choices?: [{ label, keys }] }
ask.list
ask.answer            always Rejected

view.attach           { secret, caps?, appearance? }   # returns id and token
view.frame            { client, after? }
view.input            { client, token, keys | paste }
view.click            { client, token, row, col }
view.wheel            { client, token, row, col, lines }   # negative lines is up
view.mouse            { client, token, row, col, action: press|move|release, button: left|middle|right, ctrl?, alt? }
view.answer           { client, token, id, choice }
view.appearance       { client, token, appearance: light|dark }
look.get
look.set              { client, token, look }
guard.get
guard.set             { client, token, guards }
view.scroll           { client, rows, line | delta }
view.select           { client, text? }
view.copy             { client }
view.search           { client, query }
view.jump             { client, to: next|previous }
view.look             { client }
view.inspect          { client, row, col }
view.image            { client, id, pane? }

events.subscribe      { filter, since? }       # blocks, occupants, asks, notifications, layout, extensions
```

`pane.wait_for` with `regex` runs against derived text, never raw ANSI, and uses a linear-time matcher. It reads the output of the newest command from its start, not the echoed command line, and then each new line as it arrives. `until: block` requires `block_id`. `until: idle_ms` is a quiet-period on the output log and does not imply the occupant is idle.

`events.subscribe` filter values are `blocks`, `occupants`, `asks`, `notifications`, `layout`, and `extensions` (M50: an extension was installed, uninstalled, enabled, disabled, reloaded, or changed state). There is no `approvals` alias. Asks are the approval object. A `notifications` entry is `{kind, pane, ...}` (M43): `{kind: "ask", pane, ask, prompt}`, `{kind: "failed", pane, block, command, exit}`, `{kind: "done", pane, name}` for an occupant, and `{kind: "agent", pane, name, state}` for a reported agent that became `blocked` or `done`.

`ask.open` may declare `choices`. Each one has a non-empty `label` and the `keys` that choice types into the pane: non-empty, at most the pane's line limit, with unique labels. The server never derives keys from the screen or the label. `view.answer` with a declared label writes that choice's keys into the pane that owns the ask, once, through the normal input path, then marks the ask answered. An undeclared label returns `Rejected` and the ask stays open. An ask without `choices` stores the answer and writes nothing. The write ignores the input lease, because an open ask already returns `Busy` for every other submit path on that pane. `ask.list` and the view show the labels, not the keys (M28).

`occupant.start` requires a pane already at a shell prompt with no foreground command. It returns when the named occupant has reported a state, or fails on timeout. A timeout does not mean the process is absent. The caller lists occupants before starting a second one.

Seen-state is per connection, not a field on the occupant row.

## 14. Failure

| Event | Server behavior |
| --- | --- |
| Client disconnect | Drop its writer, lease, and size ownership. If it was the size owner, the PTY size stays at the last value. The pane keeps running. |
| Slow client | Snapshot instead of a queued diff. PTY thread does not block. |
| Protocol mismatch | That connection receives an error and loses the actions it cannot name. The server process stays up. |
| Pane close | Abort live blocks, cancel open asks, clear the occupant name, wake waiters. |
| Last pane ends | The server stops as on SIGTERM (M40). |
| Server stop or crash | Children receive SIGHUP. Next start marks leftover `running` blocks `aborted`. Logs and finished blocks remain. |
| Submit retry after crash | The idempotency key was durable on the block row. The retry returns that row. |
| OSC flood, `cat` of a large file | Coalesced frames. Raw bytes go to the capped log. Derived text for non-fullscreen blocks is capped. |

## 15. Decisions

| Decision | Choice | Why |
| --- | --- | --- |
| Who owns the prompt | Hybrid yield, section 5.1 | A permanent Warp-style editor breaks Tab and agent TUIs. A permanent raw tty makes Submit scrape the command. |
| Session lifetime | Alive across detach. Dead with the server. | This is the contract tmux users already accept. Resurrection plugins restore layout, not live processes. |
| SSH | Raw tty for an ssh the user types. An ssh the server starts carries integration on its remote command (M29). | Warpify-over-SSH is the memory and startup bug class to stay out of. The server-started path installs nothing on the remote host. |
| Embedded model | `model.complete` only (M22): one explicit prompt, with that pane's earlier Chat turns when Chat sends it (M46), the reply on the bus, never written to a PTY | Leave stories after Warp's login wall were about the agent taking over the terminal. An explicit call cannot take it over. |
| Occupant state | Reported by the agent client | Herdr's screen and hook classifier marks working sessions blocked, and the docs warn that a false idle types into an approval. |
| Wait success | Acknowledgement of that submit | Measurements of `send-keys` show the bytes can arrive and the application can still not submit. Visible text has been treated as success and was wrong. |
| Scrollback | Pull, per client, by uncompressed offset | tmux's maintainer has said the outer scrollback cannot be kept honest once panes exist. Line numbers move when the log is trimmed. |
| History people search | Blocks | Alternate-screen agent transcripts are redraws. The byte log also stores secrets. Clean text exists when a command block or an agent client wrote it. |
| Language | Rust for the server and the native clients | The schema is Rust types. The emulator is C behind a stable ABI (M32). Outside agents speak JSON-RPC and stay in their own language. |
| Encoding | CBOR server frames in the section 10 frame, JSON lines for the grid handshake and client messages, plus JSON-RPC | The contract is the frame and the Rust types. Protobuf waits on a real third-party client. |
| Clipboard | Explicit copy, OSC 52 to the focused client | Copy-on-select and OSC 52 have clobbered clipboards, including agent transcripts. |
| TERM | A name remote hosts can be given via terminfo install | Color-through-SSH is mostly a missing terminfo entry, which a private name recreates. |
| Emulator | `libghostty-vt` `vt-1.0.2` through its C ABI, chosen by M32. M33 swaps it in for `vt100` 0.18.1 | It is the only candidate with grapheme clusters, and it keeps the most M33 state itself. See "Re-running the emulator choice (M32)" below. |
| Images and ligatures | Out of the v1 cell. Images are a capped side table (M30) | Ligatures are shaping. One image protocol, Kitty graphics, in a capped table beside the grid keeps the memory bound. |

### Re-running the emulator choice (M32)

M33 adds modern VT behavior, so M32 measures the emulator again before M33 builds on it. The candidates are `vt100` 0.18.1 (the current one), `alacritty_terminal` (the newest release on crates.io), and `libghostty-vt` `vt-1.0.2` through its C ABI, which its header declares stable from 1.0. `libghostty-vt` builds only with Zig 0.17 or later.

One fixture suite in `crates/emu-spike` ran against every candidate. The crate was removed on 2026-12-21, after the decision; commit 7129803 has it. It has the four M1 fixtures and one fixture per M33 check. Each fixture is `pass`, `fail`, or `none`. `none` means the engine keeps no state and sends no reply for it, so the server would have to add it beside the engine, as M30 added Kitty graphics. Fixtures are in two groups:

- Cell fixtures: grapheme clusters (ZWJ emoji, a flag, a skin tone, mode 2027), OSC 8 links in the cell, and SGR 58 and 59 underline colors. These cannot be added beside the engine without parsing every byte twice.
- Side fixtures: mode 2026, OSC 9;4, OSC 10 to 12 queries, mode 2031 and DSR 996, OSC 22, and the kitty keyboard flags. The server can track these from the byte stream, as it tracks OSC 133.

A release build measures throughput: 100 MB of mixed text and SGR through each parser, reported in MB/s.

The decision rule is fixed before the measurements:

1. A candidate that fails any M1 fixture is out.
2. A candidate that is slower than half of `vt100`'s throughput is out.
3. Among the rest, the one with the most cell-fixture passes wins. A tie goes to the one with more side-fixture passes, then to `vt100` (no swap), then to the one that builds with cargo alone.
4. A swap also needs every engine fact the server reads today: cell text and width, bold, underline, foreground color, cursor position, alternate screen, mouse mode, logical text without soft wraps, and a scroll callback (M30). A candidate missing one is out.

If the choice changes, M33 includes the swap, and every earlier test still passes.

Result, 2026-12-07. The fixture table is in MILESTONES.md under M32.

| | `vt100` 0.18.1 | `alacritty_terminal` 0.26.0 | `libghostty-vt` vt-1.0.2 |
| --- | --- | --- | --- |
| M1 fixtures (4) | 4 | 4 | 4 |
| Cell fixtures passed (7) | 0 | 3 | 4 |
| Side fixtures passed (6) | 0 | 3 | 6 |
| Throughput, MB/s, three release runs | 58.9, 52.1, 44.7 | 111.1, 103.4, 97.5 | 100.1, 88.9, 186.3 |
| Builds with | cargo | cargo | Zig 0.17.0, then cargo links the static library |

Rules 1 and 2 keep all three. Rule 3 picks `libghostty-vt`: 4 cell passes against 3 and 0. Rule 4 holds: the C ABI gives cell text and width, bold, underline, foreground color, cursor position, alternate screen, mouse tracking, and unwrapped text. It has no scroll callback. A tracked grid reference follows the scroll instead, which is what the M30 image anchor uses the callback for, and the fixtures checked that.

Two notes on the measurement:

- No candidate joins a grapheme cluster by default. `libghostty-vt` joins them once mode 2027 is set, which is what M33 asks for. The mode 2027 fixture first checked only that the mode was recognized. It was changed to set the mode and check all three clusters, the wording of the M33 check, after the first `libghostty-vt` run, and it runs the same for every candidate. Without that fixture, `libghostty-vt` still wins: 3 cell passes ties `alacritty_terminal`, and 6 side passes against 3 breaks the tie.
- Building `libghostty-vt` costs a Zig toolchain and about 4 minutes of CPU (28 minutes of wall time at a load average over 100). Zig's own downloader failed here three ways, so the working route is Ghostty's documented offline one: fetch the five packages in `deps/libghostty-vt.txt`, unpack them into a package directory, then `zig build --system <dir> -Demit-lib-vt -Demit-xcframework=false` with a fresh cache. M33 decides how the server build obtains the library.

## 16. Milestone 1

The status of every milestone lives in [MILESTONES.md](MILESTONES.md). This section is M1 there. Prove the server, not the GUI.

1. A PTY reader that stays live while a client writer is blocked.
2. An emulator chosen by a spike. Candidates to measure, not to adopt on reputation: `vte`, `vt100`, the wezterm terminal crate, the alacritty terminal crate. The spike must show grapheme-width behavior, alternate screen, OSC 133 passed through into the raw log while the grid stays correct, and carriage-return collapse.
3. Framing, unknown-type skip, and a conformance fixture in `proto/` that round-trips Snapshot and GridDiff, including a wide glyph and a spacer.
4. The OSC transition table, with fixtures for empty Enter, D without C, A-while-input redraw, and a nested host change.
5. One block row inserted at A and closed at D, with `command_typed` taken from Submit.
6. Submit returning `Busy` on a dirty line and on an open ask, without writing.
7. A JSON-RPC `block.run` and `block.get` against that pane.

The native GUI, FTS, images, and remote clients come after those seven hold.

## 17. Testing the contract

- Slow-client test: fill the writer queue, confirm the child still produces output, confirm the next frame the client receives is a snapshot.
- Second-client test: a JSON-RPC resize and a focus call do not change the PTY size or the native client's keyboard.
- Yield test: with mouse tracking on, or with no OSC 133, the editor is absent and keys reach the PTY.
- Ask test: a click and a key delivered to the live grid do not resolve the ask. `send_keys` returns `Busy`.
- Wait test: a pane that merely contains the command text does not complete the wait. Completion is the D marker or the agent client's ack of that id.
- Recovery test: kill the server, start it, observe `aborted` blocks and intact finished blocks, and observe that the old idempotency key does not write again.
- Redraw test: a transient prompt sequence does not mint a child block.
