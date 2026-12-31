# 60-second demo

The site's silent loop (`site/demo.mp4`) is the first half of this. The narrated version is for YouTube and the README. Record it in your own voice over a screen capture of the real app.

## Set up

```sh
cargo build --bin ptyra
npm --prefix web run build
node site/demo/stage.mjs --video
```

`stage.mjs` starts a private server under a fresh `/tmp/pd-*` home, with projects in `/Users/Shared/acme`, and drives the browser terminal. The agents are scripted stand-ins (`site/demo/agent.sh`). Everything else is the real app: panes, borders, reports, the question and the answer. It writes `site/demo.mp4` and the stills in `site/img/`.

For a narrated take, run the same scene in the desktop app with real agents, or record the stage's browser window with QuickTime.

## Shot list

| Time | Screen | Voice |
|------|--------|-------|
| 0-5 s | One pane, `api`, at a prompt. | "I run four coding agents at once. This is how I keep track of them." |
| 5-15 s | Split into four: `api`, `web`, `shell`, `infra`. Claude starts in `api`, Codex in `web`, Grok in `infra`. | "Each agent gets its own pane. The border color is its state: yellow working, purple done, green a plain shell." |
| 15-25 s | `infra` turns red. A question appears above it: "Apply migration 0042 to staging?" | "When one needs me, it turns red and asks. The question sits beside the terminal, so a stray keystroke can't answer it." |
| 25-32 s | Cmd+P. The switcher lists `infra` first under Needs you. | "Cmd+P puts whatever needs me at the top." |
| 32-40 s | Click Yes. Grok applies the migration, the border goes purple, Needs you is empty. | "One click types exactly that answer. Done." |
| 40-50 s | The phone: the navigator, then the same kind of question with Yes and No. | "Away from my desk, I answer from my phone over Tailscale." |
| 50-60 s | Close the window, reopen it: every pane is still there. Then the logo and ptyra.com. | "The shells live in a local server, so closing the app stops nothing. ptyra is free and open source. Link below." |

The silent loop ends by copying Codex's reply from the `web` pane's header.

## Stills

| File | Shows |
|------|-------|
| `site/img/panes.png` | Four panes, one asking. |
| `site/img/switcher.png` | Cmd+P with `infra` under Needs you. |
| `site/img/ask.png` | The question with Yes and No. |
| `site/img/answered.png` | After Yes: Nothing needs you. |
| `site/img/phone-navigator.png`, `phone.png` | The phone layout. |
