<p align="center">
  <img src="assets/larry.png" alt="Larry, Tuinamp's sheep, drawn in block characters" width="240">
</p>

<h1 align="center">Tuinamp Jukebox</h1>

<p align="center">
  A music player for the terminal, in the spirit of Winamp and Musicmatch Jukebox.<br>
  Your music, internet radio, YouTube and SoundCloud, with the keyboard (vim keys) or the mouse.
</p>

<p align="center">
  <img src="assets/demo.gif" alt="Tuinamp playing: the library, the playlist, the visualizer and the player" width="720">
</p>

---

Tuinamp plays your music folders from a library you browse like Windows
Media Player's, artists and then their albums, each with its cover. A
sidebar, like Winamp's media library, picks what you see. A Winamp-style
player sits on top: the spectrum analyzer, the track's waveform as the
seek bar, the album art, a 10-band equalizer. On a small screen it
shrinks to a bar at the bottom, and the sidebar becomes a drawer; on a
phone held upright, Now Playing looks like a phone's music app. It
plays internet radio in every common format and records it, and, with
[yt-dlp](https://github.com/yt-dlp/yt-dlp) installed, searches and plays
YouTube and SoundCloud. It runs in any terminal on Linux, on Android through
[Termux](https://termux.dev), and on Windows.

Larry, up there, is Tuinamp's sheep. He stands where the album art goes
when a track has none, blinking while the music plays and asleep when it
doesn't.

## Features

- **Player:** play, pause, stop, previous and next, seeking on a two-row
  waveform, volume and mute, shuffle and repeat. The track's tempo in
  BPM, worked out from its sound. Speed from 0.25× to 2×
  keeping the pitch, A-B repeat, fade out and crossfade between tracks.
  A 10-band equalizer with presets and your own. Nine visualizer looks,
  from the spectrum to an oscilloscope and a VU meter, and off: the name
  in braille dots. Album art in real
  pixels in kitty, Ghostty and foot (sixel), in blocks everywhere else. Now Playing
  shows the whole player and what comes up next, and on a phone the art
  big on top, like a phone's music app.
  → [Player manual](manuals/player.md)
- **Library:** your music folders, scanned once and kept in a database,
  so it opens at once even with thousands of tracks. Artists (or album
  artists), then an artist's albums, every album a block with its cover,
  details, quality, plays and tracks. Recently added, recently played and
  never played. Search, jumping by album or by letter, and a tag editor
  for one track or many, with helpers to fill tags from file names and
  rename files from tags.
  → [Library manual](manuals/library.md)
- **Radio:** Icecast and Shoutcast stations, HLS (`.m3u8`), in MP3, AAC
  and HE-AAC, Opus, Vorbis and FLAC, with the song titles they send.
  Record what plays to a file, from now or from minutes back. A station
  list you edit, with an example of each format to start with.
  → [Radio manual](manuals/radio.md)
- **Online** (optional, needs yt-dlp): search YouTube (songs or
  playlists) and SoundCloud, paste links, play while it downloads.
  The selected song's thumbnail shows under the results, and it's the
  album art when it plays.
  Signed in to YouTube through your browser: your likes, Watch later,
  playlists, your subscriptions' latest videos and your history, and a
  heart in the Player for the songs you've liked. A SoundCloud user's
  likes and playlists, yours or anybody's.
  → [Online manual](manuals/online.md)
- **Playlists:** the playlist, saved playlists (`.m3u8`, so other players
  open them too), each one's tracks a click away in the sidebar, and play
  next (`e`) for what should come right after the current track. The
  session is kept: you're back where you left off.
  → [Playlists manual](manuals/playlists.md)
- **Settings:** themes (Catppuccin, Tokyo Night, Nightfox and more, or
  your own), keys you can remap, Nerd Font icons or plain ones, and six
  languages: English, Español, Deutsch, Français, Italiano, Português.
  Everything is in a `config.toml` you can edit by hand too.
  → [Settings manual](manuals/settings.md)
- **Your desktop:** media keys and the desktop's media controls (MPRIS)
  on Linux, a media notification on Termux, and `tuinamp ctl` to control
  it from scripts.

## Getting around

The sidebar on the left picks what the screen shows: **Now Playing**,
**Library** (Artist, Album Artist, Album, Recently Added, Recently
Played, Never Played), **Radio**, **Playlists** and **Online**. The
view it picks is on its right.

- `Ctrl+h` goes to the sidebar, `Ctrl+l` back to the view. In the
  sidebar, `j` `k` move and `Enter` opens.
- `1`–`5` go straight to its views, top to bottom. `g` and an initial go
  to each: `g n` Now Playing, `g a` artists, `g l` albums, `g r` radio,
  `g p` playlist, `g y` online… Press `g` (or `Space`, the leader key)
  and a panel at the bottom shows everything that can follow.
- `F1`, or `?` where there's no F1 (Android's keyboard), lists every key.
  Its search finds any of them, and `Enter` on one does it.
- With the mouse or a touch screen, tap anything: rows, buttons, the
  sidebar, ☰ on a narrow screen, the keys in the bottom panel.
- A name too long for its column ends in `…`; on the row the cursor is
  on, it slides so you can read it whole. It all fits down to 40 columns,
  for phones.

Every key is also in the [shortcuts cheat sheet](shortcuts.md).

## Installing

Every release has ready-made packages on the
[Releases page](https://github.com/giquo/tuinamp-jukebox/releases/latest):
Linux (`.deb`, `.rpm`, AppImage, `.tar.gz`, for x86_64 and arm64) and
Windows (a ZIP) and Termux on Android (aarch64, armv7). With Rust, `cargo install tuinamp` builds it from
[crates.io](https://crates.io/crates/tuinamp), also on macOS (see
[From source](#from-source-linux)).

On Linux (x86_64, arm64) and Termux, one line installs the latest
release, with no Rust and no sudo, in `~/.local` (on Termux, in `$PREFIX`):

```sh
curl -fsSL https://raw.githubusercontent.com/giquo/tuinamp-jukebox/master/get.sh | sh
```

It checks the download against the release's `SHA256SUMS`, and puts
Tuinamp among your apps with its icon. You end up with one copy: in
`~/.cargo/bin` if you have Rust, so `cargo install tuinamp` writes the
same file, else in `~/.local/bin` (Termux: `$PREFIX/bin`). One of yours
in another of these folders is removed. For everyone on the computer:
`… | sudo sh -s -- --prefix /usr/local`; to take it out again,
`… | sh -s -- --uninstall`.

### Updating

```sh
tuinamp update
```

It updates Tuinamp the way you installed it: get.sh's binary (Linux,
Termux) again in the same folder, the `.deb` or `.rpm` (downloaded,
checked, then `sudo apt install` / `sudo dnf install`), the AppImage in
place. In `~/.cargo/bin` it downloads the built binary too, so nothing
is compiled (`cargo install tuinamp` still works, and is what runs where
there's no binary, like macOS). Installed with winget:
`winget upgrade giquo.Tuinamp`.

### Requirements

- **[yt-dlp](https://github.com/yt-dlp/yt-dlp)**, on the `PATH`, for
  YouTube and SoundCloud. Everything else (your music, internet radio)
  works without it. YouTube changes often, so keep yt-dlp up to date:
  distribution packages, Debian's and Ubuntu's in particular, can lag
  behind and stop working.

  ```sh
  pipx install yt-dlp              # any Linux (or the official binary from its releases)
  sudo pacman -S yt-dlp            # Arch
  sudo dnf install yt-dlp          # Fedora
  pkg install python && pip install yt-dlp   # Termux
  winget install yt-dlp.yt-dlp     # Windows
  brew install yt-dlp              # macOS
  ```

  Tuinamp never comes with yt-dlp: you install it yourself.

### Linux

Download the package for your system from the
[latest release](https://github.com/giquo/tuinamp-jukebox/releases/latest)
(`amd64`/`x86_64` for most PCs, `arm64`/`aarch64` for a Raspberry Pi and
the like), then:

```sh
# Debian, Ubuntu
sudo apt install ./tuinamp_*_amd64.deb
# Fedora, openSUSE
sudo dnf install ./tuinamp-*.x86_64.rpm
```

The packages put **Tuinamp Jukebox** among your apps, with Larry as its
icon, opening in your terminal.

- **AppImage** (x86_64, any distribution, nothing to install):
  `chmod +x tuinamp-*-x86_64.AppImage`, then run it from a terminal.
- **`.tar.gz`**: the program, its desktop entry and icon. Put `tuinamp`
  somewhere on your `PATH`.

Run `tuinamp`, or open it from your apps. It starts with `~/Music`;
Settings (`Space` `,`) takes other folders.

### Windows

Download `tuinamp-<version>-windows-x86_64.zip` from the
[latest release](https://github.com/giquo/tuinamp-jukebox/releases/latest),
unzip it anywhere, and open `Tuinamp.bat`: it opens Tuinamp in Windows
Terminal. `LEEME.txt` in the ZIP has the details, in Spanish.

The program isn't signed, so Windows may warn about it the first time
(SmartScreen: **More info** → **Run anyway**).

### Termux (Android)

Download `tuinamp-<version>-android-aarch64.tar.gz` from the
[latest release](https://github.com/giquo/tuinamp-jukebox/releases/latest)
into the phone's Downloads (`android-armv7` instead if
`dpkg --print-architecture` says `arm` in Termux: an older or cheaper
device, with a 32-bit Android), then, in Termux (it needs Android 8 or
newer):

```sh
termux-setup-storage    # once, to reach Downloads
tar xzf ~/storage/downloads/tuinamp-*-android-*.tar.gz
cp tuinamp-*-android-*/tuinamp $PREFIX/bin/
tuinamp
```

Or build it on the phone:

```sh
pkg install rust git
git clone https://github.com/giquo/tuinamp-jukebox
cd tuinamp-jukebox
cargo build --release
cp target/release/tuinamp $PREFIX/bin/
```

For the media notification with its buttons, also install the
[Termux:API](https://wiki.termux.com/wiki/Termux:API) app and
`pkg install termux-api`.

### From source (Linux)

1. Install [Rust](https://rustup.rs), and what building needs: a C
   compiler and, on Linux, the ALSA sound library's headers.

   ```sh
   # Debian, Ubuntu
   sudo apt install build-essential pkg-config libasound2-dev
   # Fedora
   sudo dnf install gcc pkgconf-pkg-config alsa-lib-devel
   # Arch
   sudo pacman -S base-devel alsa-lib
   ```

2. Install it from [crates.io](https://crates.io/crates/tuinamp):

   ```sh
   cargo install tuinamp
   ```

   That puts `tuinamp` in `~/.cargo/bin`. For the app entry with its
   icon too, build it from the repository instead:

   ```sh
   git clone https://github.com/giquo/tuinamp-jukebox
   cd tuinamp-jukebox
   ./install.sh
   ```

   `install.sh` builds Tuinamp and puts it in `~/.local`: the program in
   `~/.local/bin`, and the app entry with its icon. For everyone on the
   computer: `cargo build --release`, then `sudo ./install.sh /usr/local`.
   `./install.sh --uninstall` takes it out again.

   On macOS (untested so far), `cargo install tuinamp` builds it and
   puts `tuinamp` in `~/.cargo/bin`; it needs no ALSA.

   For the Windows ZIP from Linux: `./build.sh x86_64-pc-windows-gnu`
   (with that Rust target and MinGW) makes
   `dist/tuinamp-<version>-windows-x86_64.zip`.

### Optional

- A [Nerd Font](https://www.nerdfonts.com) in your terminal for the icons
  (without one, Settings → Theme `i` switches to plain symbols).
- [kitty](https://sw.kovidgoyal.net/kitty/), [Ghostty](https://ghostty.org)
  or [foot](https://codeberg.org/dnkl/foot) to see album art in real pixels.

## Where things are kept

| | Linux, Termux | macOS | Windows |
|---|---|---|---|
| Settings, stations, themes | `~/.config/tuinamp/` | `~/Library/Application Support/tuinamp/` | `%APPDATA%\tuinamp\` |
| Library, playlists, session | `~/.local/share/tuinamp/` | `~/Library/Application Support/tuinamp/` | `%APPDATA%\tuinamp\` |
| Radio recordings | `~/Music/tuinamp-radio/` | `~/Music/tuinamp-radio/` | `Music\tuinamp-radio\` |

Settings → About shows the exact folders.

Once a day Tuinamp asks GitHub whether there's a newer version, and says
so, with the command that updates it (it downloads nothing itself; see
[Updating](#updating)). Settings → General → Update check turns that
off.

## Command line

```text
tuinamp [FOLDER...]          open Tuinamp, scanning these folders
tuinamp scan [FOLDER...]     scan only, print a report
tuinamp import PLAYLIST...   copy .m3u/.m3u8 files into your playlists
                             (--replace: over the one of the same name)
tuinamp export [NAME...]     copy saved playlists to this folder (no NAME: list them)
tuinamp completions bash     Tab completion: add `source <(tuinamp completions bash)` to ~/.bashrc
tuinamp ctl play-pause|play|pause|stop|next|prev
                             control the running Tuinamp (for media keys)
tuinamp update               update to the latest release, the way it was installed
tuinamp --theme NAME         start with a theme (remembered)
tuinamp --glyphs nerd|unicode|ascii
tuinamp --keys               list every key
tuinamp --version
```

## License

Tuinamp is free software, under the [MIT](LICENSE-MIT) or
[Apache 2.0](LICENSE-APACHE) license, at your choice: use it, change it,
share it. Larry's art is by giquo.

It's built in Rust with [ratatui](https://ratatui.rs),
[rodio](https://github.com/RustAudio/rodio),
[symphonia](https://github.com/pdeljanov/Symphonia),
[rusty_aac](https://crates.io/crates/rusty_aac),
[opus-pure](https://crates.io/crates/opus-pure),
[lofty](https://github.com/Serial-ATA/lofty-rs) and many more; each
keeps its own license.


## Disclaimer (Author's note)

Hi! I'm Giquo, and this is the first time I do a project like this, I hope you enjoy and you like it, and have a little bit of a blast from the past with this music player.\
I worked on this from 3 different machines: Debian, Fedora and Termux, tried my best to cover everything I could, doing the QA as well, mentioning this for any Windows/Mac users that want to give it a try and you find issues, I'm trying to make it dummy easy to use the most I can and know ATM.\
The translation is 100% done by the agent, I hope it's fine, so any of you that speaks any of the optional configurable languages will be my testers on this, sorry in advance if anything doesn't sound ... coherent.\
Feel free to report, I cannot promise I'll cover everything, but I'll try my best, I already made Tuinamp my own and only music player daily and think it will be that way from now on, maybe.\


## Manuals

[Player](manuals/player.md) ·
[Library](manuals/library.md) ·
[Radio](manuals/radio.md) ·
[Online](manuals/online.md) ·
[Playlists](manuals/playlists.md) ·
[Settings](manuals/settings.md)

What changed in each version is in the [changelog](CHANGELOG.md).
