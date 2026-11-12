#!/usr/bin/env bash
# Release builds named after the version and platform, in dist/:
#
#   ./build.sh                        this machine's platform
#   ./build.sh x86_64-pc-windows-gnu  one or more Rust targets
#   ./build.sh all                    this machine + Windows
#
# Gives e.g. dist/tuinamp-0.1.0-linux-x86_64 and
# dist/tuinamp-0.1.0-windows-x86_64.exe. The version comes from
# Cargo.toml, so bump it there.
set -euo pipefail
cd "$(dirname "$0")"

# `cargo pkgid` prints e.g. "path+file:///…/tuinamp-jukebox#tuinamp@0.1.0";
# the version is what's after the last "@" (or "#" on older cargo).
pkgid=$(cargo pkgid)
version=${pkgid##*[@#]}
host=$(rustc -vV | sed -n 's/^host: //p')

case "${1:-}" in
    "") targets=("$host") ;;
    all) targets=("$host" x86_64-pc-windows-gnu) ;;
    *) targets=("$@") ;;
esac

# A Rust target (arch-vendor-os-abi) as a short "os-arch".
platform() {
    local arch=${1%%-*} os
    case $1 in
        *windows*) os=windows ;;
        *android*) os=android ;;
        *apple-darwin*) os=macos ;;
        *linux*) os=linux ;;
        *) os=${1#*-} ;;
    esac
    echo "$os-$arch"
}

mkdir -p dist
for target in "${targets[@]}"; do
    echo "==> $target"
    cargo build --release --target "$target"
    ext=""
    [[ $target == *windows* ]] && ext=".exe"
    out="dist/tuinamp-$version-$(platform "$target")$ext"
    cp "target/$target/release/tuinamp$ext" "$out"
    echo "    $out ($(du -h "$out" | cut -f1))"
done
