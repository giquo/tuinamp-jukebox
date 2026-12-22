# Tuinamp Jukebox — Feature List

Tuinamp Jukebox is inspired by Winamp, Musicmatch Jukebox and Windows Media Player. It aims to bring a modern TUI look to playing local audio and streams from the terminal.

- Built in **Rust** with **Ratatui** (+ crossterm), as a project to learn the language.
- AI assisted, for production speed and for explanations during development.
- Uses **Nerd Fonts** glyphs for buttons, with a plain Unicode/ASCII fallback when they're not available.
- Keyboard-first (vim motions), with mouse support added on top.

> Legend: `❓` = open question / decision pending. `(later)` = not MVP.

[`layout-mockup.md`](layout-mockup.md) has the drafts of the tabbed layout up to 0.12.0. The
layout since 0.13.0 (a sidebar picking the view) is described in [Sidebar and views](#sidebar-and-views-done-0130)
below and in the [manuals](manuals/player.md).

---

## List of features

### Music Player Panel
Displays the track currently playing. On a tall screen it runs across the top, the width of
the screen; on a shorter one it's a transport bar at the bottom (two rows of
waveform, the track and the controls), and the whole Player is in Now Playing. (done, 0.13.0)

#### Head unit
- Show the current time of the playing track. Clicking it (or a key) cycles between **elapsed time** and **remaining time** (shown negative, e.g. `-02:47`).
- Show the quality: bitrate in kbps (plus sample rate, e.g. `320 kbps · 44.1 kHz`; mark VBR).
- Show the tempo in BPM under the sample rate, from the tags or worked out from the sound, local files and online songs. Not on the radio.
- Show a bar visualization (spectrum analyzer via FFT), plus other views: peak caps, mirror (up/down and left/right), line, oscilloscope, VU meter, LED, dots, luminance, and off (the name in braille dots). (done, `␣ v` cycles them)
- Show the track name (scroll/marquee if too long, Winamp style).
- Show the album art, square and as tall as the visualizer: real pixels in kitty / Ghostty (kitty graphics protocol), half blocks elsewhere. (done)
- Larry, the sheep, where a track has no art, centered in a square frame. (done, 0.10.1; centered in 0.13.0)
- Shuffle, repeat and EQ in the column right of the visualizer, under the quality and speed.

#### Control Buttons
- **Previous track**, disabled if there isn't one.
  - Always goes to the previous track, however far into this one (decided 2026-11-12).
  - With shuffle on, it follows what actually played (the shuffle history); Next after
    that replays the same tracks forward again, like a browser's back and forward.
- **Play/Pause**, toggles icon and action depending on whether the track is playing or paused.
- **Stop**. Resets the position to 0; Play afterwards starts the same track from the beginning.
- **Next track**, disabled if there isn't one.
- **Position seek bar**: a waveform the width of the Player, two rows tall (both channels combined, played part highlighted), computed once per track in the background and cached in the library DB. Plain bar while it computes and on the radio.
- The transport buttons and the volume in one row under the seek bar. (0.13.0)
- **Volume bar**, with a clickable speaker button to mute/unmute.
- **Shuffle** button.
- **Repeat** button, cycles through: `repeat playlist` → `repeat single track` → `off`.
- **Playback speed**: 0.25×, 0.5×, 0.75×, 1×, 1.25×, 1.5×, 1.75×, 2×, shown next to the seek bar. (done, 0.5.0: `[` / `]`, `Backspace` for 1×)
  - Keeps the pitch (time-stretching), so voices don't sound higher or lower.
- **A-B repeat**: loop part of a track between a start time and an end time, typed in two
  fields (`mm:ss`). (done, 0.5.0: `b` marks A and B, `B` types them)

