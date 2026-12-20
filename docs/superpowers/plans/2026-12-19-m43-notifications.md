# M43 Notifications Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** When an ask opens, a block fails, or an agent is blocked or done in a pane the user is not looking at, the desktop app bounces the Dock, sets the badge, remembers the pane for a Dock click, and posts a clickable macOS notification once macOS allows it.

**Architecture:** The server gives every `notifications` entry `{kind, pane, ...}` and adds reported-agent `blocked` and `done`. The desktop core polls that one stream on its own control connection and forwards each entry to the web UI, which decides whether the pane is unseen and calls back into the core for the bounce, the badge and the banner.

**Tech Stack:** Rust (ptyra server, desk-core, Tauri 2), objc2-user-notifications 0.3 (objc2 0.6, objc2-foundation 0.3, block2 0.6), React + Vitest.

**Spec:** `docs/superpowers/specs/2026-12-19-notifications-design.md`, PRD "### Notifications (M43)" and section 13, MILESTONES M43 checks.

## Global Constraints

- One stream: `events.subscribe { filter: "notifications", since }`. No second behavior in the grid encoding.
- Entry shapes, exactly: `{kind:"ask",pane,ask,prompt}`, `{kind:"failed",pane,block,command,exit}`, `{kind:"done",pane,name}`, `{kind:"agent",pane,name,state}` with `state` only `blocked` or `done`.
- No notification for `working`, `idle`, `clear`, pane output, a bell, or a title change. A repeated reported state adds nothing.
- Nothing here writes to a PTY, answers an ask, or moves another client's focus.
- Poll interval 500 ms. The poller starts at the current cursor, so old entries never notify.
- Rate limit: one reaction per pane in 5 s; later entries in that window are dropped, not queued.
- `tauri-plugin-notification` is not used.
- serde must not deny unknown fields. Plain hyphen, never an em dash, in code, comments and docs.
- Tests never touch the user's live server, the installed app, or `~/Library/Application Support/ptyra`.

## Review Focus

1. A pane closed between the entry and the click: a notification or Dock click for a pane that no longer exists does nothing (no error, no blank tile). Test in Task 4.
2. The server restarts while the app runs: the poller reconnects and starts at the new cursor; a cursor larger than the new server's makes it reset rather than go silent. Test in Task 2.
3. A blocked occupant pane counts once in the badge (its ask), not twice. Test in Task 4.
4. The window is active but the pane is in another tab: that is unseen, so it is remembered and notified, but the Dock does not bounce. Test in Task 4.
5. Looking at a pane clears its unseen entries, so a later Dock click does not jump back to a pane the user already saw. Test in Task 4.

---

### Task 1: Server stream names its pane

**Files:**
- Modify: `crates/ptyra/src/bus.rs` (`note_failure` ~965, `feed` ~400-437, `note_report` ~188, `note_call` "ask.open" and "occupant.report_state" ~1741-1765)
- Modify: `crates/ptyra/tests/control.rs:728` if its "Ship it?" assertion reads `text`
- Create: `crates/ptyra/tests/notifications.rs`

**Interfaces:**
- Produces: the four entry shapes in Global Constraints on `events.subscribe {filter:"notifications"}`, both in `events[].body` (with `since`) and in `snapshot`.

- [ ] **Step 1: Write the failing tests** in `crates/ptyra/tests/notifications.rs`, reusing the helper style of `agent_report.rs` (`Server`, `rpc`, `pane_token`, `run_on_pane`, `cursor_of`).
  - `notifications_name_their_pane`: two panes p1 and p2. Take `cursor` first. Open an ask on p2 with prompt `"Ship it?"`; run `false` in p2 through `block.run` and wait for it to finish; `occupant.start` on p2 then `occupant.report_state {state:"done"}`. Subscribe with `since`. Assert the bodies, in order, contain `{kind:"ask",pane:"p2",ask:<id>,prompt:"Ship it?"}`, `{kind:"failed",pane:"p2",block:<block id>,command:"false",exit:1}`, `{kind:"done",pane:"p2",name:<occupant name>}`, and that no body has `pane:"p1"`.
  - `reported_agent_notifies_on_blocked_and_done_only`: in p1 run `ptyra report` with the pane's token for `claude` in order `working`, `blocked`, `blocked`, `working`, `done`, `clear`. Assert the `agent` entries after the starting cursor are exactly `[{kind:"agent",pane:"p1",name:"claude",state:"blocked"}, {kind:"agent",pane:"p1",name:"claude",state:"done"}]`.
  - Include `notifications_never_carry_pane_output` only if cheap: print a line of output in p1 and assert no new entry.

