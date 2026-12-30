# Desktop app

> Panes, tabs, splits, worktrees, Chat, Look, notifications and phone access in the ptyra desktop app.

The desktop app shows every pane of your ptyra server. It starts the server the first time you open it, and finds the running one after that. Quitting the app can leave the server and every shell running.

## The window

- The **navigator** lists workspaces, tabs and panes, each pane with a colored dot for its state. Click a pane to show it.
- The **tab bar** at the top switches tabs. The **+** button opens a new tab.
- The **tiles** in the middle show up to four panes of the current tab, each with a header that names it.
- **Chat** and **History** are side panels. History lists recent commands with their directory, exit code and duration.
- The sliders button at the top right opens **Settings**. The puzzle-piece button beside it opens [Extensions](extensions.html).

![The ptyra desktop app with the navigator on the left, four tiled panes, and History below](../img/panes.png "The navigator, four tiles, and History. Each border shows its pane's state.")

## Keyboard shortcuts

| Mac | Linux and Windows | Action |
|---|---|---|
| <kbd>Cmd</kbd>+<kbd>D</kbd> | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd> | Split the active pane right |
| <kbd>Cmd</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd> | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>E</kbd> | Split the active pane down |
| <kbd>Cmd</kbd>+<kbd>Option</kbd>+<kbd>←</kbd> <kbd>→</kbd> <kbd>↑</kbd> <kbd>↓</kbd> | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>←</kbd> <kbd>→</kbd> <kbd>↑</kbd> <kbd>↓</kbd> | Move to the neighboring pane |
| <kbd>Cmd</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> | Zoom the active pane, or unzoom it |
| <kbd>Cmd</kbd>+<kbd>Shift</kbd>+<kbd>W</kbd> | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>W</kbd> | Close the active pane |
| <kbd>Cmd</kbd>+<kbd>P</kbd> | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> | Go to pane: the quick switcher |
| <kbd>Shift</kbd>+<kbd>Page Up</kbd> / <kbd>Page Down</kbd> | Same | Scroll the pane's history |
| <kbd>Esc</kbd> | Same | Return from scrollback to live output |

The same actions are in the **Pane** menu. Every other key goes to the shell, so <kbd>Ctrl</kbd>+<kbd>C</kbd> interrupts the running program as usual.

## Type, click and paste

- **Editing keys.** <kbd>Option</kbd>+<kbd>Delete</kbd> on a Mac, or <kbd>Alt</kbd>+<kbd>Backspace</kbd> elsewhere, deletes a word. <kbd>Cmd</kbd>+<kbd>Delete</kbd> on a Mac sends <kbd>Ctrl</kbd>+<kbd>U</kbd>, which deletes the line in most prompts. Function keys, <kbd>Shift</kbd>+<kbd>Tab</kbd> and modified arrow keys reach the program too.
- **Images.** Paste an image or a file into a pane, and ptyra saves a copy and types its path at the cursor. Claude Code and other agents can open it from there. You press Enter.
- **Mouse.** When a program such as Neovim takes the mouse, your clicks, drags and wheel go to it. Hold <kbd>Shift</kbd> and drag to select text instead.
- **Cursor.** The cursor takes the shape the program chooses, such as a bar in Neovim's insert mode.

## Panes, tabs and splits

A tab tiles up to four panes. Split a pane to add one beside it or below it. Closing a pane closes up the space it left. A new pane starts in the directory the pane you split from was last in.

Click the pencil on the current tab to rename it. You can also double-click a tab or press **F2** while it has focus. To rename a workspace, click its name in the navigator. To rename a pane, click its name in the header. **Enter** saves and **Esc** cancels. Names are shared with every client and survive restarts. Scripts keep using the ids.

Click the **×** on the current tab to close it. Review the shell count and any listed agents or commands, then choose **Close tab** to end all its shells. **Cancel** or **Esc** keeps them running. The last tab has no close button.

## Quick switcher

