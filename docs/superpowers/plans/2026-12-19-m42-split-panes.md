# M42 Split Panes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The desktop app tiles up to four panes (two columns by two rows) in a tab, local or over ssh, and types only into the focused tile.

**Architecture:** The server stores each tab's `tiles` in the layout and honors `pane.split`'s direction. The desktop app opens one desk-core `Session` (one view and one grid connection) per tile, so every existing per-view rule applies per tile. The web UI draws the tiles, keeps one focused tile, and routes every command by pane.

**Tech Stack:** Rust (crates/ptyra, crates/desk-core, apps/desktop/src-tauri on Tauri 2), React + TypeScript (web/), vitest.

**Spec:** docs/superpowers/specs/2026-12-19-split-panes-design.md. PRD section 7 "Split panes (M42)" and section 13 `tiles` are the contract.

## Global Constraints

- PRD wins. One bus: no second behavior in the grid or JSON-RPC encoding.
- At most four tiled panes per tab, at most two per row or column. Splits are even halves.
- `pane.split` `focus` defaults to false. No API call moves the human's keyboard.
- A refused split returns `Rejected`, starts no shell, and writes nothing.
- Only the earliest grid client showing a pane resizes it. JSON-RPC never resizes a PTY.
- `unknown` agent state is drawn as unknown, never idle.
- Only an ask's own button answers it (`view.answer`).
- serde must not deny unknown fields. `tiles` is optional in every client type, so older servers still parse.
- Menu accelerators: Cmd-D split right, Cmd-Shift-D split down, Cmd-Option-Arrow focus, Cmd-Shift-Enter zoom, Cmd-Shift-W close. They never reach a PTY.
- Docs and UI copy use a plain hyphen, never an em dash.
- Test: `cargo test`, `npm --prefix web test`. Format: `cargo fmt --all`. Lint: `cargo clippy --workspace --all-targets -- -D warnings`.
- Commits have no co-author trailer.

## Review Focus

