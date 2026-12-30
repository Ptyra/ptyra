# Talk to your agents from Slack, with a chat for each pane

Date: 2026-12-30. Status: approved by the user on 2026-12-30. M66. Builds on [the chat design](2026-12-28-chat-remote-design.md) (M65), whose rules for when a message is typed, replies, questions and safety all stay.

## Why

The user wants the same private chat in Slack, in a work workspace and a personal one, beside Telegram. With several chats, one on/off switch would send work code to a personal chat and personal projects to an employer's Slack. So each pane gets one chat.

## Goals

- Slack does what Telegram does: message an open session, get its reply, answer Claude Code's Yes or No.
- Several Slack workspaces and Telegram are connected at the same time.
- Each pane talks to exactly one chat, and no other chat can see or message it.

## Not in this version

- Anyone but the user, shared channels, or a bot that others can talk to.
- One pane in two chats.
- Everything M65 left out: shells, new sessions, ssh panes, files and images.

It has failed if a pane's text reaches a chat the user did not pick for it, or if any M65 promise breaks.

## What the user sees

**In ptyra.** The phone button opens a short list: Off, then each connected chat by name, such as `Telegram`, `Acme` and `Mike's Slack`. Slack names come from the workspace. The header shows the chosen name. With only one chat connected the button stays a plain on/off switch.

    p3  claude, done            [phone: Acme v]
                                  Off
                                  Telegram
                                * Acme (Slack)
                                  Mike's Slack (Slack)

**In Slack,** as a direct message with the user's own bot:

    You:    panes
    ptyra:  gateway (p3): claude, done
    You:    gateway: now add tests
    ptyra:  Sent to claude in gateway.
    ptyra:  gateway is done. "Added 14 tests, all pass."
    You:    (in that message's thread) fix the gap too
    ptyra:  gateway asks to run Bash: git push origin main   [Yes] [No]

- Commands are the bare words `panes`, `cancel`, `mute` and `unmute`, because Slack keeps `/` for its own commands.
- A reply in the thread of a pane's message goes to that pane. The bot answers in the thread it was asked in.
- `panes` lists only this chat's panes. Asking for any other pane gets "No pane called gateway here", so a workspace never learns the names of panes that belong elsewhere.

## Turning it on, once per workspace

1. Install the Slack extension and press Set up, Add a workspace.
2. Press the link. Slack opens with the app already filled in. Pick the workspace, create the app and install it. A company workspace may ask an admin first.
3. Paste the two tokens Slack shows, one for the connection and one for the bot. They go in the Keychain or Secret Service.
4. Send the one-time code to the bot, as with Telegram. That locks it to one person in that workspace.

Each chat has its own note before its first pane is turned on. Slack's says that replies and commands pass through Slack, that the workspace's owners may be able to read or export them, and to check an employer's rules first.

Forget disconnects one workspace and turns its panes off. Stop chat access turns every pane off, in every chat.

## Approaches

- **A. A chat for each pane (chosen by the user, 2026-12-30).** Work and personal never mix. Costs a change to M65's switch and a small menu.
- **B. Every chat reaches every pane that is on.** No server change, but it mixes them.
- **C. One Slack workspace at a time.** Smaller, but the user uses both.

## How it works

**1. The server** changes one thing: the pane's switch holds the name of a chat instead of on or off.

- `pane.remote { pane, to }` with a view's token, where `to` is `telegram`, `slack/<workspace id>`, or null for off. The part before `/` is the extension.
- An extension can send to, hear from, and answer questions for only the panes set to one of its own chats. `agent.send` and `agent.decide` name the chat a message came from, and the server refuses it unless that is the pane's chat. The rule is in the server, so a mistake in an extension cannot cross extensions, and one workspace cannot message another's pane.
- Each reply and question carries the chat it was made for. Changing or turning off a pane's chat drops what was not sent yet, closes its open question and drops its held message, as turning it off does today.
- A saved switch that was on becomes `telegram`. The only chat before this was Telegram.

**2. The shared core** moves out of the Telegram extension into its own crate that both use. It has one instance per chat, so pairing, held messages and mute never cross.

**3. The Slack extension** is one process with one outgoing connection per workspace (Socket Mode). It opens no port. The app asks for two permissions only: read its own direct messages and write as itself. It listens only to direct messages from the paired person, and ignores bots, edits, channels and everyone else without a reply.

- Slack does not hold messages for long while the Mac is off or asleep. On reconnecting, the bot reads the direct message since the last one it handled. As with Telegram, messages under 5 minutes old are handled and older ones are skipped, with a count.
- Slack can deliver a message twice. Each is handled once, and that is saved before anything is typed.
- Slack rewrites `&`, `<`, `>` and links. They are turned back before typing. Text sent to Slack is shown as plain text, so an agent's reply cannot make a link, a mention or formatting.
- Slack ends each connection every few hours. The extension opens a new one, and nothing is lost or typed twice.

It needs one new library, a WebSocket client.

## Safety

Everything in M65's Safety section holds. In addition:

- A company's Slack belongs to the company. ptyra cannot limit who reads it there. The setup note says so.
- Two tokens per workspace. Neither lets anyone write as the user, so neither can message a pane.
- A question too long for one Slack message has no buttons, as in Telegram.

## Done when

- In two real workspaces and Telegram at once, each with its own pane, an agent is messaged and replies in the right chat only.
- Yes and No from Slack answer a real Claude Code question, and the pane agrees.
- A message from one workspace to another's pane, or from Slack to a Telegram pane, writes nothing and does not name the pane.
- Changing a pane's chat while a reply, a question and a held message wait sends none of them to either chat.
- A person who is not paired, a bot, a channel message, an edit and a repeated delivery write nothing.
- A dropped connection and a sleep of under 5 minutes lose nothing and type nothing twice.
- A saved M65 switch comes back as Telegram. M65's checks still pass.
- No token, reply or question text is in a log or state file.

## My calls, for the user to check

- One Slack extension for all workspaces, with no fixed limit on how many.
- The workspace's own name in the menu.
- Bare command words in Slack. Telegram keeps its slashes.
- The bot says nothing about panes that belong to another chat.

## Left to the builder

Internal names, exact wording, dialog layout, and which WebSocket library. Slack's exact limits on message length, buttons and sending rate, and the filled-in app link, are to be confirmed against Slack's documentation while planning.
