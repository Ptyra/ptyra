# M45 Quick switcher design

## Intent

The user watches up to four agents in tiles, local and over Tailscale, with more panes in other tabs. Getting to the right pane should take a keystroke and a few letters, not a hunt through the navigator, and the panes that need the user should be the first thing offered.

## Goals

- Cmd+P opens a switcher in the desktop app. Typing filters the panes, Enter shows the chosen one.
- Panes that need the user come first: an open ask, a blocked reported agent, and an M43 entry (failed block, done) the user has not seen.

## Non-goals

- No commands (split, new tab, ssh) in the switcher. It goes to panes.
- The terminal view, `ptyra window`, and the Orca panel are unchanged.
- No server change and nothing new on the bus. Everything it lists is already in the web UI.

## Anti-goals

- Opening, typing in, or closing the switcher writes nothing to a PTY and answers no ask.
- A key typed while the switcher is open never reaches the pane behind it.

## Approaches

1. **A switcher in the web UI over the data it already has (chosen).** The tree, asks, reported agents, and the M43 unseen entries are all in `App`. Showing a pane reuses the navigator's path.
2. **A server call that ranks panes.** Puts UI ordering on the bus for one client. Rejected: no second consumer, and the bus would grow a behavior only the app uses.
3. **Filter the navigator in place.** No new surface, but it needs the mouse or focus in the sidebar, and a hidden navigator has nowhere to type.

The user approved approach 1 on 2026-12-19.

## Design

- Cmd+P opens it, from the app menu item "Go to Pane..." (so the shortcut is a menu accelerator, as the split items are) and from a key handler in the web UI for the browser build. Cmd+K is not used: terminals use it to clear the screen. Pressing Cmd+P while open closes it.
- Layout: a dialog at the top center with an input and a list. Two sections: "Needs you", then "Panes". A pane in Needs you is not repeated under Panes.
- Needs you, in order: panes with an open ask (text: the prompt), panes with no occupant whose reported agent is `blocked`, then panes with an unseen M43 entry, newest first (text: `<command> exited <exit>`, `done`). One row per pane, the first reason in that order.
- Each row: the pane's display name (occupant, then reported agent, then pane id), its id, its `ssh` destination or folder, and its tab title. Rows in Needs you carry a colored dot as the navigator does.
- Filter: case-insensitive; every space-separated word must appear in the row's pane id, agent or occupant name, host, ssh destination, folder, or tab title. An empty filter lists everything. No fuzzy scoring.
- Keys: Up and Down move the selection (wrapping), Enter shows the selected pane and closes, Escape closes. A click on a row does the same as Enter. Closing returns keyboard focus to the focused tile.
- Showing a pane is the navigator's `showPane` path: its tile when tiled in some tab, otherwise the focused tile. It also counts as looking at the pane for M43.
- Light and dark themes both.

## Left to the builder

- The component and file names, and how the key events are captured while the switcher is open.
