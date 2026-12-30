<img src="docs/brand/png/icon-128.png" alt="" width="72">

# ptyra

**Every agent in one terminal.** ptyra is a local terminal for running coding agents such as Claude Code, Codex, Grok and OpenCode side by side. Each pane's border shows whether it is free, busy, done, or needs you.

![Four ptyra panes: an agent working, one done, a shell, and one asking whether to apply a migration](site/img/panes.png)

- **Agents report their own state.** ptyra never guesses it from the screen.
- **Only a person can answer an agent's question.** A stray key or another script cannot.
- **Shells outlive the window.** A background server owns them. If something is running when you quit, ptyra asks whether to keep it going.
- **Your phone can reach a waiting agent** through a private Telegram or Slack chat.
- **Each agent can have its own Git worktree**, so two can work on one repository.
- **Scripts can drive everything** through a [local JSON-RPC socket](site/docs/api.md).

The user docs are in [site/docs](site/docs/index.md): [desktop app](site/docs/desktop-app.md), [agent setup](site/docs/agents.md), [terminal and CLI](site/docs/terminal.md), [scripting API](site/docs/api.md), [extensions](site/docs/extensions.md), [chat from Telegram](site/docs/telegram.md) and [Slack](site/docs/slack.md), and the [FAQ](site/docs/faq.md).

## Install

macOS is the main platform. Linux packages and the Windows app, which runs your shells in WSL2, are in testing.

### Linux and Windows

