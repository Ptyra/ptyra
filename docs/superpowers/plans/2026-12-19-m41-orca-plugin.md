# M41 Orca plugin Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** An Orca plugin that shows a ptyra dashboard inside Orca: open asks (answerable), agent states, the pane tree, and block history for the panes the user's ptyra server runs.

**Architecture:** A `trusted-worker` (Node, ESM) connects to the ptyra control socket at the desktop app's per-user location, attaches as a view with the attach secret, follows `view.frame` with `after` and `events.subscribe`, and posts a coalesced state object to an `html` panel. The panel is a Vite bundle of the shared React components from `web/` behind an Orca implementation of `PtyraSource`. The worker answers an ask only when the panel asks it to, which happens only from an ask's own button. No server change.

**Tech Stack:** Node (worker, `node:net`, `node:test`), TypeScript, React, and Vite (panel), Orca plugin manifest format 2.

**Spec:** [docs/superpowers/specs/2026-12-18-gui-client-design.md](../specs/2026-12-18-gui-client-design.md), section "Orca plugin". Orca's API: `docs/reference/plugin-manifest.md` and `docs/reference/plugin-authoring.md` in github.com/stablyai/orca, read on 2026-12-19.

## Global Constraints

- PRD.md is the contract, and the AGENTS.md rules hold. M41 needs its PRD amendment before its first check (Task 1).
- M41 starts only after the user approves running it while M40 and M35 are open. Record that approval in MILESTONES.md, as was done for M40.
- One command bus. The plugin is a client: it uses existing bus methods only. Anything it lacks is added to the bus under the PRD for every client, not inside the plugin.
- "A key, click, or paste on the live terminal answers an ask. Only an ask's own buttons, through `view.answer`, may answer it." (an anti-goal)
- "The app shows an agent as idle or done without that agent reporting it." (an anti-goal): `unknown` is drawn as unknown.
- "No live terminal screen in v1". The panel can point to the desktop app for a pane.
- "If no ptyra server is running, the panel says so and offers to open the desktop app. The plugin does not start a server itself."
- The worker is a child of Orca and outside every pane, so M39 allows it to attach. If Orca was started from inside a ptyra pane, the attach is refused: the panel shows that plainly, and the worker does not retry the attach.
- Manifest: `manifestVersion: 2`, `execution: "trusted-worker"`, one `contributes.panels` entry with `ui: "html"` and `whenHidden: "keep"`, and `engines.orca: ">=1.4.291"` (the newest "Since" used: `whenHidden`).
- Orca limits: a worker post is at most 256 KiB, at most 10,000 objects and 100 levels deep, and at most 200 posts per 10 seconds. Orca drops a post over a limit. A request input is at most 64 KiB, and an answer at most 1 MiB.
- The panel frame has no network. Assets load by relative URL from the plugin folder, and nothing outside it loads.
- Paths: macOS `~/Library/Application Support/ptyra/ptyra.sock`; Linux `$XDG_RUNTIME_DIR/ptyra/ptyra.sock` (default `/run/user/{uid}/ptyra/ptyra.sock`). These are the same as `crates/desk-core/src/location.rs`.
- serde must not deny unknown fields. Likewise, the worker ignores fields it does not know.
- Docs and copy use a plain hyphen, never an em dash.
- Build: `npm` (not pnpm). Rust tests: `GHOSTTY_VT_DIR=$PWD/vendor/libghostty-vt/install cargo test`. Format: `cargo fmt --all`.

## Review Focus

1. **The server restarts or stops while Orca stays open.** Expect the panel to show "not running" within 2 s, then "running" again with fresh data. The worker reconnects and rereads `view.secret`, which changes on every server start. Owner: Task 2, `reconnects_after_server_restart`.
2. **A long history or long commands would push a post past 256 KiB or 10,000 objects.** Expect the worker to drop the oldest blocks until the post fits and to mark the list as trimmed. A post must never be silently dropped by Orca. Owner: Task 2, `state_post_stays_inside_orca_limits`.
3. **An ask is answered elsewhere (the desktop app, the terminal view) while the panel shows it.** Expect it to vanish from the panel. Clicking a stale button shows the server's error on that ask and changes nothing. Owner: Task 2 `answered_elsewhere_disappears`, Task 3 `stale_answer_shows_error`.
4. **Orca was started from a ptyra pane, so the attach is refused.** Expect one plain message in the panel and no retry loop. Owner: Task 2, `refused_attach_is_reported_once`.
5. **Orca stops the idle worker, or the panel is hidden and shown again.** Expect a reopened panel or a restarted worker to show the current state at once, without waiting for the next change. Owner: Task 2 `hello_returns_current_state`, Task 3 `panel_asks_for_state_on_mount`.

