#!/bin/sh
# Install Tuinamp from its latest release, with no Rust and nothing to
# build: Linux (x86_64, arm64) and Termux on Android (aarch64,
# armv7).
#
#   curl -fsSL https://raw.githubusercontent.com/giquo/tuinamp-jukebox/master/get.sh | sh
#
# Options, after `sh -s --` when piped:
#   --prefix DIR   where to install (default ~/.local; Termux: $PREFIX)
#   --version X    a given release (1.1.0) instead of the latest
#   --uninstall    take it out again (same prefix)
#
# On Linux it installs the program in DIR/bin, and its menu entry and
# Larry as its icon, so it shows up among your apps. For everyone on the
# computer: `| sudo sh -s -- --prefix /usr/local`.
# Your settings, library and playlists are never touched.
set -eu

repo=giquo/tuinamp-jukebox
prefix=
version=
uninstall=false

say() { printf '%s\n' "$*"; }
die() { printf 'get.sh: %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
    case $1 in
        --prefix) [ $# -ge 2 ] || die "--prefix needs a folder"; prefix=${2%/}; shift ;;
        --prefix=*) prefix=${1#--prefix=}; prefix=${prefix%/} ;;
        --version) [ $# -ge 2 ] || die "--version needs a number"; version=${2#v}; shift ;;
        --version=*) version=${1#--version=}; version=${version#v} ;;
        --uninstall) uninstall=true ;;
        -h | --help)
            say "Usage: get.sh [--prefix DIR] [--version X] [--uninstall]"
            say "Installs Tuinamp from https://github.com/$repo/releases"
            exit 0 ;;
        *) die "unknown option: $1 (see --help)" ;;
    esac
    shift
done

# Where it runs, and so which release file it takes.
termux=false
if [ -n "${TERMUX_VERSION:-}" ] || case ${PREFIX:-} in *com.termux*) true ;; *) false ;; esac; then
    termux=true
fi
os=$(uname -s)
arch=$(uname -m)
if $termux; then
    # What Termux itself is built for, if dpkg can say: a 64-bit processor
    # may have a 32-bit Android, where uname still says aarch64.
    arch=$(dpkg --print-architecture 2>/dev/null) || arch=$(uname -m)
    case $arch in
        aarch64 | arm64) asset_arch=android-aarch64 ;;
        arm | armv7* | armv8l) asset_arch=android-armv7 ;;
        *) die "Termux on $arch: there are only aarch64 and armv7 builds. Try: pkg install rust && cargo install tuinamp" ;;
    esac
    [ -n "$prefix" ] || prefix=${PREFIX:?}
elif [ "$os" = Linux ]; then
    case $arch in
        x86_64 | amd64) asset_arch=linux-x86_64 ;;
        aarch64 | arm64) asset_arch=linux-arm64 ;;
        *) die "no ready-made build for Linux on $arch. With Rust: cargo install tuinamp" ;;
    esac
    [ -n "$prefix" ] || prefix=$HOME/.local
elif [ "$os" = Darwin ]; then
    die "no ready-made build for macOS yet. With Rust (https://rustup.rs): cargo install tuinamp"
else
    die "for $os, see https://github.com/$repo#installing"
fi

bin=$prefix/bin/tuinamp
apps=$prefix/share/applications
icons=$prefix/share/icons/hicolor
doc=$prefix/share/doc/tuinamp

# The menus and icon themes notice new files sooner when told.
refresh() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database -q "$apps" 2>/dev/null || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -q -t "$icons" 2>/dev/null || true
    fi
}

if $uninstall; then
    rm -fv "$bin"
    if ! $termux; then
        rm -fv "$apps/tuinamp.desktop" "$icons/256x256/apps/tuinamp.png"
        rm -rfv "$doc"
        refresh
    fi
    say "Tuinamp uninstalled from $prefix."
    exit 0
fi

command -v curl >/dev/null 2>&1 || die "it needs curl (Termux: pkg install curl)"
command -v tar >/dev/null 2>&1 || die "it needs tar"
if command -v sha256sum >/dev/null 2>&1; then
    sha256() { sha256sum "$1" | cut -d' ' -f1; }
elif command -v shasum >/dev/null 2>&1; then
    sha256() { shasum -a 256 "$1" | cut -d' ' -f1; }
else
    die "it needs sha256sum or shasum, to check the download"
fi

# The latest release's number, from where GitHub's "latest" link leads
# (no API, so no rate limit).
if [ -z "$version" ]; then
    url=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$repo/releases/latest") ||
        die "couldn't reach GitHub"
    version=${url##*/v}
    case $version in
        [0-9]*) ;;
        *) die "couldn't tell the latest version (from $url)" ;;
    esac
fi

name=tuinamp-$version-$asset_arch
base=https://github.com/$repo/releases/download/v$version
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

say "==> Downloading Tuinamp $version ($asset_arch)"
curl -fL --progress-bar -o "$tmp/$name.tar.gz" "$base/$name.tar.gz" ||
    die "couldn't download $base/$name.tar.gz"
curl -fsSL -o "$tmp/SHA256SUMS" "$base/SHA256SUMS" ||
    die "couldn't download the checksums ($base/SHA256SUMS)"
want=$(awk -v f="$name.tar.gz" '$2 == f || $2 == "*" f { print $1 }' "$tmp/SHA256SUMS")
[ -n "$want" ] || die "$name.tar.gz isn't in SHA256SUMS"
[ "$(sha256 "$tmp/$name.tar.gz")" = "$want" ] ||
    die "the download doesn't match its checksum; nothing was installed"

tar xzf "$tmp/$name.tar.gz" -C "$tmp"
src=$tmp/$name

say "==> Installing in $prefix"
mkdir -p "$prefix/bin"
# Through a temporary name, so a running tuinamp isn't overwritten
# in place.
cp "$src/tuinamp" "$bin.new"
chmod 755 "$bin.new"
mv -f "$bin.new" "$bin"
say "    $bin"

if ! $termux; then
    mkdir -p "$apps" "$icons/256x256/apps" "$doc"
    # The entry runs this copy by its full path: ~/.local/bin isn't on
    # every desktop session's PATH.
    sed "s|^Exec=tuinamp\$|Exec=$bin|" "$src/tuinamp.desktop" > "$apps/tuinamp.desktop"
    chmod 644 "$apps/tuinamp.desktop"
    cp "$src/tuinamp.png" "$icons/256x256/apps/tuinamp.png"
    cp "$src/LICENSE-MIT" "$src/LICENSE-APACHE" "$src/THIRD-PARTY-LICENSES.md" "$doc/"
    chmod 644 "$icons/256x256/apps/tuinamp.png" "$doc"/*
    refresh
    say "    $apps/tuinamp.desktop (Tuinamp Jukebox, among your apps)"
fi

case ":$PATH:" in
    *":$prefix/bin:"*) ;;
    *) say "Note: $prefix/bin isn't on your PATH; add it to run tuinamp by name." ;;
esac
command -v yt-dlp >/dev/null 2>&1 ||
    say "For YouTube and SoundCloud, also install yt-dlp: https://github.com/yt-dlp/yt-dlp"
say "Done. Run: tuinamp"
