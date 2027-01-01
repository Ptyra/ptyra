# FAQ

> Answers about privacy, supported platforms, how ptyra compares to tmux, and fixes for common problems.

## What is ptyra?

ptyra is a local terminal for running coding agents side by side. Claude Code, Codex, Grok, OpenCode and plain shells run in panes, and each pane's border shows whether it is free, busy, done, or needs you. A background server owns the shells, so they keep running when you close the window. ptyra is free and open source under the MIT License.

## Which platforms does ptyra run on?

macOS on Apple silicon and Intel. Linux builds for x86_64 and ARM64 are in testing. See [installation instructions](./#install-on-linux). The [Windows 11 build](./#windows-11-with-wsl2) uses WSL2 and is in testing.

## Does ptyra send my terminal output to an AI model?

Not unless you choose to. Shell output is never sent to a model on its own. You can select text in a pane and press **Add to Chat**, which puts it in your message for you to send. Chat sends only the messages in Chat, and, when you switch models, the pane's earlier Chat messages. Text you sent to the terminal from Chat stays out of that context too. A model's reply is shown in Chat and never typed into a pane.

The agents you run in panes talk to their own providers, as they do in any terminal.

## Can I message my agents from my phone?

Yes, from a private [Telegram](telegram.html) or [Slack](slack.html) chat. You can give a waiting agent its next task, read its reply, and answer Claude Code's permission questions. Every pane starts off, only your own account is answered, and a message can never reach a shell prompt. Replies from the panes you turn on pass through Telegram or Slack. To see the panes themselves, use the [browser terminal](desktop-app.html#use-ptyra-from-your-phone).

## How do I change the colors, font or prompt?

Open **Settings**, then [**Look**](desktop-app.html#look). It changes panes inside ptyra only, and can import your iTerm colors on a Mac.

## Does ptyra have telemetry?

No usage data is sent anywhere. The app checks GitHub for a newer release when it opens, which you can [turn off](desktop-app.html#updates). If you install the telemetry extension and set an account label, you can opt in with `telemetry.opt`. Even then, ptyra only appends `submit` and `ask` lines, with no command text or output, to a `telemetry.jsonl` file in your state directory. Nothing is uploaded.

## Where are my API keys stored?

Provider keys you add in Settings go in the macOS Keychain, Secret Service on Linux, or Windows Credential Manager. They are never written to a settings file, and never passed on a command line.

## How is ptyra different from tmux?

Both keep shells running after you disconnect and both split panes. ptyra adds what tmux cannot see: each command as a searchable block with its exit code, pane states reported by the agents themselves, questions only a person can answer, a worktree per pane, Chat beside each pane, and an API for scripts and agents. ptyra does not try to replace tmux's scripting language or its keybinding system.

## Can ptyra stop risky agent commands?

[Guardrails](agents.html#guardrails) can block or ask before risky shell commands from Claude Code, Codex and Grok. They catch mistakes, not an agent trying to get around them. Coming in the next release.

## Can an agent approve its own permission prompts through ptyra?

No. A question opened with `ask.open` can only be answered by a person clicking a choice in a view. `ask.answer` on the control socket always fails. Processes running inside ptyra panes cannot attach a view either, even with the view secret, so an agent in a pane cannot reach the answer button.

## macOS says ptyra cannot be opened

The app is signed but not notarized by Apple yet. Open **System Settings**, then **Privacy & Security**, scroll to the message about ptyra, and choose **Open Anyway**. You only need to do this once.

## A pane's agent shows unknown

That agent has not sent a report. Claude Code and Codex connect by themselves when you type `claude` or `codex` in a pane, and Codex sends its first report with your first prompt. Other agents need their hooks: see [Agent setup](agents.html). ptyra never guesses an agent's state from the screen, so `unknown` means exactly that, and it is never treated as idle.

## My script gets Busy

`block.run` refuses when the pane cannot take a command:

- An earlier `block.run` still holds the input lease. Call `input.release` with the pane id.
- A question is open in that pane. A person has to answer it first.
- A command is still running, or a full-screen program like vim owns the screen.
- The pane's shell has not shown its first prompt yet. Wait with `pane.wait_for` and `"until": "prompt"`.
- The script is targeting its own pane. Run commands in a different pane.

## ptyra attach says it cannot attach

Views refuse to attach from inside a ptyra pane, or from any process the server started, so that agents cannot answer questions. Run `ptyra attach` or `ptyra window` from a terminal outside ptyra.

## Do I have to change my shell config?

No. ptyra adds shell integration for zsh, bash, fish, nushell and elvish when it starts the shell, through the shell's arguments and environment only. It never edits your rc files, local or remote.

## Where does ptyra keep its data?

The desktop app keeps everything in `~/Library/Application Support/ptyra/` on a Mac and `~/.local/state/ptyra/` on Linux: the command index, layout, Chat history, border colors and logs. A server you start yourself uses `PTYRA_STATE`, which defaults to a new `/tmp/ptyra-<pid>.state` directory each time. See [Where state goes](terminal.html#where-state-goes).

## Is ptyra free?

Yes. ptyra is open source under the [MIT License](https://github.com/Ptyra/ptyra/blob/main/LICENSE). Subscriptions and API providers you connect in Chat bill you directly.
