# Terminal and CLI

> Every ptyra command, the terminal view's keys and status line, environment variables, and where ptyra keeps its state.

The `ptyra` command starts the server, shows a pane inside the terminal you already use, opens a native window, and sends agent reports. With the Mac app, link the command onto your PATH first:

```sh
sudo ln -s /Applications/ptyra.app/Contents/MacOS/ptyra /usr/local/bin/ptyra
```

From a source build, the command is `target/release/ptyra`, or `cargo run -p ptyra --` followed by its arguments.

## Commands

| Command | What it does |
|---|---|
| `ptyra` | Starts a server if none is running, then shows its pane in this terminal |
| `ptyra attach` | Shows a running server's pane in this terminal |
| `ptyra window` | Opens a native macOS window on a running server. Needs the `window` extension |
| `ptyra serve` | Runs the server only, with no view |
| `ptyra dump <command>` | Runs one command and prints the final screen |
| `ptyra report <name> <state>` | Reports an agent's state to its pane. See [Agent setup](agents.html) |
| `ptyra hooks claude` \| `codex` \| `grok` \| `opencode` | Prints hook configuration for that agent |
| `ptyra extension list` \| `install` \| `uninstall` \| `enable` \| `disable` \| `reload` \| `run` | Manages extensions. See [Extensions](extensions.html) |

Run `ptyra`, `attach` and `window` from a terminal outside ptyra. A process inside a ptyra pane cannot attach a view to the server. That keeps an agent from answering its own questions.

## Start ptyra in your terminal

```sh
ptyra
```

```text
control /tmp/ptyra-12345.sock
```

The first line is the control socket. Keep it: other views and scripts find this server through it. Your shell fills the terminal, with the three newest commands and a status line in the bottom four rows.

Closing the terminal closes the view only. Open the same server again with:

```sh
PTYRA_SOCKET=/tmp/ptyra-12345.sock ptyra attach
```

With several panes open, pick one with `PTYRA_PANE`:

```sh
PTYRA_SOCKET=/tmp/ptyra-12345.sock PTYRA_PANE=p4 ptyra attach
```

### Attach to the desktop app's server

The desktop app keeps its server at a fixed location. On a Mac:

```sh
dir="$HOME/Library/Application Support/ptyra"
PTYRA_SOCKET="$dir/ptyra.sock" PTYRA_GRID_DIR="$dir" ptyra attach
```

On Linux the sockets are in `$XDG_RUNTIME_DIR/ptyra/` and the state in `~/.local/state/ptyra/`.

## The status line

The bottom row tells you what the pane is doing. Its color and first word change with the state.

Terminal colors and the zsh prompt follow the look saved in the desktop app's **Settings > Look**. The font stays with that app. A new local zsh uses the chosen prompt style; other shells keep their own prompt.

| Status | Color | Means |
|---|---|---|
| `edit ls` | Green | At a prompt. ptyra's editor holds what you type until Enter |
| `running make` | Cyan | That command is still running. <kbd>Ctrl</kbd>+<kbd>C</kbd> reaches it |
| `done exit 0` | | The last command's exit code |
| `done exit 127` | Red | The last command failed. 127 means the shell could not find the program |
| `alt` | | A full-screen program such as vim or less owns the screen |
| `mouse` | | The program has taken the mouse |
| `raw` | | The shell has not reported a prompt yet |
| `ask Ship it?` | Magenta | A question is open. Typing does not answer it |
| | Yellow | Input is not logged, for example at a password prompt |

At a prompt, letters and numbers stay in ptyra's editor until you press Enter. Tab, the arrow keys and other control keys go to the shell along with what you typed, so completion and history search keep working. When a program owns the screen, every key goes straight to it.

## The panel: scroll, search and answer

Press <kbd>Ctrl</kbd>+<kbd>]</kbd> to open the panel. The shell keeps running underneath. <kbd>Esc</kbd> or <kbd>Ctrl</kbd>+<kbd>]</kbd> returns to the live screen.

