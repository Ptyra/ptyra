# Guardrails (M68) - design

Date: 2027-01-01. Asked for by the user, who chose approach A and the four defaults. Not built. PRD needs its amendment before the first check.

## Why

An agent in a pane can erase a disk, delete files outside its project, force push, or throw away uncommitted work if its own settings let it. That matters most when it runs with permission prompts skipped. ptyra already hears about each tool call before it runs, but only reports `working`. Guardrails use that moment to stop a mistake.

## Goals

- One set of rules for Claude Code, Codex and Grok in local panes.
- The developer picks Block, Ask me or Allow for each rule.
- Works when the agent skips its own permission prompts.
- Never touches a command a person types.

## Non-goals

- Containing a determined agent. That needs a sandbox.
- Private files, and one pane running commands in another. Each is its own later design.
- Custom rules, and rules per project or per pane. Add them when someone needs one.

What would make it a failure: it stops ordinary work so often that people turn it off, or the page promises more safety than there is.

## Approaches

- **A. Check each command in the agent's hook before it runs. Chosen.** One set of rules, with the same meaning in every agent.
- B. Write each agent's own permission rules. Less code, but each agent matches differently, so one setting would behave three ways.
- C. Replace `rm` and `git` in panes. Could catch some scripts, but `/bin/rm` gets past it and it changes the person's own typing.

## What was tested first

2027-01-01, Claude Code 2.1.358, Codex 0.180.0, Grok 2.0.31, each run without a screen, with every prompt skipped, and told only to run `touch ran.txt`. A control run with no decision created the file in all three.

| Hook answer | Claude Code | Codex | Grok |
|---|---|---|---|
| deny | not run | not run | not run |
| ask | not run | **run anyway** | not run |

- Codex carries on when a hook answers `ask`, so ptyra must never send it one.
- Codex skips a hook the person has not trusted. Its first test ran with no hook at all, and nothing in its reply said so. The results above are from a run that trusted the hook.
- On screen, `ask` shows the agent's own question with ptyra's reason. No left the file uncreated and Yes created it, in both. Grok was run with prompts skipped. Claude Code was run in auto mode with `Bash` already allowed, because its screen for skipping prompts asks a person to accept responsibility first. Claude Code on screen with prompts skipped is left for the final check. Without a screen it refused.
- Grok's question also offers to always allow that command. That is the agent's own choice list, and ptyra still asks the next time.

## Rules

| Id | Settings label | Default | Matches |
|---|---|---|---|
| `disk` | Erase a disk | Block | `mkfs*`, `newfs*`, `diskutil` erase, partition and zero commands, `dd of=` or a redirect to a disk under `/dev` |
| `delete` | Delete files outside the project folder | Ask me | `rm`, `rmdir`, `unlink`, `shred`, and `find` with `-delete` or `-exec rm`, on a path outside the project, or on the project folder or its `.git` itself |
| `push` | Force push | Ask me | `git push` with `--force`, `-f`, `--force-with-lease`, `--mirror`, or a `+` refspec |
| `discard` | Throw away uncommitted work | Ask me | `git reset --hard`, `git clean -f`, `git checkout -f` or `checkout -- <path>`, `git restore` of the working tree, `git switch --discard-changes`, `git stash drop` and `clear` |

- The project folder is the git root of the folder the agent's call names, or that folder when there is no repository. The home folder and those above it are never a project.
- Temporary folders (`$TMPDIR`, `/tmp`, `/private/tmp`) count as inside, but not the temporary folder itself.
- Symlinks in a path's parent folders are resolved before comparing.
- A path ptyra cannot work out, such as `rm -rf $DIR`, counts as outside. It can work out `$HOME`, `$PWD`, `$TMPDIR`, `$(pwd)`, `$(mktemp -d)`, and a variable the same command set to something it can work out.
- A command is split at `;`, `&&`, `||`, `|`, `&` and new lines, outside quotes. Each part is checked, also inside `if`, loops, `{ }` and `( )`. A `cd` changes the folder for the parts after it, and one inside `( )` only until the closing bracket.
- `sudo`, `env`, `command`, `exec`, `nohup`, `nice`, `time`, `timeout`, `xargs`, `rtk`, leading assignments and a full path such as `/bin/rm` are looked through. So are `sh -c`, `bash -c`, `zsh -c`, `eval`, and git's own options such as `-C`.
- Text that is not run matches nothing: `echo "rm -rf /"`, a commit message that names a command, and the body of a heredoc being written to a file. A heredoc fed to a shell is checked. While this document was being written, another tool's guard refused to save it because of the `echo` example.
- When several rules match, the strictest setting wins: Block, then Ask me, then Allow.

