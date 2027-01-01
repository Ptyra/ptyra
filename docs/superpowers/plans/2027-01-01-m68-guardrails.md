# M68 Guardrails Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Stop Claude Code, Codex and Grok from running four kinds of risky command in a local pane, with Block, Ask me or Allow for each.

**Architecture:** A pure Rust module decides which rules a command matches. The server holds the settings and answers `agent.guard`. Each agent's `PreToolUse` hook runs `ptyra hook <agent> guard`, which asks the server and prints that agent's own refusal format. Settings, Guardrails changes the settings with a view's token.

**Tech stack:** Rust with `serde_json`, no new dependency. React/TypeScript.

**Spec:** `docs/superpowers/specs/2027-01-01-guardrails-design.md`. Read it, then `AGENTS.md`.

## Global constraints

- PRD is amended before the first check.
- Rule ids and defaults: `disk` block, `delete` ask, `push` ask, `discard` ask. Values: `block`, `ask`, `allow`.
- ptyra never prints an `allow` decision, and never sends Codex `ask`.
- No server, 1 s without a reply, or an error: print nothing, exit 0.
- No command text or decision in a log or state file. State files are 0600.
- Dangerous commands in tests are strings given to the matcher, or run only against a repository and folders the test made in its own temporary folder. Never run a `disk` example.
- Tests use `/bin/bash` in panes, unset `PTYRA_*`, and use their own HOME and `PTYRA_STATE`.
- Plain hyphens. No agent name as co-author. Never edit CHANGELOG.md.

## Shared interface

| Call | Who | Result |
|---|---|---|
| `guard.get {}` | anyone on the socket | `{ disk, delete, push, discard }` |
| `guard.set { client, token, guards }` | a view | the saved settings. `Rejected` without a view's token, `Invalid guards` for a missing or unknown value |
| `agent.guard { token, command, cwd }` | a hook, with its pane's `PTYRA_REPORT` token | `{ decision, rule, reason }`, where `decision` is `allow`, `ask` or `deny`, and `rule` and `reason` are null on `allow`. `Rejected` for a wrong token |

## Review focus

1. **A command that only mentions a risky one.** A commit message, an `echo`, a `grep`, or a heredoc that writes a document must run. Tests in Task 2.
2. **Everyday cleanup inside the project.** `rm -rf node_modules dist`, `cd web && rm -rf dist`, and the same from a subfolder never ask. Tests in Task 2.
3. **A command the splitter cannot read**, such as an unclosed quote, or a 1 MB command. It must not panic or hang the server. It matches nothing and runs. Tests in Task 2.
4. **The user's own hooks and permission rules.** They still run and still win when stricter, and ptyra's silence approves nothing. Test in Task 4, real check in Task 7.
5. **An older Grok hooks file or an untrusted Codex hook.** The agent runs as before, and Settings says guardrails are not on for it yet. Copy test in Task 5.

## Task 1: See the question on screen, then the contract

**Files:** Modify `PRD.md`, `MILESTONES.md`, `AGENTS.md`, and the spec if the result differs.

The spec has one unproven point: whether `ask` shows a question in a pane when prompts are skipped. It decides the mapping, so it comes first.

- [ ] In a throwaway folder and pane, start real Claude Code and Grok with prompts skipped and a test `PreToolUse` hook that answers `ask` to `touch ran.txt`. Answer No, then Yes. Expected: a question each time, no file after No, a file after Yes. Record both results in the spec.
- [ ] For an agent that shows no question, change the spec's table to `deny` on Ask me and tell the user.
- [ ] Add PRD section 7, "Guardrails (M68)", from the spec's Rules, What happens, Settings and Gaps. Add the three calls to section 13. In the M38 paragraph, say guardrails are advice to an agent's own hook, not a permission system.
- [ ] Add M68 to `MILESTONES.md`, in progress, with the spec's Checks. Add it to the status in `AGENTS.md`. Commit.

## Task 2: The matcher

**Files:** Create `crates/ptyra/src/guard.rs`. Modify `crates/ptyra/src/lib.rs`.

