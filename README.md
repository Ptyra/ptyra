# Using ptyra

Run `ptyra attach` and `ptyra window` from a terminal outside ptyra. A pane and its descendants cannot attach a view.

ptyra is a local terminal. One server owns the shell. You can close the view and open another one, in the same terminal or in a native window, and the shell keeps running.

Run the commands below from the repo root.

## First build

The server links `libghostty-vt`. Build that once, then build ptyra:

```sh
scripts/libghostty-vt.sh
cargo build -p ptyra
```

Running it again after a finished emulator build does nothing.

## Start

```sh
cargo run -p ptyra
```

That is the normal way to start. It needs a terminal on stdin. It starts a server, starts your shell, and draws that shell in the terminal you launched it from. The first line it prints is the control socket, for example:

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

On macOS, this opens a window on the same server. Closing the window leaves the server and the shell running.

```sh
PTYRA_SOCKET=/tmp/ptyra-12345.sock cargo run -p ptyra -- window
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
