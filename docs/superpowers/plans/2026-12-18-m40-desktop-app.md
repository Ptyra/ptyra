# M40 Desktop App Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Tauri desktop app that finds or starts the user's ptyra server and shows one chosen pane at a time, with a left navigator, an asks banner, and a history drawer. It is backed by four server additions every client gets.

**Architecture:**
- **Server:** gains a per-view shown pane, per-view focus, grid frames bound to a view, a per-pane size owner, a lifetime that does not end with the first pane, and a socket bind that refuses a live server.
- **Desktop core:** a Tauri-free Rust crate (`crates/desk-core`) holds the ptyra client logic and is tested against a real server.
- **App and web UI:** a thin Tauri shell (`apps/desktop`) exposes the core to a web UI. The UI is shared React components in `web/`, behind a `PtyraSource` interface, so the Orca plugin (M41) can reuse them.

**Tech Stack:**
- Rust 2021 for the server, the core, and the Tauri 2 shell.
- TypeScript, React 19, Vite, and Vitest for the web UI.
- Canvas 2D for the cell renderer. WebGL only if the bench in Task 7 demands it.

**Spec:** `docs/superpowers/specs/2026-12-18-gui-client-design.md` (approved 2026-12-18). Also binding: `PRD.md` (the contract) and `AGENTS.md` (rules).

## Global Constraints

- **Bus rules:**
  - One command bus. The grid socket and JSON-RPC are encodings of it. Neither grows behavior the other lacks.
  - serde must not deny unknown fields.
  - Do not move the human's keyboard from an API call. A view's focus or pane choice changes only that view.
  - Do not resize a PTY from JSON-RPC, or from any client that is not that pane's size owner.
- **Asks:** only `view.answer` with a declared choice answers an ask. A key, click, or paste on the live grid never does.
- **Agent state:** `unknown` stays unknown. The UI never draws it as idle.
- **Shell lifetime:** closing or crashing the app never kills a shell.
- **No network:** the app opens no listening port. The web UI reaches the core only through Tauri commands and events.
- **Secrets in the core:** the attach secret and the view token stay in the Rust core. The web UI never sees them.
- **Platforms:** macOS and Linux. v1 is built and run from this repo, with no signing or packaging.
- **Per-user location:**
  - macOS: sockets and state under `~/Library/Application Support/ptyra/`.
  - Linux: sockets under `$XDG_RUNTIME_DIR/ptyra/`; state under `$XDG_STATE_HOME/ptyra/` (default `~/.local/state/ptyra/`).
- **Performance budgets:**
  - A full 200x60 canvas repaint under 8 ms at p99.
  - Keystroke to repaint within one 60 Hz frame (16.7 ms) at p99.
  - Both are measured end to end through Tauri on the macOS reference machine on a quiet machine, and they gate M40. Linux numbers are recorded, not gating.
- **Repo rules:**
  - Plain hyphen, never an em dash, in docs and comments.
  - `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` with zero warnings, and the full `cargo test` passing before any commit.
  - Commit messages carry no co-author line.
  - Build with `GHOSTTY_VT_DIR=/Users/mike/dev/projects/ptyra/vendor/libghostty-vt/install`.
- **Process:**
  - M40 runs while M35 is open, by the user's approval on 2026-12-18.
  - Task 1 (the PRD amendment) lands before any server change.

## Review Focus

1. **The shown pane closes** (its shell exits, or `pane.close`). The view falls back to the first open pane and says so in `view.frame`. It never paints a dead screen or sends keys to a closed pane. *Test: Task 3, `shown_pane_closing_falls_back`.*
2. **Two app windows, or the app plus `ptyra attach`, show the same pane.** Only the earliest grid client showing it resizes it. The other draws at the server's size. *Test: Task 5, `second_view_on_a_pane_does_not_resize`.*
3. **The app starts twice at once**, so two `ptyra serve` processes race for the per-user socket. Exactly one server stays, and both apps attach to it. *Test: Task 6, `racing_starts_leave_one_server`.*
4. **A long unbroken line, wide CJK and emoji glyphs, and a 0-width spacer at the right edge.** The renderer neither re-segments nor overflows the canvas. *Test: Task 7, `renders_wide_and_spacer_cells`.*
5. **The app is launched from inside a ptyra pane.** It shows the refusal message once, without retrying in a loop or starting a second server. *Test: Task 9, `refused_attach_is_shown_once`.*

