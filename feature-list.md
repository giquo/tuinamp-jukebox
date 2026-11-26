# TUInamp Jukebox — Feature List

TUInamp Jukebox is inspired by both Winamp and Musicmatch Jukebox. It aims to bring a modern TUI look to playing local audio and streams from the terminal.

- Built in **Rust** with **Ratatui** (+ crossterm), as a project to learn the language.
- AI assisted, for production speed and for explanations during development.
- Uses **Nerd Fonts** glyphs for buttons, with a plain Unicode/ASCII fallback when they're not available.
- Keyboard-first (vim motions), with mouse support added on top.

> Legend: `❓` = open question / decision pending. `(later)` = not MVP.

See [`layout-mockup.md`](layout-mockup.md) for the ASCII layout.

---

## List of features

### Music Player Panel
Displays the track currently playing.

#### Head unit
- Show the current time of the playing track. Clicking it (or a key) cycles between **elapsed time** and **remaining time** (shown negative, e.g. `-02:47`).
- Show the quality: bitrate in kbps (plus sample rate, e.g. `320 kbps · 44.1 kHz`; mark VBR).
- Show a bar visualization (spectrum analyzer via FFT), plus other views: peak caps, mirror (up/down and left/right), line, oscilloscope, VU meter, LED, dots, luminance. (done, `␣ v` cycles them)
- Show the track name (scroll/marquee if too long, Winamp style).
- Show the album art, square and as tall as the visualizer: real pixels in kitty / Ghostty (kitty graphics protocol), half blocks elsewhere. (done)

#### Control Buttons
- **Previous track**, disabled if there isn't one.
  - Always goes to the previous track, however far into this one (decided 2026-11-12).
  - With shuffle on, it follows what actually played (the shuffle history); Next after
    that replays the same tracks forward again, like a browser's back and forward.
- **Play/Pause**, toggles icon and action depending on whether the track is playing or paused.
- **Stop**. Resets the position to 0; Play afterwards starts the same track from the beginning.
- **Next track**, disabled if there isn't one.
- **Position seek bar**: a waveform two rows tall (both channels combined, played part highlighted), computed once per track in the background and cached in the library DB. Plain bar while it computes and on the radio.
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

### Current Playlist Panel
A panel with 3 tabs: **Playlist | Saved Playlists | Queue**.

- *Playlist* plays a list of tracks and can be edited live.
- *Queue* plays songs and removes each one from the list after playing (FIFO).

**Queue vs Playlist priority:** queued tracks play first; when the queue is empty, playback
resumes the playlist where it left off (Winamp/foobar style).

**Shuffle and repeat** (decided 2026-11-12, library added 2026-11-13): on the playlist,
shuffle is a shuffled order where every track plays once before any repeats. Playing from
the library's Tracks pane, it shuffles the tracks after the one started (a whole album when
the album is played). The queue never shuffles. Of the repeat modes only
repeat-one works on the queue (it repeats the queued track); the queue is never looped.

#### Playlist
Holds the list of tracks being played. The user can save those tracks as a new playlist or overwrite a saved one.

- Display the list of tracks to be played, highlighting the current one.
- The current playlist is **always editable** (reorder, remove, add).
- If it was loaded from a saved playlist, display its name. If it has been modified since loading, mark it dirty with `*` (e.g. `Discovery*`).
- **Save** button: overwrites the saved playlist it came from. Disabled if it isn't a saved playlist or there are no changes.
- **Save as** button: saves the tracks as a new playlist.
- Clear playlist.
- Info: total time and track count.

#### Saved Playlists
A list of saved playlists. When focusing a single element, show:
- Load (replace current playlist) / append to current playlist.
- Edit (rename).
- Delete (with confirmation).
- Total time and track count of this playlist.

Storage: `.m3u8` files in `~/.local/share/tuinamp/playlists/`, so other players can open them. (done)
Keys: `Ctrl+s` / `␣ p s` save, `␣ p a` save as; on Manage `Enter` load, `a` append, `R` rename, `d` delete.

#### Queue
A list of its own, like Rhythmbox's Play Queue, separate from the playlist. (done)
- `e` adds a track, an album or artist (all its tracks), a VISUAL selection, a playlist row or a
  saved playlist to the end.
- Queued tracks play before the playlist goes on; each one leaves the queue once played or
  skipped. When the queue runs out, playback goes back to the playlist (or library) on the
  track after the one the queue interrupted.
- The Queue tab lists them, the playing one first with ▶. Enter plays one now, `d` takes one
  out (the playing one: skips it), `J`/`K` reorder, `␣ q c` / Clear empties it.
- Total time of the queued songs.
- Later maybe: a history of what it played.
- The queue survives a restart, with the session: a queued track that was playing comes
  back loaded at the same spot.

---

### Main Panel
Holds the following tabs: **Library | Radio | YouTube Music**.

#### Music Library
Displays the user's local music in 3 sub-panes (Musicmatch style):

1. **Album Artist** (switchable to **Artist**)
2. **Album**
3. **Tracks**

Each sub-pane lists its category, including an **All** entry.