1. **A tile closing under the user** (its pane's shell exits, or another client closes it). The arrangement closes up, the app drops that tile's session, focus moves to a remaining tile, and no key goes to the closed pane. Test: `closed_tile_moves_focus_and_drops_its_session` (Task 4) and `shell_exit_closes_up_the_tiles` (Task 1).
2. **Two app windows, or the app plus the terminal view, on one tab.** The earliest grid client per pane keeps sizing it. A second window's tiles don't resize panes it does not own. Test: `second_client_does_not_resize_a_tiled_pane` (Task 2).
3. **An ssh destination that fails** (typo, offline Tailscale host). The pane shows ssh's own error and exits like any pane. The tile closes up, the status line says the ssh ended before a shell started, and the app keeps the destination out of the remembered list until a shell there reports its host (OSC 7). Test: `failed_ssh_destination_is_not_remembered` (Task 4).
4. **Restart with a pane whose shell fails to start.** It is dropped from `tiles`, and the rest stay tiled. Test: `tiles_survive_a_restart` covers a failed spawn (Task 1).
5. **Keys typed during a focus change** (a click on another tile mid-typing). Each key goes to the tile focused when it was pressed. Test: `keys_follow_focus_at_keypress` (Task 4).

---

### Task 1: Tiles on the server

**Files:**
- Modify: `crates/ptyra/src/layout.rs`: the `TabRec` tiles, `split_at`, `close`, `move_pane`, `create_pane`, `tree`, `to_json`, `load`
- Modify: `crates/ptyra/src/bus.rs:1454-1492` (`pane.split` maps a refused split to `Rejected`)
- Modify: `crates/ptyra/src/main.rs`, the restart path that marks failed spawns `aborted`, so those panes leave `tiles`
- Test: `crates/ptyra/tests/tiles.rs` (new)

**Interfaces:**
- Produces, in layout.rs:
  - `pub struct Tiles { pub dir: Dir, pub groups: Vec<Vec<String>> }` and `pub enum Dir { Right, Below }`. `groups.len()` is at most 2, each group has 1 or 2 panes, and no tab ever holds an empty group.
  - `pub enum SplitError { UnknownPane, Full }`
  - `split_at(&mut self, pane: &str, direction: &str, focus: bool, cwd: Option<PathBuf>) -> Result<String, SplitError>`. An unrecognized direction is `Full`.
- Produces on the wire, per tab, in `tree()`, `pane.list`, `view.frame` `layout`, and `layout.json`: `"tiles": {"dir": "right"|"below", "groups": [["p1","p3"],["p2"]]}`. A tab with no open tiled pane has `"tiles": null`.

- [ ] **Step 1: Write the failing tests** in `tests/tiles.rs`. Drive a `Bus::open()` the way `tests/remote.rs` does, with a `tiles(tab)` helper that reads the tab's `tiles` from `pane.list`. The `ssh` and restart tests may start a real server the way `tests/resurrect.rs` does.
  - `splits_tile_up_to_two_by_two`:
    - Split p1 `right`: `{dir:"right", groups:[[p1],[p2]]}`.
    - Split p1 `below`: `groups:[[p1,p3],[p2]]`.
    - Split p2 `below`: `groups:[[p1,p3],[p2,p4]]`.
    - Starting from one pane, split `below` first: `dir` is `"below"`.
  - `split_past_two_by_two_is_rejected_without_a_shell`:
    - At 2x2, every split of every pane in either direction returns error `Rejected`.
    - With `[[p1],[p2]]` (dir `right`), a further `right` split returns `Rejected`.
    - With `[[p1,p3],[p2]]`, splitting p1 `below` returns `Rejected`.
    - After each refusal, `pane.list` has the same panes and `tiles` is unchanged.
    - An unknown direction (`"up"`) returns `Rejected`. An unknown pane still returns `UnknownPane`.
  - `close_closes_up_the_group`:
    - From 2x2, close p3: `[[p1],[p2,p4]]`.
    - Close p1: the lone group `[p2,p4]` takes the root direction, so `{dir:"below", groups:[[p2],[p4]]}`.
    - Close p4: `{groups:[[p2]]}`.
  - `create_fills_the_first_free_tile`:
    - In a tab with one pane, `pane.create` tiles right of it.
    - Repeated creates fill below the first group's pane, then below the second group's.
    - A fifth create is in the tab's `panes` but not in `tiles`.
    - `pane.move` into a full tab leaves the pane untiled.
    - `pane.move` out of a tiled tab closes up that tab's tiles.
  - `shell_exit_closes_up_the_tiles`: on a real server with two tiled panes, `exit` in p2 leaves `{groups:[[p1]]}`.
  - `tiles_survive_a_restart`:
    - Tile three panes, stop the server, and restart it with the same `PTYRA_STATE`: same `tiles`.
    - Then make one pane's saved shell a path that does not exist (edit `layout.json`) and restart: that pane leaves `tiles` and the rest stay.
  - `split_with_ssh_tiles_the_remote_pane`: `pane.split {pane, direction:"right", ssh:["me@box"]}` tiles the new pane, and `layout.json` saves its `ssh` (as `ssh_args_are_validated_and_saved` does in remote.rs).
- [ ] **Step 2: Run** `cargo test --test tiles`. Expected: compile errors or FAIL on missing `tiles`.
- [ ] **Step 3: Implement.**
  - Add `tiles: Option<Tiles>` to `TabRec`.
  - `split_at` follows the PRD section 13 rule. Insert the new pane right after the split pane, and return `Err(SplitError::Full)` before minting an id or making a pane.
  - `create_pane` and `move_pane` place a pane with `place(tab, pane)` in the PRD's slot order. `close` and `move_pane` (source tab) call `remove(tab, pane)`, which closes up groups and drops `tiles` to `None` when nothing is left.
  - `bus.rs`: `Err(UnknownPane)` maps to `"UnknownPane"`, and `Err(Full)` maps to `"Rejected"`.
  - In `main.rs`, every place that marks a pane `aborted` or `ended` also removes it from `tiles`. Do it in `Layout::close` or `mark_aborted`, so there is one path.
  - Existing callers of `split`/`split_with` keep their `Option` shape (`.ok()`).
- [ ] **Step 4: Run** `cargo test --test tiles`, then the full `cargo test`. Expected: all PASS. Existing tests that split without a direction or past 2x2 must be updated only when they relied on the old ignore-direction behavior. Name any you change in the commit message.
- [ ] **Step 5: Commit** `git commit -m "M42: tiles on the server: pane.split honors direction up to two by two"`

### Task 2: One session per tile in desk-core

**Files:**
- Modify: `crates/desk-core/src/lib.rs`: `TreeNode` tabs gain `tiles: Option<Tiles>` (serde default), parsed from the frame's `layout`
- Modify: `crates/desk-core/src/session.rs` only if a test shows a gap. A `Session` already attaches one view, shows one pane, and resizes through its grid connection.
- Test: `crates/desk-core/tests/session.rs`

**Interfaces:**
- Consumes: the `tiles` wire shape from Task 1.
- Produces: `desk_core::Tiles { dir: String, groups: Vec<Vec<String>> }` (Serialize, Deserialize, Clone, Debug) on each tree tab. Several `Session`s on one `Location` are independent.

- [ ] **Step 1: Write the failing tests** in session.rs, with the existing `Server` helper. Split the first pane `right` through `s.request("pane.split", ...)`, then attach two sessions and `show` one pane each.
  - `each_tile_sizes_its_pane`:
    - Session A resizes to 30x80 and session B to 30x40.
    - `pane.list`, or each pane running `stty size`, reports its own size: 30 80 for A's pane and 30 40 for B's.
  - `tile_keys_reach_only_their_pane`:
    - A sends `echo only-a\r` and B sends `echo only-b\r`.
    - `block.list {pane}` shows `echo only-a` only in A's pane and `echo only-b` only in B's.
  - `second_client_does_not_resize_a_tiled_pane`:
    - After A sizes its pane, a third session C shows the same pane and resizes to 10x20.
    - The pane keeps A's size.
  - `tree_carries_tiles`: the first `Update.tree` after the split has the tab's `tiles` with both panes.
- [ ] **Step 2: Run** `cargo test -p desk-core --test session`. Expected: FAIL on `tiles` (the sizing and keys tests may already pass; keep them as proof).
- [ ] **Step 3: Implement** `Tiles` parsing.
- [ ] **Step 4: Run** the desk-core tests 3 times. Expected: PASS each time.
- [ ] **Step 5: Commit** `git commit -m "M42: desk-core reads tiles, and sessions per tile size and type independently"`

### Task 3: The app core holds a session per tile

**Files:**
- Modify: `apps/desktop/src-tauri/src/lib.rs`: `Inner`, commands, event emission, panel settings
- Test: `apps/desktop/src-tauri/src/lib.rs` `#[cfg(test)]` unit tests for routing, and Task 2's tests for the sockets

**Interfaces:**
- Consumes: `desk_core::Session`, `Tiles`.
- Produces these Tauri commands. Each takes `pane: String` where it acts on a tile, and returns `Result<_, String>`:
  - `open_tile(pane)`: attach and show, idempotent. `close_tile(pane)`: drop the session.
  - `send_keys(pane, keys)`, `paste(pane, text)`, `resize(pane, rows, cols)`, `answer(pane, ask_id, choice)`, `search_blocks(pane, query)`.
  - `focus(pane)`: that tile's view calls `view.focus`.
  - `split(pane, direction, ssh: Option<String>) -> String`: returns the new pane id. On a refusal it returns the error text "A tab holds at most two columns and two rows".
  - `close_pane(pane)`: `pane.close`. `zoom(pane)`.
  - `recent_destinations() -> Vec<String>`. `remember_destination(dest)`, stored beside the panels settings, most recent first, at most 10, no duplicates.
- Produces this event: `update` with payload `{ pane?: string, ...Update }`. Screen, secret, and editor updates carry the pane of the session that produced them. Tree, asks, agents, and status come from one session (the first tile's) to avoid duplicates.

- [ ] **Step 1: Write the failing unit tests** in lib.rs:
  - `routes_by_pane`: with a fake `Inner` holding two tiles, `send_keys("p2", ...)` reaches only p2's session.
  - `destinations_are_mru_and_capped`: 12 inserts with repeats leave 10 entries, most recent first, unique.
  - `refused_split_explains_why`: a `Rejected` from `pane.split` maps to the error text above.

  Split the routing behind a trait or a map so it is testable without Tauri.
- [ ] **Step 2: Run** `cargo test -p ptyra-desktop`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - `Inner { sessions: HashMap<String, Session>, refused: bool }`.
  - Each tile's update thread tags its pane.
  - Secure input follows the tile whose `focus` was last called.
  - `restart` drops every session.
- [ ] **Step 4: Run** the unit tests, `cargo clippy -p ptyra-desktop -- -D warnings`, and `cargo build` for the app. Expected: PASS and clean.
- [ ] **Step 5: Commit** `git commit -m "M42: the app core keeps one session per tile and routes by pane"`

### Task 4: The tiled UI

**Files:**
- Modify: `web/src/source.ts`:
  - `PtyraSource` commands gain a `pane` argument.
  - `subscribe` updates carry `pane?`.
  - `TreeNode` tabs gain `tiles?`.
  - New `openTile`, `closeTile`, `split`, `closePane`, `zoom`, `recentDestinations`, `rememberDestination`.
- Modify: `web/src/tauri-source.ts`, `web/src/mock-source.ts` (a mock with tiles and per-pane screens)
- Create: `web/src/app/Tiles.tsx` (lays out tiles from `tiles` or the zoomed pane) and `web/src/app/TileHeader.tsx`
- Create: `web/src/app/SplitDialog.tsx`: "This Mac" or "Another machine" with a destination input and the recent list
- Modify: `web/src/app/App.tsx` (focused tile state, routing, history follows focus, navigator clicks), `web/src/app/Navigator.tsx`, `web/src/app/app.css`
- Modify: `apps/desktop/src-tauri/src/lib.rs` for the menu items with the accelerators, which emit `menu` events the UI handles
- Test: `web/src/app/app.test.tsx` and a new `web/src/app/tiles.test.tsx`

**Interfaces:**
- Consumes: Task 3's commands and event.
- Produces: no new server calls.

- [ ] **Step 1: Write the failing tests** with the mock source:
  - `tiles_render_each_pane`:
    - With `tiles {dir:"right", groups:[["p1","p3"],["p2"]]}`, three tile canvases render with headers p1, p3, and p2.
    - p1 is top-left, p3 is below it, and p2 is on the right. Check the grid positions in the DOM.
    - Each tile's screen comes from its own pane's updates.
  - `keys_go_only_to_the_focused_tile`: typing with p3 focused calls `sendKeys("p3", ...)` only.
  - `clicking_a_tile_sends_nothing`: clicking p2 focuses it (accent class), and `sendKeys` and `paste` are not called.
  - `keys_follow_focus_at_keypress`: type "a" in p1, click p2, type "b". That is `sendKeys("p1","a")` then `sendKeys("p2","b")`.
  - `ask_banner_over_its_tile_only`:
    - An ask on p2 shows its banner inside p2's tile and in no other.
    - Its button calls `answer("p2", id, choice)`.
    - Clicking p2's canvas does not answer it.
  - `split_buttons_and_menu_disable_when_full`:
    - At 2x2, split right and split down are disabled with the title "A tab holds at most two columns and two rows".
    - With `[[p1],[p2]]`, p1's split right is disabled and its split down is enabled.
  - `split_on_another_machine_runs_ssh`:
    - Split down, choose Another machine, type `mac-mini`, confirm.
    - That calls `split("p1","below","mac-mini")`, and after success `rememberDestination("mac-mini")`.
    - The recent list shows earlier destinations as choices.
  - `failed_ssh_destination_is_not_remembered`: when `split` rejects, `rememberDestination` is not called, and the error shows in the dialog.
  - `closed_tile_moves_focus_and_drops_its_session`:
    - With p3 focused, a tree update without p3 calls `closeTile("p3")`.
    - Focus moves to p1, and the next keys go to p1.
  - `close_asks_when_a_block_is_running`: closing a pane whose latest block is `running` asks to confirm, and cancel calls nothing.
  - `zoom_shows_one_tile`: a zoomed pane renders alone, and zooming again restores the tiles.
  - `history_follows_the_focused_tile`: focusing p2 shows "History · p2".
  - `unknown_agent_in_tile_header_stays_unknown`.
  - `navigator_untiled_pane_shows_in_focused_tile`: clicking an untiled p5 shows it in the focused tile through that tile's session (`openTile("p5")`), and the server tiles are unchanged.
- [ ] **Step 2: Run** `npm --prefix web test`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement.**
  - Use CSS grid for the tiles, with even halves and a 1 px divider in the existing palette.
  - The focused tile gets an accent border in both themes.
  - Each tile mounts the existing canvas component bound to its pane and reports its rows and cols through `resize(pane, ...)` on mount and on window resize.
  - Menu events map to the same handlers as the header buttons.
- [ ] **Step 4: Run** `npm --prefix web test` 3 times and `npm --prefix web run build`. Expected: PASS and the build succeeds. The existing app tests still pass with the per-pane API.
- [ ] **Step 5: Commit** `git commit -m "M42: the desktop app tiles up to four panes"`

### Task 5: End to end in the real app, and closing M42

Claude does this task, not a delegate.

- [ ] **Step 1: Build** the release app (`npx tauri build` in apps/desktop with `GHOSTTY_VT_DIR` and `PTYRA_PROFILE=release`). Run it against a scratch HOME, never the user's live server.
- [ ] **Step 2: Check each, with a screenshot:**
  - one, two, three, and four tiles
  - a refused fifth split, disabled with its reason
  - typing reaches only the focused tile
  - each tile's `stty size` matches its tile
  - an ask banner over its tile only, answered by its button
  - a split to another machine. Use `localhost` over ssh if the user's ssh allows it; otherwise record that the ssh path was proved by tests only.
  - zoom and unzoom
  - closing a tile
  - light and dark themes, checked for pixel problems
- [ ] **Step 3: Run the full checks:**
  - `cargo fmt --all`
  - clippy
  - `cargo test --workspace` 3 times
  - `cargo test --release --test budgets`
  - `npm --prefix web test`
  - `npm --prefix apps/orca test` and `npm --prefix apps/orca run e2e` (the panel parses `tiles`)

  All pass.
- [ ] **Step 4: Close out.**
  - Tick the M42 checks whose proofs pass and record the run in MILESTONES.md.
  - Set M42 `done` only if all pass.
  - Update AGENTS.md.
  - Set M43 to `in progress` in the same change only if the user still wants it.
  - Commit `M42: done`.
