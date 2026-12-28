# M63 Look design

Status: approved by the user on 2026-12-28, including starting M63 while M61 is open.

## Intent

The user's prompt looks wrong in ptyra. Powerlevel10k names colors ("blue", "green") and ptyra paints them with its built-in palette, not the one the user picked in iTerm. The user also no longer likes the prompt's bar format. In their words: "i want to be able to change the look for inside ptyra."

## Goals

- A Look section in Settings changes terminal colors, font, and prompt.
- Nothing outside ptyra changes. iTerm, `~/.zshrc`, and `~/.p10k.zsh` stay as they are.
- With nothing chosen, ptyra looks exactly as it does today.

## Non-goals

- Prompt styles for bash, fish, nushell, and elvish, or for ssh panes. They keep their own prompt.
- Matching Powerlevel10k's options, or a free-form prompt format.
- Theming the app around the panes. Border colors stay where they are.
- Path, date, and time in the pane header. The prompt now covers this.
- The optional native window's font (`PTYRA_FONT` stays).

## Anti-goals

- An agent or program in a pane can change the look.
- A prompt style breaks blocks, click-to-move, or past commands.
- Slow prompts: a style adds no noticeable delay in a large git repository.

## Approaches

1. **ptyra draws its own prompt (chosen).** Simple, set by clicking, works without Powerlevel10k. Fewer options than Powerlevel10k.
2. **A second Powerlevel10k config for ptyra.** All its styles, but set up through its wizard, and only when it is installed.
3. **Colors and font only.** Least work, but keeps the bar the user dislikes.

The user chose approach 1 on 2026-12-28. An extension was ruled out: extensions cannot change how the app draws.

## What the user sees

    Settings > Look

    Colors   [ Tokyo Night v ]  [Import from iTerm]
             Text, Background, Cursor, and the 16 terminal colors
    Font     [ System v ]   Size [ 13 ]
    Prompt   ( ) My shell's own   (•) Simple   ( ) Two lines
             [x] path  [x] git branch  [ ] time  [x] how long it took
    Preview  (drawn with the choices above)

    Simple       ~/dev/ptyra  main  2m 47s ❯ cargo test

    Two lines    ~/dev/ptyra  main  2m 47s
                 ❯ cargo test

**Colors.** Themes: Default (today's), Tokyo Night, Catppuccin Mocha, Dracula, Nord, Solarized Dark, Solarized Light. Changing one color makes the choice Custom. Save recolors every open pane, including text already on screen. Colors a program sets as exact RGB do not change.

**Import from iTerm.** Copies the colors of iTerm's default profile into Custom. Nothing is saved until Save. The button is only in the Mac app, and only when iTerm's settings exist.

**Font.** A list of the common monospaced fonts found on this computer, plus Other for typing a name. Size is 9 to 32. Icons keep coming from the bundled symbols font. Save applies at once, and the pane's columns and rows follow the new size.

**Prompt.** Applies to zsh panes opened after Save. Open panes keep theirs. The default stays My shell's own. Time is when the prompt appeared, not a ticking clock. "How long it took" appears after a command of 3 seconds or more. The arrow is red after a failed command. The prompt uses the chosen terminal colors.

## How it works

- **Stored on the server:** colors and prompt, in `{state}/look.json` (0600). The server owns pane colors and starts the shells, so every view of a pane agrees, phone included.
- **Stored with the app's preferences:** font and size, beside the border colors.
- **Bus:** `look.get` returns the saved look. `look.set { client, token, look }` needs a view's token, like `view.answer`, so a pane's programs cannot call it. A bad color, unknown style, or unknown item is rejected whole and changes nothing.
- **Colors:** the server sets the emulator's default foreground, background, cursor, and 256-color palette, changing only the first 16 entries. OSC 4, 10, 11, and 12 then answer correctly, and a program's own palette changes still win. Grid frames carry the default foreground and background in the existing `palette` field (entries 256, 257, and 258 for the cursor); the app already reads the first two.
- **Prompt:** the choice reaches a new zsh through its environment. After the user's `.zshrc`, ptyra's hooks switch Powerlevel10k off for that shell with its own `prompt_powerlevel9k_teardown`, then set `PROMPT` and `RPROMPT` before each prompt, after every other theme's hook. The variables are unset so child shells do not see them. The shell's own prompt marks are added last, as now.
- **Text in the prompt:** a folder or branch name is shown as text and never run, whatever characters it holds.

Tested on 2026-12-28 with the user's own zsh setup in a throwaway shell: after the teardown the new prompt was drawn, its marks were kept, and Powerlevel10k's hooks were gone.

## Risks

- Powerlevel10k's instant prompt draws the old bar from a cache before `.zshrc` finishes, so it may flash in a new pane. The build must suppress it for that shell, or this design comes back to the user.
- iTerm can keep separate light and dark colors. Import uses the dark set when the profile has one.

## Checks

- E2E in the app: pick a theme, and a pane's existing text and background change. Restart the server, and they stay.
- E2E with a real zsh and Powerlevel10k: each style draws, blocks, click-to-move, and past commands still work, and no old bar flashes.
- A branch and a folder named with `$(...)`, `%`, and backquotes run nothing.
- `look.set` without a valid token is rejected and writes nothing.
- OSC 4, 10, and 11 queries return the chosen colors.
- Import against a sample iTerm settings file. iTerm's file is only read.
- With no saved look, frames and prompts match today's.
- `~/.zshrc`, `~/.p10k.zsh`, and iTerm's settings are byte-for-byte unchanged after the run.

## Documents

PRD.md gets a Look section, the two bus methods, and an update to the palette text before the first check. MILESTONES.md gets M63. M61 is still open, waiting for the first signed release, so M63 needs the same exception M62 had. The site docs for the desktop app and terminal are updated.

## Left to the builder

The exact theme values (from each theme's published palette), the list of font names to look for, and the section's layout, within the existing Settings style.