- Tracks with no Album Artist tag fall back to Artist. Compilations are grouped under "Various Artists".
- Playing order for "All": album artist → year → album → disc → track number. (done)
- Enter / double tap on a track plays it and the rest of the Tracks pane after it, without
  touching the playlist (on an album: the whole album), and stops there: the playlist doesn't
  follow on. Enter in the playlist plays the playlist. `p` appends to the playlist, `e` queues. (done)
- **Search / filter** (`/`, vim style) across artist/album/title.
- Sorting options: albums by name and year (done); tracks by any column, `o` / `O` (done, 0.8.0); date added (later).
- Library management:
  - Configurable music folders.
  - Initial scan plus rescan (later: file watching for changes).
  - Tag cache in SQLite so startup doesn't re-read every file.
- Tag editing: see [Tag editor](#tag-editor-done-020-file-name-helpers-in-060) below.

#### Tag editor (done, 0.2.0; file-name helpers in 0.6.0)
The library shows tags exactly as they are in the files (no automatic merging of
"ARTURO GIRALDO JR." and "Arturo Giraldo Jr."), so the user can spot inconsistencies
and fix them here.

- **Single-track dialog:** a form with title, artist, album artist, album, year, genre,
  track number/total, disc number/total, compilation flag. Read-only info below it:
  path, format, duration, bitrate, sample rate.
- **Bulk editing:** edit several tracks at once. The selection comes from:
  - an entry in the Artist or Album pane (all its tracks), or
  - a visual selection (`v`) in the Tracks pane.
  Fields with the same value on every selected track show that value; fields that differ
  show `<multiple values>` and are left untouched unless the user types something.
  Typical uses: fix the album artist or year of a whole album, mark an album as a compilation.
- Bulk helpers: auto-number tracks in the current order (done, 0.2.0); fill tags from the
  file name (`%track% - %title%`) and vice versa (done, 0.6.0: the "From filename" and
  "Rename files" rows, for one track or many). Renamed files keep their play counts and
  waveforms, and the playlist, queue, session and saved playlists follow them.
- Before saving, show a summary ("Change album artist on 14 files?") and ask to confirm.
- Writing uses `lofty` (it writes ID3v2, Vorbis comments, MP4 atoms...). After a save, update
  the SQLite row straight away so the library refreshes without a rescan.
- Files that can't be written (WMA, unreadable tags, read-only folders) are listed with the reason.
- Keys: `i` (or `␣ t i`) opens the editor on the selection; `␣ t b` starts a VISUAL
  selection in the Tracks pane; `Space` picks single tracks in VISUAL. `e` is kept
  for enqueue, as in cmus. (done)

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
  song, add it to the playlist or queue. A song plays while it downloads to
  `~/.cache/tuinamp/youtube/<id>.m4a` (seeking once it's all there), then
  plays like a file.
  The Playlist and Queue mark YouTube songs with the YouTube logo.
- Done: play a YouTube link from the clipboard (`Ctrl+v`, or a terminal paste), copy a
  song's link (`y`) from the results, Playlist, Queue or Player.
- Done: Settings → YouTube shows the cache (each song, its size and when it last played,
  and the total), deletes one song or all of them, and cleans up at startup the songs
  not played in a number of days (off by default).
- Done: sign in with a profile (a browser's cookies or a cookies.txt, through yt-dlp):
  My YouTube lists your Liked videos, Liked music, Watch later and playlists.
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
- Help overlay listing keybindings (done; on `F1` since 0.8.0).
- Status bar: current mode, key hints, messages. (done; since 0.8.0 normal mode shows only `F1 help`, dialogs and key sequences still list their keys)
- Mouse support: click buttons, seek/volume bars, select list items, scroll.
  - Ratatui has no built-in click handling: store each widget's `Rect` and hit-test mouse events manually.

### Vim motions
- `j`/`k` move, `Ctrl-h/j/k/l` move focus between panels (Player, Playlist, Artist, Album, Tracks), `gg`/`G` top/bottom, `Ctrl-d`/`Ctrl-u` half page.
- Search mode (`/`) recolors the library panel (thick border + search color with the Terminal theme; elsewhere the SEARCH badge on the tab bar) and the status badge, so it's obvious where keys go.
- `/` search, `n`/`N` next/previous match.
- Number keys switch tabs, like cmus views: `1`-`3` Library / Radio / Youtube, `7`-`9` Playlist / Manage / Queue. `Tab` is free.
- `Space` play/pause; `<`/`>` previous/next; `-`/`+` volume; `m` mute.
- `dd` remove from playlist/queue, `p` paste (move tracks), `v` visual selection for multiple tracks.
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
| Windows | `.zip` with `tuinamp.exe`, `TUInamp.bat` and `LEEME.txt` (x86_64) | `build.sh` makes it since 0.9.2. Still to port: `tuinamp ctl` off Unix sockets (named pipe, or leave it out) and the local time in recording names (seconds since 1970 for now) |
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
12. Distribution: deb, rpm, Linux binaries, Termux, Windows, macOS (for 1.0.0).