#### Playback engine (later)
- Gapless playback.
- ReplayGain (track/album).
- Crossfade (done: Settings → General → Player, 0-5 s).
- **Equalizer** (10-band, Winamp style) with presets. (done, 0.10.0: bands an octave apart from 31 Hz to 16 kHz and a preamp, ±12 dB; 12 presets and your own in `config.toml`; `E` or the Player's EQ toggle)

---

### Playlists
In the sidebar (since 0.13.0): **Current** (the playlist) and every saved playlist as an entry
of its own, showing its tracks. Until 0.12.0 a panel with 3 tabs: Playlist | Manage | Queue.

**Play next vs Playlist priority:** tracks marked to play next play first, after the current
one; then playback resumes the playlist (or what the library started) where it left off
(Winamp/foobar style).

**Shuffle and repeat** (decided 2026-11-12, library added 2026-11-13): on the playlist,
shuffle is a shuffled order where every track plays once before any repeats. Playing from
the library, it shuffles the tracks after the one started. Tracks marked to play next never
shuffle; of the repeat modes only repeat-one works on them, and they're never looped.

#### Playlist
Holds the list of tracks being played. The user can save those tracks as a new playlist or overwrite a saved one.

- Display the list of tracks to be played, highlighting the current one.
- The current playlist is **always editable** (reorder, remove, add).
- If it was loaded from a saved playlist, display its name. If it has been modified since loading, mark it dirty with `*` (e.g. `Current · Discovery*` in the sidebar).
- **Save** button: overwrites the saved playlist it came from. Disabled if it isn't a saved playlist or there are no changes.
- **Save as** button: saves the tracks as a new playlist.
- Clear playlist.
- Info: total time and track count.

#### Saved Playlists
Each one is an entry in the sidebar, under Playlists, showing its tracks; the Playlists heading
lists them all with their total time and track count. On one:
- Load (replace current playlist) / append to current playlist / play it next.
- Edit (rename).
- Delete (with confirmation).

Storage: `.m3u8` files in `~/.local/share/tuinamp/playlists/`, so other players can open them. (done)
Keys: `Ctrl+s` / `␣ p s` save, `␣ p a` save as; on a saved playlist `Enter` load, `a` append, `e` play next, `R` rename, `d` delete.

#### Play next (done, 0.13.0; the Queue until 0.12.0)
- `e` marks a track, an artist (all its tracks), a VISUAL selection, a playlist row, a saved
  playlist or a YouTube song to play right after the current track, in the order marked.
- Each one goes once played or skipped; then playback goes back to the playlist (or library)
  on the track after the one they interrupted.
- Now Playing's Up next shows them after the current track.
- They survive a restart, with the session.
- Until 0.12.0 this was the Queue, a tab of its own (Enter, `d`, `J`/`K`, `␣ q c`); it was
  retired for being little used.

### Now Playing (done, 0.13.0)
The sidebar's first entry (`1`, `g n`, or a tap on the bar's track; `Esc` or `g n` again goes
back): the whole Player and **Up next**, what plays in order: what played (dimmed), the
current track, the tracks marked to play next, then the rest.
- Later: a full-screen Now Playing for phones, like SoundCloud's Android app.

### Sidebar and views (done, 0.13.0)
A sidebar on the left, like Winamp's media library and Windows Media Player, picks what the
view on its right shows: Now Playing; Library (Artist, Album Artist, Album, Recently Added,
Recently Played, Never Played); Radio; Playlists; Online. Moving over a local view shows it
at once; YouTube's lists open with Enter. `h` / `l` close and open its branches.
- Below 90 columns it's a drawer over the view (Ctrl+h or ☰ opens it, picking a view closes it).
- `1`-`5` go to its views top to bottom; `g` + an initial to each.

### Library
Until 0.12.0 the Main Panel had tabs (Library | Radio | YouTube) and the library 3 sub-panes,
Musicmatch style (Album Artist, Album, Tracks). Since 0.13.0, like Windows Media Player's:

- **Artist** / **Album Artist** list the artists, with **All**; Enter opens one: its albums.
- **Album** shows every album. Each album is a block: its cover (loaded on a thread of its
  own, only for the albums on screen), title, album artist, year and genre, tracks and
  length, format and quality, plays and when last; its tracks on the right, a "Disc n" row
  over each disc on albums with more than one.