---

### Task 1: PRD amendment and the M41 milestone

**Files:**
- Modify: `PRD.md`: a new section 7 subsection "Orca plugin (M41)" after "Desktop app (M40)", and the section 13 bullet list.
- Modify: `MILESTONES.md`: the status table row, the "Current status" approval note, and a new "## M41 Orca plugin" section after M40.
- Modify: `AGENTS.md`: the "Current status" paragraph.

**Interfaces:**
- Produces: the acceptance checks below, each naming its proof test. Tasks 2 to 4 must use exactly these test names.

- [ ] **Step 1: Write the PRD subsection.** One paragraph, in the style of "Desktop app (M40)", stating:
  - the plugin is a `trusted-worker` and an `html` panel;
  - the worker finds the server only at the desktop app's per-user control socket, never starts one, and attaches with the attach secret;
  - the panel shows the pane tree, agent states (`unknown` as unknown), all open asks with one button per declared choice, and the selected pane's block history with search;
  - only an ask's button answers it, through `view.answer`;
  - there is no live terminal screen;
  - a missing server and a refused attach are shown as such;
  - the worker's posts stay within Orca's limits.
- [ ] **Step 2: Write the M41 section in MILESTONES.md.** Status `in progress`, with the user's approval date and the spec and plan links. Then these checks, each with a `Proof:` line:
  - [ ] The worker finds the server at the per-user location, attaches as a view, and relays the tree, agents, asks, and blocks. Proof: `relays_tree_agents_asks_and_blocks` in apps/orca/worker/bridge.test.mjs.
  - [ ] Only an ask's button answers it, and it writes exactly that choice. Proof: `answer_only_from_request` (bridge.test.mjs), `only_ask_buttons_answer` (web/src/orca/panel.test.tsx).
  - [ ] `unknown` stays unknown. Proof: `unknown_agent_stays_unknown` in panel.test.tsx.
  - [ ] A missing server, a refused attach, and a restart are shown and recovered as the PRD says. Proof: `reports_missing_server`, `refused_attach_is_reported_once`, `reconnects_after_server_restart` in bridge.test.mjs.
  - [ ] Posts stay within Orca's size, object, and rate limits. Proof: `state_post_stays_inside_orca_limits`, `posts_are_coalesced_under_rate_limit` in bridge.test.mjs.
  - [ ] The plugin validates and runs in Orca. Proof: `orca plugin validate apps/orca` passes, and the Task 5 E2E is recorded here.
- [ ] **Step 3: Update AGENTS.md "Current status"** to say M41 is in progress with its approval date. Change no other text.
- [ ] **Step 4: Commit.** `git add PRD.md MILESTONES.md AGENTS.md && git commit -m "M41: PRD amendment and milestone for the Orca plugin"`

### Task 2: Worker bridge

**Files:**
- Create: `apps/orca/worker/bridge.mjs`: everything except Orca's entry point.
- Create: `apps/orca/worker/bridge.test.mjs`: `node:test` tests against a real `ptyra serve`.
- Create: `apps/orca/package.json`: `{"private":true,"type":"module","scripts":{"test":"node --test worker/"}}`. No dependencies.

