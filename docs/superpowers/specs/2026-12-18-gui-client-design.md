# ptyra desktop app and Orca plugin: design

Date: 2026-12-18. Status: draft for approval. Decisions from the conversation are recorded inline.

## Intent

ptyra is a local terminal server where humans and agents are two clients of one command bus. Today a person reaches it through a terminal view (`ptyra`, `ptyra attach`) or the macOS-only native window (`ptyra window`). Both suit people who live in a terminal.

The user wants ptyra to serve terminal users and GUI users alike. The first step is a desktop app that a GUI user can open with one click to see and steer their terminals and agents, plus a plugin that brings ptyra into Orca (an Electron agent IDE). The long-term direction, not part of this work, is a T3 Code style agent workspace (chat threads that drive agents, diff review, PR flows). This work must not block that path.

What makes the app worth having is what ptyra already guarantees and other agent GUIs get wrong:

- Blocks with a real exit code, duration, and author (`via`, principal, `routed_by`).
- Agent (occupant) state that is reported, never guessed. `unknown` is shown as unknown.
- Waits that complete on the shell's finish marker or an explicit ack.
- Asks (approvals) that live beside the terminal, and only a human view can answer them (M39).
- One input lease per pane, so a human and an agent never type over each other.
- Sessions that outlive every view and come back after a server restart.

## Goals

1. A desktop app, built with Tauri, for macOS and Linux (where the ptyra server runs). In v1 it is built and run from this repo.
2. One click opens it. It finds the user's running ptyra server or starts one. Closing it leaves the server and every shell running.
3. A terminal-first layout (chosen from mockups):
   - **Top bar:** tabs, each with a state dot, a `+` for a new tab, and two toggle icons at the right that show or hide the navigator and the history drawer.
   - **Left navigator:** a tree of workspaces, then tabs, then panes. Each pane shows its occupant's name and state dot. A "Needs you" section counts open asks and failed blocks. Clicking a pane shows it.
   - **Center:** the selected pane's live terminal. It takes keyboard and paste input and is drawn from ptyra's cells. An open ask for that pane shows as a banner above the terminal, with one button per declared choice.
   - **Bottom drawer:** that pane's block history. Each row shows the command, exit code, duration, and author, with search.
   - **Status line:** who holds the input lease, and a note that the server is running and shells survive closing the app.
4. Each toggle's shown or hidden state is remembered between launches. With the navigator hidden, an open ask still shows as the banner on its pane, and the tab gets a dot, so nothing that needs the human can disappear.
5. An Orca plugin that shows a ptyra dashboard inside Orca: open asks (answerable), agent states, and block history for the panes ptyra runs.
6. The UI pieces (cell renderer, asks, history, agent list, navigator tree) are shared web components used by both the app and the Orca panel.

## Non-goals (this work)

- Chat threads that drive agents, diff review, commit and PR flows, multi-agent orchestration (direction B, later).
- Remote, phone, or LAN access. The single-user trust model (PRD invariant 9) stays as it is.
- Windows.
- Replacing Orca's built-in terminal. Orca has no terminal-provider API.
- A live terminal screen inside the Orca panel in v1 (see the Orca section).
- Replacing `ptyra window` or the terminal view. Both stay. M35's bench is about `ptyra window`.
- Side-by-side rendering of split panes. A tab's splits exist and are listed in the navigator, but the center shows one pane at a time (decided 2026-12-18; a later milestone can add side-by-side).
- Signed, notarized, or packaged releases. v1 is built and run from this repo (decided 2026-12-18).
- Keyboard shortcuts in the app by default. Every key goes to the terminal, as in ptyra's views today.

## Anti-goals (failure even if it works)

- A key, click, or paste on the live terminal answers an ask. Only an ask's own buttons, through `view.answer`, may answer it.
- The app shows an agent as idle or done without that agent reporting it.
- The app grows behavior the command bus does not have. The app is a client. Anything it needs from the server is added to the bus, under the PRD, for every client.
- Closing or crashing the app kills a shell.
- The app opens a network port. The web UI talks to the Rust core only through Tauri's in-process messaging.

## Constraints