Press <kbd>Cmd</kbd>+<kbd>P</kbd> on a Mac, or <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> on Linux and Windows. The switcher lists panes that need you first, then every other pane. Type any words to filter, for example `api claude`, then press **Enter** to show that pane.

![The quick switcher listing the infra pane under Needs you, above the other panes](../img/switcher.png)

## Pane states and border colors

Each pane's border, its header line, its navigator dot and Chat's accent show the pane's state:

- **Free** (green): at a prompt, or running an agent that has not reported yet. Its header says "no status".
- **Busy** (yellow): a command is running, or an agent is working. The pane stays busy when Claude replies with work still running in the background.
- **Done** (purple): for four seconds after a command succeeds, or until an agent that reported `done` reports again.
- **Needs you** (red): an open question, a failed command you have not looked at, or an agent that reported `blocked`.

A question from a script or agent appears above its pane with a button for each choice. Clicking one types that choice's keys into the pane, once.

![A question above the infra pane asking to apply a migration to staging, with Yes and No buttons](../img/ask.png)

To change the colors, open **Settings**, then **Border colors**. A profile sets one color for the navigator, one for History, and four colors (free, busy, done, needs you) for each pane position, so side-by-side panes can be told apart. Create, rename and switch profiles there, then **Save**.

## Look

Open **Settings**, then **Look**, to change terminal colors, the font, and the zsh prompt. Nothing outside ptyra changes: iTerm, `~/.zshrc`, and `~/.p10k.zsh` stay as they are. With nothing chosen, panes look as they did before.

