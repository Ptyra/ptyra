#!/bin/sh
# Builds libghostty-vt, the terminal emulator the server links (M32, M33).
#
# Everything is pinned and checked by SHA-256: the Zig compiler, the Ghostty
# source, and the five Zig packages libghostty-vt needs. Downloads use curl.
# Zig's own downloader is not used: it failed in three ways on 2026-12-07 (see
# MILESTONES.md, M32 T3). The build follows Ghostty's offline route
# (nix/build-support/fetch-zig-cache.sh): unpack the packages into a package
# directory, then `zig build --system`.
#
# Output: vendor/libghostty-vt/install/{include,lib}. The ptyra build
# script links from there, or from $GHOSTTY_VT_DIR when that is set.
# Running it again after a finished build does nothing.
set -eu

VERSION=vt-1.0.2
ZIG=0.17.0
ROOT="$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)"
OUT="$ROOT/vendor/libghostty-vt"
WORK="$OUT/work"
INSTALL="$OUT/install"

# Hosted ARM runners support SVE. WSL and other Linux hosts may not.
BUILD_ID=$VERSION
set --
if [ "$(uname -s)" = Linux ]; then
  target="$(uname -m)-linux-gnu"
  BUILD_ID="$VERSION-$target-baseline"
  set -- "-Dtarget=$target" -Dcpu=baseline
fi

if [ -f "$INSTALL/VERSION" ] && [ "$(cat "$INSTALL/VERSION")" = "$BUILD_ID" ]; then
  echo "libghostty-vt $VERSION is already in $INSTALL"
  exit 0
fi

case "$(uname -m)-$(uname -s)" in
  arm64-Darwin) ZIG_TARGET=aarch64-macos ZIG_SHA=b607e9b9234790a008116ae5bdb71c6243b84b9fb42a53a9e70fde41c06c536a ;;
  x86_64-Darwin) ZIG_TARGET=x86_64-macos ZIG_SHA=4f9a1c5269aa17ebda5e6d3c2b89d6cbf36f7d2b22a0306e9ab98f25f95529c6 ;;
  x86_64-Linux) ZIG_TARGET=x86_64-linux ZIG_SHA=1cbe9df9f27e6b78d14ccbca43b6703a404ef79ef1c463de901d7f088d4e2026 ;;
  aarch64-Linux) ZIG_TARGET=aarch64-linux ZIG_SHA=9e8d11661d4ae3bd57702a3832781e23ad151dde5798e16a5ccd503f65234ff8 ;;
  *) echo "no pinned Zig $ZIG for $(uname -m)-$(uname -s)" >&2; exit 1 ;;
esac

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}

# fetch <url> <sha256> <file>: downloads once, and always verifies.
fetch() {
  if [ ! -s "$3" ]; then
    echo "fetching $1"
    curl -sSfL --retry 3 -o "$3.part" "$1"
    mv "$3.part" "$3"
  fi
  got="$(sha256 "$3")"
  if [ "$got" != "$2" ]; then
    echo "checksum mismatch for $1: expected $2, got $got" >&2
    rm -f "$3"
    exit 1
  fi
}

mkdir -p "$WORK/downloads"
DL="$WORK/downloads"

fetch "https://ziglang.org/download/$ZIG/zig-$ZIG_TARGET-$ZIG.tar.xz" "$ZIG_SHA" "$DL/zig.tar.xz"
fetch "https://github.com/ghostty-org/ghostty/archive/refs/tags/$VERSION.tar.gz" \
  c5c138c4a5673999b6678a4c7b48791c195ea86376cbb2221460a826eeaa16fc "$DL/ghostty.tar.gz"

# name|url|sha256 of the file|Zig package hash
PACKAGES='aro|https://deps.files.ghostty.org/aro-d0c8c4d9c55daa7ef6e40cf0f630a5b5e900989b.tar.gz|cbe70387fdec7ba9bdaea4c28f1ea4a09a771eec03fd8165bff1f9ae9f604daa|aro-0.0.0-JSD1QtuBNwCASyBtNF3pqTl_W3oAJQGEVyFAtrBSE_Pa
highway|https://deps.files.ghostty.org/highway-66486a10623fa0d72fe91260f96c892e41aceb06.tar.gz|87d4f8893ef4e08f224973608ffebf94268a81380ba79c12e8841968c80aa212|N-V-__8AAGmZhABbsPJLfbqrh6JTHsXhY6qCaLAQyx25e0XE
translate_c|https://deps.files.ghostty.org/translate_c-02ff0c523fb92a38939b04d0145c4a9602a74d56.tar.gz|e344433bcce14759529e58ea600e67d7c39846b1775b122f88db7cb4dad58591|translate_c-2.0.0-Q_BUWltOBwBYABF84EUL208pIFeUIwbBs29FmVBaafN5
uucode|https://deps.files.ghostty.org/uucode-1fb73433bba5d93366c57f23ff2e9d7939746500.tar.gz|9e574f5b72c07f426eb31e2604860f22ba0fc5f9ccb44ef44e3212a5e9001828|uucode-0.2.0-ZZjBPm6FVgBcY-79AHV8ckQj86z0JwOyVyj89VeZrEiv
wuffs|https://deps.files.ghostty.org/wuffs-7411f488fe2e2c205c3d3b3d28638b7356522930.tar.gz|17877d346f7988651d6c62e45b2e3b05c86809a6442c5e34612374b2a9719a1c|N-V-__8AAP5JWgCGP_AD0teWpa4krRvE9VPZzvviGdbmN4jI'

echo "$PACKAGES" | while IFS='|' read -r name url sum hash; do
  fetch "$url" "$sum" "$DL/$name.tar.gz"
done

rm -rf "$WORK/zig" "$WORK/src" "$WORK/shim" "$WORK/pkg" "$WORK/cache"
mkdir -p "$WORK/zig" "$WORK/src" "$WORK/shim" "$WORK/pkg"
tar xJf "$DL/zig.tar.xz" -C "$WORK/zig" --strip-components 1
tar xzf "$DL/ghostty.tar.gz" -C "$WORK/src" --strip-components 1
ZIG_BIN="$WORK/zig/zig"
export ZIG_GLOBAL_CACHE_DIR="$WORK/cache"

# Zig unpacks each package exactly as a build would, from the local files.
{
  printf '.{\n    .name = .fetch_shim,\n    .version = "0.0.0",\n'
  printf '    .fingerprint = 0x5d559c7454d9543b,\n    .paths = .{""},\n    .dependencies = .{\n'
  echo "$PACKAGES" | while IFS='|' read -r name url sum hash; do
    printf '        .%s = .{ .url = "file://%s", .hash = "%s" },\n' "$name" "$DL/$name.tar.gz" "$hash"
  done
  printf '    },\n}\n'
} >"$WORK/shim/build.zig.zon"
echo 'pub fn build(_: *@import("std").Build) void {}' >"$WORK/shim/build.zig"
(cd "$WORK/shim" && "$ZIG_BIN" build --fetch=needed --pkg-dir "$WORK/pkg" --cache-dir "$WORK/shim/.zig-cache")

# Ghostty versions itself from git. Without this it finds this repository, and
# a ptyra release tag stops the build.
export GIT_CEILING_DIRECTORIES="$WORK"

rm -rf "$INSTALL"
(cd "$WORK/src" && "$ZIG_BIN" build --system "$WORK/pkg" "$@" \
  -Demit-lib-vt -Demit-xcframework=false -Doptimize=ReleaseFast --prefix "$INSTALL")
echo "$BUILD_ID" >"$INSTALL/VERSION"
echo "libghostty-vt $VERSION is in $INSTALL"
