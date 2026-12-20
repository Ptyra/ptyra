# M43 Notifications design

## Intent

The user watches up to four agents in tiles, some local and some on other machines over Tailscale. When one of them needs the user, fails, or finishes while the user is looking elsewhere (another app, another tab, a pane not on screen), macOS should say so, and clicking the notification should take the user to that pane. The point is to stop polling the screen, not to add noise.

## Goals

- One notification per event, however many tiles the app shows.
- Only for a pane the user is not looking at.
- Clicking it shows that pane.
- The Dock badge says how many things wait on the user.

## Non-goals

- No notification for `working`, `idle`, `clear`, pane output, a bell, or a title change.
- No in-app notification center, history, or sound settings. macOS owns those, and turning notifications off is macOS's setting.
- The terminal view, `ptyra window`, and the Orca plugin are unchanged.

## Anti-goals

- A flood: a loop of failing commands in a hidden pane must not post one notification per command.
- A notification that writes to a PTY, answers an ask, or moves another client's focus.
- A state guessed from the screen. Only the stream's entries notify (PRD invariant 3).

## Approaches

1. **One server-wide `notifications` stream with pane ids (chosen).** The server already has an event log with a `notifications` kind, but its bodies are inconsistent (`{text}`, `{kind: "failed"}`, `{text: "occupant done", name}`) and name no pane, and reported agents never enter it. Giving every entry `{kind, pane, ...}` and adding reported `blocked` and `done` lets the app's core read one stream for the whole app.
2. **Diff what the web UI already receives.** No server change, but the app only watches blocks for panes it shows, so a failed block in an untiled pane would be missed.
3. **Read one tile's view notices.** Notices are per view, carry no pane, and the chosen tile can close.

The user picked approach 1 on 2026-12-19.

## Design

### Server

- `notifications` entries (PRD section 13):
  - `{kind: "ask", pane, ask, prompt}` when an ask opens.
  - `{kind: "failed", pane, block, command, exit}` when a block finishes with a non-zero exit.
  - `{kind: "done", pane, name}` when an occupant reports `done`.
  - `{kind: "agent", pane, name, state}` when a pane's reported agent becomes `blocked` or `done`. A report that repeats the current state adds nothing.
- Per-view `notices` in `view.frame` stay as they are.
- `events.subscribe { filter: "notifications", since }` is how a client reads it. The desktop core polls it every 500 ms on its own control connection. Notifications tolerate that latency, and polling keeps the main loop unchanged.

### Desktop core (Rust)

- One poller per app, not per tile session. It keeps the cursor and sends each new entry to the web UI as a `ptyra://notification` event. On connect it starts from the current cursor, so old entries never notify.
- `notify(title, body, pane)` posts a macOS notification through `tauri-plugin-notification` (2.6 or later), carrying the pane so a click can return it.
- A click comes back through `Notification::on_action` and is sent to the web UI as a `notification-click` event with the pane.
- `set_badge(count)` sets the Dock badge with Tauri's window badge API. Zero clears it.
- The app asks for permission once at start.

### Web UI

- The web UI decides whether to notify, because it knows the tiles, the shown tab, and window focus.
- "Looking at the pane" means the window is active (`document.hasFocus()`, updated on focus and blur) and the pane is tiled in the shown tab, or is the shown pane of an untiled tab.
- Rate limit: one notification per pane in 5 seconds. Later entries in that window are dropped, not queued.
- Title: the pane's displayed agent (occupant first, then the reported agent) or the pane id. Body: the ask prompt, `<command> exited <exit>`, `done`, or `blocked`.
- Clicking a notification focuses the window, switches to the pane's tab, and focuses its tile, or shows it in the focused tile when it is not tiled. That is the same path as clicking the pane in the navigator.
- Badge: open asks plus panes with no occupant whose reported agent is `blocked`. A blocked occupant already has an open ask and is counted once.

## First task: a spike

The v2.6.0 release notes say desktop clicks reach `on_action`, but do not name macOS. Before the rest, a throwaway build posts one notification from the release app and checks that clicking it reaches `on_action` with the pane. If it does not, the fallback is `UNUserNotificationCenter` with a delegate via `objc2-user-notifications`, behind the same `notify` and click event. The spike's result goes into the plan.

## Left to the builder

- How the poller shares the core's control connection or opens its own.
- The exact Tauri badge call and the notification identifier scheme.
- Test seams for window focus and the notification sink in the web tests.