| Key | Action |
|---|---|
| <kbd>Page Up</kbd> / <kbd>Page Down</kbd> | Scroll a page |
| <kbd>↑</kbd> / <kbd>↓</kbd> | Scroll a line |
| <kbd>Home</kbd> / <kbd>End</kbd>, or <kbd>g</kbd> / <kbd>G</kbd> | Top and bottom |
| <kbd>[</kbd> / <kbd>]</kbd> | Previous and next prompt |
| <kbd>/</kbd> then a search and <kbd>Enter</kbd> | Search history and commands |
| <kbd>n</kbd> / <kbd>N</kbd> | Next and previous match |
| A number | Answer an open question with that choice |
| <kbd>Tab</kbd> | Page through open questions |

Press <kbd>Ctrl</kbd>+<kbd>]</kbd> twice to send one literal <kbd>Ctrl</kbd>+<kbd>]</kbd> to the pane. To use another key, set `PTYRA_VIEW_KEY`, for example `PTYRA_VIEW_KEY=ctrl-g ptyra attach`. It takes `ctrl-` and a letter, `]`, `\`, `^` or `_`.

## Native window

On a Mac, install the **window** extension from the [Extensions page](extensions.html) once. Then run:

```sh
PTYRA_SOCKET=/tmp/ptyra-12345.sock ptyra window
```

This opens a macOS window on the same server, with history and open questions in a sidebar. **Commands** opens New Tab, Rename Tab, Resize to Window, Copy and Search. **Inspector** shows the cell under the pointer. A drag selects text, and Edit > Copy copies it. Copying is never automatic. <kbd>Ctrl</kbd>+<kbd>&#96;</kbd> shows or hides a second view. Closing the window leaves the server running.

## Run one command

`dump` runs a command in a fresh terminal and prints what the screen showed, without starting a long-running server. It is handy for checking how a program draws:

```sh
ptyra dump ls /
```

```text
Applications    etc             private         Users
bin             home            sbin            usr
cores           Library         System          var
dev             opt             tmp             Volumes
```

## Run the server on its own

`serve` listens without drawing anything. Give it a socket path and a size:

```sh
PTYRA_SOCKET=/tmp/ptyra.sock PTYRA_ROWS=40 PTYRA_COLS=120 ptyra serve
```

Without `PTYRA_ROWS` and `PTYRA_COLS`, the first shell starts at 24 rows by 80 columns. A second `serve` on a live socket refuses to start and exits 1.

## Stop the server

The server's process id sits next to the socket:

```sh
kill "$(cat /tmp/ptyra-12345.sock.pid)"
```

This stops the server and hangs up every shell. Closing a view never does.

## Environment variables

### Set by you

| Variable | Effect |
|---|---|
| `PTYRA_SOCKET` | The control socket to start or attach to |
| `PTYRA_STATE` | The state directory. Default `/tmp/ptyra-<pid>.state` |
| `PTYRA_GRID_DIR` | Where the screen socket goes. Default `/tmp` |
| `PTYRA_PANE` | The pane `attach` shows |
| `PTYRA_ROWS`, `PTYRA_COLS` | The first shell's size for `serve` |
| `PTYRA_VIEW_KEY` | The panel key, for example `ctrl-g` |
| `PTYRA_SUDO=1` | Adds a `sudo` wrapper that keeps your terminal type for root |

### Set inside every pane

| Variable | Value |
|---|---|
| `PTYRA_SOCKET` | The control socket of this pane's server |
| `PTYRA_WORKSPACE_ID`, `PTYRA_TAB_ID`, `PTYRA_PANE_ID` | Where this pane is |
| `PTYRA_REPORT` | This pane's report token, used by agent hooks |
| `PTYRA_TTY` | This pane's terminal device |

A script inside a pane can use these to find its server and its own pane, as the [Scripting API](api.html) examples do.

## Where state goes

Each server keeps its logs, command index, layout and look in `PTYRA_STATE`. The default changes with every start, so set your own directory when you want the next start to reopen the same panes:

```sh
PTYRA_STATE="$HOME/.ptyra" ptyra
```

On restart, each saved pane gets a fresh shell in its saved directory. Finished commands stay in history, and a command that was still running is marked aborted. The desktop app always uses `~/Library/Application Support/ptyra/` on a Mac.

The control and screen sockets are readable only by you. Do not put them in a shared directory.

## Remote shells over ssh

A pane started through the API with an `ssh` destination gets the same shell integration on the remote host (zsh or bash), without installing anything there or editing remote files. An `ssh` you type yourself stays a plain terminal. See `pane.create` in the [Scripting API](api.html#create-split-and-close-panes).