See the instructions for [Linux](site/docs/index.md#install-on-linux) and [Windows 11 with WSL2](site/docs/index.md#windows-11-with-wsl2).

### macOS

Download the `.dmg` for your Mac from [Releases](https://github.com/Ptyra/ptyra/releases/latest), `arm64` for Apple silicon or `x86_64` for Intel, and drag ptyra to Applications. The app is signed ad hoc, not notarized, so the first open may be blocked: open System Settings, then Privacy & Security, and choose Open Anyway.

Agent hooks call `ptyra report`, so put the command on your PATH:

```sh
sudo ln -s /Applications/ptyra.app/Contents/MacOS/ptyra /usr/local/bin/ptyra
```

## Build from source

You need Rust, Node.js and a C toolchain. On Linux, install the [native dependencies](site/docs/index.md#build-from-source) first. Run the commands in the rest of this file from the repo root.

The server links `libghostty-vt`. Build that once, then build ptyra:

```sh
scripts/libghostty-vt.sh
cargo build -p ptyra
```

Running it again after a finished emulator build does nothing.

## Package the desktop app

After that build, install the app's and the web UI's dependencies, then package:

```sh
npm --prefix web ci
npm --prefix apps/desktop ci
npm --prefix apps/desktop run package
```

This builds release binaries and writes `target/release/bundle/macos/ptyra.app` and `target/release/bundle/dmg/ptyra_<version>_<arch>.dmg`. The script sets `CI=true`, which skips the Finder step that arranges the disk image window. That step hangs without Automation permission. The bundle is signed ad hoc. Notarizing it needs an Apple Developer ID.

## Rename workspaces, tabs and panes

Click the workspace name in the navigator to rename it. Double-click a tab or click the pane name in its header. You can also double-click either name in the navigator. Enter saves the name and Escape cancels. Names are shared across clients and persist across restarts. Scripts continue to use the original IDs.

## Border colors

Open Settings with the sliders button at the top right and choose Border colors. A profile sets one color for the navigator, one for history, and four for each pane position: free, busy, done, and needs attention. The Default profile uses a blue navigator, orange history, and green, yellow, purple, and red pane states. A pane turns yellow while a command or agent runs, purple for four seconds after a command succeeds (or until a `done` agent reports again), and red when it has an open question, an unseen failure, or a blocked agent. A pane whose agent has not reported yet stays green. The pane border, the active pane's header line, its navigator dot, and Chat's accent follow that color. Create, rename, and switch profiles in Settings, then Save.

## Look

Open Settings and choose Look to change the terminal colors, the font and the zsh prompt inside ptyra only. On a Mac you can import your iTerm colors. iTerm and your shell's own files stay as they are. See [Look](site/docs/desktop-app.md#look).

## Chat and panels

In Settings, choose Panels to move Navigator, Chat and History between left, right and bottom or hide a panel. Drag the inner edges to resize. The toolbar's left, right and bottom icons show or hide whichever panel is assigned to that position.

Chat follows the active pane. Terminal sends the text and Enter to that pane. Shift+Enter inserts a newline. Paste an image or use the + button to add files; Terminal receives the saved file paths. The play button sends, and the stop button cancels a reply that is still running. Use the terminal directly for passwords and verification codes. ptyra stores successful Chat exchanges, including text sent to the terminal, in a local `chat.sqlite` file with owner-only permissions. Each pane restores its own messages after restart. Drafts and destination selections last until the window closes or reloads.

For a subscription, choose **Providers** at the top of Chat, select Claude Code, Codex or Grok, and choose **Sign in and open**. Complete the provider's verification in the new tab or its browser window. **Verify and open** checks an existing login before launching the CLI. The corresponding official CLI must be installed on your shell PATH. After signing in, choose Claude Code, ChatGPT · Codex or Grok under Subscriptions in Chat for a direct reply with the CLI’s default model. Each request waits up to about a minute. You can close the login tab. To use an interactive CLI, choose Terminal in its tab. Interactive sessions end when the server restarts.

In Settings, choose AI providers and add a name, base URL and comma-separated model IDs. ptyra appends `/chat/completions` to the base URL. Use HTTPS or a loopback HTTP endpoint. ptyra stores keys in the macOS Keychain, Secret Service on Linux, or Windows Credential Manager. Use Forget key and Save to delete one. Changing a provider name or base URL requires reentering its key. Selecting a model sends the message to that provider. The reply stays in Chat. Shell output is included only when you add it yourself.

The copy icon under a model's reply copies that reply. The one in a pane's header copies the latest finished reply from the agent in that pane.

Drag over text in a pane to open a popup with Copy, Add to Chat, and Add to each agent on screen. Add to Chat puts the text in that pane's message box, and adding to an agent pastes it at the agent's prompt. Neither one presses Enter.

Typing at a prompt lists matching past commands from every open pane. Down chooses one, and Tab, Enter, or a click puts it on the prompt without running it. Esc closes the list.

Every model in a pane shares that pane's conversation. When you switch from one model or subscription to another, the next request carries the pane's earlier Chat messages from every model, so it picks up where the last one left off. The newest messages that fit about 32,000 characters go along, and the header shows how many are in context. Messages sent to the terminal stay out, and earlier attachments are mentioned by name only.

## Desktop and browser scrollback

Scroll vertically or use Shift+Page Up and Shift+Page Down. Escape returns to live output. Each pane has its own history.

On a clean server shutdown, ptyra saves recent primary-screen text and colors for open panes in a private `scrollback.json` in the state directory. A restart places those rows above the new shell. They are never sent as input. The saved output can contain sensitive text printed by programs. Older rows are trimmed to bound storage. A force quit or crash can lose output since the last clean shutdown.

## Worktrees and session recovery

Inside a Git repository, choose **Pane > Split right in worktree** or **Split down in worktree** and enter a branch. ptyra uses an existing branch or creates one from HEAD. The checkout lives beside the repository under `<repo>.worktrees/<branch>`. Closing a pane leaves its checkout and branch intact.

A pane that received an authenticated agent report in the week before shutdown offers **Resume** or **Skip** at its first restored prompt. Typing dismisses the offer. Resume asks Claude Code, Codex, Grok or OpenCode for its latest session in that directory. The CLI chooses the session, so two panes in one directory can resume the same conversation.

Claude Code and Codex report their state with no setup when you type `claude` or `codex` in a pane. Codex asks you to trust ptyra's hooks the first time. For OpenCode, save the output of `ptyra hooks opencode` as `.opencode/plugins/ptyra.js` with ptyra on PATH. For Grok, save the output of `ptyra hooks grok` as `~/.grok/hooks/ptyra.json`. Starting a CLI alone does not register a report.

## Extensions

The puzzle-piece button beside Settings installs optional features: the browser terminal, GitHub pull requests on your panes, [Telegram](site/docs/telegram.md), [Slack](site/docs/slack.md), the task board and more. See [Extensions](site/docs/extensions.md) for the list and for writing your own.

With Telegram or Slack you can message the agent in a pane, read its reply, and answer Claude Code's permission questions from your phone. Every pane starts off. Only your own paired account is answered, and a message never reaches a shell.

## Browser terminal

From a terminal outside ptyra, run these commands after the first build.

```sh
npm --prefix web ci
npm --prefix web run build
cargo build --manifest-path extensions/browser/Cargo.toml
ptyra extension install --from extensions/browser
ptyra extension run browser
```

Open the private link printed by the launcher. Keep the link private because it grants shell access. The launcher defaults to loopback. It connects to the desktop server or starts it if needed. With both views on the same pane, the first view controls its size.

For another device on your tailnet, run `ptyra extension run browser -- --tailnet` and open the entire printed link on that device. The launcher binds only to the local Tailscale IPv4 address and falls back to loopback if unavailable. A new launch generates a new key. Below 700 CSS pixels, use the Navigator button to switch panes, tap an ask to answer it, and tap the terminal to type.

Press Ctrl+C in the launcher to stop browser access. The shells keep running. The Vite development server on port 5173 does not grant shell access.

## Start

```sh
cargo run -p ptyra
```

Run this from a terminal outside ptyra. A pane, and anything it starts, cannot attach a view. It needs a terminal on stdin. It starts a server, starts your shell, and draws that shell in the terminal you launched it from. The first line it prints is the control socket, for example:

```text
control /tmp/ptyra-12345.sock
```

Keep that path. A later view finds the server through it.

The built binary is the same program:

```sh
./target/debug/ptyra
```

## What you see

The shell fills the terminal except the bottom four rows. Those are the three newest history rows and a status line. The prompt starts at the top of the area above them. Empty rows between the prompt and the history are unused space. Dragging the terminal window resizes the shell. The history and the status stay on the bottom.

History is the recent commands. A failed command is red, a running command is cyan, a success is green, and anything else is dim. The status line is:

- magenta while an ask is open
- yellow while input is not logged (a password prompt)
- red after a command exits non-zero
- cyan while a command is running
- green at the prompt
- blue otherwise

Program colors, bold, underline, and links come through. A cell the program did not color uses your terminal's own colors. The cursor is the inverse cell.

Keys you type go to the shell. Ctrl-C goes to the shell too. It does not quit ptyra.

## While it is running

Press **Ctrl-]** to open the panel. It takes the keyboard while the shell keeps running. Esc or Ctrl-] returns to the live screen. Press Ctrl-] twice in a row to send one literal Ctrl-] to the pane. To change the key, set `PTYRA_VIEW_KEY` before starting or attaching, for example `PTYRA_VIEW_KEY=ctrl-g ptyra attach`. Use `ctrl-` followed by a letter, `]`, `\`, `^` or `_` (case insensitive). Invalid names use Ctrl-].

- Page Up and Page Down move a page. Up and Down move a line. Home and End (or g and G) go to the top and bottom. Use [ and ] for the previous and next prompts.
- Press /, type a search and press Enter. Use n and N for the next and previous matches. The panel searches primary screen history and block commands, skipping full-screen redraws.
- Open asks appear below the grid. Press the number beside a choice to answer. After a successful answer, the panel shows any remaining asks or returns to the live screen. Tab pages through asks. An ask without choices is informational.

At a normal prompt the status starts with `edit`. Letters and numbers stay there until you press Enter, and the status shows the line as you type it (`edit ls`). Enter runs it. Backspace deletes. Tab, arrows, and other control keys are given to the shell, along with anything you have already typed, so completion and history search stay in the shell.

When a program owns the screen, that editor is gone and every key except the panel key goes straight to the program. The status line names the situation. The words below are labels on that line, not commands. Typing one of them sends it to the shell, which will fail if no program has that name.

- `running ls` means that command is still going. Ctrl-C reaches it.
- `alt` means a full-screen program, such as vim or less, is using the screen.
- `mouse` means the program has taken the mouse.
- `raw` means the shell has not reported a prompt yet.
- `done exit 0` is the last command's exit code. A non-zero code, such as `done exit 127`, means that command failed. The shell is still running. 127 means the shell could not find the program. The status turns red.
- `ask Ship it?` means an ask is open. The status turns magenta. Typing in the shell does not answer it. Press Ctrl-] and choose a numbered answer, or use the window below.

When the shell enables bracketed paste, pasting multiple lines leaves them in the shell for review until you press Enter.

Each history row is one command: its id, the text, the directory, the outcome (`running`, `exit 0`, `failed 2`, `done`, or `edit`), how long it took, who submitted it (`client` or `api`), and the account label when there is one.

A link in the terminal view opens with your terminal's own link click. The shell keeps running if you close this view.

## Leave the view up

Closing this terminal, or ending the `cargo run` process, closes the view only. The server and the shell keep running.

Open the same server again with the socket path from the start line:

```sh
PTYRA_SOCKET=/tmp/ptyra-12345.sock cargo run -p ptyra -- attach
```

`PTYRA_PANE` shows one pane when several are open:

```sh
PTYRA_SOCKET=/tmp/ptyra-12345.sock PTYRA_PANE=<pane id> cargo run -p ptyra -- attach
```

## Native window

On macOS, install the optional window extension once from the repository root. Run both commands outside a ptyra pane with the control socket printed by your server. Closing the window leaves the server and the shell running.

```sh
export PTYRA_SOCKET=/tmp/ptyra-12345.sock
cargo run -p ptyra -- extension install --from extensions/window
cargo run -p ptyra -- window
```

The window shows the same shell, with the same typing rules. History and open asks sit in the sidebar. Two buttons sit above them:

- Commands opens New Tab, Rename Tab, Resize to Window, Copy, and Search. A field at the top filters that list. Picking a row closes the list and returns the keyboard to the shell.
- Inspector shows the cell under the pointer and the recent control sequences. It does not take the keyboard.

Click a cell on the prompt's row to move the cursor there. That works only at the prompt, and only when the shell has asked for click events. A drag selects text. The selection stays on screen until you copy it. Edit, then Copy, or Commands, then Copy, puts it on the clipboard. Edit, then Paste, sends the clipboard to the shell.

Search reads this pane's scrollback and its command history. It skips whatever a full-screen program has drawn. Resize to Window makes the shell match the window.

An open ask is listed in the sidebar and in Commands, with one button per choice. Press the button to answer. If that choice was saved with keys, those keys are typed into the pane once. A click or a key on the shell leaves the ask open.

Control-backtick shows or hides a second view of the same shell. Quit is in the ptyra menu.

If both this window and a terminal view are open, the window owns the shell's size.

## Orca plugin

The Orca plugin shows the desktop app's server in a panel inside Orca: the panes, each agent's state, open asks with their choice buttons, and command history. See [apps/orca/README.md](apps/orca/README.md).

## Stop the server

The server's pid is in `<socket>.pid`, next to the control socket:

```sh
kill "$(cat /tmp/ptyra-12345.sock.pid)"
```

That stops the server and hangs up the shells. Closing a view does not do this.

## One command

`dump` runs one command and prints the screen. It does not start the long-running server.

```sh
cargo run -p ptyra -- dump ls
```

## Start the server on its own

`serve` listens and does not draw. Give it the socket and a size, then attach or open the window as above.

```sh
PTYRA_SOCKET=/tmp/ptyra.sock PTYRA_ROWS=40 PTYRA_COLS=120 cargo run -p ptyra -- serve
```

Without `PTYRA_ROWS` and `PTYRA_COLS`, the shell starts at 24 rows by 80 columns.

## Where state goes

Each server writes its logs and layout under `PTYRA_STATE`. The default is `/tmp/ptyra-<server pid>.state`. Set `PTYRA_STATE` to a directory you choose when you want the next start to reopen the same panes:

```sh
PTYRA_STATE=$HOME/.ptyra cargo run -p ptyra
```

A restart starts a new process for each saved pane. Finished commands are kept. A command that was still running is marked aborted.

The control socket and the grid socket are mode 0600. Do not point them at a shared directory.

The grid socket is `/tmp/ptyra-<server pid>.grid.sock`. `PTYRA_GRID_DIR` moves it to another directory. Set it to the same value for the server and every view, as the tests do to keep their sockets apart.

## Website and docs

The website and the user docs live in `site/`. Docs are Markdown in `site/docs/`; the build turns them into pages and writes `sitemap.xml`, `robots.txt`, `llms.txt` and `llms-full.txt`:

```sh
npm --prefix site ci
npm --prefix site run dev                                   # build and serve at http://127.0.0.1:4173
SITE_URL=https://example.com npm --prefix site run build    # build site/dist for that address
```

## License

Copyright (c) 2026 [Michael Chau](https://chaumichael.com).

ptyra is under the [MIT License](LICENSE). It links libghostty-vt from Ghostty, also MIT; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
