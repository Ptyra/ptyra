# Getting started

> Install ptyra, open your first panes, and learn the handful of ideas that explain everything else.

ptyra is a terminal for working with coding agents. You run Claude Code, Codex, Grok, OpenCode or a plain shell in panes side by side, and each pane's border tells you whether it is free, busy, done, or needs you. The shells live in a background server, so closing the window does not stop them.

![Four ptyra panes: an agent working with a yellow border, one done in purple, a shell at a green prompt, and an agent in red asking whether to apply a migration](../img/panes.png "One agent working, one done, a shell, and an agent waiting on your answer.")

## Install

### Download the Mac app

1. Download the latest `.dmg` from [Releases](https://github.com/Ptyra/ptyra/releases/latest). Choose `arm64` for Apple silicon or `x86_64` for Intel.
2. Open it and drag **ptyra** to **Applications**.
3. Open ptyra. The app is not notarized by Apple yet, so macOS may block the first launch. Open **System Settings**, then **Privacy & Security**, and choose **Open Anyway**.

The app includes the `ptyra` command. To use it in a terminal, link it onto your PATH:

```sh
sudo ln -s /Applications/ptyra.app/Contents/MacOS/ptyra /usr/local/bin/ptyra
ptyra --help
```

```text
usage: ptyra [serve|bridge|attach|window|dump <command>|report <name> <state>|hooks claude|codex|grok|opencode|hook claude|codex|grok reply|question|alert|extension ...]
```

### Windows 11 with WSL2

Windows support is in testing. Use an x64 Windows 11 PC with a WSL2 distribution such as Ubuntu 22.04 or newer. Open PowerShell and run `wsl --list --verbose`. Look for a **2** in the Version column. If WSL is missing, run `wsl --install` in an administrator PowerShell window. Restart if prompted, then open Ubuntu and finish creating your Linux user.

1. Download the `.msi` from [Releases](https://github.com/Ptyra/ptyra/releases/latest) and run it. If a release has no `.msi`, the Windows build is not ready yet.
2. Open ptyra and choose your WSL2 distribution. If the list is empty after you finish setup, click **Refresh**.
3. Click **Connect**. If the distribution needs ptyra, review the selected distribution and click **Install Ptyra**. This runs apt as root in that distribution to install the bundled Linux package and its dependencies. The installer requires a Debian-based distribution with network access.

Keep your Git checkout and agent tools inside that distribution. The Windows app sends commands and receives terminal frames over the standard input and output of `wsl.exe -d <distribution> -- ptyra bridge`. No listening port is required. Closing the window leaves your shells running. Stopping the distribution or running `wsl --shutdown` ends those processes.

Windows stores provider keys in Credential Manager and desktop preferences and Chat history under `%LOCALAPPDATA%\Ptyra`. The shell layout, scrollback and command history stay in Linux under `$XDG_STATE_HOME/ptyra` or `~/.local/state/ptyra`.

### Install on Linux

Linux packages are in testing. On Ubuntu 22.04 or newer, run `uname -m` and choose the matching file from [Releases](https://github.com/Ptyra/ptyra/releases/latest). Use `x86_64` for Intel or AMD and `aarch64` for ARM64. If a release has no Linux assets, use the source instructions below.

For the Debian package, run this from your download directory and open ptyra from the application menu.

```sh
sudo apt install "./ptyra-linux-$(uname -m).deb"
```

For the standalone AppImage on Ubuntu 22.04, use these commands.

```sh
sudo apt install libfuse2 libnotify-bin libsecret-tools
chmod +x "ptyra-linux-$(uname -m).AppImage"
"./ptyra-linux-$(uname -m).AppImage"
```

Use a desktop session with a notification service and an unlocked Secret Service keyring. The server keeps its state under `$XDG_STATE_HOME/ptyra`, which defaults to `~/.local/state/ptyra`.

### Build from source

On Ubuntu 22.04, install the native dependencies first.

```sh
sudo apt install file libgirepository1.0-dev build-essential pkg-config curl git xz-utils libssl-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libnotify-bin libsecret-tools patchelf
```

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
# macOS only
open target/release/bundle/macos/ptyra.app
```

Linux packages are written under `target/release/bundle/deb` and `target/release/bundle/appimage`.

## New in 0.1.8

ptyra 0.1.7 offers this version when it opens.

- [Guardrails](agents.html#guardrails) block or ask before Claude Code, Codex or Grok runs a risky shell command. Change the four rules in **Settings**, **Guardrails**. If you use Grok, [save its hooks again](agents.html#grok) first.
- A Claude Code pane turns green when you [stop Claude](agents.html#claude-code) with No or Escape.
- Room for many more panes, and one pane that fails to open no longer closes the others.

## New in 0.1.7

Version 0.1.6 and older cannot update themselves. Download 0.1.7 once, and ptyra offers later versions when it opens.

- Chat with your agents [from Telegram](telegram.html) or [Slack](slack.html).
- [Look](desktop-app.html#look): terminal colors, font and zsh prompt, inside ptyra only.
- [Copy an agent's whole reply](desktop-app.html#copy-an-agents-reply) with one click.
- [Mouse clicks, pasted images and more editing keys](desktop-app.html#type-click-and-paste) in terminal programs.
- Codex connects by itself, and Codex and Grok panes turn red when they [wait on you](agents.html#codex).
- A pane stays busy while Claude Code's background work runs.
- [Speak](desktop-app.html#chat) to write a Chat message on a Mac.
- A question when you [quit with work running](desktop-app.html#restarts-and-resuming-agents), and [updates](desktop-app.html#updates) from inside the app.

## Your first five minutes

1. **Open the app.** You get one pane running your login shell, in your home directory.
2. **Split it.** Press <kbd>Cmd</kbd>+<kbd>D</kbd> to split right and <kbd>Cmd</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd> to split down. On Linux and Windows, use <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd> and <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>E</kbd>. A tab holds up to four panes.
3. **Start an agent.** Type `claude` (or `codex`, `grok`, `opencode`) in one pane. It runs exactly as it would in any terminal.
4. **Run something slow in another.** Try `sleep 5; echo finished`. The border turns yellow while it runs, then purple for a few seconds when it succeeds. A command that fails turns the border red until you look at it.
5. **Run your agent.** Its pane shows when it is working, done, or waiting on you. Claude Code needs no setup, Codex asks you once to trust ptyra's hooks, and OpenCode and Grok need a one-time setup. See [Agent setup](agents.html).
6. **Close the window.** Open the app again. Your panes, their shells and their scrollback are still there.

## How ptyra works

A few ideas explain everything else in these docs.

**One server owns every shell.** The server starts each shell, keeps its output, and records each command you run. Everything you look at is a client of that server: the desktop app, the terminal view (`ptyra attach`), a browser tab, or a script. Closing a client never stops a shell. Stopping the server does.

**Workspaces, tabs and panes.** A workspace holds tabs, a tab tiles up to four panes, and a pane is one shell. Panes have short ids like `p3`, which scripts use. You can rename any of them, and the names survive restarts.

**Blocks.** Each command you run at a prompt becomes a block: the command text, its directory, exit code, duration, and output. History and search work on blocks, not on raw screen text. This depends on shell integration, which ptyra adds to zsh, bash, fish, nushell and elvish when it starts them. Your rc files are never edited.

**Pane states.** Every pane is in one of four states, shown by its border color.

| State | Default color | Means |
|---|---|---|
| Free | Green | At a prompt, or running an agent that has not reported yet |
| Busy | Yellow | A command or an agent is working |
| Done | Purple | A command just succeeded, or an agent reported it finished |
| Needs you | Red | An open question, a failed command you have not looked at, or an agent waiting for permission |

**Agents report their own state.** ptyra never guesses what an agent is doing from its screen. An agent's hook sends a short report to its pane. Without reports, the pane shows the shell's state only, and an agent's state is shown as `unknown`, never as idle.

**Asks.** A script or agent can put a question next to a pane, with labeled choices such as Yes and No. Only you can answer it, by clicking a choice. A keystroke in the terminal never answers it. While a question is open, that pane refuses commands from scripts.

## Where to go next

- [Desktop app](desktop-app.html): splits, tabs, worktrees, Chat, notifications, Look, and using ptyra from your phone.
- [Chat from Telegram](telegram.html) and [Chat from Slack](slack.html): message a waiting agent, read its reply, and answer Claude Code's permission questions.
- [Agent setup](agents.html): hooks for Claude Code, Codex, OpenCode and Grok, and resuming agents after a restart.
- [Terminal and CLI](terminal.html): every `ptyra` command, the terminal view's keys, and environment variables.
- [Scripting API](api.html): drive panes from scripts and agents over the control socket, with examples.
- [Extensions](extensions.html): GitHub, phone access, Telegram, Slack and more, and how to write your own.
- [FAQ](faq.html): privacy, platforms, and fixes for common problems.
