#!/bin/sh
# End-to-end desktop bench (M40 Task 10 Step 1).
#
# Builds the Tauri app (release by default; --debug for a debug build) and
# runs it with PTYRA_DESK_BENCH=1. The app starts its own server on a short
# /tmp location, times 1000 keystrokes and 1000 full 200x60 CellCanvas
# repaints, prints two lines, and exits.
#
# keys: performance.now() from the UI sendKeys invoke of one printable char
# until CellCanvas finishes painting the screen whose cells contain that
# echoed char at the expected cursor cell. The prompt editor holds keys
# until Enter, so the bench first runs sleep 120 to yield the editor; the
# tty still echoes. Backspace after each key keeps the line from wrapping.
# Five warmup keys are not counted.
#
# repaint: times the CellCanvas paint (draw) of a fully dirty 200x60 screen
# at the window devicePixelRatio. The printed number is draw time only.
# Screens are pushed into the same CellCanvas subscribe path. Five warmup
# frames are not counted.
#
# Prints exactly:
#   keys p50 X p99 Y
#   repaint p50 X p99 Y
# in milliseconds with 2 decimals. Exits 0 on success, non-zero on failure
# or a 120 s timeout of the bench run.
set -eu
cd "$(dirname "$0")/.."
ROOT=$(pwd)
PROFILE=release
for arg in "$@"; do
  case "$arg" in
    --debug) PROFILE=debug ;;
    --release) PROFILE=release ;;
    *)
      echo "usage: scripts/desk-bench.sh [--debug|--release]" >&2
      exit 2
      ;;
  esac
done

export GHOSTTY_VT_DIR="${GHOSTTY_VT_DIR:-$ROOT/vendor/libghostty-vt/install}"
if [ "$PROFILE" = release ]; then
  export PTYRA_PROFILE=release
  TAURI_FLAGS=""
else
  unset PTYRA_PROFILE || true
  TAURI_FLAGS="--debug"
fi

# Build output stays off stdout so a successful run prints exactly two lines.
(
  cd "$ROOT/apps/desktop"
  # shellcheck disable=SC2086
  npx tauri build $TAURI_FLAGS
) >&2

BUNDLE="$ROOT/target/$PROFILE/bundle/macos/ptyra.app/Contents/MacOS/ptyra-desktop"
PLAIN="$ROOT/target/$PROFILE/ptyra-desktop"
if [ -x "$BUNDLE" ]; then
  BIN="$BUNDLE"
elif [ -x "$PLAIN" ]; then
  BIN="$PLAIN"
else
  echo "desk-bench: built binary not found" >&2
  exit 1
fi

OUT=$(mktemp /tmp/desk-bench-out.XXXXXX)
ERR=$(mktemp /tmp/desk-bench-err.XXXXXX)
APP_PID=""
KEEP=0
cleanup_bench() {
  if [ -n "$APP_PID" ] && kill -0 "$APP_PID" 2>/dev/null; then
    kill -TERM "$APP_PID" 2>/dev/null || true
    sleep 0.2
    kill -KILL "$APP_PID" 2>/dev/null || true
  fi
  if [ -n "$APP_PID" ]; then
    DIR="/tmp/pdb$APP_PID"
    if [ -f "$DIR/ptyra.pid" ]; then
      SPID=$(tr -d ' \n' < "$DIR/ptyra.pid")
      if [ -n "$SPID" ]; then
        kill -TERM "$SPID" 2>/dev/null || true
        sleep 0.2
        kill -KILL "$SPID" 2>/dev/null || true
      fi
    fi
    if [ "$KEEP" = 0 ]; then
      rm -rf "$DIR"
    fi
  fi
  rm -f "$OUT" "$ERR"
}
trap cleanup_bench EXIT

PTYRA_DESK_BENCH=1 "$BIN" >"$OUT" 2>"$ERR" &
APP_PID=$!
DEADLINE=$(( $(date +%s) + 120 ))
while kill -0 "$APP_PID" 2>/dev/null; do
  NOW=$(date +%s)
  if [ "$NOW" -ge "$DEADLINE" ]; then
    echo "desk-bench: timed out after 120 s" >&2
    cat "$ERR" >&2 || true
    exit 1
  fi
  sleep 0.2
done
set +e
wait "$APP_PID"
STATUS=$?
set -e
if [ "$STATUS" -ne 0 ]; then
  KEEP=1
  echo "desk-bench: app exited $STATUS" >&2
  cat "$ERR" >&2 || true
  cat "$OUT" >&2 || true
  exit 1
fi

KEYS=$(grep -E '^keys p50 [0-9]+\.[0-9]{2} p99 [0-9]+\.[0-9]{2}$' "$OUT" | tail -n 1 || true)
REPAINT=$(grep -E '^repaint p50 [0-9]+\.[0-9]{2} p99 [0-9]+\.[0-9]{2}$' "$OUT" | tail -n 1 || true)
if [ -z "$KEYS" ] || [ -z "$REPAINT" ]; then
  echo "desk-bench: missing result lines" >&2
  cat "$ERR" >&2 || true
  cat "$OUT" >&2 || true
  exit 1
fi
printf '%s\n%s\n' "$KEYS" "$REPAINT"