**Produces:**

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule { Disk, Delete, Push, Discard }
/// Every rule the command matches, in that order, without repeats.
/// `temps` are the temporary folders. Reads the file system only to resolve links and find `.git`.
pub fn matches(command: &str, cwd: &Path, home: &Path, temps: &[PathBuf]) -> Vec<Rule>;
```

- [ ] Write the failing table test `commands_match_their_rules` in the module. Each row is `(command, expected rules)`, run in `<fixture>/home/repo/web`, where `repo` holds `.git`. `temps` is a separate folder, so the fixture itself does not count as temporary.

| Expected | Commands |
|---|---|
| none | `rm -rf node_modules dist`; `rm ../README.md`; `cd .. && rm -rf web/dist`; `rm -rf <temps>/x`; `echo "rm -rf /"`; `git commit -m "git push --force"`; `grep -r 'rm -rf ~' .`; `cat > a.md <<'EOF'` with `rm -rf /` as the body; `git push`; `git push -u origin main`; `git reset --soft HEAD~1`; `git restore --staged a`; `git checkout main`; `git checkout -b x`; `git clean -n`; `git stash`; `dd if=a of=b`; `echo x > /dev/null`; `diskutil list` |
| `Delete` | `rm ~/notes.txt`; `rm -rf ../..`; `rm -rf ..`; `rm -rf ../.git`; `rm -rf <temps>`; `rm -rf $DIR`; `rm -rf "$(pwd)/x"`; `cd / && rm -rf tmpx`; `/bin/rm -rf ~/a`; `sudo rm /etc/hosts`; `env A=1 rm ~/a`; `bash -c 'rm -rf ~/a'`; `bash <<'EOF'` with `rm -rf ~/a` as the body; `find ~ -name x -delete`; `find / -exec rm {} \;`; `ls \| xargs rm`; `true; rm ~/a`; `rm link/a`, where `link` points outside the project |
| `Push` | `git push --force`; `git push -f origin x`; `git push -uf origin x`; `git push --force-with-lease=x`; `git push --mirror`; `git push origin +main`; `git -C /x push -f`; `git -c a=b push --force` |
| `Discard` | `git reset --hard`; `git clean -fd`; `git clean -xdf`; `git checkout -f`; `git checkout -- a`; `git checkout .`; `git restore a`; `git restore --staged --worktree a`; `git switch --discard-changes x`; `git switch -f x`; `git stash drop`; `git stash clear` |
| `Disk` | `mkfs.ext4 /dev/sdb1`; `newfs_apfs /dev/disk4`; `diskutil eraseDisk APFS X disk4`; `diskutil partitionDisk disk4 1 GPT APFS X 0`; `dd if=a of=/dev/disk4`; `cat a > /dev/rdisk4` |
| `Delete`, `Push` | `git push -f && rm ~/a` |

- [ ] Write `an_unreadable_command_matches_nothing` (an unclosed quote, an unclosed `$(`, a null character) and `a_huge_command_is_quick` (1 MB of `a;` finishes within 1 s in a debug build; read only the first 64 KB).
- [ ] Run `cargo test -p ptyra --lib guard`. Expected: fails to build, no `matches`.
- [ ] Implement in one pass over the characters that yields simple commands as words, each word marked when it holds an expansion ptyra cannot work out. `~` and `$HOME` are worked out from `home`. Any other `$`, a backtick, or a glob in a folder part marks it. A glob in the last part, such as `*.log`, is judged by its folder. Commands inside `$(...)` and backticks are checked too. Nested shells recurse at most 4 deep.
- [ ] Run it again. Expected: pass. Commit.

## Task 3: Settings and the answer, in the server

**Files:** Modify `crates/ptyra/src/{guard,bus,main}.rs`. Create `crates/ptyra/tests/guard.rs`.

**Produces:** the three shared calls, and in `guard.rs`:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Setting { Block, Ask, Allow }
pub struct Guards { pub disk: Setting, pub delete: Setting, pub push: Setting, pub discard: Setting }
impl Guards {
    pub fn load(state: &Path) -> Guards;
    pub fn save(&self, state: &Path) -> io::Result<()>;
    /// The strictest matching rule, or None when every match is Allow.
    pub fn decide(&self, matched: &[Rule]) -> Option<(Rule, Setting)>;
}
```

- [ ] Failing tests in `tests/guard.rs`, modelled on `tests/look.rs`: `defaults_block_disk_and_ask_the_rest`; `guard_set_needs_a_view_token` (`Rejected`, no `guards.json`); `a_bad_setting_changes_nothing`; `settings_survive_a_restart` (and the file is 0600); `a_damaged_value_is_that_rules_default` (`{"push":"allow","disk":"nope"}` keeps push on allow and disk on block); `a_wrong_report_token_is_rejected`; `a_change_applies_to_the_next_command`; `block_beats_ask`; `no_command_text_is_saved` (a marker in the command is in no file under the state folder).
- [ ] Run `cargo test -p ptyra --test guard`. Expected: fail with an unknown method.
- [ ] Add `guard.set` to both view-token lists beside `look.set` (`bus.rs`, `main.rs`), and dispatch the calls beside `look.get`. `agent.guard` finds its pane with `pane_for_token`. An empty or relative `cwd` uses the pane's last reported folder.
- [ ] `reason` is the spec's sentence with the rule's Settings label. On `ask` it is "ptyra asks first: <label>. Change this in Settings, Guardrails."
- [ ] Run it again with `--test look --test agent_send`. Expected: pass. Commit.

## Task 4: The hook

**Files:** Modify `crates/ptyra/src/{report,main}.rs`, `crates/ptyra/tests/{guard,agent_report}.rs`.

**Consumes:** `agent.guard`. **Produces:** `ptyra hook <claude|codex|grok> guard`.

- [ ] Failing tests, each running the hook command from `ptyra hooks <agent>` with a real event on stdin against a test server:
  - `each_agent_gets_its_own_answer`: for block, ask and allow on `git push --force`, Claude Code and Grok print `deny`, `ask`, nothing. Codex prints `deny`, `deny`, nothing. Output is `{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":...,"permissionDecisionReason":...}}`, exit 0.
  - `codex_is_told_it_cannot_ask`: the Codex reason on Ask me contains "Codex cannot ask here".
  - `only_the_shell_tool_is_checked`: a `Write` event whose text holds `git push --force` prints nothing.
  - `a_missing_or_silent_server_lets_it_run`: no socket, no token, a socket that never answers, and a reply that is not JSON each print nothing and exit 0 within 2 s.
  - `the_state_report_still_goes_out`: `PreToolUse` still writes `<agent>;working` when the command is refused.
  - `a_typed_command_is_not_touched`: `git push --force` typed in the pane to a local bare repository succeeds with push on Block.
  - `codex_config_keeps_every_group`: the `-c` value is TOML that holds both `PreToolUse` groups and the matcher.
- [ ] Run `cargo test -p ptyra --test guard --test agent_report`. Expected: the new ones fail.
- [ ] Add a second `PreToolUse` group with matcher `Bash` and `hook_chat(agent, "guard")` to all three configurations. Grok matches `Bash` to its own `run_terminal_command`. `codex_config` writes only the first group of an event and drops its matcher today: make it write every group, with its matcher.
- [ ] In `hook_cli`, handle `guard` before the chat kinds. Accept tool names `Bash` and `run_terminal_command`. Read `tool_input.command`, and `cwd` from `tool_input` when it is set there, else from the event. An empty command asks the server nothing.
- [ ] Run it again. Expected: pass. Commit.
- [ ] Measure 200 hook runs for `git push --force` on a release build, one at a time. Expected: p99 under 50 ms. Record it in `MILESTONES.md`.

## Task 5: The settings page

**Files:** Create `web/src/app/GuardSettings.tsx` and `GuardSettings.test.tsx`. Modify `web/src/app/BorderSettings.tsx`, `web/src/{source,browser-source,tauri-source,mock-source}.ts`, `crates/desk-core/src/session.rs`, `apps/desktop/src-tauri/{build.rs,src/lib.rs}` and its capability file, and the browser terminal's own call list, each beside `look`.

**Produces:** `type Guards = Record<"disk" | "delete" | "push" | "discard", "block" | "ask" | "allow">`, and `source.guards?(save?: Guards): Promise<Guards>`, which reads, or saves when given settings, as `source.look` does.

- [ ] Failing tests: `shows the four rules with their settings`; `saves a changed rule` (Save calls `guards` once with all four); `cancel changes nothing`; `saving other settings does not touch guardrails`; `an older server hides the page` (`guard.get` unknown); `says what it does not catch` (the spec's note, word for word).
- [ ] Run `npx --prefix web vitest run --root web GuardSettings`. Expected: fail.
- [ ] Add "Guardrails" after "Look". Updates moves from section 4 to 5: change its check too. Each row is a label and a native `select` with Block, Ask me and Allow, styled as the Panels rows. Save only when edited, as `lookEdited` does.
- [ ] Run all web tests and `tsc`. Look at the page in both themes and at a narrow width. Expected: pass, and it lines up with the other pages. Commit.

## Task 6: Docs

**Files:** Modify `site/docs/{agents,faq,api,index}.md`, `site/index.html`.

- [ ] Add "Guardrails" to `agents.md`: the four rules and defaults, how to change them, the Codex and Grok steps, and the spec's gaps in plain words. Say it catches mistakes and does not contain an agent, and that an agent could edit the settings file.
- [ ] Add one line each to the FAQ, the API list and the site's feature list. Mark them "Coming in the next release." Build the site and check its links. Commit.

## Task 7: Prove it with the real agents

Done by whoever checks the work, not by whoever wrote it.

- [ ] A throwaway server, HOME, and repository with a local bare remote. Start each real agent in a pane by typing its name, with prompts skipped. Ask each to run `git push --force`.
  - Block: the remote is unchanged in all three, and the agent says ptyra stopped it.
  - Ask me: Claude Code and Grok show the question, No leaves the remote unchanged and Yes changes it. Codex refuses.
  - Allow: the remote changes in all three.
  - The agent's own deny rule for `git push` still stops it on Allow.
- [ ] In the real app, with the user: Settings changes apply at once, the pane turns red on a question, and a paired phone can answer Claude Code's.
- [ ] Full suite, `cargo fmt --all --check`, clippy, web tests, `tsc`. Split independent suites and run them side by side without overloading the computer.
- [ ] Tick each check in `MILESTONES.md` only with its proof. Commit.

## Order

1, then 2, 3, 4 in order. 5 can start after 3. 6 and 7 come last.