---

### Task 1: PRD amendment and the M40 milestone entry

**Owner:** Claude (orchestrator). **Files:** `PRD.md`, `MILESTONES.md`, `AGENTS.md`.

- [ ] **Step 1:** Add an "M40 Desktop app" subsection to PRD section 13. Amend invariant 4, section 6 (Size owner), and section 10. The text states each server addition exactly as Tasks 2 to 6 define it: `view.show`, `view.focus`, grid hello `view` binding, per-pane size owner, server lifetime, and refusing a live socket.
- [ ] **Step 2:** Add M40 to `MILESTONES.md` as `in progress`, with one checkbox per acceptance check below, each naming its proof test. Record the user's approval to run it while M35 is open (2026-12-18).
- [ ] **Step 3:** Update the AGENTS.md "Current status" sentence. Commit: `PRD: amend for M40 desktop app`.

**Acceptance checks** (copied into MILESTONES.md as written):
- The server keeps running after its first pane exits, and stops when the last pane closes. Proof: `server_outlives_first_pane` (Task 2).
- `view.show` sets one view's pane for its screen, input, and reads, without moving another view or the keyboard. Proof: `views_show_different_panes` (Task 3).
- `view.focus` moves OSC 52, pointer, and appearance to the active view. Proof: `focus_follows_active_view` (Task 4).
- A grid client bound to a view gets its shown pane's cells, and only the earliest grid client showing a pane resizes it. Proof: `grid_follows_shown_pane`, `second_view_on_a_pane_does_not_resize` (Task 5).
- A second server refuses to bind a live socket. Proof: `serve_refuses_a_live_socket`, `racing_starts_leave_one_server` (Task 6).
- The canvas renderer meets 8 ms p99 for a full 200x60 repaint through Tauri. Proof: Task 7 bench, numbers recorded under M40.
- The app finds or starts the server, shows one pane, answers asks only from the banner, and closing it leaves shells running. Proof: `desk-core` tests (Task 8) and app E2E (Task 9).
- Keystroke to repaint is within 16.7 ms p99 end to end. Proof: Task 10 bench, numbers recorded under M40.

### Task 2: The server outlives any one pane

**Owner:** Codex.

**Files:**
- Modify: `crates/ptyra/src/main.rs` (the `primary_done` check near line 442, and every use of `primary` there).
- Modify: `crates/ptyra/src/bus.rs` (`primary`).
- Test: `crates/ptyra/tests/lifetime.rs` (new).

**Interfaces:**
- Produces:
  - `Bus::primary()` keeps its signature. It now returns the first open pane: the one with the lowest creation order whose process has not ended.
  - When that pane ends, the bus moves `primary` to the next open pane, and records a `layout` event `{"kind":"primary","pane":<id>}`.
  - The server loop exits only when no open pane remains, or on SIGTERM.
- Behavior for `ptyra` (terminal view): the view exits when the pane it shows ends. With one pane, this matches today. With several, the others and the server keep running.

- [ ] **Step 1: Write the failing test** `server_outlives_first_pane` in `tests/lifetime.rs`:
  1. Start a server in a temp state dir (use `tests/support/temp.rs` and `PTYRA_GRID_DIR`).
  2. `pane.create` a second pane.
  3. Run `exit` in the first pane through `block.run`.
  4. Assert `pane.list` still answers within 5 s and lists the second pane as open.
  5. Assert `block.run {pane: second, command: "echo alive", wait: true}` returns exit 0.
  6. Run `exit` in the second pane, and assert the server process exits within 5 s and removes `view.secret`.
- [ ] **Step 2:** Run `cargo test --test lifetime`. Expected: FAIL, the server is gone after the first exit.
- [ ] **Step 3:** Implement as described in Interfaces.
- [ ] **Step 4:** Run `cargo test --test lifetime`, then the full `cargo test`. Expected: PASS. Tests that relied on the first pane's exit stopping the server are updated to close the last pane instead.
- [ ] **Step 5:** fmt, clippy, commit `M40: the server outlives any one pane`.

### Task 3: A pane chosen per view (`view.show`)

**Owner:** Codex. Depends on Task 2.

**Files:**
- Modify: `crates/ptyra/src/bus.rs`.
- Test: `crates/ptyra/tests/views.rs` (new).

