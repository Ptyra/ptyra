# M69 A Stopped Claude Code Pane Turns Green: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Report `idle` for a Claude Code pane when a person answers No or presses Escape.

**Architecture:** The `UserPromptSubmit` hook runs `ptyra hook claude watch`, which starts `ptyra hook claude watching` as a detached child and returns. That child follows the session record and writes one OSC 7701 report.

**Tech stack:** Rust, `serde_json`, `libc`. No new dependency.

**Spec:** `docs/superpowers/specs/2027-01-01-claude-interrupt-design.md` and PRD "A stopped Claude Code turn (M69)".

## Global constraints

- The hook prints nothing and exits 0, always. Claude Code adds a prompt hook's output to the conversation.
- No text from the record is printed, logged or sent.
- No new server method. No change for Codex or Grok.
- Plain hyphens. No agent name as co-author. Never edit CHANGELOG.md.
- Tests unset `PTYRA_*`, use their own HOME and folder, and leave no process.

## Review focus

- A line written in two parts: nothing is decided until its newline arrives.
- A record that does not exist yet: read it from its start once it appears.
- A large record on resume (over 100 MB): only what is added is read.
- A record replaced by a shorter one: start again from its start.
- A terminal that is gone: the helper ends without an error.

### Task 1: Decide from the record (Codex)

**Files:** Create `crates/ptyra/src/stopped.rs`; modify `crates/ptyra/src/lib.rs`.

**Produces:** `pub enum Entry { Stopped, Ended, Other, Ignored }` and `pub fn entry(line: &str) -> Entry`.

- `Stopped`: `type` is `user`, `isSidechain` is not true, `message.content` is a list, and its first item with `type` `text` has `text` starting with `[Request interrupted by user`.
- `Ended`: `type` is `system` and `subtype` is `turn_duration` or `stop_hook_summary`, and `isSidechain` is not true.
- `Other`: any other `user` or `assistant` entry that is not a sidechain.
- `Ignored`: everything else, and a line that is not JSON.

- [ ] Write unit tests for each row, for the same words in an assistant reply, in a `tool_result`, in a typed message (content is a string), later in a longer text, and in a sidechain entry. See them fail, implement, see them pass.

### Task 2: The helper (Codex)

**Files:** Modify `crates/ptyra/src/main.rs`, `crates/ptyra/src/report.rs`; test in `crates/ptyra/tests/stopped.rs` (new) and `crates/ptyra/tests/agent_report.rs`.

**Interfaces:**
- `report.rs`: `UserPromptSubmit` of Claude Code keeps `working` first and adds `[ -n "$PTYRA_HOOK" ] && "$PTYRA_HOOK" hook claude watch "$PPID" || true`. `$PPID` is Claude Code.
- `hook claude watch <pid>`: needs `PTYRA_REPORT` and `PTYRA_TTY`, a pid over 1, and an absolute `transcript_path` in the event. It does not need `PTYRA_SOCKET`. It takes the record's length now (0 when missing), starts `hook claude watching <pid> <path> <length>` with its own program, no input, output or error, and its own process group, and returns without waiting.
- `hook claude watching`: every 250 ms, ends if the pid is gone (`kill(pid, 0)` is `ESRCH`), then reads added whole lines. `Stopped` sets a mark. `Other` clears it. `Ended` ends the helper. When a read finds the mark set by an earlier read and no `Other` since, it writes the `idle` report for `claude` to `PTYRA_TTY`, without making it a controlling terminal, and ends. Share the writing with `report_cli`.

Tests, each running the real hook command from `ptyra hooks claude` with a stand-in for Claude Code (a `/bin/sh` that lives until the test ends it) and a plain file as `PTYRA_TTY`:

- [ ] `a_stop_reports_idle`: append a stop line; within 2 s the file holds exactly one `claude;idle` report.
- [ ] `a_queued_message_reports_nothing`: append a stop line and a user message together; after 1 s nothing is reported.
- [ ] `a_finished_turn_ends_the_helper`, `the_helper_ends_with_claude` (kill the stand-in): no helper process is left within 2 s, and nothing is reported.
- [ ] `old_stops_do_not_count`: a record that already holds a stop line reports nothing.
- [ ] `the_hook_prints_nothing_and_returns`: no output, exit 0, and back in under 1 s while the helper runs. Also for a missing token, a bad pid and bad JSON.
- [ ] One test for each line in Review focus.
- [ ] See them fail, implement, see them pass. `cargo fmt --all`, `cargo clippy -p ptyra --all-targets -- -D warnings`.

### Task 3: Docs (Codex)

**Files:** `site/docs/agents.md`.

- [ ] Say that a Claude Code pane turns green when you answer No or press Escape, "Coming in the next release.", that Escape before Claude has produced anything does not, and that ssh panes do not.

### Task 4: Real Claude Code (Claude, then the user)

- [ ] In a throwaway server: No, Escape during a command, Escape while writing, a queued message, a normal reply, and background work. Read `pane.list` each time.
- [ ] No helper left after `/exit` and after `kill -9`.
- [ ] 200 timed runs of the prompt hook.
- [ ] Full suite, then tick `MILESTONES.md` with proof. Ask before pushing or rebuilding the app.
