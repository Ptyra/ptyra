#!/bin/sh
# Builds the Orca plugin into target/orca-plugin/, ready to copy into its own Git repo.
# It holds the manifest, the worker, the built panel and the README, and no tests.
set -eu
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/target/orca-plugin"

npm --prefix "$ROOT/web" run build:orca >&2

rm -rf "$OUT"
mkdir -p "$OUT/worker"
cp "$ROOT/apps/orca/orca-plugin.json" "$ROOT/apps/orca/README.md" "$OUT/"
cp "$ROOT/apps/orca/worker/main.mjs" "$ROOT/apps/orca/worker/bridge.mjs" "$OUT/worker/"
cp -R "$ROOT/apps/orca/panel" "$OUT/panel"
echo "$OUT"