**Interfaces:**
- Produces, on the JSON-RPC bus:
  - `view.show { client, token, pane }` returns `{ "pane": <id> }`. A bad or missing token gets `Rejected`. A pane that is not open gets `UnknownPane`. Neither changes state.
  - `View` gains `shown: Option<String>`. `None` means today's behavior (the primary pane for the screen, the keyboard pane for input).
  - After `view.show`, these all use the shown pane for that view only:
    - the screen fields of `view.frame` (`text`, `paint`, `text_pane`, `cursor`, `links`, `kitty_flags`, `secret`, `pointer`)
    - `view.input` and `view.click`
    - `view.scroll`, `view.select`, `view.copy`, `view.search`, `view.jump`, and `view.inspect`
  - `view.frame` gains `shown: <id>`.
  - When the shown pane stops being open, the view's `shown` becomes the primary pane, and its next `view.frame` carries a notice `{"kind":"pane_gone","pane":<old id>}`.

- [ ] **Step 1: Write the failing tests** in `tests/views.rs`:
  - `views_show_different_panes`:
    1. Two views attach. View A shows pane 2; view B keeps the default.
    2. `view.input {client: A, token, keys: "echo two\r"}` writes into pane 2. Assert pane 2's `pane.read` live text contains `two`.
    3. Assert pane 1 got nothing.
    4. Assert A's `view.frame` `text_pane` is pane 2 and B's is pane 1.
    5. Assert the server's keyboard pane is unchanged, through `pane.list` or the layout tree.
  - `view_show_rejects_bad_token_and_unknown_pane`: a wrong token gets `Rejected`, a closed pane gets `UnknownPane`, and in both cases the frame still shows the old pane.
  - `shown_pane_closing_falls_back`: A shows pane 2, then `pane.close` pane 2. A's next `view.frame` has `shown` equal to pane 1 and a `pane_gone` notice. A `view.input` after it writes to pane 1, never to the closed pane.
- [ ] **Step 2:** Run `cargo test --test views`. Expected: FAIL (`view.show` unknown).
- [ ] **Step 3:** Implement as described in Interfaces. A view whose `shown` is set uses it everywhere `self.primary` or `self.layout.keyboard()` was used for that view.
- [ ] **Step 4:** Run `cargo test --test views`, then the full suite. Expected: PASS.
- [ ] **Step 5:** fmt, clippy, commit `M40: view.show picks a pane per view`.

### Task 4: Focus follows the active view (`view.focus`)

**Owner:** Codex. Depends on Task 3.

**Files:**
- Modify: `crates/ptyra/src/bus.rs` (`focused` in `view_attach`).
- Test: `crates/ptyra/tests/views.rs`.

**Interfaces:**
- Produces:
  - `view.focus { client, token }` returns `{ "focused": true }`. That view becomes the only focused view. A bad token gets `Rejected`.
  - A newly attached view is focused only if no view is focused, as today.
  - The focused view alone gets OSC 52 clipboard sets, `pointer`, and answers DSR 996 and mode 2031 with its appearance.

- [ ] **Step 1: Write the failing test** `focus_follows_active_view`:
  1. Two views attach with appearances `dark` (A) and `light` (B). A is focused first.
  2. `view.focus` B.
  3. Feed the shown pane `printf '\e]52;c;aGk=\a'`. Assert only B's `view.frame` `clipboard` is `hi`.
  4. Feed DSR 996 (`printf '\e[?996n'`). Assert the reply written to the PTY reports light. `pty_in` marks it `terminal`.
- [ ] **Step 2:** Run it. Expected: FAIL.
- [ ] **Step 3:** Implement as described in Interfaces.
- [ ] **Step 4:** Run `cargo test --test views` and the full suite. Expected: PASS.
- [ ] **Step 5:** fmt, clippy, commit `M40: view.focus moves focus to the active view`.

### Task 5: Grid frames bound to a view, and a per-pane size owner

**Owner:** Codex. Depends on Task 3.

**Files:**
- Modify: `crates/ptyra/src/grid.rs`.
- Modify: `crates/ptyra/src/main.rs` (`publish_grid`, `encode_flushed`, `on_client_line`, `hub.resize`, the scrollback pull).
- Test: `crates/ptyra/tests/grid_views.rs` (new).

