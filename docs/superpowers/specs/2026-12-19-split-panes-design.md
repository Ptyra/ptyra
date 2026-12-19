# Split panes in the desktop app (M42)

Date: 2026-12-19. Asked for by the user, who opted out of design questions ("just go ahead and dive into it"). Every call below not quoted from the user is marked as Claude's call.

## Intent

The user watches several coding agents at once, "either locally or on separate machines (via tailscale)", one per pane. Today the desktop app shows one pane at a time, so watching four agents means clicking between them. The user wants the terminal split "like herdr", with a fixed ceiling: "make the split max to 2x2 - 2 panes horizontally and 2 vertically."

Success: one app window shows up to four live panes, each one a local shell or an ssh session to another machine, each one typeable when focused, with that pane's agent state and asks visible without switching.

## Goals

- A tab shows one, two, three, or four panes, tiled in at most two columns and two rows.
- Split the focused pane right or down, from a button or a key, into a local shell or into an ssh session to a machine the user names.
- Keys and paste go only to the focused cell. Clicking a cell focuses it and sends nothing.
- Each pane's PTY is sized to its cell.
- Each cell shows its pane's id, host or ssh destination, agent state (`unknown` stays unknown), and that pane's open ask with its buttons.
- Zoom one cell to the whole tab and back.
- The arrangement survives a server restart, like the rest of the layout.

## Non-goals

- More than four panes tiled in a tab, or more than two in a row or column.
- Dragging dividers. Splits are even halves (Claude's call: the user asked for a fixed grid, and even halves need no stored ratios).
- Splits in the terminal view (`ptyra attach`) or the native window (`ptyra window`). They keep showing one pane.
- Rearranging panes by drag.

## Anti-goals

- An API call that moves the human's keyboard. Splitting from the API still leaves focus alone (`focus` defaults to false), and the app's focused cell is the app's own.
- A cell that types into a pane other than the one it shows.
- A split that resizes a pane some other client owns.

## Constraints

- PRD rules hold: one bus, layout changes go through the server, the earliest grid client showing a pane is its size owner, only an ask's own button answers it, `unknown` stays unknown.
- M39: the app attaches with the attach secret. Every cell is a view, so every cell attaches.
- The M40 budgets stay: a 200x60 repaint under 8 ms and a keystroke on screen within 16.7 ms at p99. Four smaller canvases draw no more cells than one full one.

## Approaches

1. **Server arrangement, one view per cell (chosen, Claude's call).** The server stores each tab's tiling and broadcasts it in the layout. The app opens one view and one grid connection per cell, and each cell's view shows its pane. Every existing per-view rule (keys, paste, scroll, size owner, secret input, asks) applies per cell with no new server behavior beyond the tiling itself. Cost: up to four attaches per app window.
2. **Client-only tiling, one view.** The app keeps the tiling and switches a single view's shown pane per cell. A view shows one pane at a time, so the other cells would go stale or need polling, and sizing would fight over one size owner. Rejected.
3. **A server-side compositor.** The server draws the 2x2 grid into one screen and the app shows it as one pane. Keys would need a server-side focus, which is exactly what the PRD forbids an API to move, and per-pane sizing and secret input break. Rejected.

## Design

### Tiling on the server

- Each tab holds an arrangement of at most four open panes. It is one of: one pane; two panes side by side (`right`) or stacked (`below`); three panes, where one of the two halves is split the other way; or four panes in a 2x2 grid.
- Stored as a root direction (`right` makes columns, `below` makes rows) and one or two groups. Each group holds one or two panes, split the other way. This is the whole space of shapes inside 2x2.
- `pane.split { pane, direction }` now honors `direction` (`right` or `below`):
  - In a tab with one tiled pane, it sets the root direction and adds a group.
  - In the root direction, it is allowed only while the tab has one group.
  - Across the root direction, it is allowed only while that pane's group has one pane. The new pane goes after the split pane.
  - Anything else returns `Rejected`, starts no shell, and writes nothing.
  - `focus` still defaults to false, and `ssh` and `cwd` work as before.
- Closing or moving a tiled pane removes it, and its group closes up. A group left empty goes away, and a lone group's panes take the root direction.
- `pane.create` and `pane.move` into a tab with room tile the pane in the first free slot, in this order: right of a lone pane, then below the first group's pane, then below the second group's pane. A tab may still hold more panes than it tiles. Those are untiled: listed in the tree, not in the arrangement. Claude's call: this keeps every existing call working instead of rejecting creates.
- `pane.zoom` keeps its meaning. The app shows a zoomed pane alone in the tab.
- The `view.frame` and `pane.list` layout gives each tab its `tiles`: `{ dir, groups: [[pane, pane?], [pane, pane?]?] }`. The layout file stores it, and a restart restores it, dropping panes that failed to start.

### The desktop app

- The center of a tab draws its `tiles`, with even halves and a thin divider. A zoomed pane fills the center.
- Each cell is one desk-core `Session`: its own view, its own grid connection, and its own canvas. The core keeps up to four, keyed by pane, and routes keys, paste, resize, answer, and search by pane. Opening a cell is `view.attach` plus `view.show`. Closing a cell drops its session.
- Exactly one cell is focused, shown with an accent border. Keys and paste go to it. Clicking a cell focuses it and sends nothing to its PTY. The focused cell's view is the one that calls `view.focus` when the window activates, so OSC 52, pointer, appearance, and secure input follow it.
- Each cell has a header: the pane id, the host or ssh destination, the agent state, and buttons to split right, split down, zoom, and close. Closing a pane whose block is running asks for confirmation first. That is Claude's call, because closing kills the process.
- An open ask shows as a banner over its own pane's cell only, with one button per choice.
- The history drawer and the status line follow the focused cell.
- The navigator lists every pane. Clicking a tiled pane focuses its cell. Clicking an untiled pane shows it in the focused cell, which only changes that cell's view.
- Splitting asks where the new pane runs. "This Mac" starts a local shell. "Another machine" takes an ssh destination, such as a Tailscale host name or `user@host`, and offers the destinations used before, stored with the panel settings. The server starts it with `pane.split { ssh: [destination] }` (M29), so the remote shell gets integration and nothing is left on the remote host.
- Keys, as menu accelerators, which never reach a PTY:
  - Cmd-D: split right
  - Cmd-Shift-D: split down
  - Cmd-Option-Arrow: focus the next cell in that direction
  - Cmd-Shift-Enter: zoom
  - Cmd-Shift-W: close the focused pane
  - The full menu also lists every action.
- When a split is not allowed, its button and menu item are disabled with a tooltip that says why ("A tab holds at most two columns and two rows").

## Left to the builder

- Divider width, header height, and colors, matching the existing `app.css` palette in both themes.
- How the core multiplexes `Update` events from several sessions to the web UI. Each event must carry its pane.
- The exact error text in tooltips, within the rule above.
