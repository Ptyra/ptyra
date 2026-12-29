# Telegram for Ptyra

Message the agents in your open panes from one private Telegram chat, get their replies, and answer Claude Code's permission questions. Chat never starts a pane and never reaches a shell.

Install **telegram** from Extensions. For an unreleased build, run the following from the repository root in a terminal outside Ptyra.

```sh
ptyra extension install --from extensions/telegram
```

## Setup

1. In Telegram, talk to BotFather and create a bot. Copy the token.
2. On the Extensions page, paste the token. It goes in the Keychain or Secret Service as `dev.ptyra.telegram`, never in a file or the log.
3. Ptyra shows a one-time code. Send that code to the bot from your own Telegram account. The code works once and expires after 10 minutes. Everyone else is ignored without a reply.
4. Turn on each pane from its header. Every pane starts off. A restart keeps the choice, and a new pane never inherits it.

Replies and commands from a pane that is on pass through Telegram. They can contain code or secrets, and bot chats are not end-to-end encrypted. Whoever controls that Telegram account controls the panes that are on. Two-step verification on the Telegram account is worth turning on.

A single Stop chat access button turns every pane off at once.

## Chat

A message names its pane once, by title or id. A reply to a pane's message goes to that pane. A message with neither is not sent anywhere, and the bot asks which pane. Two panes with one title: the bot lists them with their ids and sends nothing.

`/panes`, `/cancel` (drops a held message), `/mute` and `/unmute`.

When the agent is busy, has a question open, or you are typing in the pane, the bot holds the message and sends it once the pane is ready. One message is held per pane, and a newer one replaces it. A held message is dropped after 12 hours, when the pane closes, when its agent exits, or when the server restarts.

Claude Code's permission questions get Yes and No. Codex shows nothing in the pane while its hook runs, and Grok has no hook that answers, so their questions are alerts without buttons. A question too long to show whole has no Yes button: answer it in ptyra.

Codex asks you to trust changed hooks once more after this extension's hooks are added.

These are the `telegram.*` methods in `extension.json`. All are `view_methods`, so the server forwards them only from a person's view, never from a program in a pane.
