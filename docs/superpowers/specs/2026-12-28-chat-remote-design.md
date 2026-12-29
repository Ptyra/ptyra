# Talk to your agents from Telegram and Slack

Date: 2026-12-28. Status: approved by the user on 2026-12-28. M65 (Telegram), then M66 (Slack).

## Why

The user runs several agent sessions in ptyra and leaves the computer. When a session is idle or done, they want to give it its next task from their phone. When it asks a question, they want to answer it. Developers at companies already talk to agents in Slack, but those agents mostly run in the cloud. This reaches the sessions already open on their own machine.

## Goals

- One private chat for every pane, whether it runs Claude Code, Codex or Grok.
- Message an open session and get its final reply back.
- Answer a permission question with Yes or No, where the agent supports it.
- The pane stays the one true conversation. Back at the desk, everything is there.

## Not in the first version

- Starting new sessions, panes or worktrees from chat.
- Anyone but the user. No shared channels, no teammates.
- Running shell commands from chat. This one is permanent, not just later.
- Panes on a remote host over ssh. They show status only.
- Files, images, voice, and live screen output.

It has failed if a message can land in a shell, reach the wrong pane, or come from someone else.

## What the user sees

    You:    /panes
    ptyra:  IBAI: claude, done / wholerun: claude, idle / shrunk: codex, working
    You:    IBAI: now add tests for the gateway
    ptyra:  Sent to claude in IBAI.
    ptyra:  IBAI is done. "Added 14 tests, all pass. One gap: ..."
    You:    (reply to that message) fix the gap too
    ptyra:  IBAI asks to run: git push origin main   [Yes] [No]

- A message names its pane once, by title or id. A reply to a pane's message goes to that pane. A message with neither is not sent anywhere, and the bot asks which pane.
- Two panes with one title: the bot lists them with their ids and sends nothing.
- `/panes`, `/cancel` (drops a held message), `/mute` and `/unmute`.
- In ptyra, a pane that is turned on shows a phone mark in its header, and shows when a message came from chat.

## Turning it on

1. Install the Telegram extension on the Extensions page and paste the token from Telegram's BotFather. The token goes in the Keychain or Secret Service, never in a file or the log.
2. ptyra shows a one-time code. The user sends it to the bot, which locks the bot to that one Telegram account. The code works once and expires after 10 minutes. Everyone else is ignored without a reply.
3. Turn on each pane from its header. Every pane starts off. A restart keeps the choice, and a new pane never inherits it.

A single "Stop chat access" button turns every pane off at once.

## Approaches

- **A. Message the open session (chosen by the user, 2026-12-28).** The server types the message into the agent in the pane, and the agent's hooks send back its reply. Works for all three agents and keeps one conversation. Costs a new, narrow permission in the server.
- **B. Resume the conversation in a second process.** Little server work, but the pane does not show the new messages, and two copies can edit the same files.
- **C. Claude Code's channels.** Least work, but Claude only, a preview, and custom channels need a development flag.

## How it works

Three parts. Only the first changes the core.

**1. The server** gets two things.

- `agent.send { pane, text }` types a message into a pane's agent. Only an enabled extension whose manifest asks for `agent_send` may call it, on its own fd 3 connection. A program in a pane gets `Rejected`.
- `agent.event { token, kind, body }` lets an agent's hook hand over its final reply or its permission question. `token` is the pane's `PTYRA_REPORT`, so a hook can speak only for its own pane. The server keeps the body in memory, passes it only to such an extension and only for a pane that is on, and never logs it.

Turning a pane on or off is a view method (M38), so only a person at a ptyra window can do it.

**2. A shared core** in Rust holds pairing, pane matching, held messages, splitting of long text, and the wording. It knows nothing about Telegram or Slack.

**3. The Telegram extension** is that core plus Telegram's bot API by long polling. **Slack** follows with Socket Mode. Neither opens a port.

### When a message is typed

`agent.send` writes only when all of these hold. Otherwise it writes nothing and says why.

- The pane is on, and is local.
- Its agent last reported `idle` or `done`, and its command is still running. At a shell prompt there is no agent, so nothing is sent.
- Nobody else holds the input lease, no ask is open, and the terminal is not hiding input.
- The person has typed nothing in the pane since their last Enter, so a half-written prompt is never mixed with the message or submitted. Keys that answer an open question do not count.
- The text does not start with `!` or `/`. Claude Code and Codex run `!` lines as shell commands, and `/` lines are the agent's own commands, which can end the session. (Added while planning.)

The text is written as one bracketed paste and then Enter. Control characters other than newline and tab are removed first, so text cannot end the paste early. The limit is 8,000 characters.

When the agent is busy, has a question open, or the person is typing, the extension holds the message, says so in chat, and sends it once the pane is ready. One message is held per pane, and a newer one replaces it, which the bot says. A held message is dropped after 12 hours, when the pane closes, when its agent exits, or when the server restarts, and the bot says so.

### Replies and questions

- **Reply.** Claude Code and Codex give the final message to their `Stop` hook as `last_assistant_message`, and Grok as `lastAssistantMessage`. Long replies are split, up to 12,000 characters, then cut with a note.
- **Question.** While a pane is on, the `PermissionRequest` hook of Claude Code sends the tool and its command, and waits for a decision for up to 10 minutes. Codex's sends the same but does not wait, so its question is an alert without buttons. The whole command is shown. One too long to show whole gets no Yes button. Yes allows that one call and never adds a rule.
- An answer belongs to one question. A tap on an old one does nothing and says it is closed.
- Grok has no hook that answers, so it sends an alert only. The same goes for any question that is not a permission, such as a choice between options.
- With the pane off, or the server gone, hooks do exactly what they do today and add no wait.

Tested on 2026-12-28 with Claude Code 2.1.358 and a fake model: the question appeared in the pane at once while the hook waited, the hook's answer closed it, an answer typed in the pane won at once, and both hooks received the command and the final reply. Codex 0.180.0, tested the same way, accepts a hook's answer but shows nothing in the pane until the hook returns. Waiting would hide the question from a person at the desk, so Codex gets alerts only.

## Safety

- Telegram bot chats are not end-to-end encrypted. Replies and commands can hold code and secrets, and they pass through Telegram or Slack. Setup says so plainly, and each pane is off until the user accepts that.
- Whoever controls the user's Telegram or Slack account controls the panes that are on. Setup suggests two-step verification.
- A stolen bot token lets someone read messages meant for the bot and write as the bot. It does not let them write as the user.
- As today (M39), a program running as the same user outside ptyra's panes is not fully shut out. This does not change that.
- Chat content is not written to ptyra's logs. Text typed into a pane reaches `pty_in` like any other typing, marked `chat`.
- PRD principle 2 changes from "only a human view can answer" to "only a human view, or the user's own paired chat on a pane they turned on".

## Done when

- A real Telegram chat messages an idle Claude Code, Codex and Grok, and each reply comes back.
- Yes and No from chat answer a real Claude Code permission question, and the pane agrees.
- Each of these writes nothing: an unpaired account, a pane that is off, a shell prompt, a half-typed prompt, a busy agent, a hidden-input prompt, and a program in a pane calling `agent.send`.
- Text holding escape sequences or an end-of-paste marker arrives as plain text and submits once.
- A restart keeps the pairing and which panes are on, and drops held messages with a note.

## My calls, for the user to check

- Telegram first, Slack as its own milestone after it.
- One held message per pane, 12 hours, and the size limits above.
- The person's keyboard always wins over chat.
- `background` (Claude still has work running) counts as busy.

## Left to the builder

Names of internal types, the exact wording of messages, the layout of the setup dialog, and how the shared core is packaged.
