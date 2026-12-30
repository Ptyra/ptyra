# Agent setup

> Each pane shows when its agent is working, done, or waiting on you. Claude Code and Codex connect by themselves. OpenCode and Grok need a one-time setup.

ptyra does not read an agent's screen to guess what it is doing. Instead, the agent's own hooks report its state to the pane it runs in. ptyra connects Claude Code and Codex for you. The others are a one-time paste: ptyra prints the configuration, and never writes into an agent's settings.

If a pane's header says "no status" next to an agent's name, that agent has not reported anything yet. Until it does, ptyra cannot tell whether it is working or waiting for you, so the pane is drawn as Free. Codex reports for the first time when you send it a message.

## How reports work

Every shell ptyra starts gets two environment variables: `PTYRA_REPORT`, a fresh random token for that pane, and `PTYRA_TTY`, the path of the pane's terminal. A hook writes a short escape sequence carrying the token to that terminal. The server takes the sequence out of the output before anything is drawn, checks the token, and sets the pane's agent state. A report with a wrong token changes nothing.

| State | Pane shows | Sent when |
|---|---|---|
| `working` | Busy | The agent got a prompt or is using a tool |
| `background` | Busy | The agent replied while work it started is still running |
| `blocked` | Needs you | The agent is asking for permission or input |
| `done` | Done | The agent finished its turn |
| `idle` | Free | The agent is waiting with nothing to do |
| `clear` | No agent | The agent's session ended |

The agent state also clears when the shell shows its next prompt, or when the pane's process exits. An agent that never reports shows as `unknown`, which is never treated as idle.

## Claude Code

Type `claude` in a pane. There is nothing to set up. In zsh, bash, fish, nushell and elvish, and in the zsh or bash of an ssh pane, ptyra starts your own `claude` with its hooks added for that run, through Claude Code's `--settings` option. Your settings files are not changed, and your own hooks and `--settings` still apply. To start Claude Code without them, type `command claude`.

Paste the hooks yourself only when `claude` is started some other way, such as by a script, by its full path, or by a `claude` function of your own:

```sh
ptyra hooks claude
```

It prints a `hooks` object for Claude Code's settings. Merge it into `~/.claude/settings.json` for every project, or into `.claude/settings.json` in one repository. If the file already has a `hooks` key, add these entries next to yours. One entry looks like this:

```json
{
  "hooks": {
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "case \"$(cat)\" in *'\"background_tasks\":[{'*) printf '\\033]7701;%s;claude;background\\007' \"$PTYRA_REPORT\" > \"${PTYRA_TTY:-/dev/tty}\" 2>/dev/null || true ;; *) printf '\\033]7701;%s;claude;done\\007' \"$PTYRA_REPORT\" > \"${PTYRA_TTY:-/dev/tty}\" 2>/dev/null || true ;; esac"
          }
        ]
      }
    ]
  }
}
```

Claude Code reports `idle` when a session starts, `working` when you submit a prompt and around each tool call, `blocked` when it asks permission, and `clear` when the session ends. It does not report your answer, so ptyra drops `blocked` as soon as you answer. The pane turns busy and shows only the agent's name until the next report.

When Claude replies, it reports `background` if it lists unfinished tasks and `done` otherwise. A dev server left running keeps the pane busy, but you still get a notification for the reply if you are looking elsewhere. When a task ends, Claude starts another turn on its own. Scheduled prompts do not count as running tasks.

The hooks that report state use shell commands and `cat`, so they need no `ptyra` binary and also work over ssh. Outside ptyra, `PTYRA_REPORT` is empty and nothing is reported.

Two more hooks hand Claude's reply and its permission questions to ptyra. The reply is what the [copy button](desktop-app.html#copy-an-agents-reply) in the pane's header copies. ptyra keeps it in memory only. Replies and questions go to [Telegram](telegram.html) or [Slack](slack.html) only from a pane where you turned chat on.

## Codex

Type `codex` in a pane. ptyra starts your own `codex` with its hooks added for that run, through Codex's `-c` option, in the same shells as Claude Code. Your settings files are not changed, and your own hooks still run.

The first time, Codex says "Hooks need review" and asks whether you trust them. Choose **Review hooks** to read them, or **Trust all and continue**. Until you do, Codex reports nothing. It asks again only when a ptyra update changes the hooks. Codex sends nothing before your first prompt, so a new session says "no status" until then.

The pane shows **Needs you** when Codex asks permission or asks you a question, and keeps showing it when Codex ends its turn with the question still open.

With these hooks Codex runs in the pane by itself, not through its shared background server, which cannot tell panes apart. To start Codex without them, type `command codex`. If you start it another way, `ptyra hooks codex` prints a `hooks` object for `~/.codex/hooks.json`. Start Codex with `--no-daemon` in that case.

## OpenCode

OpenCode uses a plugin file. Save the printed plugin into your project:

```sh
mkdir -p .opencode/plugins
ptyra hooks opencode > .opencode/plugins/ptyra.js
```

The plugin calls `ptyra report`, so the `ptyra` command must be on your PATH. With the Mac app, link it first:

```sh
sudo ln -s /Applications/ptyra.app/Contents/MacOS/ptyra /usr/local/bin/ptyra
```

## Grok

Save the printed hooks as a file of their own, then restart Grok:

```sh
mkdir -p ~/.grok/hooks
ptyra hooks grok > ~/.grok/hooks/ptyra.json
```

The pane shows **Needs you** when Grok asks permission or asks you a question. If you turned on Grok's `shared_daemon` setting or use `--leader`, start Grok with `--no-leader`, because a shared process cannot tell panes apart.

## Other agents

Any agent with hooks can report with the `ptyra report` command:

```sh
ptyra report myagent working
ptyra report myagent done
```

The first word is the agent's name, the second its state. Outside a ptyra pane the command does nothing and exits 0, so a hook never fails because of it. A plain `printf` works too, with no binary needed:

```sh
printf '\033]7701;%s;myagent;blocked\007' "$PTYRA_REPORT" > "${PTYRA_TTY:-/dev/tty}"
```

## Check that it works

In any ptyra pane, report by hand:

```sh
ptyra report test blocked
```

The border turns red and the pane is listed under **Needs you** in the quick switcher. Press Enter at the prompt to clear it, since the next prompt resets the agent state.

## Resume after a restart

When the server restarts, a pane whose agent reported in the week before shutdown offers **Resume** or **Skip** at its first prompt. Resume runs the agent's own continue command in that directory:

| Agent | Command ptyra runs |
|---|---|
| Claude Code | `claude --continue` |
| Codex | `codex resume --last` |
| Grok | `grok --continue` |
| OpenCode | `opencode --continue` |

The agent picks its latest session in that directory, so two panes in one directory resume the same conversation. Starting an agent without hooks registers nothing, so there is nothing to resume.
