# ptyra for Orca

This plugin shows your ptyra terminal server in a panel inside Orca:

- the workspaces, tabs and panes
- each agent's state, as the agent reported it. An agent that has not reported stays `unknown`.
- every open ask, with one button per choice
- the selected pane's command history, with search

The panel has no live terminal. The terminal is in the ptyra app.

## What it needs

The plugin needs the server that the ptyra desktop app runs. It looks only at the app's per-user socket, and it never starts a server itself. If no server is running, the panel says so and offers an Open ptyra button. When the server comes back, the panel picks it up again without a reload.

The plugin attaches the same way a ptyra view does. It runs as a child of Orca, outside every ptyra pane, so the server lets it attach. If the server refuses, the panel shows the server's message and does not try again.

## Answering an ask

Only an ask's own button answers it. Pressing a choice types that choice's saved keys into the pane once. Clicking the ask's text or anywhere else in the panel leaves the ask open. An ask answered somewhere else disappears from the panel.

## Development

From the ptyra checkout:

```sh
npm --prefix web run build:orca
orca plugin dev load apps/orca
orca plugin open local.ptyra --panel dashboard
```

Orca reloads the plugin when its files change. `orca plugin logs` shows what the worker printed. The worker's tests run with `npm --prefix apps/orca test`.

`scripts/orca-plugin.sh` builds the plugin into `target/orca-plugin/`, with no tests, ready for its own repository.

The Intended end-to-end suite runs the worker against a separate debug server in a temporary home for each scenario. With Node 22.18 or newer, build `target/debug/ptyra` and run `npm --prefix apps/orca ci` first. If the Orca CLI is on PATH, install the web dependencies with `npm --prefix web ci` too. The suite validates the package without loading it in Orca.

```sh
npm --prefix apps/orca run e2e
```

The same command also runs the browser suite, written with `@intendedjs/playwright`. It loads the built panel (`npm --prefix web run build:orca`) in Chromium at Orca's 360 px width, connects it to the real worker and a temporary server, and drives it by clicking and typing. Open ptyra is caught by the test and never starts the app. Install Playwright's Chromium once with `npx --prefix apps/orca playwright install chromium`. To run only the browser suite:

```sh
npm --prefix apps/orca run e2e:panel
```