- [ ] **Step 2: Run to see them fail**

Run: `rtk proxy cargo test -p ptyra --test notifications`
Expected: FAIL (bodies lack `pane`; no `agent` entries).

- [ ] **Step 3: Implement in `bus.rs`**
  - `note_failure(&mut self, pane: &str, row: &Value)` pushes `{kind:"failed",pane,block:row["id"],command:row["command_typed"],exit:row["exit_code"]}`. View notices stay `{"kind":"failed"}` as today.
  - "ask.open" pushes `{kind:"ask",pane:result["pane"],ask:result["id"],prompt}`.
  - "occupant.report_state" done pushes `{kind:"done",pane:result["pane"],name}` (look the pane up from the occupant if the result has none).
  - One helper `note_agent(&mut self, pane: &str, before: Option<(String,String)>, after: Option<(String,String)>)` called from both `feed` (where `agent_changed`) and `note_report`; it pushes `occupants` as today and, when `after`'s state is `blocked` or `done` and differs from `before`'s, pushes `{kind:"agent",pane,name,state}`.

- [ ] **Step 4: Run to see them pass, then the whole suite**

Run: `rtk proxy cargo test -p ptyra --test notifications && rtk proxy cargo test --workspace`
Expected: PASS, nothing else regressed (notably `control.rs`, `notices.rs`, `agent_report.rs`).

- [ ] **Step 5: Update PRD section 13 only if the shipped shape differs from the amendment, then commit**

```bash
git add crates/ptyra/src/bus.rs crates/ptyra/tests/notifications.rs crates/ptyra/tests/control.rs
git commit -m "M43: notifications name their pane; reported agent blocked and done notify"
```

### Task 2: desk-core notification poller

**Files:**
- Create: `crates/desk-core/src/notifications.rs`
- Modify: `crates/desk-core/src/lib.rs` (module and re-export), `crates/desk-core/src/session.rs` (make `Rpc`, `connect`, `call` `pub(crate)`)
- Test: `crates/desk-core/tests/session.rs`

**Interfaces:**
- Consumes: Task 1 entry shapes.
- Produces:
  - `pub struct Notifications` with `pub fn open(loc: &Location) -> Result<Self>` (own control connection, cursor taken from a snapshot subscribe) and `pub fn poll(&mut self) -> Result<Vec<serde_json::Value>>` (bodies after the cursor, oldest first; advances the cursor).
  - If the reply's `cursor` is below the stored cursor (server restarted), `poll` resets to that cursor and returns nothing.

- [ ] **Step 1: Write the failing tests** in `crates/desk-core/tests/session.rs` using its `Server` helper.
  - `one_stream_for_all_tiles`: start a server, attach two `Session`s showing two different panes, open `Notifications`. Open one ask on the second pane through control `ask.open`. `poll()` (retry up to 2 s) returns exactly one body with `kind:"ask"` and that pane, and a second `poll()` returns nothing. A second `Notifications::open` after the ask returns nothing on its first `poll()` (starts at the current cursor).
  - `poller_resets_after_a_server_restart`: open, stop the server, start a fresh server on the same location, reconnect with a new `Notifications::open`; it returns nothing old, then returns one new ask.

- [ ] **Step 2: Run to see them fail**

Run: `rtk proxy cargo test -p desk-core --test session one_stream poller_resets`
Expected: FAIL to compile (`Notifications` missing).

- [ ] **Step 3: Implement `notifications.rs`** on top of `Rpc`.

- [ ] **Step 4: Run to see them pass**

