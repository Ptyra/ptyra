# M43 Notifications design

## Intent

The user watches up to four agents in tiles, some local and some on other machines over Tailscale. When one of them needs the user, fails, or finishes while the user is looking elsewhere (another app, another tab, a pane not on screen), macOS should say so, and clicking the notification should take the user to that pane. The point is to stop polling the screen, not to add noise.

## Goals

- One reaction per event, however many tiles the app shows.
- Only for a pane the user is not looking at.
- A Dock bounce and badge that work on the unsigned build, and clicking the Dock icon takes the user to the latest such pane.
- A clickable macOS notification that shows its pane, once the app is signed and macOS allows it.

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
- `bounce()` asks for the user's attention once (`request_user_attention(Informational)`), which bounces the Dock icon one time. It needs no permission.
- `set_badge(count)` sets the Dock badge with Tauri's window badge API. Zero clears it. It needs no permission.
- A Dock click on the running app (`RunEvent::Reopen`) is sent to the web UI as a `dock-click` event.
- Notifications go through `UNUserNotificationCenter` directly, via `objc2-user-notifications`, with a delegate set at start:
  - At start the app calls `requestAuthorizationWithOptions` once (alert and badge) and remembers whether it was granted.
  - `notify(title, body, pane)` posts only when granted, with the pane in `userInfo`. When refused it does nothing.
  - The delegate's `didReceiveNotificationResponse` reads the pane and sends a `notification-click` event to the web UI. `willPresentNotification` is not implemented, so nothing shows while the app is active.
- `tauri-plugin-notification` is not used (see the spike below).

### Web UI

- The web UI decides whether to notify, because it knows the tiles, the shown tab, and window focus.
- "Looking at the pane" means the window is active (the app window's own focus events, sent as `ptyra://window-focus`; a web view can keep document focus while its app is hidden, found in the real-app run; DOM focus and blur are the browser fallback) and the pane is tiled in the shown tab, or is the shown pane of an untiled tab.
- A reaction for an unseen pane: bounce the Dock while the window is not active, remember the entry as unseen, and call `notify`. Rate limit: one reaction per pane in 5 seconds. Later entries in that window are dropped, not queued.
- Unseen entries are cleared for a pane when the user looks at it. A `dock-click` shows the pane of the latest unseen entry, if any.
- Title: the pane's displayed agent (occupant first, then the reported agent) or the pane id. Body: the ask prompt, `<command> exited <exit>`, `done`, or `blocked`.
- Clicking a notification focuses the window, switches to the pane's tab, and focuses its tile, or shows it in the focused tile when it is not tiled. That is the same path as clicking the pane in the navigator.
- Badge: open asks plus panes with no occupant whose reported agent is `blocked`. A blocked occupant already has an open ask and is counted once.

## Spike results (2026-12-19)

1. `tauri-plugin-notification` 2.8.1 posts through `notify-rust` and `mac-notification-sys`, the deprecated `NSUserNotification` API. On macOS 26.6.2 the banner showed, but the user's click never reached `on_action`, and the user's VS Code crashed around that click (no crash report was found, so the cause is unconfirmed). Not used.
2. `UNUserNotificationCenter` from the release bundle: `requestAuthorization` failed at once with `UNErrorDomain` 1, "Notifications are not allowed for this application", with no prompt. That held when launched through `open` and after re-signing ad hoc with the bundle id as identifier. The Mac has no signing identity, and prior art (claude-notifications-go) ships a signed, notarized helper for this. So banners need a signed app.

The user chose on 2026-12-19 to build the unsigned reactions (Dock bounce, badge, Dock click) now, with banners through `UNUserNotificationCenter` that turn on by themselves once macOS allows them.

## Left to the builder

- How the poller shares the core's control connection or opens its own.
- The exact Tauri badge call and the notification identifier scheme.
- Test seams for window focus and the notification sink in the web tests.
