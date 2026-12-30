# Chat from Slack

> Message the agents in your open panes from a private Slack chat, in one or more workspaces, beside Telegram.

This does in Slack what [chat from your phone](telegram.html) does in Telegram: give a waiting agent its next task, read its reply, and allow or refuse Claude Code's commands. Each pane talks to one chat that you pick, so work can stay in your work Slack and personal projects in your own.

Your computer must be on, awake and online, with ptyra's server running.

This is not in the 0.1.6 download. It comes with the next release, or you can [build from source](./#build-from-source) now.

## Set it up

Do this once for each workspace.

1. In ptyra, open **Extensions**, install `slack`, and press **Set up**.
2. Open the link. Slack shows the app already filled in. Pick the workspace, create the app, and install it. A company workspace may ask an admin first.
3. In Slack, under **Basic Information**, make an app-level token with the `connections:write` scope. It starts with `xapp-`.
4. Under **OAuth & Permissions**, copy the bot token. It starts with `xoxb-`.
5. Paste both tokens in ptyra and press **Connect**.
6. ptyra shows a six-digit code. Send it to the ptyra app in Slack as a direct message. The code works once and expires after 10 minutes. From then on the app answers only you.

Then press the phone button in a pane's header and pick the chat. Every pane starts off.

## Use it

```text
You:    panes
ptyra:  gateway (p3): claude, done
You:    gateway: now add tests
ptyra:  Sent to claude in gateway.
ptyra:  gateway is done. "Added 14 tests, all pass."
```

Start a message with the pane's title or id and a colon, or reply in the thread of one of that pane's messages. Replies to something you sent in a thread stay in that thread.

| Message | What it does |
| --- | --- |
| `panes` | Lists the panes that use this chat |
| `cancel` | Drops the messages that are waiting |
| `mute`, `unmute` | Stops and restarts replies, questions and alerts |

These have no `/`, because Slack keeps `/` for its own commands.

Waiting messages, questions and limits work [as they do in Telegram](telegram.html#use-it). If the connection drops, ptyra reads what you sent in the meantime when it is back. It does not type anything older than 5 minutes, and tells you how many it skipped.

## A chat for each pane

A pane has one chat at a time. Another chat cannot message it, does not list it, and answers "No pane called gateway here." if you name it. If you change a pane's chat, any reply, question or message still waiting is dropped, not sent to the new chat.

## Privacy and safety

Replies and commands from the panes you pick pass through Slack, and they can contain code or secrets. The owners of a workspace may be able to read or export its direct messages. Check your employer's rules before you use a work workspace.

Phone notifications name the pane and say what happened, such as "gateway is done." They leave out what the agent wrote.

Whoever controls your Slack account controls those panes. If you lose your phone, press **Stop chat access**, which turns every pane off in every chat, or **Forget**, which disconnects one workspace and turns its panes off. To remove the app from Slack as well, delete it at [api.slack.com/apps](https://api.slack.com/apps).

Both tokens are kept in the Keychain on a Mac and in the Secret Service on Linux. ptyra does not write replies or questions to its logs.
