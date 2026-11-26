#!/usr/bin/env bash
# Install TUInamp from this folder: the program, its menu entry
# (tuinamp.desktop, so it shows up among your apps and opens in a
# terminal) and Larry as its icon. Linux and other freedesktop systems.
#
#   ./install.sh                  for you alone, in ~/.local (no sudo)
#   sudo ./install.sh /usr/local  for everyone (build first, as you:
#                                 cargo build --release)
#   ./install.sh --uninstall      takes it all out again (same prefix)
#
# It builds the release program first (cargo build --release), or, with
# no Rust installed, takes a target/release/tuinamp copied in.
# Your settings, library and playlists are never touched.
set -euo pipefail
cd "$(dirname "$0")"

uninstall=false
prefix="$HOME/.local"
for arg in "$@"; do
    case $arg in
        --uninstall) uninstall=true ;;
        -h | --help) sed -n '2,13s/^# \{0,1\}//p' "$0"; exit 0 ;;
        *) prefix=${arg%/} ;;
    esac
done

bin="$prefix/bin/tuinamp"
apps="$prefix/share/applications"
icons="$prefix/share/icons/hicolor"
doc="$prefix/share/doc/tuinamp"

# The menus and icon themes notice new files sooner when told.
refresh() {
    command -v update-desktop-database >/dev/null && update-desktop-database -q "$apps" 2>/dev/null || true
    command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$icons" 2>/dev/null || true
}

if $uninstall; then
    rm -fv "$bin" "$apps/tuinamp.desktop"
    rm -fv "$icons"/*/apps/tuinamp.png "$icons/scalable/apps/tuinamp.svg"
    rm -rfv "$doc"
    refresh
    echo "TUInamp uninstalled from $prefix."
    exit 0
fi

# Up to date with the code here (quick when it already is). Without cargo,
# a program built elsewhere and copied in will do; as root (sudo), the one
# you built, so target/ doesn't fill with root's files.
if [[ $EUID -eq 0 && -x target/release/tuinamp ]]; then
    :
elif command -v cargo >/dev/null; then
    echo "==> Building the release program (a few minutes the first time)"
    cargo build --release
elif [[ ! -x target/release/tuinamp ]]; then
    echo "No target/release/tuinamp, and no cargo to build it (https://rustup.rs)." >&2
    exit 1
fi

echo "==> Installing in $prefix"
install -Dm755 target/release/tuinamp "$bin"
# The entry runs this copy by its full path: ~/.local/bin isn't on every
# desktop session's PATH.
mkdir -p "$apps"
sed "s|^Exec=tuinamp$|Exec=$bin|" assets/tuinamp.desktop > "$apps/tuinamp.desktop"
chmod 644 "$apps/tuinamp.desktop"
for icon in assets/icons/hicolor/*/apps/tuinamp.*; do
    install -Dm644 "$icon" "$icons/${icon#assets/icons/hicolor/}"
done
install -Dm644 -t "$doc" LICENSE-MIT LICENSE-APACHE
refresh

echo "    $bin"
echo "    $apps/tuinamp.desktop (TUInamp Jukebox, among your apps)"
echo "    $icons/…/apps/tuinamp.png, .svg"
case ":$PATH:" in
    *":$prefix/bin:"*) ;;
    *) echo "Note: $prefix/bin isn't on your PATH; add it to run tuinamp by name in a terminal." ;;
esac
