#!/bin/bash
# A scripted stand-in for a coding agent, for demo recordings only.
# It prints progress and reports its state to its pane with `ptyra report`,
# the same way a real agent's hooks do.
name=$1
# Hands the finished reply to ptyra, so the pane header offers to copy it.
reply() { printf '{"last_assistant_message":"%s"}' "$1" | ptyra hook codex reply >/dev/null; }
say() { printf '%s\n' "$1"; sleep "${2:-0.7}"; }
ptyra report "$name" working
case $name in
claude)
  say "Reading src/routes/auth.ts"
  say "Reading src/middleware/limit.ts"
  say "Editing src/routes/auth.ts  +24 -3"
  say "Running npm test"
  n=0
  while :; do n=$((n + 1)); say "  ✓ auth > rate limit $n" 1.4; done
  ;;
codex)
  say "Planning the nav refactor"
  say "Editing src/components/Nav.tsx"
  say "Editing src/components/Menu.tsx"
  say "Running npm test" 1.2
  say "✓ 41 tests passed"
  say "Ready for review" 0.2
  reply "The nav is now a menu. All 41 tests pass."
  ptyra report "$name" done
  read -r
  ;;
grok)
  # The Yes in the banner types y. Real agents do not echo it.
  stty -echo
  say "Reading migrations/0042_add_index.sql"
  say "Plan ready: 2 changes" 0.2
  ptyra report "$name" blocked
  read -r answer
  if [ "$answer" = y ]; then
    ptyra report "$name" working
    say "Applying migration to staging" 1.2
    say "✓ Migration applied" 0.2
    ptyra report "$name" done
  else
    say "Skipped" 0.2
    ptyra report "$name" idle
  fi
  read -r
  ;;
esac