**Interfaces:**
- Consumes: the bus as it is. `view.attach { secret }` returns `{ id, token }`. `view.frame { client, after }` returns a frame with `version`, `tree`, `asks`, `lease`, and `shown`. `events.subscribe { filter: "blocks", since }` returns `{ cursor, events }`. `block.list { pane }` returns blocks. `view.answer { client, token, id, choice }` and `view.search`. The frame and block mapping is in `crates/desk-core/src/session.rs` (`read_frames`, `Rpc::blocks`). Mirror it field for field.
- Produces:
  - `location(env = process.env, platform = process.platform) -> { control: string, secretPath(): string }`. `secretPath` is `view.secret` beside the real path of `${control}.pid`, as desk-core reads it.
  - `createBridge({ location, post, log }) -> { start(): void, stop(): Promise<void>, handle(name, input): Promise<unknown> }`. `post(name, payload)` is `orca.panels.post`.
  - State shape posted as `post("state", State)`:
    ```ts
    type State = {
      status: { server: "running" | "down" | "refused"; message?: string };
      tree: TreeNode[];
      agents: Agent[];
      asks: Ask[];
      pane?: string;
      blocks: Block[];
      trimmed: boolean;
    };
    ```
    `TreeNode`, `Agent`, `Ask`, and `Block` are exactly as in `web/src/source.ts`.
  - Request names for `handle`:
    - `hello` with `{}` returns `State`.
    - `select` with `{ pane }` returns `State`, with that pane's blocks.
    - `answer` with `{ id, choice }` returns `{ ok: true }`, or throws `Error(serverMessage)`.
    - `search` with `{ pane, query }` returns `Block[]`.
    - `openApp` with `{}` returns `{ ok: true }`, or throws.

