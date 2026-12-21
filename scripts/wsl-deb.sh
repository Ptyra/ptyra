#!/bin/bash
# Branch builds ship the CLI before the next full Linux desktop release.
set -euo pipefail
cargo build --locked --release -p ptyra
stage=$(mktemp -d)
cleanup() {
    local pidfile="$stage/run/ptyra/ptyra.sock.pid"
    if [[ -s "$pidfile" ]]; then
        kill -TERM "$(cat "$pidfile")" || true
        # The detached server saves its layout before removing the pid file.
        for _ in {1..100}; do
            [[ -e "$pidfile" ]] || break
            sleep 0.1
        done
        if [[ -e "$pidfile" ]]; then
            echo "Ptyra did not shut down. Preserving $stage" >&2
            exit 1
        fi
    fi
    rm -rf "$stage"
}
trap cleanup EXIT
install -Dm755 target/release/ptyra "$stage/usr/bin/ptyra"
mkdir "$stage/DEBIAN"
cat >"$stage/DEBIAN/control" <<EOF
Package: ptyra-wsl
Version: 0~git$(git log -1 --format=%ct).$(git rev-parse --short HEAD)
Architecture: $(dpkg --print-architecture)
Maintainer: Ptyra contributors
Description: Ptyra terminal server for WSL2 development builds
Depends: libc6 (>= 2.35), libgcc-s1, libsqlite3-0, bash, curl, git
EOF
dpkg-deb --root-owner-group --build "$stage" "ptyra-linux-$(uname -m).deb"
# Exercise the packaged executable without changing the build host.
dpkg-deb -x "ptyra-linux-$(uname -m).deb" "$stage/extracted"
export HOME="$stage/home" XDG_RUNTIME_DIR="$stage/run" XDG_STATE_HOME="$stage/state"
mkdir -p "$HOME" "$XDG_RUNTIME_DIR"
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"view.attach","params":{}}' |
    "$stage/extracted/usr/bin/ptyra" bridge |
    python3 -c 'import json,sys; assert json.load(sys.stdin)["result"]["token"]'