Run: `rtk proxy cargo test -p desk-core`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/desk-core
git commit -m "M43: desk-core reads the notifications stream once per app"
```

### Task 3: Desktop shell - poller, Dock, badge, banners

**Files:**
- Create: `apps/desktop/src-tauri/src/notify.rs` (UNUserNotificationCenter: authorization, post, delegate)
- Modify: `apps/desktop/src-tauri/src/lib.rs` (poller thread after `attach_now` succeeds, commands, `RunEvent::Reopen`)
- Modify: `apps/desktop/src-tauri/Cargo.toml` (macOS-only deps `objc2 = "0.6"`, `objc2-foundation = "0.3"`, `objc2-user-notifications = "0.3"`, `block2 = "0.6"`)
- Modify: `web/src/source.ts`, `web/src/tauri-source.ts`

**Interfaces:**
- Consumes: `Notifications::open`, `Notifications::poll` (Task 2).
- Produces (Tauri events, each payload as named):
  - `ptyra://notification` with the entry body (`Value`).
  - `ptyra://dock-click` with no payload, from `RunEvent::Reopen`.
  - `ptyra://notification-click` with `{pane}`, from the delegate's `didReceiveNotificationResponse` reading `userInfo.pane`.
- Produces (Tauri commands): `bounce()` → `request_user_attention(Some(UserAttentionType::Informational))` on the main window; `set_badge(count: u32)` → `set_badge_count(None)` when 0, else `Some(count as i64)`; `notify(title: String, body: String, pane: String)` → posts only when authorization was granted, identifier `ptyra-<pane>-<millis>`, `userInfo {pane}`; a no-op when refused or not macOS. On non-macOS the module compiles to no-ops.
- Produces (PtyraSource, all optional, desktop only):
  - `onNotification?(listener: (n: Notification) => void): () => void`
  - `onDockClick?(listener: () => void): () => void`
  - `onNotificationClick?(listener: (pane: string) => void): () => void`
  - `bounce?(): Promise<void>`, `setBadge?(count: number): Promise<void>`, `notify?(title: string, body: string, pane: string): Promise<void>`
  - `export type Notification = { kind: "ask"; pane: string; ask: string; prompt: string } | { kind: "failed"; pane: string; block: string; command: string; exit: number } | { kind: "done"; pane: string; name: string } | { kind: "agent"; pane: string; name: string; state: "blocked" | "done" }` in `source.ts`.

- [ ] **Step 1: Implement `notify.rs`.** Reuse the spike's pattern: a `define_class!` delegate implementing `UNUserNotificationCenterDelegate` (only `didReceiveNotificationResponse`, which emits `notification-click` through a stored `AppHandle` and calls the completion handler), set on `currentNotificationCenter` at setup before `requestAuthorizationWithOptions_completionHandler` (alert | badge). Store "granted" in an `AtomicBool`. Log a refusal once with `eprintln!`, never panic. Keep the delegate alive for the app's lifetime.

- [ ] **Step 2: Wire `lib.rs`.** One poller thread per app: after the server is attached, loop `Notifications::open` then `poll()` every 500 ms, emitting each body; on error sleep 1 s and reopen. A second `attach_now` (restart) must not start a second thread (a flag in `AppState`). Add `RunEvent::Reopen { .. }` to the existing `.run` match. Register the three commands.

- [ ] **Step 3: Implement the source methods** in `tauri-source.ts` with `listen` and `invoke`, matching how `onMenu` and `setSplitMenu` are done.

- [ ] **Step 4: Verify the build and lint**

Run: `cd apps/desktop && GHOSTTY_VT_DIR=/Users/mike/dev/projects/ptyra/vendor/libghostty-vt/install PTYRA_PROFILE=release npx tauri build` then `rtk proxy cargo clippy --workspace --all-targets -- -D warnings` and `npm --prefix web run build`
Expected: bundle builds, 0 clippy warnings, web type-checks.

- [ ] **Step 5: Commit**

```bash
git add apps/desktop web/src/source.ts web/src/tauri-source.ts Cargo.lock
git commit -m "M43: desktop reads notifications; Dock bounce, badge, Dock and banner clicks"
```

### Task 4: Web reactions

**Files:**
- Create: `web/src/app/notify.ts` (pure decision logic), `web/src/app/notifications.test.tsx`
- Modify: `web/src/app/App.tsx`, `web/src/mock-source.ts` (emit notifications and record bounce/badge/notify calls for tests)

**Interfaces:**
- Consumes: Task 3 PtyraSource methods and `Notification`.
- Produces:
  - `export function badgeCount(asks: Ask[], tree: TreeNode[]): number` - open asks plus panes with no occupant whose `agent.state === "blocked"`.
  - `export function message(n: Notification, title: string): { title: string; body: string }` - body is the ask prompt, `` `${command} exited ${exit}` ``, `done`, or `blocked`.
  - `export class Reactions { constructor(now: () => number); react(n: Notification, looking: boolean, active: boolean): "drop" | "notify" | "bounce"; look(pane: string): void; latest(): string | undefined }` - `drop` when looking or within 5000 ms of that pane's last reaction; `bounce` means notify and bounce (window inactive); `latest()` is the newest unseen pane.