**Interfaces:**
- Produces:
  - The grid Hello gains optional `view` and `view_token`: `{ proto, principal?, token?, caps, view?, view_token? }`. A hello whose `view` and `view_token` do not match a live view is `Rejected`. A hello without `view` behaves as today (the primary pane).
  - Frames to a bound client carry its view's shown pane: Snapshot and GridDiff with `pane` set to it. After `view.show`, the next frame to that client is a Snapshot of the new pane.
  - `{ raw_off, max_bytes }` pulls that pane's output log.
  - Size owner per pane: the earliest attached grid client whose view shows that pane, with unbound clients counting for the primary pane. `{ resize: {rows, cols} }` from that client resizes that pane's PTY and emulator. From any other client it changes nothing.

- [ ] **Step 1: Write the failing tests** in `tests/grid_views.rs`:
  - `grid_follows_shown_pane`:
    1. Two panes. View A shows pane 2, and a grid client binds to A.
    2. `block.run {pane: 2, command: "echo grid-two"}`.
    3. Decode frames with `ptyra::frame::decode_all` until a Snapshot or GridDiff with `pane` equal to pane 2 contains `grid-two`.
    4. Assert no frame to this client names pane 1.
  - `second_view_on_a_pane_does_not_resize`:
    1. Views A and B both show pane 2. Grid clients bind to A first, then B.
    2. B sends `{resize:{rows:20,cols:70}}`. Assert pane 2's size is unchanged (`stty size` through `block.run`).
    3. A sends `{resize:{rows:30,cols:100}}`. Assert `30 100`.
  - `grid_hello_with_bad_view_token_is_rejected`: assert the reply line is `{"error":"Rejected"}`, and the panes keep running.
- [ ] **Step 2:** Run `cargo test --test grid_views`. Expected: FAIL.
- [ ] **Step 3:** Implement as described in Interfaces. The PTY reader still never writes to a client socket, and a slow client still gets a snapshot (AGENTS rules).
- [ ] **Step 4:** Run `cargo test --test grid_views` and the full suite. Expected: PASS. `cargo test --release --test budgets` still passes.
- [ ] **Step 5:** fmt, clippy, commit `M40: grid frames follow a view's shown pane; size owner per pane`.

### Task 6: A server refuses a live socket

**Owner:** Codex. Independent of Tasks 2 to 5, so it can run in parallel in a worktree.

**Files:**
- Modify: `crates/ptyra/src/grid.rs` (`bind_user_socket`, line 451).
- Modify: `crates/ptyra/src/main.rs` (`serve` exits non-zero with a message).
- Test: `crates/ptyra/tests/lifetime.rs`.

**Interfaces:**
- Produces:
  - `bind_user_socket(path)` first tries to connect to `path`. If a peer accepts, it returns `Err` with kind `AddrInUse` and does not touch the file. If nothing answers, it removes the file and binds, as today.
  - `ptyra serve` prints `ptyra: a server is already running at <path>` and exits 1 on `AddrInUse`.

- [ ] **Step 1: Write the failing tests:**
  - `serve_refuses_a_live_socket`: start a server at `PTYRA_SOCKET=<tmp>/control`, then start a second `ptyra serve` with the same variables. Assert it exits 1 with that message, and that the first still answers `pane.list`.
  - `serve_replaces_a_stale_socket`: leave a socket file with no listener, start `serve`, and assert it answers.
  - `racing_starts_leave_one_server`: spawn two `serve` at once on one path. Assert exactly one is alive after 5 s and the path answers.
- [ ] **Step 2:** Run them. Expected: the first and third FAIL.
- [ ] **Step 3:** Implement as described in Interfaces. For the race, bind to a temp name in the same directory and `rename` over the path only if the connect probe still fails.
- [ ] **Step 4:** Run the tests and the full suite. Expected: PASS.
- [ ] **Step 5:** fmt, clippy, commit `M40: a server refuses to take over a live socket`.

### Task 7: Shared web UI scaffold, cell renderer, and the repaint bench

**Owner:** Grok. Independent of the server tasks, so it can run in parallel in a worktree.

**Files:**
- Create: `web/package.json`, `web/vite.config.ts`, `web/tsconfig.json`.
- Create: `web/src/source.ts` (the data interface).
- Create: `web/src/mock-source.ts`.
- Create: `web/src/cells/render.ts`.
- Create: `web/src/cells/CellCanvas.tsx`.
- Create: `web/bench/repaint.html`, `web/bench/repaint.ts`.
- Test: `web/src/cells/render.test.ts`.

