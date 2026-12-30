# Chat from Telegram

> Message the agents in your open panes from one private Telegram chat, get their replies, and answer Claude Code's permission questions.

You leave the computer and an agent finishes. From your phone you can give it the next task, read its reply, and allow or refuse a command. The message goes to the agent already running in the pane, so everything is there when you are back.

Your computer must be on, awake and online, with ptyra's server running.

This is not in the 0.1.6 download. It comes with the next release, or you can [build from source](./#build-from-source) now.

## Set it up

1. In Telegram, message **@BotFather**, send `/newbot`, and copy the token it gives you.
2. In ptyra, open **Extensions**, install `telegram`, and press **Set up**. Paste the token and press **Connect**.
3. ptyra shows a six-digit code. Send it to your new bot from your own Telegram account. The code works once and expires after 10 minutes. From then on the bot answers only that account.
4. In the header of each pane you want to reach, press the phone button so it says **On**. Every pane starts off, and a new pane starts off too. If you also [connected Slack](slack.html), the button opens a list instead: pick **Telegram**.

## Use it

```text
You:    /panes
ptyra:  api (p3): claude, done
You:    api: now add tests for the gateway
ptyra:  Sent to claude in api.
ptyra:  api is done. "Added 14 tests, all pass."
```

Start a message with the pane's title or id and a colon, or reply to one of that pane's messages. A message that names no pane is not sent anywhere: the bot asks which one.

| Command | What it does |
| --- | --- |
| `/panes` | Lists the panes that use this chat |
| `/cancel` | Drops the messages that are waiting |
| `/mute`, `/unmute` | Stops and restarts replies, questions and alerts |

If the agent is busy, has a question open, or you are typing in the pane, the message waits and is sent when the pane is ready. One message waits per pane, and a newer one replaces it. A waiting message is dropped after 12 hours, when the pane closes, when its agent exits, when you turn chat off, or when ptyra restarts, and the bot tells you.

## Questions

| Agent | Reply | Permission question |
| --- | --- | --- |
| Claude Code | Yes | **Yes** and **No** buttons |
| Codex | Yes | An alert. Answer it in ptyra. |
| Grok | Yes, with [its hooks installed](agents.html#grok) | An alert. Answer it in ptyra. |

Yes allows that one command and nothing after it. The question also stays open in the pane, and the first answer counts, wherever it comes from. After 10 minutes only the pane can answer. A question too long to show whole has no buttons.

If you saved Grok's hooks before this version, save them again. Codex asks you once more to trust its hooks.

## What it cannot do

- Start a pane or run a shell command. Messages reach an agent, never a shell prompt.
- Send messages that start with `/` or `!`, which agents run as their own commands. The limit is 8,000 characters.
- Reach a pane on another host over ssh.
- Let anyone else in. Groups, channels and forwarded messages are ignored.

## Privacy and safety

Telegram bot chats are not end-to-end encrypted. Replies and commands from the panes you turned on pass through Telegram, and they can contain code or secrets.

Whoever controls your Telegram account controls those panes, so turn on two-step verification in Telegram. If you lose your phone, press **Stop chat access** in the Telegram dialog, which turns every pane off in every chat, or **Forget**, which disconnects the bot and turns its panes off. Turning a pane off also drops any reply from it that was still waiting to be sent.

The bot token is kept in the Keychain on a Mac and in the Secret Service on Linux. ptyra does not write replies or questions to its logs.