**Colors.** Pick Default (today's colors), Tokyo Night, Catppuccin Mocha, Dracula, Nord, Solarized Dark, or Solarized Light. Changing one color names the choice Custom. On a Mac, **Import from iTerm** copies the colors of iTerm's default profile into Custom when iTerm's settings exist. **Save** recolors every open pane, including text already on screen. Colors a program set as exact RGB do not change.

**Font.** The list is System plus the common monospaced fonts found on this computer, and Other for typing a name. Size is 9 to 32. Icons still come from the bundled symbols font. **Save** applies at once, and the pane's columns and rows follow the new size.

**Prompt.** Applies to zsh panes opened after **Save**. Open panes keep theirs. The default stays My shell's own. Simple is the chosen items and `❯` on one line. Two lines puts the items on one line and `❯` on the next. Time is when the prompt appeared. How long it took appears after a command of 3 seconds or more. The arrow is red after a failed command.

The preview uses the choices above and does not change any pane. If the server is older than this app, Settings still opens and the font still saves; colors and the prompt ask you to restart the server.

## Notifications

On a Mac, the Dock badge counts panes with an open question, a blocked agent, a failed command, or an unseen agent reply, including one with background work still running. A failure or reply stays on the badge until you look at that pane. Open questions and blocked agents still count after you look. If the window is inactive, the Dock icon also bounces once. The badge needs no permission. On Linux and Windows it posts a desktop notification and marks the window as needing attention. For notification banners on a Mac, open **System Settings**, then **Notifications**, then **ptyra**, turn on **Allow notifications**, and reopen ptyra. A pane you are already looking at stays quiet. Notifications come from questions, failed commands, and agents that report `blocked`, `background` or `done`.

## Worktree per pane

Inside a Git repository, choose **Pane** > **Split right in worktree** or **Split down in worktree** and type a branch name. ptyra uses the branch if it exists and creates it from `HEAD` if not. The checkout goes beside your repository, in `<repo>.worktrees/<branch>`, and the new pane opens there.

Use this to let two agents work on the same repository without touching each other's files. Closing the pane leaves the checkout and the branch in place. Remove them with `git worktree remove` when you are done.

## GitHub from a pane

Install the `github` extension from the Extensions page and sign in with `gh auth login`. Each pane on this computer then has a **GitHub** button in its header. It opens that pane's branch:

- **Create a pull request.** Check the title, description and base branch, then press **Push and create**. ptyra pushes your commits, never by force, and opens the pull request. Uncommitted changes stay where they are.
- **Merge.** When the checks have passed and GitHub says it is ready, pick how to merge and press **Merge**. ptyra merges only the commit it showed you, and leaves the branch in place.
- **Send failed checks to an agent.** Press **Show what failed** to read the end of each failed GitHub Actions log, then **Add to Chat** or **Add to** an agent on screen. You press Enter.
- **Start from an issue.** Under **Issues**, choose one to open a new worktree pane on its own branch, started from the latest default branch. The issue's text waits in that pane's Chat box, unsent. This one needs room for another pane in the tab.

Only you can press these. An agent in a pane cannot use them through ptyra, though it can still run `gh` itself. Pull requests from a fork are not supported yet: open those on github.com.

## Copy an agent's reply

You do not have to select a long answer by hand. There are two copy buttons:

- **In a pane's header**, the copy icon copies the agent's latest finished reply. It appears once the agent has replied.
- **In Chat**, the copy icon under each model reply copies that reply.

You get the reply as the agent wrote it, in Markdown, without the terminal's line breaks. The button shows **Copied**, or **Copy failed** if it could not.

The header button works with Claude Code, Codex, and Grok with [its hooks installed](agents.html#grok). If you saved Grok's hooks from an earlier build, save them again.

ptyra keeps only the latest reply of each pane, in memory and never in a file. A newer reply replaces it, and it is gone when the agent exits or the pane or server closes. A reply over 200,000 characters is not kept, so the button does not appear.

## Chat

Chat follows the active pane. Pick a destination from the menu at the top of the panel:

- **Terminal** types your text into the pane and presses Enter. Pasted images and attached files are saved, and their paths are typed into the pane.
- **A subscription** (Claude Code, ChatGPT · Codex, or Grok) asks that CLI directly and shows the reply in Chat.
- **A provider** you added in Settings (any OpenAI-compatible API) shows its reply in Chat.

<kbd>Enter</kbd> sends, <kbd>Shift</kbd>+<kbd>Enter</kbd> adds a line, and the stop button cancels a reply.

On a Mac, turn on Dictation in **System Settings > Keyboard**, then click **Speak** beside Attach. Your words appear in the message box and stay there until you press **Send** or Enter.

**Models share the pane's conversation.** When you switch from one model to another, the next message carries the pane's earlier Chat messages, about the newest 32,000 characters. The header shows how many are in context. Messages you sent to the terminal stay out. Shell output is never sent to a model unless you select it and add it yourself, and replies never reach the terminal.

### Ask about something on screen

Drag over text in a pane. When you release the mouse, a small popup offers:

- **Copy** copies the text. Nothing is copied until you press it, or <kbd>Cmd</kbd>+<kbd>C</kbd> on a Mac or <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> elsewhere.
- **Add to Chat** opens Chat and puts the text in the message box, ready for your question. Nothing is sent until you press Enter. If Chat was set to Terminal and no agent runs in that pane, pick who to ask first.
- **Add to claude**, or whichever agent is on screen, pastes the text into that agent's own prompt and moves the keyboard there. You press Enter.

<kbd>Esc</kbd> closes the popup. The browser terminal has the same popup on a computer. A phone does not.

### Reuse a past command

Type two or more characters at a prompt and a small menu lists past commands that match, from all your open panes.

- Press <kbd>↓</kbd> to choose one, then <kbd>Tab</kbd> or <kbd>Enter</kbd> to put it on the prompt. A click does the same. It never runs until you press <kbd>Enter</kbd> on the prompt.
- Keep typing to ignore it. <kbd>Enter</kbd> runs exactly what you typed, <kbd>Tab</kbd> completes and <kbd>↑</kbd> goes to your shell's history, as before.
- Press <kbd>Esc</kbd> to close it for this command.

The menu uses the commands ptyra ran, not your shell's history file. Start a command with a space to keep it out of the menu. A phone does not show it.

### Sign in to a subscription

Choose **Providers** at the top of Chat, select Claude Code, Codex or Grok, and choose **Sign in and open**. Finish the provider's sign-in in the new tab. The official CLI must be installed and on your shell's PATH. After that, pick it under **Subscriptions** in Chat.

### Add an API provider

Open **Settings**, then **AI providers**, and enter a name, a base URL and comma-separated model ids. ptyra calls `<base URL>/chat/completions`, over HTTPS or a local HTTP address. The key goes in the macOS Keychain (Secret Service on Linux, Credential Manager on Windows), never in a settings file. Choose **Forget key** to delete it.

Chat history is kept per pane in `chat.sqlite`, readable only by you.

## Panels

Open **Settings**, then **Panels**, to put Navigator, Chat and History on the left, right or bottom, or hide one. Drag a panel's inner edge to resize it. The left, right and bottom buttons in the toolbar show or hide whatever is there.

## Updates

A few seconds after the desktop app opens, it checks GitHub once for a newer release. The check sends nothing about you, your computer's name or your panes. In **Settings > Updates**, you can see the app and server versions, turn off **Check for updates when ptyra opens**, or choose **Check now**. If GitHub is unreachable, only a manual check shows the error.

The question shows the new version, release notes, shell count and running agents and commands. **Later** leaves everything running and asks again next time. On macOS and AppImage, **Install** downloads and verifies the signed update, replaces the app and restarts the server and app. On Windows and Debian packages, **Download** opens the release page for a manual install.

Restarting the server ends every shell and the programs in it. Save your work first. Panes reopen in their directories and supported agents offer to resume. If a manual install left an older compatible server running on macOS or Linux, ptyra asks whether to restart it. Choose **Later** to keep it running.

## Restarts and resuming agents

When you quit while an agent or a command is running, ptyra asks what to do. **Keep running** closes the app and leaves every shell working. **Stop everything** also stops the server, which ends every program in your panes. **Cancel** stays in the app. With nothing running, the app quits and leaves the server on. Pressing Cmd+Q again while the question is open quits and keeps everything running. Quitting from the Dock, or shutting down your Mac, does not ask. On Windows, closing the app never asks and leaves the server running.

When the server itself stops cleanly, for example when you restart your Mac, it saves each open pane's directory, shell and recent screen text. The next start opens a fresh shell in each pane, with the saved text above it. Saved text is never typed into the shell. A crash or force quit can lose output since the last clean stop.

If an agent reported its state in a pane during the week before shutdown, that pane offers **Resume** or **Skip** at its first prompt. Resume asks Claude Code, Codex, Grok or OpenCode to continue its latest session in that directory. Typing anything dismisses the offer.

## Use ptyra from your phone

There are two ways. To message your agents from a chat app, set up [Telegram](telegram.html) or [Slack](slack.html). To see and type in the panes themselves, use the browser terminal described here.

You can open the same panes in a browser on another device on your [Tailscale](https://tailscale.com) network. Install the **browser** extension from the [Extensions page](extensions.html), then run this in a terminal outside ptyra:

```sh
ptyra extension run browser -- --tailnet
```

In a source checkout, build and install the extension first:

```sh
npm --prefix web ci
npm --prefix web run build
cargo build --manifest-path extensions/browser/Cargo.toml
ptyra extension install --from extensions/browser
```

Open the whole printed link on your phone. The link carries a private key that grants shell access, so do not share it. Each launch makes a new key. Press <kbd>Ctrl</kbd>+<kbd>C</kbd> in the launcher to stop access. The shells keep running.

Without `--tailnet`, or when you choose **Open** on the Extensions page, the link works only on the computer running ptyra. On a narrow screen, use the Navigator button to switch panes, tap a question to answer it, and tap the terminal to type.

<p class="pair"><img src="../img/phone-navigator.png" alt="ptyra on a phone, listing a question under Needs you" loading="lazy"><img src="../img/phone.png" alt="ptyra on a phone, showing the question with Yes and No buttons" loading="lazy"></p>