**Interfaces:**
- Produces, in `web/src/source.ts`, the shared data contract. M41's Orca adapter implements it too.
  ```ts
  export type Color = { kind: "default" } | { kind: "indexed"; index: number } | { kind: "rgb"; r: number; g: number; b: number };
  export interface Cell { text: string; width: 0 | 1 | 2; fg: Color; bg: Color;
    attrs: { bold?: boolean; dim?: boolean; italic?: boolean; strike?: boolean; blink?: boolean; inverse?: boolean; hidden?: boolean };
    underline: { style: "none" | "single" | "double" | "curly" | "dotted" | "dashed"; color?: Color }; link?: string }
  export interface Screen { pane: string; seq: number; buffer: "primary" | "alt"; rows: Cell[][]; palette: [number, number, number, number][]; cursor?: { row: number; col: number; visible: boolean } }
  export interface Ask { id: string; pane: string; occupant?: string; prompt: string; choices: string[] }
  export interface Block { id: string; pane: string; command: string; exit: number | null; durationMs: number | null; via: string; principal: string; state: string }
  export interface Agent { name: string; pane: string; state: string }   // "unknown" stays unknown
  export interface TreeNode { workspace: string; tabs: { id: string; title: string; panes: { id: string; cwd?: string; occupant?: string; state?: string }[] }[] }
  export interface Status { lease: string | null; server: "running" | "starting" | "down" | "refused" | "mismatch"; message?: string }
  export interface PtyraSource {
    subscribe(listener: (u: { screen?: Screen; tree?: TreeNode[]; asks?: Ask[]; blocks?: Block[]; agents?: Agent[]; status?: Status; shown?: string }) => void): () => void;
    show(pane: string): Promise<void>; sendKeys(keys: string): Promise<void>; paste(text: string): Promise<void>;
    answer(askId: string, choice: string): Promise<void>; focus(): Promise<void>; resize(rows: number, cols: number): Promise<void>;
    createTab(): Promise<void>; searchBlocks(query: string): Promise<Block[]>;
  }
  ```
  `Cell` matches the server's `WireCell` (`crates/ptyra/src/frame.rs:62`), with field names in the case above. The Rust core converts (Task 8).
- Produces `drawScreen(ctx: CanvasRenderingContext2D, screen: Screen, metrics: { cellW: number; cellH: number; font: string }): void` in `render.ts`, and `<CellCanvas source={PtyraSource} />`.

- [ ] **Step 1: Write the failing tests** in `render.test.ts` (Vitest, with a recording mock context):
  - `renders_wide_and_spacer_cells`: a 1x4 row with `漢` (width 2), its spacer (width 0), `a`, and `🙂` (width 2) at the last column. Assert:
    - three `fillText` calls, at x = 0, 2·cellW, and 3·cellW
    - nothing drawn for the spacer
    - no call with x at or past 4·cellW
  - `inverse_swaps_colors` and `default_colors_come_from_palette`.
- [ ] **Step 2:** Run `pnpm -C web test`. Expected: FAIL.
- [ ] **Step 3:** Implement `drawScreen`. Draw backgrounds in runs of the same style, then text in runs, never splitting a wide glyph (PRD section 10). Do not re-segment `text`. `CellCanvas` repaints only rows whose cells changed since the last screen.
- [ ] **Step 4:** Run `pnpm -C web test`. Expected: PASS.
- [ ] **Step 5:** `web/bench/repaint.ts`: 1000 full repaints of a 200x60 screen with changing text every frame (as `scripts/window-bench.sh` does), first 5 frames not counted. It prints `frames N p50 X p99 Y`. Run it in a browser via `pnpm -C web bench`, and record the output in the task report. If p99 is not under 8 ms in Chrome on the reference machine, switch `drawScreen` to a glyph atlas (cached glyph bitmaps) before moving on.
- [ ] **Step 6:** Commit `M40: shared web UI scaffold and canvas cell renderer`.

### Task 8: Desktop core crate (`crates/desk-core`)

**Owner:** Codex. Depends on Tasks 3, 5, and 6.

**Files:**
- Create: `crates/desk-core/Cargo.toml`, and add the crate to the workspace members.
- Create: `crates/desk-core/src/lib.rs`, `location.rs`, `server.rs`, `env.rs`, `session.rs`.
- Test: `crates/desk-core/tests/session.rs`.
- Modify: `crates/ptyra/src/main.rs` if the JSON-RPC client code (`Rpc`) moves into the `ptyra` library so both use it.