- PRD.md is the contract, and AGENTS.md's rules hold. In particular: one command bus; the grid socket and the control socket are encodings of it; no second behavior in either; serde does not deny unknown fields; do not move the human's keyboard from an API call; do not resize a PTY from JSON-RPC or from a client that is not that pane's size owner.
- The server and the native clients are Rust. In the Tauri app, the code that talks to ptyra lives in the Rust core. The web UI never touches a socket.
- M35 is open, and AGENTS.md says no later milestone starts while one is open. The user approved running this work while M35 waits on its bench, on 2026-12-18. That approval is recorded in MILESTONES.md when the milestone opens.
- Each new milestone needs its PRD amendment before its first check.
- M39 holds: `view.attach` needs the attach secret, and refuses a peer inside a pane, the server's descendants, or a pane's session. The app's Rust core must be a process that passes this check: it starts the server as its child (like the terminal view does), so it is the server's parent, not its descendant.
- The Orca plugin API is alpha. A panel runs in a sandboxed frame with no network. Only a `trusted-worker` (a Node process the user approves at install) can open the ptyra socket. Worker to panel messages are capped at 200 per 10 seconds and 256 KiB each.

## Approaches considered

| Approach | Trade-offs | Outcome |
| --- | --- | --- |
| Grow `ptyra window` (Rust, AppKit, Metal) into the app | Fastest rendering and no new toolchain, but macOS only. Panels and search in raw AppKit are slow to build. Nothing is reusable for the Orca plugin. Direction B would be painful. | Not chosen. |
| Tauri: Rust core plus a web UI | The ptyra client stays in Rust. No network port. The web components are reused by the Orca panel. Web is the easiest base for direction B. Adds a TypeScript toolchain. The canvas renderer has to earn the speed the Metal one already has. | **Chosen by the user.** |
| Electron | Same reuse, same stack as Orca, but the bridge to ptyra would be Node, against the "native clients are Rust" rule. Heavier. | Not chosen. |

Layout: three mockups were shown (right sidebar; left navigator with a bottom history drawer; both). The user chose the left navigator with the bottom drawer, and asked for show/hide toggles for both panels. The interactive mockup is in `.superpowers/brainstorm/` (not committed).

Server lifecycle: the user chose "the app finds or starts the server" over "attach only".

## Design

### Pieces

1. **Server additions** (Rust, `crates/ptyra`, under a PRD amendment). See below. Every client gets them.
2. **Desktop app** (new): a Tauri 2 app. Its Rust core starts or finds the server, holds the control and grid connections, and exposes a small command and event surface to the web UI.
3. **Shared web UI** (new): TypeScript components. The cell renderer draws ptyra's cells to a canvas. There are components for the navigator, asks banner, history drawer, agent list, and status line.
4. **Orca plugin** (new): a `trusted-worker` that connects to the ptyra control socket, plus an `html` panel built from the shared components.

### Server additions (need the PRD amendment)

The app needs three things the server does not do today. Each is added to the bus, documented in the PRD, and available to every view.

1. **A known place to find the server.** Today the control socket is `/tmp/ptyra-{pid}.sock` unless `PTYRA_SOCKET` is set, so nothing can find a running server. The app uses a fixed per-user location for its server:
   - macOS: `~/Library/Application Support/ptyra/` holds the control socket, the grid socket (`PTYRA_GRID_DIR`), and the state directory (`PTYRA_STATE`).
   - Linux: `$XDG_RUNTIME_DIR/ptyra/` for the sockets, `$XDG_STATE_HOME/ptyra/` (default `~/.local/state/ptyra/`) for state.

   The state directory is persistent, not under `/tmp`, so the app's sessions survive a reboot through the existing resurrection (M27). The app starts the server as `ptyra serve` with those variables set, calling `setsid` before exec as the existing launcher (`ensure_server` in `main.rs`) does, so the server outlives the app. `ptyra attach` with `PTYRA_SOCKET` set to that path reaches the same server from a terminal. Changing the CLI's own default location is not part of this work.
