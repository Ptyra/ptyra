#!/bin/sh
# Builds the Orca plugin into target/orca-plugin/, the contents of Ptyra/orca-plugin.
# It holds the manifest, the worker, the built panel and the README, and no tests.
set -eu
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/target/orca-plugin"

npm --prefix "$ROOT/web" run build:orca >&2

# Keep .git, so the folder can stay a clone of Ptyra/orca-plugin between builds.
mkdir -p "$OUT"
find "$OUT" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
mkdir -p "$OUT/worker"
cp "$ROOT/apps/orca/orca-plugin.json" "$ROOT/apps/orca/README.md" "$OUT/"
cp "$ROOT/apps/orca/worker/main.mjs" "$ROOT/apps/orca/worker/bridge.mjs" "$OUT/worker/"
cp -R "$ROOT/apps/orca/panel" "$OUT/panel"
echo "$OUT"