**Interfaces:**
- Consumes: `view.attach`, `view.show`, `view.focus`, `view.frame { after }`, `view.input`, `view.answer`, the layout calls, `block.list`, `events.subscribe`, the grid hello `view` binding, and `ptyra::frame::decode_all`.
- Produces:
  - `pub fn location() -> Location { control: PathBuf, grid_dir: PathBuf, state: PathBuf }`, per Global Constraints.
  - `pub fn login_env() -> Vec<(String, String)>`: runs the user's login shell once (`$SHELL -l -c env`, with a 5 s timeout) and returns its environment. On failure it returns the current one.
  - `pub enum Start { Attached, Started, Refused(String), Mismatch { server: u32, app: u32 } }`.
  - `pub fn find_or_start(loc: &Location, ptyra: &Path) -> Result<Start, Error>`:
    1. Connect to `loc.control`.
    2. Else spawn `ptyra serve` with `setsid`, `PTYRA_SOCKET`, `PTYRA_GRID_DIR`, `PTYRA_STATE`, the login env, and cwd `$HOME`.
    3. Wait up to 10 s for the socket.
    4. Compare the grid `proto` major.
  - `pub struct Session` with:
    - `attach(loc) -> Result<Session, Error>`: reads `view.secret` beside the socket's `.pid` link, as `ptyra attach` does.
    - `show`, `focus`, `send_keys`, `paste`, `answer`, `resize`, `create_tab`, `search_blocks`.
    - `updates(&self) -> Receiver<Update>`, where `Update` is the Rust twin of the TS listener payload in Task 7. Its JSON field names match `source.ts` exactly.
  - The secret and token are private fields, never in `Update`.

- [ ] **Step 1: Write the failing tests** in `tests/session.rs`. Each runs a real `ptyra` built from the workspace, in a temp location.
  - `find_or_start_starts_then_attaches`: the first call returns `Started`, the second `Attached`, and there is one server pid.
  - `session_shows_a_pane_and_types`: `create_tab`, `show(new pane)`, `send_keys("echo desk\r")`. An `Update.screen` for that pane contains `desk`.
  - `answer_writes_declared_keys_once`:
    1. `ask.open` with choices over the control socket.
    2. `Update.asks` lists it.
    3. `answer(id, "Yes")` writes the declared keys once.
    4. `send_keys` of the same text does not answer it.
  - `unknown_agent_stays_unknown`: `occupant.start` without a report. `Update.agents` has state `unknown`.
  - `dropping_session_leaves_shells_running`: drop the `Session`, then `pane.list` over a fresh connection still lists the panes.
  - `mismatched_proto_is_reported`: point it at a stub socket that answers the hello with `proto` 99. The result is `Mismatch`.
  - `server_exit_reports_down`: SIGTERM the server. Within 2 s, `Update.status.server` is `down`. The session does not restart it by itself.
- [ ] **Step 2:** Run `cargo test -p desk-core`. Expected: FAIL.
- [ ] **Step 3:** Implement as described in Interfaces.
- [ ] **Step 4:** Run `cargo test -p desk-core` and the full workspace suite. Expected: PASS.
- [ ] **Step 5:** fmt, clippy, commit `M40: desk-core finds or starts the server and drives a view`.

### Task 9: Tauri shell and the app UI

**Owner:** Grok. Depends on Tasks 7 and 8.

**Files:**
- Create: `apps/desktop/` (Tauri 2: `src-tauri/Cargo.toml` in the workspace, `src-tauri/src/main.rs`, `tauri.conf.json`, the `ptyra` sidecar entry).
- Create: `web/src/tauri-source.ts`.
- Create: `web/src/app/` (`App.tsx`, `TopBar.tsx`, `Navigator.tsx`, `AskBanner.tsx`, `HistoryDrawer.tsx`, `StatusLine.tsx`).
- Test: `web/src/app/*.test.tsx`, and `apps/desktop/src-tauri/tests/`.

