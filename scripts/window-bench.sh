#!/bin/sh
# Times full 200x60 redraws of the native window's Metal renderer (M35).
#
# Every row gets new text each frame, so every row is shaped and drawn. The
# first five frames warm the glyph atlas and are not counted. Prints
# "frames N p50 X p99 Y" in milliseconds. The budget is p99 under 8 ms on the
# reference machine in MILESTONES.md, M35.
set -eu
cd "$(dirname "$0")/.."
cargo build --release -q -p ptyra
cargo build --release -q --manifest-path extensions/window/Cargo.toml
exec extensions/window/target/release/ptyra-window --bench "${1:-1000}"
