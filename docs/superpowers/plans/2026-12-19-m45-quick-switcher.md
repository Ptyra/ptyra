# M45 Quick Switcher Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Cmd+P in the desktop app opens a switcher that lists the panes needing the user first, filters by typed words, and shows the chosen pane the way the navigator does.

**Architecture:** A React component in the web UI over data `App` already holds (tree, asks, M43 unseen entries). The desktop app adds a "Go to Pane..." menu item with the Cmd+P accelerator that emits the existing `ptyra://menu` event; the web key handler covers the browser build. No server or bus change.

**Tech Stack:** React + Vitest (web), Tauri 2 menu (Rust).

**Spec:** `docs/superpowers/specs/2026-12-19-quick-switcher-design.md`, PRD "### Quick switcher (M45)", MILESTONES M45 checks.

## Global Constraints

- No server change and nothing new on the bus.
- Opening, typing in, or closing the switcher writes nothing to a PTY and answers no ask. No key typed while it is open reaches a pane.
- Cmd+P toggles it. Cmd+K is not used.
- Needs you order: open ask, then no-occupant pane whose reported agent is `blocked`, then unseen M43 entries newest first. One row per pane, first reason wins. A pane in Needs you is not repeated under Panes.
- Filter: case-insensitive, every space-separated word must appear in one of: pane id, display name (occupant, then reported agent), host, ssh destination, cwd, tab title.
- Showing a pane is `App`'s existing `showPane` path.
- Light and dark themes. Plain hyphen, never an em dash.

## Review Focus

1. Cmd+P pressed in the browser build with the menu also firing in Tauri: the switcher must not open and immediately close (double toggle). Test in Task 1.
2. A pane closes while the switcher is open: its row disappears and the selection stays in range; Enter on an emptied list does nothing. Test in Task 1.
3. Filter matches nothing: the list says "No panes match" and Enter does nothing. Test in Task 1.
4. After Escape, keys go to the focused tile again (focus returns). Test in Task 1 (`switcher_escape_closes_and_keeps_focus`).
5. A tab with no title: the row shows the tab id, as the navigator does. Test in Task 1.

---

### Task 1: Web switcher

**Files:**
- Create: `web/src/app/Switcher.tsx`, `web/src/app/switcher.test.tsx`
- Modify: `web/src/app/notify.ts` (`Reactions.unseen()`), `web/src/app/App.tsx` (state, Cmd+P, `onMenu("go-to-pane")`), `web/src/app/app.css`

**Interfaces:**
- Produces:
  - `Reactions.unseen(): Notification[]` - the latest entry per unseen pane, newest first (replaces the pane-only list; `latest()` stays and returns `unseen()[0]?.pane`).
  - `export function switcherRows(tree: TreeNode[], asks: Ask[], unseen: Notification[], filter: string): { needs: Row[]; panes: Row[] }` with `type Row = { pane: string; name: string; where: string; tab: string; reason?: string }` in `Switcher.tsx`. `reason` is the ask prompt, `blocked`, `` `${command} exited ${exit}` ``, or `done`.
  - `<Switcher tree asks unseen onShow onClose />`.
  - Menu id `go-to-pane` toggles it; so does Cmd+P in the window key handler. A Tauri source must not toggle twice for one press: in Tauri the menu accelerator consumes the key, so the web handler only sees Cmd+P in the browser build; the test asserts one press = open.

- [ ] **Step 1: Write the failing tests** in `web/src/app/switcher.test.tsx` with the mock source (multi-tab tree as in `notifications.test.tsx`):
  - `switcher_lists_what_needs_you_first`: p3 has an open ask "Ship it?", p2 (no occupant) has reported agent `blocked`, p4 had an unseen failed entry `false exited 1`, p1 is plain. Cmd+P → the Needs you rows are p3, p2, p4 in that order with those reasons; Panes lists p1 only.
  - `switcher_filters_by_every_word`: typing `REV api` keeps only the pane whose occupant is `reviewer` and cwd contains `api`; typing `zzz` shows "No panes match" and Enter does nothing.
  - `switcher_shows_the_chosen_pane`: Down then Enter on a pane in another tab switches to that tab and focuses its tile; a click on an untiled pane shows it in the focused tile; the switcher closes.
  - `switcher_escape_closes_and_keeps_focus`: Escape closes; the next typed key goes to the focused tile's pane (`sendKeys` called for it).
  - `switcher_keys_never_reach_a_pane`: with the switcher open, type letters, Enter on no match, Backspace, arrows: `sendKeys`, `paste`, and `answer` are never called.
  - Plus: a pane closed while open drops its row and keeps the selection in range; a tab without title shows its id; `go-to-pane` from `onMenu` opens it and a second one closes it.

- [ ] **Step 2: Run to see them fail**

Run: `npm --prefix web test -- switcher`
Expected: FAIL (module missing).

- [ ] **Step 3: Implement** `Switcher.tsx`, `Reactions.unseen()`, the App wiring, and styles for both themes (reuse the existing `.dialog` look; selected row uses the navigator's `.pane.on` colors).

- [ ] **Step 4: Run web and Orca tests**

Run: `npm --prefix web test && npm --prefix web run build && npm --prefix apps/orca test && npm --prefix apps/orca run e2e`
Expected: all pass.

- [ ] **Step 5: Commit** `M45: quick switcher in the web UI`

### Task 2: Menu item and real-app run

**Files:**
- Modify: `apps/desktop/src-tauri/src/lib.rs` (`app_menu`: `MenuItem::with_id(app, "go-to-pane", "Go to Pane...", true, Some("CmdOrCtrl+P"))` in the Pane submenu, emitted through the existing menu event path)
- Modify: `MILESTONES.md`, `AGENTS.md`; Create: `docs/e2e/2026-12-19/m45-*.png`

- [ ] **Step 1: Add the menu item**, build the release bundle, clippy 0 warnings.
- [ ] **Step 2: Real-app run** with a scratch HOME: an ask in a pane in another tab and a blocked report in a third pane; Cmd+P (posted to the app's pid) lists them first; type a few letters and Enter reaches a pane in another tab; Escape returns typing to the tile. Dark and light screenshots of the open switcher.
- [ ] **Step 3: Full checks** (fmt, clippy, `cargo test --workspace`, web, Orca), then mark M45 done with the run record in one commit.
