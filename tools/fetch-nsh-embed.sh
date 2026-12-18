#!/usr/bin/env bash
set -euo pipefail

NSH_VERSION=0.10.1
BASE_URL="https://github.com/longbridge/nsh/releases/download/v$NSH_VERSION"
SHA256_IOS=58bf9d2789c7b3a522e8135797bb01423ebfb1a9a34c2cf389678264b72cb272
SHA256_ANDROID=0ca6a19943dd2a2bbde5deb31962554875a0c6e41e157e8a350dc4931d68b888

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