## What happens

1. Each agent's `PreToolUse` hook for its shell tool also runs `ptyra hook <agent> guard`.
2. That program checks the command itself. The command never goes to the server, so it cannot be logged there, and a slow disk cannot hold up a pane.
3. Only when a rule matches, it asks the server for the settings with `guard.get`.
4. The hook prints the agent's answer, or nothing for `allow`. Nothing means no opinion: the agent's own permissions still apply, and ptyra never approves anything.

| Setting | Claude Code, Grok | Codex |
|---|---|---|
| Block | deny | deny |
| Ask me | ask | deny |
| Allow | nothing | nothing |

The reason names ptyra, the rule and where to change it, and tells the agent not to work around it: "ptyra blocked this: Force push. Ask the user to run it or change Settings, Guardrails. Do not try another way." For Codex on Ask me it adds that Codex cannot ask here.

An `ask` should appear as the agent's own question. In Claude Code that should turn the pane red and, where chat is on, send the question to the phone as today. The checks below prove it.

If the server is missing, slow (1 s) or returns an error, the hook prints nothing and the command runs. A ptyra problem never stops an agent.

Neither the command nor the decision is logged.

## Settings

Settings, Guardrails: four rows, each with Block, Ask me and Allow. Under them:

> These catch mistakes. They do not contain an agent: a command inside a script is not seen. Codex cannot ask, so Ask me blocks there. Codex has no guardrails until you trust ptyra's hooks. Grok needs its hooks saved again.

- `guard.get` reads the settings. `guard.set { client, token, guards }` changes them and needs a view's token, as `look.set` does, so a program in a pane gets `Rejected`.
- They are saved in `{PTYRA_STATE}/guards.json`, mode 0600. The server reads the file only when it starts. A change in the app applies to the next command, with no restart.
- A missing file means the defaults. A broken file or an unknown value means the default for that rule, never Allow.
- An agent running as the user can edit that file. The next server start would then use it. The docs say so.

## Gaps to state in the docs

- Scripts, `make` targets, and programs that delete files themselves.
- A command ptyra cannot read: over 64 KB, nested too deep, or with an unclosed quote. It runs, because most are long files being written.
- Panes started with `ssh`, whose hooks have no ptyra to ask.
- Claude Code or Codex started by another agent, or by full path, which gets no ptyra hooks.
- OpenCode.
- File edits and other tools. Only the shell tool is checked.

## Upgrading

Guardrails are on, with the defaults, after the update. Claude Code gets them in panes whose shell started after it. Codex asks the person to trust its changed hooks. Grok's hooks file must be saved again. The release notes say all three.

## Checks

- [ ] Each rule's matches and near misses, in a table of commands, including quoted text, heredocs, `cd`, `sudo`, `bash -c`, git options, symlinks and unknown paths.
- [ ] Real Claude Code, Codex and Grok with prompts skipped are stopped from a force push to a throwaway local repository, and the same push goes through on Allow.
- [ ] Ask me shows a question on screen in real Claude Code and Grok with prompts skipped. Yes runs that command and No does not. Claude Code's also reaches a paired chat.
- [ ] Codex never receives `ask`.
- [ ] A force push typed by a person in the same pane is not touched.
- [ ] A program in a pane cannot change a setting over the command bus. A change in the app applies to the next command.
- [ ] With the server stopped, or a broken reply, the command runs.
- [ ] No command text is in a log or state file because of a guardrail.
- [ ] The check adds under 50 ms to a command at p99 on the M35 reference machine.

If the on-screen question fails in an agent, Ask me blocks in that agent, as in Codex.

## Calls made in writing this

The user did not decide these: the exact matches, the temporary folder exception, an unknown path counting as outside, and the 50 ms limit.
