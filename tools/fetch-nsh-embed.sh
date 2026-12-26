#!/usr/bin/env bash
set -euo pipefail

NSH_VERSION=0.11.1
BASE_URL="https://github.com/longbridge/nsh/releases/download/v$NSH_VERSION"
SHA256_IOS=3d01eb66dca7d8f3402506ca27c8c5fe0778e7606e972faf5f62d4787e1d6541
SHA256_ANDROID=9102f125ad1effbe613f8ba07bb566d066819c179c7f1775907211337ca4e2c8

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST="${NSH_EMBED_ROOT:-$ROOT/.nsh-embed}/$NSH_VERSION"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/nsh-embed.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

fetch() {
    local platform="$1" sha="$2" must="$3"
    local zip="nsh-embed-$platform.zip" out="$DEST/$platform"
    if [ -f "$out/.sha256" ] && [ "$(cat "$out/.sha256")" = "$sha" ] && [ -e "$out/$must" ]; then
        echo "$out"
        return
    fi
    local work="$WORK/$platform"
    mkdir -p "$work"
    echo "fetch-nsh-embed: downloading $BASE_URL/$zip" >&2
    curl -fsSL --retry 3 -o "$work/$zip.sha256" "$BASE_URL/$zip.sha256"
    published="$(awk '{print $1; exit}' "$work/$zip.sha256")"
    [ "$published" = "$sha" ] || {
        echo "fetch-nsh-embed: $zip.sha256 says $published, pinned is $sha" >&2
        exit 1
    }
    curl -fsSL --retry 3 -o "$work/$zip" "$BASE_URL/$zip"
    (cd "$work" && echo "$sha  $zip" | shasum -a 256 -c - >&2)
    unzip -q "$work/$zip" -d "$work/x"
    [ -e "$work/x/nsh-embed-$platform/$must" ] || {
        echo "fetch-nsh-embed: $zip has no nsh-embed-$platform/$must" >&2
        exit 1
    }
    rm -rf "$out"
    mkdir -p "$DEST"
    mv "$work/x/nsh-embed-$platform" "$out"
    echo "$sha" > "$out/.sha256"
    echo "$out"
}

case "${1:-all}" in
    ios) fetch ios "$SHA256_IOS" NativeShell.xcframework/Info.plist ;;
    android) fetch android "$SHA256_ANDROID" nsh.aar ;;
    all)
        fetch ios "$SHA256_IOS" NativeShell.xcframework/Info.plist
        fetch android "$SHA256_ANDROID" nsh.aar
        ;;
    *)
        echo "usage: $0 [ios|android|all]" >&2
        exit 2
        ;;
esac
