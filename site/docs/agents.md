# Agent setup

> Connect Claude Code, Codex, OpenCode or Grok so each pane shows when its agent is working, done, or waiting on you.

ptyra does not read an agent's screen to guess what it is doing. Instead, the agent's own hooks report its state to the pane it runs in. Each setup below is a one-time paste. ptyra prints the configuration, and never writes into an agent's settings for you.

## How reports work

Every shell ptyra starts gets two environment variables: `PTYRA_REPORT`, a fresh random token for that pane, and `PTYRA_TTY`, the path of the pane's terminal. A hook writes a short escape sequence carrying the token to that terminal. The server takes the sequence out of the output before anything is drawn, checks the token, and sets the pane's agent state. A report with a wrong token changes nothing.

| State | Pane shows | Sent when |
|---|---|---|
| `working` | Busy | The agent got a prompt or is using a tool |
| `blocked` | Needs you | The agent is asking for permission or input |
| `done` | Done | The agent finished its turn |
| `idle` | Free | The agent is waiting with nothing to do |
| `clear` | No agent | The agent's session ended |

The agent state also clears when the shell shows its next prompt, or when the pane's process exits. An agent that never reports shows as `unknown`, which is never treated as idle.

## Claude Code

Print the hook configuration:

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
            "command": "printf '\\033]7701;%s;claude;done\\007' \"$PTYRA_REPORT\" > \"${PTYRA_TTY:-/dev/tty}\" 2>/dev/null || true"
          }
        ]
      }
    ]
  }
}
```

Claude Code then reports `working` when you submit a prompt and around each tool call, `blocked` when it asks permission, `done` when it stops, and `clear` when the session ends. The hooks are plain `printf` lines, so they need no `ptyra` binary and also work over ssh. Outside ptyra, `PTYRA_REPORT` is empty and nothing is reported.

## Codex

```sh
ptyra hooks codex
```

This prints two parts. Paste the first, a `hooks` object, into Codex's `hooks.json` at user or project level. Paste the second, a `notify` line, at the top level of `~/.codex/config.toml`:

```toml
notify = ["sh", "-c", "printf '\\033]7701;%s;codex;done\\007' \"$PTYRA_REPORT\" > \"${PTYRA_TTY:-/dev/tty}\" 2>/dev/null || true"]
```

Codex runs `notify` when a turn completes, so the pane shows **Done** even without the hooks file.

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

## Grok and other agents

Any agent with hooks can report with the `ptyra report` command:

```sh
ptyra report grok working
ptyra report grok done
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