- [ ] **Step 1: Write the failing tests.** A helper `startServer()` does the following:
  - spawns `target/debug/ptyra serve` with `PTYRA_SOCKET`, `PTYRA_GRID_DIR`, and `PTYRA_STATE` in a fresh short `/tmp/po-XXXX` directory (socket paths are capped at 104 bytes);
  - waits for the socket;
  - returns `{ dir, stop() }`.

  The bridge gets `location` pointed at that directory. Tests:
  - `relays_tree_agents_asks_and_blocks`: run `echo hi` through a second control client with `block.run { wait: true }`, then `ask.open` with `choices: [{label:"yes",keys:"y"}]`. Within 3 s the last posted state has `status.server == "running"`, one tab with the pane, the ask with `choices == ["yes"]`, and after `select`, a block whose `command == "echo hi"` and `exit == 0`.
  - `answer_only_from_request`: open an ask with choices `[{label:"yes",keys:"echo picked\r"},{label:"no",keys:"echo declined\r"}]`. Wait 2 s while the bridge runs: `block.list` has no `echo picked` block. Then run `handle("answer", {id, choice:"yes"})`. Within 3 s `block.list` has exactly one `echo picked` block and no `echo declined`, and the next post has no asks.
  - `answered_elsewhere_disappears`: answer the ask from a second attached view. The next post has no asks.
  - `reports_missing_server`: no server at `location`. Within 1 s, post `status.server == "down"`. No process is spawned: assert that no `ptyra serve` child exists.
  - `refused_attach_is_reported_once`: point `secretPath` at a file holding a wrong secret. Post `status.server == "refused"` with the server's message exactly once in 5 s, and the server sees one attach.
  - `reconnects_after_server_restart`: stop the server; `down` within 2 s; start it again on the same directory; `running` within 4 s, with the new secret.
  - `state_post_stays_inside_orca_limits`: `select` a pane after running 400 commands of 2,000 characters each. The posted JSON is at most 256 KiB, has at most 10,000 objects and arrays, has `trimmed == true`, and keeps the newest blocks.
  - `posts_are_coalesced_under_rate_limit`: run 300 quick commands. Count posts over any 10 s window: at most 50 (the budget is a quarter of Orca's 200). The final post holds the final state.
  - `hello_returns_current_state`: after the first post, `handle("hello")` equals the last posted state.
- [ ] **Step 2: Run them to see them fail.** Run `cd apps/orca && npm test`. Expected: every test fails with `Cannot find module './bridge.mjs'`.
- [ ] **Step 3: Implement `bridge.mjs`.**
  - Use one `node:net` connection for calls and one for the held `view.frame` loop, as desk-core does.
  - Use newline-delimited JSON-RPC 2.0.
  - After a connect error (ENOENT, ECONNREFUSED) or a socket close, post `down` and try to connect again every 1 s.
  - After `Rejected` on attach, post `refused` and stop trying until `stop()`/`start()`.
  - Posting:
    - keep one latest `State`;
    - post it at most every 250 ms, and only when its JSON differs from the last post;
    - before posting, measure it, and drop the oldest blocks until it fits within 256 KiB and 10,000 objects, setting `trimmed`.
  - `openApp`:
    - macOS: `open -a ptyra`.
    - Linux: `ptyra-desktop` from `PATH`, started detached.
    - On failure, reject with the command's error text.
- [ ] **Step 4: Run the tests and see them pass.** Run `cd apps/orca && npm test`. Expected: 9 pass, then 3 runs in a row with no failure.
- [ ] **Step 5: Commit.** `git add apps/orca && git commit -m "M41: Orca worker bridge to the ptyra control socket"`

### Task 3: Plugin entry, manifest, and the panel

**Files:**
- Create: `apps/orca/orca-plugin.json`.
- Create: `apps/orca/worker/main.mjs`: the Orca entry.
- Create: `apps/orca/worker/main.test.mjs`: runs `activate` with a fake `orca`.
- Create: `web/orca.html`, `web/src/orca/panel.tsx`, `web/src/orca/orca-source.ts`, `web/src/orca/panel.test.tsx`, `web/vite.orca.config.ts`.
- Modify: `web/package.json`: a `build:orca` script (`tsc --noEmit && vite build -c vite.orca.config.ts`).
- Modify: `.gitignore`: `apps/orca/panel/` (the build output).

**Interfaces:**
- Consumes: `createBridge`, `location`, `State`, and the request names (Task 2). `AskBanner`, `Navigator`, and `HistoryDrawer` from `web/src/app`, and `PtyraSource` from `web/src/source.ts`.
- Produces:
  - Manifest:
    ```json
    {
      "manifestVersion": 2,
      "execution": "trusted-worker",
      "id": "ptyra",
      "name": "ptyra",
      "version": "0.1.0",
      "description": "Asks, agents, and block history from your ptyra terminal server.",
      "author": { "name": "ptyra" },
      "engines": { "orca": ">=1.4.291" },
      "main": "worker/main.mjs",
      "contributes": {
        "panels": [
          {
            "id": "dashboard",
            "title": "ptyra",
            "icon": "blocks",
            "entry": "panel/index.html",
            "ui": "html",
            "whenHidden": "keep"
          }
        ]
      }
    }
    ```
  - `main.mjs`:
    - `export default async function activate(orca)` creates the bridge with `post: (n, p) => orca.panels.post(n, p)` and `log: orca.log`;
    - registers `orca.panels.handle(name, (input) => bridge.handle(name, input))` for the five names, then starts the bridge;
    - `export async function deactivate()` awaits `bridge.stop()`.
  - `createOrcaSource(plugin = window.orca.plugin): PtyraSource`:
    - `subscribe` calls `plugin.request("hello", {})`, then follows `plugin.on("state", ...)`, mapping `State` to the listener update;
    - `answer` calls `plugin.request("answer", { id, choice })`;
    - `searchBlocks` calls `request("search", ...)`;
    - `show(pane)` calls `request("select", { pane })`;
    - `sendKeys`, `paste`, `resize`, `focus`, and `createTab` reject with `Error("not available in the Orca panel")`.
  - Panel layout, top to bottom:
    - the status line (running / not running with an "Open ptyra" button that calls `openApp` / refused with its message);
    - "Needs you": every open ask as an `AskBanner` labelled with its pane;
    - the `Navigator` (clicking a pane calls `show`);
    - the `HistoryDrawer` for the selected pane;
    - a one-line note that the live terminal is in the ptyra app.

- [ ] **Step 1: Write the failing tests.**
  - `main.test.mjs`: `activate_registers_handlers_and_posts`. A fake `orca` records `panels.handle` and `panels.post`. After `activate`, the five handlers are registered, and with no server at a temp location a `state` post with `status.server == "down"` arrives within 1 s. `deactivate()` resolves within 2 s.
  - `panel.test.tsx` (vitest, jsdom, with a fake `plugin` that records requests and can emit `state`):
    - `panel_asks_for_state_on_mount`: `hello` is requested once, and its state renders.
    - `only_ask_buttons_answer`: typing keys and clicking the history, the navigator, and the ask text send no `answer`. Clicking the `yes` button sends exactly `{ id, choice: "yes" }`.
    - `unknown_agent_stays_unknown`: an agent with state `unknown` renders the text `unknown` and no idle or done class.
    - `stale_answer_shows_error`: an `answer` that rejects with `Error("UnknownAsk")` shows that text by the ask, and the panel keeps working.
    - `server_down_offers_the_app`: state `down` shows "ptyra is not running" and an "Open ptyra" button that requests `openApp`.
    - `refused_shows_message`: state `refused` shows the message and no "Open ptyra" button.
- [ ] **Step 2: Run them to see them fail.** Run `cd apps/orca && npm test` and `cd web && npm test`. Expected: the new tests fail on missing modules.
- [ ] **Step 3: Implement the entry, the source, the panel, and the build.** `vite.orca.config.ts` builds `orca.html` with `base: "./"`, into `../apps/orca/panel` as `index.html`, with one JS and one CSS asset and no external or runtime imports. Reuse `app.css` for the shared components.
- [ ] **Step 4: Run the tests and the build.** Run `cd apps/orca && npm test`, `cd web && npm test && npm run build && npm run build:orca`. Expected: all pass, and `apps/orca/panel/index.html` references only relative `./assets/...` paths: `grep -E 'src="(https?:|/)' apps/orca/panel/index.html` prints nothing.
- [ ] **Step 5: Commit.** `git add apps/orca web .gitignore && git commit -m "M41: Orca plugin entry, manifest, and dashboard panel"`

### Task 4: Docs and the publish folder

**Files:**
- Create: `scripts/orca-plugin.sh`: builds the panel and copies `orca-plugin.json`, `worker/main.mjs`, `worker/bridge.mjs`, `panel/`, and a README into `target/orca-plugin/`, ready for a separate Git repo. It copies no test files.
- Create: `apps/orca/README.md`: what the plugin shows, that it needs the ptyra desktop app's server, how to load it for development (`orca plugin dev load apps/orca` after `npm --prefix web run build:orca`), and that answering an ask needs a click on its button.
- Modify: `README.md`: a short "Orca plugin" section that links `apps/orca/README.md`.

- [ ] **Step 1: Write the script and the docs.**
- [ ] **Step 2: Run** `scripts/orca-plugin.sh && ls target/orca-plugin`. Expected: `orca-plugin.json`, `worker/`, `panel/`, `README.md`, and no `*.test.*`.
- [ ] **Step 3: Commit.** `git add scripts/orca-plugin.sh apps/orca/README.md README.md && git commit -m "M41: Orca plugin docs and publish folder"`

### Task 5: E2E in Orca, and closing M41

Claude does this task, not a delegate. Installing Orca on this machine is an outward action: ask the user first.

- [ ] **Step 1: With the user's approval, install Orca** (≥ 1.4.291), and run `orca plugin validate apps/orca`. Expected: valid.
- [ ] **Step 2: Load the plugin** with `orca plugin dev load apps/orca`. Approve the trusted worker at the prompt only if the user is present to approve it. Do not click a permission dialog on the user's behalf.
- [ ] **Step 3: With the ptyra desktop app's server running, check each of these in Orca, with a screenshot each:**
  1. The panel shows the pane tree, agent states, and the block history of the selected pane. Search finds a typed command.
  2. An ask opened over the control socket shows with its buttons. Typing in Orca's own terminal and clicking around do not answer it. Its button answers it once (the pane's `pty_in` holds exactly the choice's keys), and the ask disappears.
  3. Answering an ask in the desktop app removes it from the panel.
  4. Stopping the server shows "ptyra is not running" and the "Open ptyra" button. Starting it again restores the panel.
  5. The panel is hidden and shown again, and Orca is restarted. The current state shows at once.
  6. Pixel check: no clipped text, overlaps, or theme clashes in Orca's light and dark themes.
- [ ] **Step 4: Run the full checks.** That is:
  - `cargo fmt --all`;
  - `cargo clippy --workspace --all-targets -- -D warnings`;
  - the full `cargo test --workspace` 3 times;
  - `cd web && npm test`;
  - `cd apps/orca && npm test` 3 times.

  All pass.
- [ ] **Step 5: Close the milestone.**
  - Tick each M41 check whose proof passed, and record the E2E in MILESTONES.md.
  - Set M41 to `done` only if every check passed.
  - Update AGENTS.md "Current status".
  - Commit `M41: done`.
  - Publishing to a separate GitHub repo with the `orca-plugin` topic is an outward action: ask the user before creating the repo, tagging, or pushing.
