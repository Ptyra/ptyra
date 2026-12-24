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
        server=$(cat "$socket.pid")
        kill -TERM "$server" 2>/dev/null || true
        # It saves its state on the way out, into the directory removed below.
        for i in {1..100}; do
            kill -0 "$server" 2>/dev/null || break
            sleep 0.1
        done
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