- App: `looking(pane)` = `document.hasFocus()` (tracked on `focus`/`blur`) and the pane is tiled in the shown tab or is the shown pane. Title is the pane's occupant, else its reported agent name, else the pane id. A dock-click or notification-click on a pane that is still in the tree runs the same path as clicking it in the navigator; a missing pane does nothing. `setBadge(badgeCount(...))` runs whenever asks or tree change.

- [ ] **Step 1: Write the failing tests** in `web/src/app/notifications.test.tsx` (fake clock, a mock source that records calls, focus stubbed with `vi.spyOn(document, "hasFocus")`):
  - `reacts_only_to_unseen_panes`: p1 tiled in the shown tab, p3 in another tab. Window active: an ask on p1 makes no call; an ask on p3 calls `notify` with the p3 title and prompt and does not call `bounce`. Window inactive: a failed block on p1 calls `notify` with body `"false exited 1"` and `bounce` once.
  - `reactions_are_rate_limited_per_pane`: two entries for p3 2 s apart produce one `notify`; a p2 entry in between still notifies; a p3 entry at 5.1 s notifies again.
  - `refused_notifications_post_nothing`: a source whose `notify` is absent (or rejects) still bounces and still remembers the pane for a Dock click; nothing throws.
  - `dock_click_shows_the_latest_unseen_pane`: unseen p3 then p2; dock-click shows p2; after looking at p2, a dock-click shows p3; after looking at p3, a dock-click does nothing.
  - `clicking_a_notification_shows_its_pane`: a notification-click for p3 switches to p3's tab and focuses its tile; for a closed pane it changes nothing.
  - `badge_counts_asks_and_blocked_agents`: one open ask on an occupant pane that is also blocked, plus one unoccupied pane with reported `blocked`, plus one with `done` → `setBadge(2)`; answering the ask → `setBadge(1)`; the agent going `working` → `setBadge(0)`.

- [ ] **Step 2: Run to see them fail**

Run: `npm --prefix web test -- notifications`
Expected: FAIL (module missing).

- [ ] **Step 3: Implement `notify.ts` and wire `App.tsx`** (subscribe in one effect, unsubscribe on unmount; call `reactions.look(pane)` whenever a pane becomes looked at).

- [ ] **Step 4: Run all web and Orca tests**

Run: `npm --prefix web test && npm --prefix apps/orca test && npm --prefix apps/orca run e2e`
Expected: all pass (the Orca panel has no notification methods and must be unaffected).

- [ ] **Step 5: Commit**

```bash
git add web/src
git commit -m "M43: web reacts only to unseen panes; badge, Dock and notification clicks"
```

### Task 5: Real-app run and close-out

**Files:**
- Modify: `MILESTONES.md` (check the boxes that passed, record the run), `AGENTS.md` (status line)
- Create: `docs/e2e/2026-12-19/m43-*.png` (window captures only)

- [ ] **Step 1: Run the release bundle** with `HOME=/tmp/e3 SHELL=/bin/zsh <bundle>/Contents/MacOS/ptyra-desktop`, two tabs, a pane not shown. From another app being frontmost:
  - `ask.open` on the hidden pane: the Dock bounces once, the badge shows 1.
  - `false` in the hidden pane: one bounce; a loop of 10 failures in 5 s gives one reaction.
  - Real Claude in the hidden pane with `ptyra hooks claude` hooks in a scratch config: blocked bounces and adds to the badge; done bounces.
  - Ask the user to click the Dock icon: the app shows that pane.
  - Confirm the unsigned build logs the authorization refusal once and posts no banner, and everything else keeps working.
  - Same checks in the light theme for the badge and any UI change.
- [ ] **Step 2: Full checks:** `cargo fmt --all --check`, clippy 0 warnings, `cargo test --workspace`, `cargo test --release --test budgets` on a quiet machine, web, Orca unit and e2e.
- [ ] **Step 3: Mark M43 done only if every check passed**, in the same commit as the run record.

```bash
git add MILESTONES.md AGENTS.md docs/e2e/2026-12-19
git commit -m "M43 done: end-to-end run recorded"
```