- **Recently Added**, **Recently Played**, **Never Played**: lists of tracks with the table's
  columns.
- A details panel under the albums and lists: the selected track's file, quality, size,
  plays, dates and path.
- `}` / `{` next album / this one's start; `f` / `F` + a letter jump to an artist or album.
- Tracks with no Album Artist tag fall back to Artist. Compilations are grouped under "Various Artists".
- Playing order for "All": album artist → year → album → disc → track number. (done)
- Enter / double tap on a track plays it and the rest of what the view shows after it, without
  touching the playlist, and stops there: the playlist doesn't follow on. Enter in the
  playlist plays the playlist. `p` appends to the playlist, `e` plays next. (done)
- **Search / filter** (`/`, vim style) across artist/album/title.
- Sorting options: albums by name and year (done); tracks by any column, `o` / `O` (done, 0.8.0; in the albums, within each one); date added (the Recently Added view, 0.13.0).
- Library management:
  - Configurable music folders.
  - Initial scan plus rescan (later: file watching for changes).
  - Tag cache in SQLite so startup doesn't re-read every file.
- Tag editing: see [Tag editor](#tag-editor-done-020-file-name-helpers-in-060) below.

#### Tag editor (done, 0.2.0; file-name helpers in 0.6.0)
The library shows tags exactly as they are in the files (no automatic merging of
"THE MIDNIGHT FOXES" and "The Midnight Foxes"), so the user can spot inconsistencies
and fix them here.

- **Single-track dialog:** a form with title, artist, album artist, album, year, genre,
  track number/total, disc number/total, compilation flag. Read-only info below it:
  path, format, duration, bitrate, sample rate.
- **Bulk editing:** edit several tracks at once. The selection comes from:
  - an artist in the artist list (all its tracks), or
  - a visual selection (`v`) in the albums or the track lists (`v`, `}`, `k`: an album).
  Fields with the same value on every selected track show that value; fields that differ
  show `<multiple values>` and are left untouched unless the user types something.
  Typical uses: fix the album artist or year of a whole album, mark an album as a compilation.
- Bulk helpers: auto-number tracks in the current order (done, 0.2.0); fill tags from the
  file name (`%track% - %title%`) and vice versa (done, 0.6.0: the "From filename" and
  "Rename files" rows, for one track or many). Renamed files keep their play counts and
  waveforms, and the playlist, the tracks marked to play next, the session and saved
  playlists follow them.
- Before saving, show a summary ("Change album artist on 14 files?") and ask to confirm.
- Writing uses `lofty` (it writes ID3v2, Vorbis comments, MP4 atoms...). After a save, update
  the SQLite row straight away so the library refreshes without a rescan.
- Files that can't be written (WMA, unreadable tags, read-only folders) are listed with the reason.
- Keys: `i` (or `␣ t i`) opens the editor on the selection; `␣ t b` starts a VISUAL
  selection; `Space` picks single tracks in VISUAL. `e` is kept for play next. (done)

#### Radio Station
- Play Icecast/Shoutcast HTTP streams (MP3, AAC-LC, Ogg Vorbis), also through `.m3u` / `.pls` links. (done)
- HE-AAC v1 and v2 (AAC+) in full, Ogg Opus with its song titles, and HLS (`.m3u8`) stations in MPEG-TS or AAC pieces, with ID3 song titles. (done, 0.11.0)
- Show "now playing" from the stream's ICY metadata. (done)
- Station list with add / edit / delete / reorder, saved to `~/.config/tuinamp/stations.conf`. (done)
- Example stations, one of each format; an update adds new ones once, and deleted ones stay deleted. (done, 0.11.0)
- Record what plays to a file, as sent (no re-encoding), from now (`r`) or from minutes back (`R`), like radio-tui. (done)
- An animated ASCII tabletop radio under the list. (done)
- Not yet: encrypted HLS streams and HLS in fragmented MP4 pieces (2 of 120 popular HLS stations).
- Later: station discovery via the radio-browser.info API; favorites.

#### YouTube Music (optional, since 0.4.0)
- No official API: would rely on yt-dlp or an unofficial client (like a port of `ytmusicapi`).
- These break often and are in a terms-of-service gray area, so keep this as the last, optional feature.
- Draft (done): search YouTube's public catalogue through `yt-dlp` (`ytsearch`), play a
  song, add it to the playlist or play it next. A song plays while it downloads to
  `~/.cache/tuinamp/youtube/<id>.m4a` (seeking once it's all there), then
  plays like a file.
  The Playlist and Up next mark YouTube songs with the YouTube logo.
- Done: play a YouTube link from the clipboard (`Ctrl+v`, or a terminal paste), copy a
  song's link (`y`) from the results, Playlist or Player.
- Done: Settings → YouTube shows the cache (each song, its size and when it last played,
  and the total), deletes one song or all of them, and cleans up at startup the songs
  not played in a number of days (off by default).
- Done: sign in with a profile (a browser's cookies or a cookies.txt, through yt-dlp):
  your Liked videos, Liked music, Watch later and playlists, in the sidebar under YouTube
  since 0.13.0 (the My YouTube pane before).
- Done: search playlists too (`Tab` while typing the search); Enter opens one's songs, Esc
  comes back to the playlists found. Subscriptions (their latest 100 videos) and History in
  the sidebar with the other lists. A heart next to `>|` while a YouTube song plays: red on
  the usual background, white on red if you've liked it (from Liked videos, loaded in the
  background and kept in `~/.cache/tuinamp/youtube-liked.txt`). Liking from the app: not
  done (yt-dlp only reads; YouTube's web API didn't report likes reliably when tried).
- Done: pictures (YouTube's thumbnails, SoundCloud's artworks): the selected song's in a
  panel under the results, and its middle square as the album art when it plays. Kept in the
  cache as `<id>.art`.
- Done: SoundCloud too, as a second source in the same tab, renamed Online. `Tab` while
  typing the search goes YouTube → YouTube's playlists → SoundCloud. Songs come as AAC
  in fragmented MP4 over HLS (yt-dlp's own downloader, no ffmpeg), play while they
  download, and are kept in `~/.cache/tuinamp/soundcloud/<id>.m4a`. Links play when
  pasted (looked up first: they name a page, not an id). Go+ songs (a 30-second
  preview only) are left out. No SoundCloud playlist search (yt-dlp has none).
- Done: a SoundCloud user (Settings → Online, `[soundcloud] user`), whose Likes and
  Playlists show in the sidebar under Online. Their songs come in one by one (each
  looked up for its length, ~0.6 s), playable as they come; opening another list
  stops it. Signed in through the YouTube profile's browser, for private playlists.
  Go+ songs in full (needs the subscription's sign-in on every download): later.
- Later: YouTube Music's own song search (real artist / album, not the channel),
  seeking before the download is done, clearing the cache.

---

### UI / UX
- Album art display (done, 0.9.0: real pixels in kitty through `ratatui-image`, half blocks elsewhere; Larry, the sheep, where a track has none, since 0.10.1).
- Themes / color schemes, the TUI equivalent of Winamp skins. Built in: Terminal, Catppuccin Mocha, Tokyo Night, Nightfox, OneDark (`T` cycles, `--theme NAME` on start). The choice is kept in `config.toml` (done, 0.7.0).
- **User themes** (done, 0.7.0): create a theme in Settings → Theme (from scratch or
  starting from a copy of any theme), and edit or delete it later. Only user themes can be
  edited; built-in ones stay as they are. Each is a file in `~/.config/tuinamp/themes/`.
  - The editor shows the theme file's path in a read-only field. In it, vim `v` selects
    and `y` yanks (copies) the path, or a part of it.
- Nerd Font glyphs with a Unicode or ASCII fallback (done, 0.7.0: Settings → Theme `i`, `--glyphs`).
- Help overlay listing keybindings (done; on `F1` since 0.8.0, also `?` since 0.13.0 for
  keyboards without F1, like Android's in Termux). Since 0.13.0 in datarig's style: sections
  that fold, the one for where it was opened first, a search over every key, and Enter does
  what a key does.
- Status bar: current mode, key hints, messages. (done; normal mode shows only `F1 ? help`,
  dialogs still list their keys)
- After a key that waits for more (`g`, Space…), a panel at the bottom lists what can
  follow, like Neovim's which-key; a tap on one does it. (done, 0.13.0)
- Small screens: the Player as a bar, the sidebar as a drawer, covers and the details panel
  only where they fit. (done, 0.13.0; down to 40 columns for phones, with a phone-style Now
  Playing: the art big on top, the track centered under it, then the seek bar and the buttons)
- Long names: cut with `…` (measured by display width, so CJK fits), and the selected row of
  the focused list slides back and forth like the Player's track line: sidebar, artists,
  tracks, album blocks, playlists, Up next (the track playing), YouTube results, stations,
  help. The sidebar is 30 columns from 140 columns of screen (24 below), and rows inside a
  branch use one column for the arrow they don't have; your YouTube playlists go without an
  icon (the heading says what they are).
- Mouse support: click buttons, seek/volume bars, select list items, scroll.
  - Ratatui has no built-in click handling: store each widget's `Rect` and hit-test mouse events manually.

### Vim motions
- `j`/`k` move, `Ctrl-h/j/k/l` move focus between the Player, the sidebar and the view, `gg`/`G` top/bottom, `Ctrl-d`/`Ctrl-u` half page.
- Search mode (`/`) recolors the library panel (thick border + search color with the Terminal theme; elsewhere the SEARCH badge on the title row) and the status badge, so it's obvious where keys go.
- `/` search, `n`/`N` next/previous match.
- Number keys go to the sidebar's views, like cmus views: `1`-`5` Now Playing / Library / Radio / Playlists / Online (until 0.12.0 tabs: `1`-`3` Library / Radio / Youtube, `7`-`9` Playlist / Manage / Queue). `Tab` is free.
- `g` + an initial goes to a view: `g n` Now Playing, `g a` artists, `g l` albums, `g w` / `g h` / `g u` recently added / played / never played, `g r` radio, `g p` playlist, `g s` saved playlists, `g y` online, `g c` the current track.
- `c` play/pause (Space is the leader key); `<`/`>` previous/next; `-`/`+` volume; `m` mute.
- `dd` remove from the playlist, `p` paste (move tracks), `v` visual selection for multiple tracks.
- Keybindings remappable via config (done, 0.7.0: `[keys]` in config.toml, `tuinamp --keys` lists them).
- ❓ Modes: just Normal + Search, or also Visual/Command (`:save name`, `:q`)?

### System integration
- **MPRIS** (done, through `souvlaki`): media keys, desktop widgets, `playerctl`.
- Desktop notification on track change (optional).
- Last.fm / ListenBrainz scrobbling. (later)
- Lyrics (`.lrc` files, synced). (later)

### Config & state
- Config file in TOML (`~/.config/tuinamp/config.toml`): music folders, theme, keybindings, glyph mode, language (done, 0.7.0). What the app changes as it's used (volume, shuffle, repeat…) is in `~/.local/share/tuinamp/state.toml`.
- Languages: English, Español, Deutsch, Français, Italiano, Português (done, 0.7.0; Settings → Language).
- Restore last session: playlist, current track and position, volume, shuffle/repeat state.

### Distribution (1.0.0)
Release builds made by GitHub Actions from a version tag, attached to the GitHub release.

| Platform | Package | Notes |
|---|---|---|
| Debian, Ubuntu | `.deb` (x86_64, arm64) | `cargo-deb` |
| Fedora, openSUSE | `.rpm` (x86_64, arm64) | `cargo-generate-rpm` |
| Other Linux | `.tar.gz` binary (x86_64, arm64) | Built on an old glibc so it runs on older distributions; needs ALSA (`libasound`) |
| Termux | Android arm64 binary | Target `aarch64-linux-android` with the Android NDK (`cargo-ndk`). Termux uses Android's libc, so a Linux arm64 binary doesn't run there. Later maybe the Termux package repository |
| Windows | `.zip` with `tuinamp.exe`, `Tuinamp.bat` and `LEEME.txt` (x86_64) | `build.sh` makes it since 0.9.2. Still to port: `tuinamp ctl` off Unix sockets (named pipe, or leave it out) and the local time in recording names (seconds since 1970 for now) |
| macOS | universal binary `.tar.gz` (Apple Silicon + Intel) and a Homebrew tap | Built on GitHub's macOS runners. Unsigned: signing and notarizing need a paid Apple developer account; Homebrew installs don't hit the "unidentified developer" warning |

- Media keys outside Linux: souvlaki (MPRIS here) also drives Windows' and macOS' media controls.
- Paths: `dirs` gives each OS's own folders (AppData on Windows, `~/Library/Application Support`
  on macOS); the docs should say so instead of only `~/.config` / `~/.local/share`.
- `cargo-dist` can generate most of this (archives, Homebrew formula, installers); the `.deb`
  and `.rpm` come from their own tools.

---

## Technical notes

### Audio backend (decide first)
| Option | Pros | Cons |
|---|---|---|
| `rodio` + `symphonia` (pure Rust) | You learn the most; easy access to samples for the visualizer/EQ | Seeking, gapless, HTTP streaming are on you |
| `libmpv` bindings | Every format, radio, YouTube (via yt-dlp), gapless and EQ almost free | Less learning; visualizer samples are harder to get |

Proposed: hide the backend behind a `Player` trait so it can be swapped later.

### Architecture
- Audio runs on its own thread; the UI loop is separate.
- Communication over channels: `Command`s go to the player (play, pause, seek…), `Event`s come back (position, track ended, error).
- A single `App` state updated by messages (Elm-style), which keeps the borrow checker happy.

### Crates to look at
- `ratatui`, `crossterm`: UI and input.
- `rodio`, `symphonia`, `cpal`: audio.
- `rustfft`: visualizer.
- `lofty`: tag/duration reading.
- `rusqlite`: library cache.
- `serde` + `toml`: config.
- `mpris-server`: Linux media integration.
- `ratatui-image`: album art.

---

## Roadmap
1. Play a single local file: play/pause/stop/seek/volume, head unit with time + kbps. (done, 0.1.0)
2. Playlist: next/previous, shuffle, repeat. (done: 0.1.0, shuffle in 0.3.0)
3. Library: scan, 3-pane browser, SQLite cache. (done, 0.1.0: scan, cache, browser, search, themes; file watching later)
4. Queue + saved playlists. (done, 0.2.0 and 0.3.0)
5. Vim motions, config file, MPRIS. (done: vim motions, MPRIS; the config file in 0.7.0)
6. Tag editor: single-track dialog, then bulk editing (needs visual selection from step 5). (done, 0.2.0; file-name helpers in 0.6.0)
7. Visualizer, EQ, playback speed, A-B repeat. (done: visualizer, speed, A-B repeat in 0.5.0; the EQ in 0.10.0)
8. Radio. (done: streams, titles, station list, recording; HLS, HE-AAC and Opus in 0.11.0)
9. YouTube Music. (done for 0.4.0: search, links, cache, My YouTube; YouTube Music's own search later)
10. Layout: the Player on top, the Playlist beside or under the library, steps for every terminal size, album art in kitty. (done, 0.9.0)
11. Release candidate: polish, a license, the repository made public. (0.12.0)
12. A new look, after Winamp's media library and Windows Media Player, that fits small screens: the sidebar, the artist and album views, Now Playing, play next instead of the Queue, the datarig-style help, the which-key panel; and the documentation (README, manuals). (done, 0.13.0)
13. Distribution: deb, rpm, Linux binaries, Termux, Windows, macOS (for 1.0.0).