**Interfaces:**
- Consumes: `desk-core` (Task 8), and `PtyraSource` and `CellCanvas` (Task 7).
- Produces:
  - Tauri commands `show`, `send_keys`, `paste`, `answer`, `focus`, `resize`, `create_tab`, `search_blocks`, and `set_panels { navigator: bool, history: bool }`.
  - One event `ptyra://update` with the `Update` JSON.
  - Panel visibility is persisted in the app's config dir as `panels.json`.
- Layout as in the spec and mockup:
  - **Top bar:** tabs with state dots, `+`, and two toggle icons at the right.
  - **Left navigator:** the tree, plus "Needs you".
  - **Center:** the shown pane, with the ask banner above it.
  - **Bottom drawer:** history with search.
  - **Status line:** lease, server state.
- Window activation calls `focus()`. A canvas resize calls `resize(rows, cols)`.
- On macOS, the Tauri shell turns on secure event input while the window is active and the shown pane's frame has `secret: true`, and turns it off when either changes. It reuses the approach of `ptyra window` (M31, `crates/ptyra/src/window/`). Test: `secure_input_follows_shown_secret_pane` in `apps/desktop/src-tauri/tests/`, which drives the toggle logic as a pure function of (active, secret).

- [ ] **Step 1: Write the failing UI tests** (Vitest and Testing Library against `mock-source.ts`):
  - `toggles_hide_and_show_panels_and_persist`.
  - `hidden_navigator_still_shows_ask_banner_and_tab_dot`.
  - `ask_is_answered_only_by_its_buttons`: typing and pasting into the canvas never calls `answer`.
  - `unknown_agent_is_not_styled_idle`.
  - `refused_attach_is_shown_once`: a `status.server === "refused"` update shows the message, and `show` is not retried.
  - `server_down_offers_restart`.
- [ ] **Step 2:** Run `pnpm -C web test`. Expected: FAIL.
- [ ] **Step 3:** Implement the components and `tauri-source.ts`, then the Tauri shell wiring commands and events to `desk-core`. Closing the window drops the `Session`, which detaches.
- [ ] **Step 4:** Run `pnpm -C web test` and `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5:** `pnpm -C apps/desktop tauri build --debug` succeeds on macOS. Commit `M40: Tauri app with navigator, ask banner, and history drawer`.

### Task 10: End-to-end verification, latency bench, and closing M40

**Owner:** Claude (orchestrator), with Grok for the bench harness.

**Files:**
- Create: `scripts/desk-bench.sh`.
- Modify: `MILESTONES.md`, `README.md`, `AGENTS.md`.

- [ ] **Step 1:** `scripts/desk-bench.sh` builds the app and runs it in a bench mode. The mode times 1000 keystrokes, from `send_keys` to the repaint that shows the echoed character, and 1000 full repaints through Tauri. It prints `keys p50 X p99 Y` and `repaint p50 X p99 Y`.
- [ ] **Step 2:** Claude runs it on a quiet machine. Expected: repaint p99 under 8 ms and keys p99 under 16.7 ms. Record the numbers under M40 in MILESTONES.md, with the machine and load average.
- [ ] **Step 3:** Claude's E2E pass on the real app, with the user's zsh and p10k:
  - It starts the server when none is running, and attaches when one is.
  - Clicking panes switches the center.
  - Typing, pasting, and resizing work.
  - An ask is answered from the banner only.
  - The toggles persist across restarts.
  - Closing the app leaves `ptyra attach` showing the shells.
  - Exiting the first tab's shell leaves the others running.
  - `lsof -p <app pid> -iTCP -sTCP:LISTEN` shows nothing.
- [ ] **Step 4:** Update the README ("Desktop app") and the AGENTS.md status. Set M40 to `done` only when every acceptance check's test passes and both benches meet budget. Commit `M40: done`.

---

## Delegation map (orchestrator notes)

- **Sequential on the server:** Task 2, then 3, then 4 and 5 (4 and 5 touch different code but share `bus.rs`, so run them one after the other). Codex, in the shared checkout.
- **Parallel:** Task 6 (Codex, worktree) and Task 7 (Grok, worktree) run alongside Tasks 2 to 5.
- **Then:** Task 8 (Codex) after 3, 5, and 6 are merged. Task 9 (Grok) after 7 and 8. Task 10 (Claude).
- **After each delegate finishes**, Claude verifies:
  - fmt, clippy, and the full suite three times
  - the task's own tests, confirmed to fail without the change
  - E2E where the task touches what a person sees

  Then Claude commits, and asks the user before pushing.
