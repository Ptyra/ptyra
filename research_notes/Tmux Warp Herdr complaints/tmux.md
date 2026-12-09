# Tmux user complaints

Research date: 2 December 2026. Scope is tmux the multiplexer (https://github.com/tmux/tmux), not unrelated names. Preference was posts from 2023-2026; older threads are included only where the same complaint is still repeated or is the canonical maintainer statement people still hit.

Signal labels used below: **strong** = many venues or a high-engagement thread plus later repeats; **medium** = several independent write-ups or a mid-size thread; **weak** = one post, low engagement, or unreproduced. Engagement numbers are copied from the pages as retrieved. They are not estimates.

Blame tags: **[tmux]** the multiplexer’s design or defaults; **[terminal]** the emulator outside tmux; **[both]** the failure needs both layers, or sources disagree about which layer drops the feature; **[app]** the program inside the pane (shell, TUI, agent).

## What do users most hate about configuring, learning, and daily use (keys, copy mode, status bar, nesting, prefixes)?

### Takeaway

The complaints that keep showing up are not crashes. They are the prefix, copy mode, and a config file you have to earn before daily use feels normal. A June 2026 comparison guide still summarizes tmux as undiscoverable, utilitarian, and "a project" to configure, and the highest-engagement 2024 Hacker News thread says the same thing in users' words. People who have already paid that cost often stop complaining and stay, because detach-over-SSH is the feature they will not give up. Nesting (local tmux plus remote tmux) is a chronic daily-use tax, not a one-off bug. The status bar itself is rarely the thing people rage about; they hate that nothing on screen teaches the keys, and that themes can silently break plugin hooks that hang off `status-right`.

### Cited Findings

- **[tmux] Strong. HN, 25 May 2024, 225 points, 271 comments.** In the thread on "Tmux is worse-is-better", colordrops wrote: "The main problem with Tmux that no one talks about is its arcane configuration and interaction patterns. If you set up a ton of config while gritting your teeth, it begins to work well, but the configuration semantics are a nightmare." kergonath, same thread: "It's the arcane shortcuts and the weird way it seems to handle most things (trying to get the mouse working is a bloody nightmare and it regularly borks the terminal). ... Such pains remain even after having felt down the rabbit hole and spent 2 weeks tweaking settings." pzmarzly: "I don't want to learn obscure multi-step keyboard shortcuts in order to open a new tab, rename a tab, resize a pane, reorder tabs, copy the scrollback buffer, etc." Defenders in the same thread (usrbinbash, skydhash, em-bee) said the config is touched rarely, mouse support is one line, and shortcuts are rebindable. — [Hacker News 40476410](https://news.ycombinator.com/item?id=40476410)

- **[tmux] Strong, and it contradicts the "set it and forget it" camp in that same thread.** fl0ki (first config in 2017): "several options have been removed, they now throw an error on startup, and mess with muscle memory for key bindings... Any time my muscle memory is betrayed, I give up and go back to screen." sigil: config "has broken backwards compatibility on me multiple times," and one `~/.tmux.conf` has to survive "tmux 1.x and some with 2.x" across servers. "Love tmux though." This is long-standing pain about upgrades, not a single bad release. — [Hacker News 40476410](https://news.ycombinator.com/item?id=40476410)

- **[tmux] Medium. Guide, reviewed 13 June 2026.** Big Iron's 2026 comparison lists tmux weaknesses as: "Nothing is discoverable - you must look up keys"; "Ugly by default: out of the box the status bar is utilitarian"; "Config is a project: a nice tmux setup is dozens of `.tmux.conf` lines." Gotchas it still lists as common: prefix collision when tmux is nested over SSH; `Ctrl-a` (the usual remap) colliding with readline beginning-of-line; editing `.tmux.conf` does nothing until `source-file`; TPM plugin lines do nothing until tpm is cloned and `prefix + I` is pressed. This is a secondary synthesis, but it matches the primary complaints and shows the list had not gone away by mid-2026. — [Big Iron, 13 June 2026](https://www.bigiron.cc/guides/tmux-vs-zellij-vs-screen-in-2026)

- **[tmux] Medium. One blog, 22 March 2025, a decade-long user.** Alexander Bulimov switched after "well over a decade" of tmux. On discoverability: "I always felt like learning about any of the features it has is hard. How can one learn about using `setw synchronize-panes` ... without looking up things online or digging through the manual?" His concrete failure: `Ctrl-b + ?` lists every binding, he "fail[s] to find anything relevant," then has to look up copy mode, yank, and `:save-buffer` to save a large stderr dump. He contrasts that with Zellij's status bar changing to show `e Edit scrollback in default editor`. He also says he would not remember a once-a-month feature such as a floating tab, while Zellij prints `Alt-f` on screen. — [bulimov.me](https://bulimov.me/post/2025/03/22/tmux-zellij/)

- **[tmux] Medium. One blog, no date on the page excerpt.** "tmux ships with a bare, almost hostile default configuration — no visible status bar worth looking at, a prefix key workflow you have to memorize before anything feels usable, and pane borders you can barely see. Getting tmux into a state I actually liked meant hundreds of lines of `.tmux.conf`, several plugins, and a plugin manager (tpm)." The author also says the prefix-plus-mnemonic model "isn't self-documenting" and that they no longer want a cheat sheet to remember whether `%` or `"` splits vertically. — [devinthemtn.com](https://devinthemtn.com/articles/zellij/)

- **[tmux] Medium-weak on the default copy-mode key itself, but the clumsiness is repeated in 2025.** Waylon Walker, 13 Feb 2022: the default copy-mode binding (`prefix-[`) "is one that is just so awkward for me to hit that I end up not using it at all." He rebound it to Enter. — [waylonwalker.com](https://waylonwalker.com/tmux-copy-mode-binding/)

- **[tmux] Medium. r/tmux, 15 July 2025, 25 points, 11 comments.** BakGikHung: copying a long path from one pane into another means "Going to copy mode, moving the cursor to the right place, and then starting copy, ending copy, takes ages and feels clunky." The highest comments (16 and 6 points) point at plugins (tmux-fingers, extrakto) rather than defending the default. One commenter (dalbertom, 6 points) says vi-mode search-then-select "becomes second nature." — [r/tmux](https://www.reddit.com/r/tmux/comments/1m0in76/im_not_happy_with_copypaste_from_buffers_in_tmux/)

- **[tmux] Medium. r/tmux, 11 March 2025, 9 points, 4 comments.** BarraIhsan wanted mouse drag to only select, then `y` to copy. "As soon you release that mouse click, the selection will automatically be copied to your clipboard and kicks you from copy mode meaning you are now far back down." polygon7195 (3 points): "I find the default behavior very annoying as well" and unbinds `MouseDragEnd1Pane`. Same complaint, smaller thread, still 2025. — [r/tmux](https://www.reddit.com/r/tmux/comments/1j8h90w/dont_treat_mouse_as_copy_selection/)

- **[tmux] Medium as a chronic how-to, not a single rage thread.** Nested sessions: the outer tmux eats the prefix, so the inner session "becomes nearly unusable" (wada.dev, local auto-tmux plus `ssh -t ... tmux`). The usual fixes are double-prefix, two different prefixes, or an F12 key-table toggle that turns the outer session off. The FreeCodeCamp write-up calls double-prefix "really annoying" and says pressing the prefix even once is annoying next to iTerm2's direct shortcuts. wada.dev tried the F12 toggle and rejected it because "F12 is far" and "not kind to the fingers," then moved the toggle onto the prefix. Unix Stack Exchange (question score 4 on the retrieved page) is the same "I detached the local session when I meant the remote one" question. — [wada.dev](https://wada-dev.com/en/blog/tmux-nested-passthrough-toggle/); [FreeCodeCamp](https://www.freecodecamp.org/news/tmux-in-practice-local-and-nested-remote-tmux-sessions-4f7ba5db8795/); [Unix Stack Exchange 294358](https://unix.stackexchange.com/questions/294358/how-to-execute-tmux-commands-on-a-remote-server-when-i-have-tmux-running-locally)

- **[tmux] Weak-medium, one design complaint inside the big 2024 thread.** amluto prefers session groups over sessions and says it is "entirely impossible to configure tmux to get session groups by default: it's a command line option, not a configuration option." Single voice, no pile-on visible in the retrieved comments. — [Hacker News 40476410](https://news.ycombinator.com/item?id=40476410)

- **[tmux] The status bar, specifically.** Direct "I hate the status bar" threads did not turn up. What did: Big Iron (June 2026) calling the default bar "utilitarian" and "ugly"; the Zellij switch posts praising an on-screen bar that lists the keys for the current mode; and tmux-continuum's own known issue that autosave "updates the `status-right` tmux variable" and "if some plugin (usually themes) overwrites the `status-right` variable, the autosave feature stops working." — [Big Iron](https://www.bigiron.cc/guides/tmux-vs-zellij-vs-screen-in-2026); [tmux-continuum README](https://github.com/tmux-plugins/tmux-continuum/)

### Inferences

Ranked by how often the complaint is repeated across venues and how much it blocks daily use, not by a vote tally. This ranking is an inference from the sources above.

1. **Prefix plus undiscoverable keys, and the config you must write before the tool feels usable.** Strongest 2023-2026 signal. Long-standing. Daily, and it is the reason switchers cite first. Partly "solved" by muscle memory for people who stay; the HN thread is split between "nightmare" and "I have not touched my config since 2018."
2. **Copy mode as the way to do ordinary copy.** Strong, still posted in 2025 (25-point and 9-point r/tmux threads) and still in the June 2026 gotcha list. Long-standing. Severity is high for mouse users and for "copy this path to the other pane," lower for people who already live in vi copy mode.
3. **Nested prefixes when tmux is both local and remote.** Medium engagement per thread, high severity for that workflow, and every 2024-2026 "how I live with tmux" piece still has a nesting section. Long-standing design, not a regression.
4. **Config and keybindings breaking across tmux versions, especially when one dotfile has to run on old servers.** Medium, inside the 225-point thread, from people who otherwise like tmux. Long-standing.
5. **Default status bar does not teach the product, and theme plugins can clobber `status-right`.** Medium as a comparison point, weak as a standalone rant. The continuum break is a real, documented plugin bug, not a tmux bug.

One-off or low-signal in this pass: the r/tmux "map jk to enter copy mode" post (3 Aug 2025, 2 points, 1 comment) is a new-user question, not a complaint cluster. Session-groups-not-in-config is one comment.

What is **[tmux]** versus the terminal: prefix, copy-mode keys, status bar, nesting, and config compatibility are tmux. Mouse "borks the terminal" (kergonath) is the boundary with the next section.

### Gaps

- No 2023-2026 thread was found whose sole topic is hatred of the status bar's appearance or information density. The status-bar notes above are side effects of other complaints.
- oh-my-tmux is a suggested wrapper in the assignment. This pass did not find user posts saying oh-my-tmux specifically fixed or failed these daily-use complaints. See the wrappers section.
- wada.dev and devinthemtn.com excerpts did not include a publication date. They read as current (Ghostty and Zellij as the alternatives) but the year is not on the retrieved text.
- Vote counts for the FreeCodeCamp article and the blogs do not exist; signal there is "a careful personal write-up," not a crowd.

## What breaks with SSH, detach/reattach, session restore after reboot, mouse, clipboard, truecolor, italic, undercurl, images, and Unicode/wide characters?

### Takeaway

Detach and reattach over SSH is the feature people defend, not a feature they say is broken. What breaks around it is nesting (previous section), terminal modes that leak when SSH dies uncleanly, and everything that has to cross from tmux's screen back to the real terminal: mouse, clipboard, 24-bit color, underline styles, hyperlinks, and images. Reboot persistence is absent on purpose; the session dies with the tmux server. Mouse and clipboard are a decade-old, maintainer-confirmed fork: tmux takes the mouse or the terminal does, never both. Color, undercurl, and images fail in a stack, and a large share of "tmux broke it" reports are the outer terminal, terminfo, or locale.

### Cited Findings

**Detach, SSH, reboot**

- **[tmux] Detach is why people stay. Strong, repeated.** chrisamiller on HN, 6 June 2024, describing university-cluster work: close the laptop, go home, mosh back, "everything is reconnected." He pairs tmux with mosh because SSH itself drops. Big Iron (13 June 2026) calls server-side persistence "the killer feature" and says emulator panes "don't persist on the remote." — [Hacker News 40599889](https://news.ycombinator.com/item?id=40599889); [Big Iron](https://www.bigiron.cc/guides/tmux-vs-zellij-vs-screen-in-2026)

- **[both] Medium-weak, one detailed 2026 papercut, high severity for that user.** Brandur Leach, 17 Sep 2026, after 15+ years of daily tmux: a remote tmux "enabled xterm's `modifyOtherKeys` in my local Tmux pane over SSH." A clean SSH exit reset it. An SSH timeout left the local pane in extended-key mode, so `Ctrl+R` and `Ctrl+D` showed up as sequences like `;5;114~`. He calls it "the fourth or fifth time I'd run into one of these papercuts" from tmux sitting between terminal and shell. The HN submission of that post showed 3 points and 2 comments; spottedmarley's reply is the usual counter: the moment he leaves tmux he needs the session from another machine. — [brandur.org](https://brandur.org/fragments/tmux-15-years); [Hacker News 49835035](https://news.ycombinator.com/item?id=49835035)

- **[tmux] Strong, structural, still true in 2026 docs and in the plugin's own README.** tmux-resurrect: "Tmux is great, except when you have to restart the computer. You lose all the running programs, working directories, pane layouts etc." A third-party guide states the mechanism plainly: detach survives anything short of a reboot because the session is the tmux server process; "A reboot kills the server and everything in it; tmux has no built-in persistence." What the plugin restores is layout, directories, and a conservative program list, "not running state." — [tmux-resurrect](https://github.com/tmux-plugins/tmux-resurrect/); [tmuxcheatsheet.dev](https://tmuxcheatsheet.dev/commands/save-restore-sessions); continuum's autosave caveat is in [tmux-continuum](https://github.com/tmux-plugins/tmux-continuum/)

**Mouse and clipboard**

- **[both] Strong. Maintainer position, repeated 2016-2025, and it is a terminal protocol limit that tmux refuses to paper over.** Unix Stack Exchange, asked Dec 2016, retrieved as score 110, 65,645 views, accepted answer score 197: with `set -g mouse on`, drag-selection is tmux's (the red highlight vanishes on mouse-up) and does not land on the system clipboard. Thomas Dickey: hold Shift (Linux), Option (iTerm2), or Fn (Terminal.app) to bypass the mouse protocol. Jack Senechal: on release, text goes to tmux's buffer and is pasted with prefix `]`, not to the primary clipboard. — [Unix Stack Exchange 332419](https://unix.stackexchange.com/questions/332419/tmux-mouse-mode-on-does-not-allow-to-select-text-with-mouse)

- **[both] Strong. Official FAQ, Nicholas Marriott, page edited 22 Jan 2024.** "Terminals do not offer fine-grained mouse support - tmux can either turn on the mouse and receive all mouse events ... or it can leave the mouse off and receive no events." "tmux makes no attempt to keep the terminal scrollback consistent (it is impossible ...), so it is very likely to be incomplete." Clipboard is a separate page, not automatic. — [tmux FAQ](https://github.com/tmux/tmux/wiki/FAQ)

- **[both] Strong. GitHub, maintainer replies across years.** #3200 (May 2022, closed): the reporter wanted scroll without giving up native VTE selection. nicm pointed at the FAQ. The reporter: "it's a technical limitation, with terminals only allowing either to pass through all mouse events, or none. Such a shame." #1804 (June 2019): nicm, "There is no picking and choosing between terminal and tmux, either tmux handles the mouse or it doesn't," and system clipboard needs OSC 52 plus terminfo `Ms`, or `copy-pipe` to xclip/pbcopy, "because this is not something that can work out of the box with most terminals." #4132 (Sep 2024, closed): a user asked for Zellij-like behavior (scroll history, drag to copy, stay in history on mouse-up). Reply is config, not a new default. #4454 (April 2025, tmux 3.5a, closed): disabling smcup/rmcup so Alacritty keymaps can scroll "shows output of old tmux sessions." nicm: "You cannot use terminal's built in scrollback with tmux because it has no way to keep it accurate. You need to use tmux's copy mode." — [#3200](https://github.com/tmux/tmux/issues/3200); [#1804](https://github.com/tmux/tmux/issues/1804); [#4132](https://github.com/tmux/tmux/issues/4132); [#4454](https://github.com/tmux/tmux/issues/4454)

- **[both] Medium. Still a troubleshooting chapter in October 2026.** A tmux 3.8 troubleshooting guide (updated 28 Oct 2026) still leads with "Can't select text normally with the mouse" and "Copy doesn't reach the system clipboard (macOS, Linux, SSH)." It says OSC 52 "is on by default in tmux 3.8 for terminals that support it," and that iTerm2 still needs "Applications in terminal may access clipboard." Shift / Option / Fn bypasses match the 2016 Stack Exchange answer. Treat this as a secondary guide that claims a 3.8 default change; the project FAQ text retrieved for this research still sends clipboard to a separate page. — [tmux.app troubleshooting](https://tmux.app/troubleshooting/)

- **[both] Medium. Dec 2024 field report.** Milad Alizadeh: mouse selection over SSH copies nvim `listchars` visualization glyphs, and "copying from tmux sessions can be frustrating" once you need scrollback or splits. His fix is OSC 52 (`set -g set-clipboard on`) plus a `clipwrite` helper. He notes OSC 52 "is not an official standard." — [mil.ad](https://mil.ad/blog/2024/remote-clipboard.html)

- **[terminal] Weak, macOS Terminal.app specifically.** Tom McLaughlin, 5 May 2024, moving from screen to tmux: "tmux doesn't just work the way I want with the Mac OS terminal." He installs `reattach-to-user-namespace`, sets `set-clipboard on`, and "You have to use the `fn-` modifier key when selecting!!" — [prairiegrade.com](https://prairiegrade.com/posts/tmux-mouse-support/)

**Truecolor, italic, undercurl, hyperlinks**

- **[both] Medium-strong as a footgun, reproduced rather than voted on.** terminal.ninja's truecolor guide, checked against tmux 3.5a: tmux does not read `COLORTERM` ("The string is not in the binary"). It uses terminfo `RGB`/`Tc`, plus DA/DSR detection for a short list (iTerm2, mintty, XTerm, tmux, screen). "kitty, Alacritty, WezTerm and Ghostty are not on it." ncurses 6.5's `alacritty` and `wezterm` entries "carry no `RGB` flag. So 'it works in iTerm2 but not in Alacritty' is not superstition, and it is not a bug in either." A wildcard `*:Tc` "is how people end up with mangled colours over SSH" from a terminal that cannot do RGB. Inside tmux, tmux answers the version query itself, so capability tests describe tmux as well as the emulator. — [terminal.ninja truecolor](https://terminal.ninja/guides/terminal-colors-truecolor/)

- **[both] Same source, underline styles and a bare-vs-tmux test.** On tmux 3.5a with `TERM=xterm-256color` and no config, "all four rows ... come out downgraded: 24-bit colour rounded to 256, every underline style plain, overline and the link gone. Strikethrough survives." Declare `usstyle` for styled and colored underlines. Separately, even before tmux: "iTerm2 draws dotted, dashed and double as plain underlines; Warp turns every style into a plain one. Terminal.app reads the codes as background colours." "Italic that comes out upright is usually the font: a family installed without its italic faces." Hyperlinks need the `hyperlinks` feature or tmux drops OSC 8. — [terminal.ninja terminal test](https://terminal.ninja/tools/terminal-test/)

- **[tmux] Medium, one 2026 user, severe because it was invisible.** Brandur, 17 Sep 2026: the Codex TUI had been emitting OSC 8 links "during the last 6+ months" and "I'd never noticed because Tmux wasn't passing them through." He calls it "another incompatibility in the bundle" and says it is fixable. This matches the test page: links are gone until `hyperlinks` is declared. — [brandur.org](https://brandur.org/fragments/tmux-15-years)

**Images**

- **[tmux] Medium. 2024-2025, maintainer-confirmed gaps, not a single missing compile flag.** spudlyo, HN 6 June 2024: sixel "was finally merged about 10 months ago," so "you can finally build mainstream Tmux with `--enable-sixel`." Support is a build option. #4329 (Jan 2025, tmux 3.5a): `kitty icat` works in a pane and not in a popup. nicm: "Popups do not currently support either of the mechanisms needed to draw images (SIXEL or passthrough)." A later comment (Oct 2025) discusses a passthrough patch; sixel in popups "is harder." `allow-passthrough` defaults to `off`, and `on` only passes through when the pane is visible (`all` includes hidden panes). — [Hacker News 40599889](https://news.ycombinator.com/item?id=40599889); [#4329](https://github.com/tmux/tmux/issues/4329); [allow-passthrough](https://libtmux.org/en/tmux/latest/catalog/options/allow-passthrough/)

- **[both] Medium. Ghostty discussion, answered 29 Apr 2025.** Images work in Ghostty until tmux. Ghostty's side: tmux "filters out all escape sequences it doesn't know," so Kitty graphics need both `allow-passthrough on` and Unicode placeholders. yazi works for one user; `viu` and `chafa` fall back to ASCII unless the right format is requested. An older r/tmux post (12 July 2021, 7 points, 4 comments) is the same neofetch-in-kitty failure; the reply was "Don't run tmux inside kitty if you want sixel graphics." — [ghostty-org/ghostty#7224](https://github.com/ghostty-org/ghostty/discussions/7224); [r/tmux](https://www.reddit.com/r/tmux/comments/oijul9/cant_display_images_in_the_terminal_while_on_tmux/)

- **[both] Medium-strong, app developer, March 2025.** sxyazi on Ghostty's sixel thread: tmux and Zellij support sixel and not the Kitty protocol. Passthrough "like a hack" fails for nested tmux, "does not work in synced tmux panes," "does not work under `tmux -CC` or `tmux popup`," and cannot be reliably detected. Quoting the tmux maintainer on tmux/tmux#4386: "You can't realistically use passthrough for anything that requires a response, that is not what it is intended for." Mitchellh's stance in that discussion (22 Nov 2024): Ghostty will not support sixel. AndydeCleyre (3 Jan 2025): "for tmux users, Ghostty will effectively lack image support until/unless it gains sixel support." Another commenter says Ghostty + tmux Kitty graphics "works perfectly" when placeholders are used. So image failure is split three ways: tmux filters unknown sequences, Ghostty refuses sixel, and apps must implement a passthrough wrapping tmux did not design for replies. — [ghostty-org/ghostty#2496](https://github.com/ghostty-org/ghostty/discussions/2496)

**Unicode**

- **[both] Medium as a FAQ, not a 2023-2026 rage thread.** WezTerm's FAQ: "tmux will substitute unicode glyphs with underscores if it believes that your environment doesn't support UTF-8." Fix is a UTF-8 `LANG` locally and on SSH hosts, then restart the tmux server, because the server keeps the old environment. "multiple garbage characters in place of what should be a single glyph" is called out as a locale problem rather than a tmux drawing bug. — [WezTerm FAQ](https://wezterm.org/faq.html)

### Inferences

- **Long-standing and still open:** mouse all-or-nothing (2016 through a 2024 FAQ edit, a Sep 2024 "make it like Zellij" issue, and an Oct 2026 troubleshooting guide); clipboard not reaching the OS without OSC 52 or a pipe; terminal scrollback being the wrong buffer (maintainer, 2017 through April 2025); no reboot persistence (the resurrect README is written around that fact); truecolor depending on a declaration tmux will not infer from `COLORTERM`.
- **Improved but still sharp edges:** sixel exists if the binary was built with it (mainstream around late 2023, per the June 2024 comment) and still does not cover popups or Kitty graphics. OSC 52 is described by a 28 Oct 2026 guide as default in tmux 3.8 when the terminal supports it; older posts and the FAQ still treat clipboard as configuration. Those two sources should not be flattened into one story.
- **One-off / single report in this pass:** Brandur's `modifyOtherKeys` leak after an SSH timeout. Real, specific, and not found as a duplicate thread here.
- **Mostly the terminal or the font, once tmux is configured:** upright italics (missing italic faces); Warp, iTerm2, and Terminal.app flattening or misreading underline styles even outside tmux; macOS Terminal.app needing Fn and, for some users, `reattach-to-user-namespace`.
- **Mostly tmux once the terminal is capable:** dropping OSC 8 until `hyperlinks` is set; downgrading RGB and underline styles until `terminal-features` says otherwise; eating Kitty graphics unless the app speaks passthrough plus placeholders; underscores for non-UTF-8 locales (tmux's substitution, triggered by the environment SSH or the OS failed to set).

### Gaps

- No 2023-2026 thread specifically about East Asian wide characters, emoji width, or ambiguous-width glyphs was found. The Unicode evidence in hand is the underscore-substitution FAQ, which is locale detection, not wcwidth.
- No user thread was found whose complaint is "italic broke inside tmux" as distinct from missing font faces or underline styles.
- Whether `escape-time` still defaults to a value that delays Esc in vim is disputed in the next section; it was not verified against the tmux manual in this pass.
- The Oct 2026 claim that OSC 52 is on by default in tmux 3.8 was not checked against the tmux 3.8 changelog.
- Comment counts on the GitHub issues were not on the retrieved pages, so those threads are cited by maintainer replies and dates, not by "most commented."

## What do people say about scrollback, search, latency, and copy/paste?

### Takeaway

Copy/paste and "where did my scrollback go" are still active complaints in 2024-2026. Search being slow on huge histories is real, measured, and mostly documented in 2020-2022; this pass did not find a fresh 2024-2026 pile-on, so treat it as long-standing and possibly improved, not as a current outrage. Perceptible typing latency is the opposite of a consensus: daily users in 2025 say they cannot feel tmux, one of them says Zellij is the one that feels slow, and the kitty author argues on Hacker News that tmux roughly halves throughput and adds context switches. A separate, older footgun, `escape-time` delaying Esc in vim, is still listed as the top vim-in-tmux gotcha by a June 2026 guide.

### Cited Findings

**Scrollback and copy/paste**

- **[tmux] Strong, maintainer, and still the answer in 2025.** #1019 (2017): nicm, "It is impossible for tmux to guarantee the consistency of the terminal scrollback and we are not going to try." Fast output, splits, window switches, and status redraws mean the outer terminal's scrollback is partial. "If you use copy mode you will find the output is complete (up to history-limit)." #4454 (3 Apr 2025): same sentence, aimed at Alacritty scroll keymaps. Big Iron (13 June 2026) still lists the user-facing form: "inside a multiplexer, your terminal's scrollback shows only the current screen; the real scrollback is in copy mode. New users get confused." — [#1019](https://github.com/tmux/tmux/issues/1019); [#4454](https://github.com/tmux/tmux/issues/4454); [Big Iron](https://www.bigiron.cc/guides/tmux-vs-zellij-vs-screen-in-2026)

- **[tmux] Medium. HN, 6-7 June 2024.** trentnelson asks whether Page Up works or whether users still need "Ctrl-B ] or whatever the magic incantation was." donio posts a `S-PPage` binding to enter copy mode. seanhunter: "I used to do all of this type of stuff to get my copy-paste to work in tmux but honestly it's still a pita." — [Hacker News 40599889](https://news.ycombinator.com/item?id=40599889)

- **[tmux] Weak, unreproduced, likely the app.** r/tmux, 11 May 2023, 3 points, then one "me too" on 26 Jan 2024: copy mode sometimes shows only a couple of old prompt lines until the pane is recreated. The 2024 comment appeared "after installing some zsh and other shell plugins (e.g. atuin)." No root cause. Do not treat this as a known tmux defect. — [r/tmux](https://www.reddit.com/r/tmux/comments/13edfa6/copymode_breaks_occasionally/)

- Copy-mode ergonomics and mouse-exit behavior are cited in the first section (r/tmux July 2025, 25 points; March 2025, 9 points) and the clipboard mechanics in the second.

**Search**

- **[tmux] Medium, measured, 2020, maintainer agreed the design is expensive.** #2258: searching a ~45,261-line history and holding `n` made tmux unresponsive for seconds. The reporter's timings on then-master: 30 `n` keypresses about 14.6 seconds, versus about 2.8 seconds after patches that skipped redundant full-history searches. nicm: tmux does a full history search to get a match count, gives up after 200 ms and searches only the visible text, and "we are now largely at the mercy of the regex engine." The reporter said Page Up was comfortable after the patches but `n`/`N` were "a bit more delayed" when the screen had to flip. — [#2258](https://github.com/tmux/tmux/issues/2258)

- **[tmux] Same era.** #2143: regex search "blocks the client for quite a time" on long lines; nicm said a lot of the time was allocation, and "Much of the remaining time is in regexec." PR #2051: with `history-limit` 300000, `seq 300000`, then search, "Highlight-search can make searching unusable on really large buffers" because it looks for every hit in the whole buffer. `highlight-search` off "works much better." — [#2143](https://github.com/tmux/tmux/issues/2143); [#2051](https://github.com/tmux/tmux/pull/2051)

- **[tmux] Niche extreme, Oct 2022.** #3352: with a `#(command)` in the status line, `refresh-client -S` slowed as scrollback grew (about 0.13s at 10M lines, 0.42s at 40M), and entering copy mode took 66 seconds at ~40M lines. Without that status line, refresh was instant at the same sizes. A comment attributes the primary cost to virtual memory size (tens of millions of lines, multi-GB). This is not the ordinary "my 10k-line scrollback is slow" report. Big Iron (June 2026) only says a 50,000-line history times many panes "uses memory" and matters "on a tiny VPS." — [#3352](https://github.com/tmux/tmux/issues/3352); [Big Iron](https://www.bigiron.cc/guides/tmux-vs-zellij-vs-screen-in-2026)

**Latency**

- **[tmux] Medium, and the users are not angry. r/tmux, 17 March 2025, 6 points, 13 comments.** fenugurod liked Zellij but "there is a noticeable delay when using it if compared with the plain terminal," and "With Tmux I can't see much or any difference." davispw (13 points): would expect microseconds, "never noticed a delay (except over slow SSH)." RomanaOswin (9 points): an old personal benchmark of Alacritty, Kitty, iTerm2, and WezTerm with and without tmux "was about 2-3ms. It's imperceptible." They also said they do not know where the results are, so the number is a recollection. philpirj (1 point): "Without `set -sg escape-time 0`, there was some delay. Since 12 years ago this setting might had become the default." — [r/tmux](https://www.reddit.com/r/tmux/comments/1jdbxnz/what_is_the_kind_of_overhead_that_i_can_expect/)

- **[tmux] Strong thread, contested measurement, 25-26 May 2024, inside the 225-point / 271-comment discussion.** kelnos, top comment: cannot get worked up about "parsing each keystroke twice." aumerle (Kovid Goyal) replies that every byte is parsed twice, cites kitty's throughput table (https://sw.kovidgoyal.net/kitty/performance/#throughput), and says that "reduces throughput by a factor of 2 at a minimum" and adds "four extra context switches" per keystroke plus response via the extra pipe. He also wrote he did not have latency measurements handy. jauntywundrkind read that table as 43 MB/s without tmux vs 30 MB/s with tmux on a low-power CPU and called the latency impact a fraction of a millisecond. aumerle answered that the average across data types is 54 MB/s vs 24 MB/s, and that another reader was on a different column. lemonwaterlime: the table is chopped off on mobile, and the page has no kitty+tmux column. This research did not re-read the kitty table, so neither MB/s pair is treated as verified here. The user-facing split is the finding: the kitty author calls the slowdown serious; the tmux users in the thread and in the 2025 Reddit post do not feel it. — [Hacker News 40476410](https://news.ycombinator.com/item?id=40476410)

- **[tmux] Conflict on `escape-time`, both sources 2025-2026, default not checked here.** Big Iron, reviewed 13 June 2026: "`escape-time` breaks vim: tmux's default escape-time adds lag to ESC in vim. Set `set -sg escape-time 10`. The single most common 'vim feels weird in tmux' cause." The March 2025 Reddit comment above hopes the default is already 0. Both can be describing different versions. Do not pick one. — [Big Iron](https://www.bigiron.cc/guides/tmux-vs-zellij-vs-screen-in-2026); [r/tmux](https://www.reddit.com/r/tmux/comments/1jdbxnz/what_is_the_kind_of_overhead_that_i_can_expect/)

### Inferences

- Scrollback confusion and copy/paste clumsiness are current (2024-2026) and long-standing. They are mostly **[tmux]** choosing its own history over the terminal's, which the maintainer says is the only accurate option once there are panes.
- Search slowness is a real tmux behavior on large histories and regex, documented by the maintainer in 2020, with patches that the reporter said helped but did not make `n`/`N` free. Freshness after 2022 is a gap, so rank it below copy/paste for "what people are saying now."
- Latency-you-can-feel is a weak user complaint against tmux in 2024-2026. The quantified case is throughput, from one advocate, with the table reading itself disputed in the thread. SSH and `escape-time` are the latency stories users actually configure around.
- The occasional "copy mode only shows two lines" report is a one-off and was suspected by the second reporter to be shell plugins.

### Gaps

- No 2024-2026 user thread was found that repeats the 2020 "search pegs the CPU" bug. It may be fixed enough, or it may be rare unless `history-limit` is huge. Not checked against current tmux source.
- RomanaOswin's 2-3 ms figure has no published table.
- The kitty throughput numbers were not re-fetched; only the disagreement about them is sourced.
- `escape-time`'s default in current tmux was not confirmed in the manual.

## How do people feel about scripting tmux (control mode, capture-pane, send-keys) when automating or driving panes from scripts or AI agents?

### Takeaway

Ordinary layout scripting is accepted as a tmux strength: `new-session`, `split-window`, and `send-keys` are why tmuxinator exists, and a 2026 sysadmin guide calls that scripting a reason to pick tmux. The 2025-2026 anger is from people driving interactive TUIs, especially coding agents. `send-keys` plus Enter looks successful, the text sits in the input box, and nothing runs. Measured write-ups blame the timing and the TUI (Claude Code / Ink) at least as much as tmux, and they all add the same discipline: send literal text, send Enter separately, then `capture-pane` and check, because tmux does not tell you the application submitted. Control mode is documented as a protocol you have to parse carefully (reply framing, escaped pane bytes, no replay cursor), which practitioners describe as easy to get wrong and silent when a client falls behind.

### Cited Findings

- **[tmux] Scripting as a feature, secondary guides, 2026.** Big Iron (13 June 2026) lists "Powerful and scriptable" among tmux's strengths and points at tmuxinator and tmuxp. A session-restore guide says many long-time users prefer "a 10-line script" of `new-session -d`, `split-window`, and `send-keys` because it "is deterministic, versionable, and never corrupts," in contrast to resurrect. That is praise of the CLI, not of driving a full-screen app. — [Big Iron](https://www.bigiron.cc/guides/tmux-vs-zellij-vs-screen-in-2026); [tmuxcheatsheet.dev](https://tmuxcheatsheet.dev/commands/save-restore-sessions)

- **[app] plus [tmux], strong for the agent niche, May 2026, one fleet.** Claudlobby issue #200, 13 May 2026, five bots on a Mac mini: every bot logged ready, and the startup prompt was sitting in the Claude Code input box unsubmitted. "Manual `tmux send-keys -t Enter`" submitted it. The same drop hit manager-to-worker dispatches and worker-to-manager reports; "three BOTREPORTs stacked" in the input box. `capture-pane` showed the text, and the manager treated "task visible in pane" as "the worker is live." The author's hypothesis: the Ink input widget is not ready for Enter in the same `send-keys` invocation as the text. Splitting text and Enter, with a short delay, "Worked." — [Claudlobby #200](https://github.com/Claudfather/Claudlobby/issues/200)

- **[app] Medium-strong, instrumented, one author.** picklog.cc measured 197 sends into Claude Code. One `send-keys "$text" Enter` submitted on the first Enter for prompts up to 62 characters (3 of 3 at 62) and never for 63 through 440 (0 of 52 in the 63-440 bucket; 63 failed 5 of 5). `send-keys -l` then a separate Enter, with no sleep, submitted 30 of 30 at 440 characters. The bundled Enter was not a pure drop: it inserted a line break, a second Enter did nothing visible, and a third submitted. Worse, a stuck prompt plus the next prompt were joined into one user message, so later sends corrupted the earlier one. The author's fix is literal text, a separate Enter, then `capture-pane` and fail if the prompt is still in the box. "The check matters more than the sleep." — [picklog.cc](https://picklog.cc/blog/tmux-send-keys-enter)

- **[app] Medium, another harness describing the same split.** getcodeman: `send-keys -l` ... `Enter` types the word Enter, because `-l` disables key-name lookup. Text and Enter in one invocation made Ink treat Enter as a newline; they insert 50-100 ms between two tmux calls. Separately, they say Claude Code 2.1.277 and later ignored Enter for roughly the first 30-50 seconds after the composer appeared (an Enter at 28 seconds stranded the prompt; one at 51 seconds submitted). They label that "observed behaviour, not something Anthropic documents." — [getcodeman.com](https://getcodeman.com/guides/claude-code-enter-key-ignored-tmux)

- **[app] Weak-medium, one session, approximate.** tmux-pilot issue #5: "In a session managing 8+ tmux agents today, approximately 30-40% of initial prompts were silently dropped. Required 2-5 re-sends." "There's no feedback mechanism to confirm delivery." The percentage is the reporter's estimate for that day, not a published benchmark. — [tmux-pilot #5](https://github.com/cmungall/tmux-pilot/issues/5)

- **[app] r/tmux post on the same failure mode.** Title and excerpt: a silent dispatch failure where "The Enter at the end can silently get absorbed," the text stays staged, and "every observable signal looks identical to success." Point count was not in the retrieved excerpt. — [r/tmux](https://www.reddit.com/r/tmux/comments/1sjasu1/tmuxbased_agent_coordination_a_silent_dispatch/)

- **[tmux] capture-pane races, library docs.** libtmux: `capture-pane -p` is "a snapshot of terminal state; it is not a log of every byte." History is bounded by `history-limit`. "An immediate capture after sending keys can race the application." Continuous output should be a pipe or control-mode `%output`, not polling. — [libtmux capturing output](https://libtmux.org/en/tmux/guides/capturing-output/)

- **[tmux] Control mode, practitioner write-up.** Giovanni Callebaut: replies are `%begin` / `%end` / `%error` blocks, notifications arrive on the same stream between blocks, and a client that mixes them corrupts the reply. `%output` is octal-escaped terminal bytes, "not guaranteed to be UTF-8," and must be fed to a terminal parser or the screen is wrong. There is no documented replay cursor: after a disconnect, "the safe recovery is to inspect the current server state again" (`list-sessions`, `list-panes`, `capture-pane`). A slow client can be `%pause`d and then closed; catching up with a fresh capture "cannot prove every line that appeared while the client was away." — [giovannicallebaut.com](https://giovannicallebaut.com/blog/tmux-control-mode/)

- **[tmux] Who speaks control mode, user perspective, May 2024.** pzmarzly, in the 271-comment thread, wants clickable tabs over SSH and lists two options: a terminal with its own client-server multiplexer (VS Code Remote SSH, WezTerm), or "iTerm2 with tmux integration (apparently nothing else implements tmux control protocol)." That is one user's belief that `-CC` is effectively an iTerm feature, not a general API people enjoy driving. — [Hacker News 40476410](https://news.ycombinator.com/item?id=40476410)

### Inferences

- Feelings split by job. Rebuilding a workspace is a tmux selling point. Puppeteering a TUI, especially an agent composer, is where people report silent data loss and have built verify-after-send rituals.
- The Enter bug, as measured, is largely **[app]**: the bytes show up in the pane, so tmux delivered them; Claude Code's composer did not submit. tmux's contribution is **[tmux]** and structural: `send-keys` returns when the keys are queued, `capture-pane` shows staged text that looks like success, and nothing in the protocol means "the application accepted a submit." The 62-vs-63-character cliff and the 30-50 second ignore window are application behavior, reported by those authors for specific Claude Code builds.
- Control mode is powerful and brittle. The complaints are about framing, escaped binary, backpressure, and no resume cursor. They read as integration cost, not as "control mode is broken," and this pass did not find a large user vote against it.
- This cluster is new (2025-2026 agent fleets) rather than a long-standing tmux grievance. Severity inside that niche is high because the failure is silent and can merge two prompts into one turn.

### Gaps

- No survey or multi-user thread with vote counts on control mode or `capture-pane` was found. The control-mode source is one technical blog.
- The r/tmux agent post's score and comment count were not in the snippet.
- Nothing here measures `send-keys` against a plain shell, only against Claude Code-style TUIs. A shell may not show this failure.
- Zellij or WezTerm scripting complaints were not collected; this question stayed on tmux.

## Which complaints are solved by wrappers (tmuxinator, tmux-resurrect, tmux-continuum, oh-my-tmux, Zellij) and which remain?

### Takeaway

Plugins and config kits move tmux from "hostile defaults" to "usable if you carry the kit." They do not remove the prefix, the mouse/clipboard fork, capability declarations, nesting, or image passthrough. tmux-resurrect and tmux-continuum are the answer to reboot, and their own docs say they restore layout rather than live process state, and that autosave breaks when a theme overwrites `status-right`. tmuxinator-style tools replace hand-rolled `send-keys` scripts for starting a workspace; they do not persist a running one. Zellij is the wrapper people actually switch to when the complaint is discoverability, and it leaves behind "installed on every server," some image-protocol cases, and at least one report of broken job control.

### Cited Findings

**What plugins cover**

- **Reboot layout: solved enough that people stop writing about the absence, with stated holes.** resurrect saves sessions, windows, panes, order, cwd, exact layouts including zoom, active session/window/pane, and grouped sessions. Optional: vim/neovim sessions and pane contents. Default programs restarted are a short list (`vi vim nvim emacs man less more tail top htop irssi weechat mutt`); everything else needs configuration. "It will not try to restore panes or windows that already exist" except the single-pane startup case. continuum saves every 15 minutes via a `status-right` hook, can start tmux on boot, and restores only when the server starts (`@continuum-restore 'on'`). Known issue: a theme that overwrites `status-right` stops autosave; put the plugin last. Andrew Johnson (2018, still the standard recipe) left program restore off. Big Iron (June 2026): "A restored vim reopens files; a restored REPL is fresh." — [tmux-resurrect](https://github.com/tmux-plugins/tmux-resurrect/); [tmux-continuum](https://github.com/tmux-plugins/tmux-continuum/); [andrewjamesjohnson.com](https://andrewjamesjohnson.com/restoring-tmux-sessions/); [Big Iron](https://www.bigiron.cc/guides/tmux-vs-zellij-vs-screen-in-2026)

- **Starting layouts: tmuxinator / tmuxp / shell, not persistence.** Big Iron shows tmuxinator YAML as the reproducible-layout tool and Zellij KDL as the thing people compare it to. Bulimov (22 Mar 2025) had "a bash script sending commands to the tmux instance" and calls Zellij layouts "much easier." The cheatsheet guide says the script approach "never corrupts," aimed at people who do not trust resurrect. — [Big Iron](https://www.bigiron.cc/guides/tmux-vs-zellij-vs-screen-in-2026); [bulimov.me](https://bulimov.me/post/2025/03/22/tmux-zellij/); [tmuxcheatsheet.dev](https://tmuxcheatsheet.dev/commands/save-restore-sessions)

- **Copy clumsiness: reduced, not removed.** The July 2025 r/tmux thread's top answers are tmux-fingers (16 points) and extrakto (6 points): fuzzy-pick a path or word instead of walking copy mode. Alizadeh and the Oct 2026 troubleshooting guide still prescribe `set-clipboard`, OSC 52, tmux-yank, or `copy-pipe` to pbcopy/wl-copy. Big Iron (June 2026): "getting text from inside tmux to your local clipboard over SSH needs tmux-yank + OSC52, or terminal-specific config. Not automatic." — [r/tmux](https://www.reddit.com/r/tmux/comments/1m0in76/im_not_happy_with_copypaste_from_buffers_in_tmux/); [Big Iron](https://www.bigiron.cc/guides/tmux-vs-zellij-vs-screen-in-2026)

- **Discoverability and looks: config kits, still a kit.** devinthemtn describes the pre-switch state as hundreds of `.tmux.conf` lines, plugins, and tpm. A 2026 macOS setup guide's "sane" tmux block is prefix remap, mouse, vi keys, truecolor `terminal-features`, `escape-time 0`, TPM, tmux-yank, tmux-resurrect, and a catppuccin theme. Big Iron's "config that makes tmux pleasant" is the same idea in miniature, and it warns that plugin lines are inert until tpm is installed. That is the complaint (config is a project) being managed, not deleted. — [devinthemtn.com](https://devinthemtn.com/articles/zellij/); [grandfactor macOS guide](https://grandfactor.github.io/macos-setup/09-terminal-and-shell.html); [Big Iron](https://www.bigiron.cc/guides/tmux-vs-zellij-vs-screen-in-2026)

**Zellij, as the alternative people use like a wrapper**

- **Solves, in the words of switchers:** sane defaults and on-screen keys (Bulimov; kstrauser on HN, 20 Mar 2025, "sane defaults," "mouse scrolling by default, and the scrolling works 100% of the time," "with tmux I'd have to RTFM each time"); copy, scrollback, and "dump scrollback to editor" without the bindings seanhunter called a pita (7 June 2024); floating panes (cosmojg, 7 June 2024, "vastly superior ... out of the box," "all the features I would otherwise add through external plugins and convoluted configuration scripts," and "more stable and more performant"; Vegenoid on floating panes; the Feb 2024 HN comment that floating panes are why they switched); KDL layouts instead of shell scripts (Bulimov; bermudev, 2025). — [bulimov.me](https://bulimov.me/post/2025/03/22/tmux-zellij/); [HN 43417011](https://news.ycombinator.com/item?id=43417011); [HN 40599889](https://news.ycombinator.com/item?id=40599889); [bermu.dev](https://bermu.dev/posts/2025/trying-zellij-after-years-of-tmux/)

- **Remains, including complaints about Zellij itself.** Not installed on servers: jwr (5 Feb 2024) went back to tmux because it "runs on remote systems which are not the most recent versions" and is "better debugged"; bermudev and Big Iron say the same (Zellij "must install ... on every machine," heavier, younger plugin scene). imsnif, Zellij's author, on that thread: it is "decidedly not true that tmux does everything Zellij does" (floating panes, multiplayer, stacked panes) and "this very often has to do with the distributions themselves and their ability to accept certain (rust) dependencies." One HN comment (5 Feb 2024): "zellij doesn't implement job control properly, so running certain daemons or other things that use process groups are very broken." aaplok (20 Mar 2025) found Zellij's menus "too much in my face ... clippy." Bulimov (22 Mar 2025) still misses automatic scroll mode on mouse wheel; Zellij "requires an extra `Ctrl-s`," and he says the issue was open. sxyazi (13 Mar 2025): Zellij supports sixel and "lacks passthrough," so Kitty graphics do not preview there. Big Iron (13 June 2026): once fluent, Zellij's on-screen hints "become noise." — [HN 39260898](https://news.ycombinator.com/item?id=39260898); [HN 40476410](https://news.ycombinator.com/item?id=40476410); [HN 43417011](https://news.ycombinator.com/item?id=43417011); [bulimov.me](https://bulimov.me/post/2025/03/22/tmux-zellij/); [ghostty#2496](https://github.com/ghostty-org/ghostty/discussions/2496); [Big Iron](https://www.bigiron.cc/guides/tmux-vs-zellij-vs-screen-in-2026)

### Inferences

| Complaint | Covered by | Still there |
| --- | --- | --- |
| Reboot wipes the session | resurrect + continuum | Live process memory, REPLs, arbitrary programs; autosave dies if `status-right` is overwritten; restore only at server start |
| Rebuilding a project layout | tmuxinator, tmuxp, shell | Not the same as restoring what was running; switchers say the format is clumsier than Zellij KDL |
| "Copy this path" is slow | tmux-fingers, extrakto, tmux-yank | Mouse vs terminal selection; OSC 52 and terminal permission; SSH clipboard is still a setup task |
| Ugly / undiscoverable defaults | TPM themes, oh-my-tmux-style distros, big dotfiles | You carry the dotfiles; version skew across servers (sigil, fl0ki); tpm must be installed separately |
| Discoverability, floating panes, mouse scroll that works immediately | Zellij | Prefix is gone only if you leave tmux; servers often lack Zellij; job-control report; mouse scroll mode not fully automatic as of Bulimov's post; Kitty graphics passthrough |
| Nested prefixes, truecolor declarations, image passthrough, agent `send-keys` races | None of these wrappers | Those complaints survive a fully plugged-in tmux |

oh-my-tmux: no user testimony in this pass. The "hundreds of lines plus tpm" quotes are about the general config-kit approach, which is the category oh-my-tmux sits in.

### Gaps

- No post was found that reviews oh-my-tmux by name, for or against.
- Whether Zellij's job-control breakage (one Feb 2024 comment) was fixed by 2026 was not checked.
- Bulimov's "open issue" on mouse-scroll entering scroll mode was not re-checked against Zellij's tracker after March 2025.
- Plugin GitHub star counts and download numbers were not collected. Popularity is inferred from how often the same two plugins are the recommended answer.

## What do people who switched to Zellij, WezTerm panes, Ghostty, or Warp say they were fleeing?

### Takeaway

Zellij switchers say they were fleeing undiscoverable keys, plugin-sized configs, and copy/scrollback setup. They were not fleeing detach; several keep tmux on servers. Ghostty and WezTerm switchers who drop local tmux say they were fleeing the prefix, the second scrollback, clipboard indirection, and terminal features tmux swallows (hyperlinks, Kitty graphics), and they say native panes do not survive SSH or quitting the app. A primary "I left tmux for Warp" post did not turn up. The counter-migration is just as common in the same threads: people try Zellij, then go back, because tmux is already on the box.

### Cited Findings

**Zellij**

- Bulimov, 22 Mar 2025, left daily-driver tmux for discoverability and layouts. He still describes the tmux procedure as something he can complete, just not "in a pinch, under pressure, or simply while tired." He misses one Zellij behavior (mouse wheel does not enter scroll mode by itself). — [bulimov.me](https://bulimov.me/post/2025/03/22/tmux-zellij/)
- devinthemtn (undated): fled "hostile" defaults, memorized prefix, invisible pane borders, and a tpm-sized config. Keeps tmux as the thing that is "preinstalled or trivially available on essentially every server." — [devinthemtn.com](https://devinthemtn.com/articles/zellij/)
- bermudev, 2025: fled the lack of a "visible UI, clear modes, pane names, tabs, and a friendlier default." "I would still choose tmux on servers." Uses both. — [bermu.dev](https://bermu.dev/posts/2025/trying-zellij-after-years-of-tmux/)
- kstrauser, HN 20 Mar 2025: fled having to "RTFM each time" for anything beyond tabs and persistent sessions. Mouse scroll "works 100% of the time" was the concrete plus. aaplok, same thread, tried Zellij and found the menus tiring. — [HN 43417011](https://news.ycombinator.com/item?id=43417011)
- seanhunter, 7 June 2024: fled copy-paste and scrollback configuration ("still a pita") and wanted session management "right out of the box." cosmojg, 7 June 2024: fled "external plugins and convoluted configuration scripts" and says Zellij has been more stable and more performant for them. Vegenoid: floating panes. mehdix, same thread: "I still use both though, depending on availibility." — [HN 40599889](https://news.ycombinator.com/item?id=40599889)
- Feb 2024, HN: one commenter switched for floating panes so background commands do not take a window. Elsewhere in the Zellij discussion that week, jwr tried Zellij and returned: tmux "does everything that zellij does, except it is more widespread ... and better debugged." dinkleberg: "Zellij is cool, but tmux is everywhere." imsnif disputed the "everything" claim. A separate comment on the worse-is-better thread says Zellij job control breaks process groups. — [HN 39259712](https://news.ycombinator.com/item?id=39259712); [HN 39260898](https://news.ycombinator.com/item?id=39260898); [HN 40476410](https://news.ycombinator.com/item?id=40476410)
- Point counts: the worse-is-better thread is 225 points and 271 comments, but it is not a Zellij migration thread; Zellij appears as a suggestion. The dedicated "I switched for floating panes" comment's score was not in the retrieved excerpt. The Brandur HN thread is the one with a retrieved score of 3 points and 2 comments, and it is about Ghostty, not Zellij.

**Ghostty**

- Brandur, 17 Sep 2026: fled a series of layering papercuts, the one that triggered the experiment being `modifyOtherKeys` stuck after an SSH timeout, then discovered OSC 8 links tmux had been swallowing. He is enjoying "clickable links, faster shortcuts (no prefix), native scrollback, and a command palette." "Persistent sessions are gone." He "will continue to be a regular user for remote sessions." He names Herdr and Superlogical as other new experiments, without evaluating them. — [brandur.org](https://brandur.org/fragments/tmux-15-years)
- Stefan VanBuren, 17 Sep 2026, prompted by Brandur: he had already dropped tmux while moving Alacritty to Kitty, "whose creator has a distaste for multiplexers." He "was rarely ssh'ing" and "didn't have a need (at the time) for persistent sessions. tmux was a glorified window and split manager." He now uses Ghostty's native splits with the same navigation keys. — [stefan.vanburen.xyz](https://stefan.vanburen.xyz/notes/tmux/)
- ghostty-org discussion #9007, answered 3 Oct 2025: the asker loves Ghostty splits and Kitty graphics and wants to stop using tmux on remote machines because "tmux ruins kitty graphics support" and they want "one tool." The reply in the retrieved excerpt: Ghostty's splits and tabs map to panes and windows; detach/reattach is a separate session-manager discussion, not something the splits already do. A third-party `gmx` project exists to add persistence on top of Ghostty's AppleScript, "vaguely tmux compatible." — [ghostty#9007](https://github.com/ghostty-org/ghostty/discussions/9007); [gmx](https://github.com/nicosuave/gmx)
- wada.dev (undated) describes a "camp 1" they considered and did not fully join: "Ghostty and WezTerm native splits need no prefix and share the clipboard. Local splits are UI sugar, tmux is infrastructure." They stayed on local tmux because they also use Alacritty, which "has no splits or tabs," and they want one muscle memory. — [wada.dev](https://wada-dev.com/en/blog/tmux-nested-passthrough-toggle/)

**WezTerm**

- lumenshell, updated 10 Nov 2026 (a guide, not a diary): native splits "drop the prefix key" and avoid "`TERM` or colour quirks," and each pane gets its own scrollback, mouse selection, find, and copy. They "don't keep your programs running after the app quits." WezTerm's multiplexer can persist via SSH/TLS domains and draw remote panes as native tabs, "The catch: a compatible version of WezTerm has to be installed on the remote system, and you're tied to WezTerm." — [lumenshell.dev](https://lumenshell.dev/alternatives/tmux)
- pzmarzly, 25 May 2024: fled "obscure multi-step keyboard shortcuts" and lists WezTerm's client-server model, beside VS Code Remote SSH, as what still works over SSH if you refuse tmux's keys. No claim they completed the switch. — [HN 40476410](https://news.ycombinator.com/item?id=40476410)
- A tuios comparison, versions checked Oct 2026 (tmux 3.8, WezTerm 20240203, Ghostty 1.3.1): WezTerm is "the one terminal here that is also a real multiplexer," and "the last stable WezTerm release is from February 2024." Ghostty "has no detach and no multiplexer of its own." This is a feature matrix, not a complaint post. — [tuios.dev](https://tuios.dev/docs/comparison)

**Warp**

- No primary "I left tmux because Warp" post was found. Warp's own docs describe native split panes (macOS `⌘D` / `⌘⇧D`, drag to reorder, close with `⌘W`) with no prefix and no mention of tmux. — [Warp split panes](https://docs.warp.dev/terminal/windows/split-panes/)
- The terminal-test page says Warp "turns every [underline] style into a plain one," which is a Warp limitation, not a reason people leave tmux. — [terminal.ninja](https://terminal.ninja/tools/terminal-test/)
- The macOS setup guide (secondary) calls Warp "a different paradigm; polarising," aimed at people new to the CLI, and says that with Ghostty, iTerm2, or WezTerm splits "you don't need tmux locally. You need it for remote work." — [grandfactor](https://grandfactor.github.io/macos-setup/09-terminal-and-shell.html)

**What they are not fleeing**

- Remote persistence. Every switch essay that mentions servers keeps tmux or screen there. chrisamiller (June 2024) is the positive statement of the thing switchers still want: laptop lid closed, session alive on the cluster. spottedmarley on Brandur's HN thread: leaving tmux is "the very same moment I suddenly need terminal access from another machine. Every time." — [HN 40599889](https://news.ycombinator.com/item?id=40599889); [HN 49835035](https://news.ycombinator.com/item?id=49835035)

### Inferences

- The migration story in 2024-2026 is local-only. People drop tmux where the terminal already has panes, a clipboard, and a scrollback, and they keep tmux where the machine is remote, old, or not theirs.
- Zellij is the escape from tmux's learning and config costs. Ghostty (and WezTerm, in guides more than in diaries) is the escape from tmux as an extra terminal in the middle: prefix, swallowed hyperlinks and images, clipboard and scrollback that are not the host's.
- Warp is a product with native panes. This research did not find users narrating a tmux exit toward it, so it should not be listed as a measured "fleeing" destination.
- Going back is common and sourced (jwr, dinkleberg, mehdix, bermudev's split, Brandur's "for remote sessions"). The reason is availability and debugged persistence, not a denial of the UX complaints.

### Gaps

- Warp: no user post-mortem of leaving tmux was found. Do not infer motives from the feature list.
- WezTerm: the sourced material is mostly comparison guides plus one HN commenter naming it as an option. A first-person "I switched from tmux to WezTerm panes because..." essay was not in this pass.
- Herdr is named by Brandur as something he is experimenting with, with no complaints or praise attached.
- Scores were not retrieved for the smaller HN comments that recommend Zellij, so those are "a comment in a larger thread," not a measured consensus. The 225-point thread is about whether multiplexers are a bad idea; the Zellij remarks inside it are a side discussion.
