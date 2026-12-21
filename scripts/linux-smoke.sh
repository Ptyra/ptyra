#!/bin/bash
# Run in an isolated Xvfb session after installing the deb.
set -eu
root=$(mktemp -d)
export XDG_RUNTIME_DIR="$root" XDG_STATE_HOME="$root/state" HOME="$root"
export APPIMAGE_EXTRACT_AND_RUN=1 SHELL=/bin/bash
socket="$root/ptyra/ptyra.sock"
"$@" &
app=$!
cleanup() {
    kill "$app" 2>/dev/null || true
    if [[ -f "$socket.pid" ]]; then
        kill -TERM "$(cat "$socket.pid")" 2>/dev/null || true
    fi
    wait "$app" 2>/dev/null || true
    rm -rf "$root"
}
trap cleanup EXIT
for i in {1..60}; do
    kill -0 "$app"
    if [[ -S "$socket" ]] && xdotool search --onlyvisible --name ptyra >/dev/null; then
        ptyra extension list | grep '"extensions"'
        exit 0
    fi
    sleep 1
done
echo "Ptyra did not open its window and control socket" >&2
exit 1