2. **A pane chosen per view.** Today a view sees only the primary pane's screen (`view.frame` `paint` and `text`, and grid frames), and `view.input` types into the server-wide keyboard pane. The app needs to show and type into the pane the user clicks, without moving any other client's keyboard. Add a per-view shown pane: a token-checked call (proposed name `view.show { client, token, pane }`) sets that view's pane. After it, that view's `view.frame` screen fields, its grid frames, and its `view.input` and `view.click` go to that pane. Other views and the keyboard pane are unchanged. This follows the AGENTS.md rule: focus changes the calling client's view.
3. **Grid frames for the shown pane.** Grid frames already carry `pane`. A grid client is tied to a view (proposed: the grid hello names the view `id`, or a grid line `{show: pane}`, decided by the builder), and receives cells for that view's shown pane. One grid connection, one shown pane in v1.

4. **The server outlives any one pane.** Today the server stops when its primary pane's shell exits (`main.rs`, the `primary_done` check), so typing `exit` in the first tab would end every other shell. The app's server stops only on an explicit stop (SIGTERM) or when the last pane closes. *(My call: this follows from the anti-goal "closing or crashing the app kills a shell". Whether the terminal-view CLI keeps today's behavior is decided in the PRD amendment.)*
5. **Per-view roles follow the shown pane and the active window.** *(My call.)*
   - `view.scroll`, `view.select`, `view.copy`, `view.search`, `view.jump`, `view.inspect`, and the frame's `links`, `kitty_flags`, and `secret` describe that view's shown pane.
   - Today the focused view is the first one attached, for good. Instead, a token-checked call reports when a view's window becomes active, and the active view is the focused one. It gets OSC 52, the pointer shape, and the appearance answers (invariants 4 and 10, PRD section 10).
   - The app turns on macOS secure event input while its window is active and its shown pane has `secret` set, as `ptyra window` does (M31).

Size: invariant 4 says a pane's PTY size changes only from its size owner, today the earliest grid client still attached. With per-view panes, the size owner is defined per pane: the earliest attached grid client showing that pane. If the app is not a pane's size owner (another view got there first), it draws that pane at the server's size, centered, and does not resize it. This is a change to invariant 4 and section 10, made in the same PRD amendment.

### Desktop app

- **Startup:**
  1. Look for a live server at the per-user control socket.
  2. If there is one, attach.
  3. If the socket is missing or stale (no server answers), start `ptyra serve` with the per-user variables, then attach.
  4. If attaching is refused (for example the app was launched from inside a ptyra pane), show that error plainly. Do not retry in a loop.
- **The ptyra binary:** the app bundles `ptyra` as a Tauri sidecar, built from this workspace. A ptyra already on `PATH` is not used.
- **Version skew:** after an app update, an older server may still be running. The app keeps using it while the grid `proto` major version matches. If it doesn't, the app says so and offers a restart: the server is stopped, and the next start resurrects the saved panes, but their running processes end. *(My call.)*
- **Shell environment:** launched from Finder or a desktop launcher, the app has a minimal environment and `/` as its directory. Before starting the server, the app reads the user's login environment (running their login shell once, as other GUI terminals do) and starts the server in `$HOME`. This is an app-side change. The server keeps starting `-i` shells. *(My call.)*
- **If the server dies mid-session:** the app shows that and offers to restart it. Resurrection brings the saved panes back. It does not restart silently. *(My call.)*
- **Connections (Rust core):** one control connection for `view.attach`, `view.frame` (held with `after`), `view.input`, `view.answer`, `view.show`, the layout calls, `block.list`, `events.subscribe`, and the others in PRD section 13. One grid connection for cells. The attach secret and view token stay in the Rust core and never reach the web UI.
- **Web UI messaging:** Tauri commands for actions (send keys, paste, answer, select pane, create tab, toggle panels) and Tauri events for updates (cells, frame data, events). No port, no localhost server.
- **Input:** keys and paste go to `view.input` for the shown pane. Paste uses `{ paste }` so the server applies bracketed paste. An ask is answered only by its banner buttons, which call `view.answer`.
- **Layout state:** the navigator tree comes from `view.frame` `tree` and `layout` plus `events.subscribe { filter: "layout" }`. New tab, rename, split, close, and move go through `tab.*` and `pane.*`. Clients do not predict layout.
- **History drawer:** `block.list` for the shown pane, updated from `events.subscribe { filter: "blocks" }`. Search uses `view.search` or the block index. The builder picks whichever already returns blocks.
- **Agents:** `occupant.list` and `events.subscribe { filter: "occupants" }`. `unknown` shows as unknown, with no idle styling.
- **Panel toggles:** stored in the app's own settings file, not on the server.
- **Closing the app:** detach. The server and the shells keep running.

### Shared web UI

- TypeScript, built with Vite. The framework is the builder's call, with this constraint: the components must also build into a self-contained bundle that an Orca `html` panel can load by relative URL, with no runtime imports.
- **Cell renderer:** draws the grid frames' cells (text, width, colors, attributes, underline, links) to a canvas. It never re-segments text (PRD section 10). xterm.js is not used, because ptyra sends cells, not bytes.
- **Data:** components take plain data and callbacks, so the same component runs on Tauri events in the app and on worker messages in Orca.

### Orca plugin

- `orca-plugin.json`, manifest format 2, `execution: "trusted-worker"`, one `contributes.panels` entry with `ui: "html"`, `whenHidden: "keep"`.
- **The worker** connects to the ptyra control socket at the per-user location, attaches as a view (it is a child of Orca, outside every pane, so M39 allows it), and relays to the panel:
  - asks (with answer buttons)
  - agent states
  - block history
  - the navigator tree

  It forwards answers from the panel with `view.answer`. It batches updates to stay inside 200 posts per 10 seconds.
- **No live terminal screen in v1:** about 20 updates a second is too slow for typing. The panel can link out to the desktop app for a pane.
- **Language:** the worker is Node speaking JSON-RPC 2.0 to the control socket. That fits the PRD, which says agents, scripts, and MCP servers stay in whatever language already speaks JSON-RPC. The "native clients are Rust" rule covers ptyra's own native views, which is why the desktop app's bridge is Rust and why Electron was not chosen. *(My call.)*
- **Location:** this repo, under its own directory, so it moves with protocol changes and uses the shared components directly. It is published to its own Git repo for Orca's catalog. *(My call.)*
- **If no ptyra server is running**, the panel says so and offers to open the desktop app. The plugin does not start a server itself.
- **Distribution:** a Git repo with the `orca-plugin` topic, installable from a Git URL.

### Milestones

Two new milestones, each with its PRD amendment before the first check. Both run while M35 waits, by the user's approval on 2026-12-18.

- **M40 Desktop app.** The server additions (per-user location, per-view shown pane, grid frames for it, per-pane size owner), the Tauri app, and the shared web UI.
- **M41 Orca plugin.** It depends on M40's server additions and the shared components.

Each milestone's acceptance checks are written with its PRD amendment, in the style of the existing ones (a named test per check).

## Quality bar

- Server additions follow the existing standard: Rust tests, `cargo fmt`, clippy with no warnings, the full suite passing repeatedly, and E2E runs in a real terminal.
- **Typing in the app feels like a terminal:** keystroke to repaint is within one frame at 60 Hz on the reference machine, and a full 200x60 canvas repaint stays under 8 ms at p99. Those are the M35 and M36 budgets. *(My call: they gate M40 on the macOS reference machine, measured end to end through Tauri's messaging and the webview canvas, on a quiet machine. On Linux they are measured and recorded but do not gate. Because they gate, the renderer choice and a bench harness come first in the plan.)*
- Every anti-goal has a test: a grid key or click does not answer an ask; `unknown` is never drawn as idle; closing the app leaves shells running; the app opens no listening port.

## Left to the builder

- The web framework and component structure, within the bundle constraint above.
- The exact names and shapes of the new bus calls (`view.show`, grid view binding), as long as they follow the PRD's style and are amended into it.
- The layout of new directories in the repo, and whether shared client code moves from `crates/ptyra/src/main.rs` into the library for the app to reuse.
- How the app's UI is tested on macOS, where Tauri's WebDriver is not available (for example the web UI against a mock core in a browser, plus Rust integration tests for the core).
- Icons, colors, and fine visual detail, starting from the mockup's dark palette.
