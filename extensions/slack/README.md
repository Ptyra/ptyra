# Slack for Ptyra

Message the agents in your open panes from a private Slack chat, get their replies, and answer Claude Code's permission questions. Chat never starts a pane and never reaches a shell. Several workspaces can be connected at once, and each pane talks to one chat.

Install **slack** from Extensions. For an unreleased build, run the following from the repository root in a terminal outside Ptyra.

```sh
ptyra extension install --from extensions/slack
```

## Setup

1. Open Slack from the pane header or the Extensions page and press the create-app link. Pick the workspace, create the app and install it.
2. Make an app-level token with the `connections:write` scope, and copy the bot token. Paste both. They go in the Keychain or Secret Service as `dev.ptyra.slack`, never in a file or the log.
3. Ptyra shows a one-time code. Send that code to the bot from your own Slack account. The code works once and expires after 10 minutes. Everyone else is ignored without a reply.
4. Turn on each pane from its header and pick that workspace. Every pane starts off.

Replies and commands from a pane that is on pass through Slack. They can contain code or secrets, and the workspace's owners may be able to read or export them. For a work account, check your employer's rules first.

Forget disconnects one workspace. Stop chat access turns every pane off.

## Chat

A message names its pane once, by title or id. A reply in a pane message's thread goes to that pane. A message with neither is not sent anywhere, and the bot asks which pane.

`panes`, `cancel` (drops a held message), `mute` and `unmute`.

These are the `slack.*` methods in `extension.json`. All are `view_methods`, so the server forwards them only from a person's view, never from a program in a pane.
