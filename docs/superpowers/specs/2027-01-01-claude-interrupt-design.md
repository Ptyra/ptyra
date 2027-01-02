# A stopped Claude Code pane turns green

Asked for by the user on 2027-01-01. This is M69.

## Why

After No to a Claude Code question, or Esc, the pane stays yellow although Claude waits for the user. Claude Code runs no hook for either, so ptyra knows nothing and shows `unknown` or the old `working`. The person should see at a glance that the pane is free.

## What was tested

Real Claude Code 2.1.358, 2027-01-01, throwaway sessions.

| Case | Hook | Session record |
|---|---|---|
| No to a question | none in over 100 s | `[Request interrupted by user for tool use]` |
| Esc while a command runs | none in over 100 s | the same line |
| Esc while it writes | none | `[Request interrupted by user]` |
| Esc before any output | none | nothing; the message goes back into the input box |
| A turn Claude starts after background work | `UserPromptSubmit` | the same lines when stopped |
| A queued message, then Esc | `UserPromptSubmit` | the line, and the next message about 10 ms later |

The `idle_prompt` notice did not come after No or Esc, and came about 60 s after a reply while background work still ran.

## Approaches

1. **A helper for each turn (chosen).** The `UserPromptSubmit` hook also starts `ptyra hook claude watch` in the background. It reads only what is added to that session's record and reports `idle` when the line appears.
2. **The server watches the record.** No extra process, but the server would open a file that a program in a pane names. Rejected.
3. **The `idle_prompt` notice.** Tested, does not work.
4. **Guess from the screen or from the Esc key.** The contract forbids it, and Esc also closes menus.

## Behavior

- The helper starts with each turn and must not delay it: the hook returns at once, and the helper holds none of the hook's input or output.
- It takes `transcript_path` and `session_id` from the hook's event and starts at the record's current end. It checks for new lines four times a second.
- Only a `user` entry whose own text starts with `[Request interrupted by user` counts. The same words in a reply, a command's output or a longer message change nothing.
- If a newer user message follows the line, it reports nothing, because Claude is already working again.
- It reports `idle` the way every hook does, with the pane's token. Green, no notification: the person just did this.
- It ends when it has reported, when a turn ends, or when Claude exits. It never outlives Claude. After an early Esc its turn has no end, so it stays until the next turn ends. Two helpers at once are harmless: both report the same thing.
- It writes nothing else, sends nothing anywhere, and logs no text from the record.

## Limits

- Esc before Claude has produced anything stays yellow until the next message.
- Panes on this Mac, Linux or WSL only. Over `ssh` there is no ptyra program to run.
- The record is Claude Code's own format. If it changes, the pane stays yellow, as today.
- Codex and Grok already report `idle` when the user interrupts.

## Checks

- Real Claude Code: No, Esc during a command and Esc while writing each turn the pane green within 2 s.
- A queued message after Esc does not leave a working pane green.
- A normal reply still ends purple, and background work still shows busy.
- The words in a reply or in command output change nothing.
- No helper is left after a turn, after Claude exits, or after Claude is killed.
- The prompt hook returns within 50 ms at p99.
