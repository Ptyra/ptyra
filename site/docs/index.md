# Getting started

> Install ptyra, open your first panes, and learn the handful of ideas that explain everything else.

ptyra is a terminal for working with coding agents. You run Claude Code, Codex, Grok, OpenCode or a plain shell in panes side by side, and each pane's border tells you whether it is free, busy, done, or needs you. The shells live in a background server, so closing the window does not stop them.

![Four ptyra panes: an agent working with a yellow border, one done in purple, a shell at a green prompt, and an agent in red asking whether to apply a migration](../img/panes.png "Two agents working, one done, a shell, and an agent waiting on your answer.")

## Install

### Download the Mac app

1. Download the latest `.dmg` from [Releases](https://github.com/Ptyra/ptyra/releases/latest).
2. Open it and drag **ptyra** to **Applications**. The app runs on Macs with Apple silicon.
3. Open ptyra. The app is not notarized by Apple yet, so macOS may block the first launch. Open **System Settings**, then **Privacy & Security**, and choose **Open Anyway**.

The app includes the `ptyra` command. To use it in a terminal, link it onto your PATH:

```sh
sudo ln -s /Applications/ptyra.app/Contents/MacOS/ptyra /usr/local/bin/ptyra
ptyra --help
```

```text
usage: ptyra [serve|attach|window|dump <command>|report <name> <state>|hooks claude|codex|opencode|extension ...]
```

### Build from source

You need Rust, Node.js and a C toolchain (Xcode Command Line Tools on a Mac). The first script downloads a pinned Zig compiler and Ghostty source, checks their SHA-256 sums, and builds the terminal emulator ptyra links.

```sh
git clone https://github.com/Ptyra/ptyra.git
cd ptyra
scripts/libghostty-vt.sh          # once
cargo build --release -p ptyra    # the server and the terminal view
```

To build the desktop app and its disk image:

```sh
npm --prefix web ci
npm --prefix apps/desktop ci
npm --prefix apps/desktop run package
open target/release/bundle/macos/ptyra.app
```

## Your first five minutes

1. **Open the app.** You get one pane running your login shell, in your home directory.
2. **Split it.** Press <kbd>Cmd</kbd>+<kbd>D</kbd> to split right and <kbd>Cmd</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd> to split down. A tab holds up to four panes.
3. **Start an agent.** Type `claude` (or `codex`, `grok`, `opencode`) in one pane. It runs exactly as it would in any terminal.
4. **Run something slow in another.** Try `sleep 5; echo finished`. The border turns yellow while it runs, then purple for a few seconds when it succeeds. A command that fails turns the border red until you look at it.
5. **Connect your agent's hooks** so its pane shows when it is working, done, or waiting on you. This takes one paste. See [Agent setup](agents.html).
6. **Close the window.** Open the app again. Your panes, their shells and their scrollback are still there.

## How ptyra works

A few ideas explain everything else in these docs.

**One server owns every shell.** The server starts each shell, keeps its output, and records each command you run. Everything you look at is a client of that server: the desktop app, the terminal view (`ptyra attach`), a browser tab, or a script. Closing a client never stops a shell. Stopping the server does.

**Workspaces, tabs and panes.** A workspace holds tabs, a tab tiles up to four panes, and a pane is one shell. Panes have short ids like `p3`, which scripts use. You can rename any of them, and the names survive restarts.

**Blocks.** Each command you run at a prompt becomes a block: the command text, its directory, exit code, duration, and output. History and search work on blocks, not on raw screen text. This depends on shell integration, which ptyra adds to zsh, bash, fish, nushell and elvish when it starts them. Your rc files are never edited.

**Pane states.** Every pane is in one of four states, shown by its border color.

| State | Default color | Means |
|---|---|---|
| Free | Green | At a prompt, nothing running |
| Busy | Yellow | A command or an agent is working |
| Done | Purple | A command just succeeded, or an agent reported it finished |
| Needs you | Red | An open question, a failed command you have not looked at, or an agent waiting for permission |

**Agents report their own state.** ptyra never guesses what an agent is doing from its screen. An agent's hook sends a short report to its pane. Without reports, the pane shows the shell's state only, and an agent's state is shown as `unknown`, never as idle.

**Asks.** A script or agent can put a question next to a pane, with labeled choices such as Yes and No. Only you can answer it, by clicking a choice. A keystroke in the terminal never answers it. While a question is open, that pane refuses commands from scripts.

## Where to go next

- [Desktop app](desktop-app.html): splits, tabs, worktrees, Chat, notifications, and using ptyra from your phone.
- [Agent setup](agents.html): hooks for Claude Code, Codex, OpenCode and Grok, and resuming agents after a restart.
- [Terminal and CLI](terminal.html): every `ptyra` command, the terminal view's keys, and environment variables.
- [Scripting API](api.html): drive panes from scripts and agents over the control socket, with examples.
- [FAQ](faq.html): privacy, platforms, and fixes for common problems.
