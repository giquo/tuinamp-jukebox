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
- Show a bar visualization (spectrum analyzer via FFT), plus other views if feasible (oscilloscope, VU meter).
- Show the track name (scroll/marquee if too long, Winamp style).

#### Control Buttons
- **Previous track**, disabled if there isn't one.
  - ❓ After ~3 s into a track, does Previous restart the current track (common behavior) or always jump back?
  - ❓ In shuffle mode, does Previous follow the shuffle history?
- **Play/Pause**, toggles icon and action depending on whether the track is playing or paused.
- **Stop**. ❓ Resets position to 0; does Play afterwards restart the same track?
- **Next track**, disabled if there isn't one.
- **Position seek bar**: a waveform two rows tall (both channels combined, played part highlighted), computed once per track in the background and cached in the library DB. Plain bar while it computes and on the radio.
- **Volume bar**, with a clickable speaker button to mute/unmute.
- **Shuffle** button.
- **Repeat** button, cycles through: `repeat playlist` → `repeat single track` → `off`.

#### Playback engine (later)
- Gapless playback.
- ReplayGain (track/album).
- Crossfade.
- **Equalizer** (10-band, Winamp style) with presets.

---

### Current Playlist Panel
A panel with 3 tabs: **Playlist | Saved Playlists | Queue**.

- *Playlist* plays a list of tracks and can be edited live.
- *Queue* plays songs and removes each one from the list after playing (FIFO).

❓ **Queue vs Playlist priority:** proposed: queued tracks play first; when the queue is empty, playback resumes the playlist where it left off (Winamp/foobar style).
❓ Do shuffle/repeat apply to the queue, or only to the playlist? (Proposed: playlist only.)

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
- Later maybe: a history of what it played, and "save as playlist".

❓ Is the queue (and its history) persisted on app restart?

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
- ❓ Playing order for "All": proposed album artist → year → album → disc → track number.
- ❓ Enter/double-click on a track: replace playlist, append to playlist, or queue? Proposed: Enter = play (replace playlist with the current selection), `a` = append, `q` = queue.
- **Search / filter** (`/`, vim style) across artist/album/title.
- Sorting options (name, year, date added).
- Library management:
  - Configurable music folders.
  - Initial scan plus rescan (later: file watching for changes).
  - Tag cache in SQLite so startup doesn't re-read every file.
- Tag editing: see [Tag editor](#tag-editor-later) below.

#### Tag editor (later)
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
- Bulk helpers (nice to have): auto-number tracks in the current order; fill tags from the
  file name (`%track% - %title%`) and vice versa.
- Before saving, show a summary ("Change album artist on 14 files?") and ask to confirm.
- Writing uses `lofty` (it writes ID3v2, Vorbis comments, MP4 atoms...). After a save, update
  the SQLite row straight away so the library refreshes without a rescan.
- Files that can't be written (WMA, unreadable tags, read-only folders) are listed with the reason.
- Keys: `i` (or `␣ t i`) opens the editor on the selection; `␣ t b` starts a VISUAL
  selection in the Tracks pane; `Space` picks single tracks in VISUAL. `e` is kept
  for enqueue, as in cmus. (done, except the file-name helpers)

#### Radio Station
- Play Icecast/Shoutcast HTTP streams (MP3, AAC-LC, Ogg Vorbis), also through `.m3u` / `.pls` links. (done)
- Show "now playing" from the stream's ICY metadata. (done)
- Station list with add / edit / delete / reorder, saved to `~/.config/tuinamp/stations.conf`. (done)
- Record what plays to a file, as sent (no re-encoding), from now (`r`) or from minutes back (`R`), like radio-tui. (done)
- An animated ASCII tabletop radio under the list. (done)
- Not yet: HLS (`.m3u8`) streams, HE-AAC and Opus (the decoder doesn't do them).
- Later: station discovery via the radio-browser.info API; favorites.

#### YouTube Music (later, optional)
- No official API: would rely on yt-dlp or an unofficial client (like a port of `ytmusicapi`).
- These break often and are in a terms-of-service gray area, so keep this as the last, optional feature.

---

### UI / UX
- Album art display (`ratatui-image`: Kitty / Sixel / halfblocks fallback). (later)
- Themes / color schemes, the TUI equivalent of Winamp skins. Built in: Terminal, Catppuccin Mocha, Tokyo Night, Nightfox, OneDark (`T` cycles, `--theme NAME` on start). Persisting the choice comes with the config file.
- Nerd Font glyphs with an ASCII fallback option.
- Help overlay (`?`) listing keybindings.
- Status bar: current mode, key hints, messages.
- Mouse support: click buttons, seek/volume bars, select list items, scroll.
  - Ratatui has no built-in click handling: store each widget's `Rect` and hit-test mouse events manually.

### Vim motions
- `j`/`k` move, `Ctrl-h/j/k/l` move focus between panels (Player, Playlist, Artist, Album, Tracks), `gg`/`G` top/bottom, `Ctrl-d`/`Ctrl-u` half page.
- Search mode (`/`) recolors the library panel (thick border + search color) and the status badge, so it's obvious where keys go.
- `/` search, `n`/`N` next/previous match.
- Number keys switch tabs, like cmus views: `1`-`3` Playlist / Manage / Queue, `4`-`6` Library / Radio / Youtube. `Tab` is free.
- `Space` play/pause; `<`/`>` previous/next; `-`/`+` volume; `m` mute.
- `dd` remove from playlist/queue, `p` paste (move tracks), `v` visual selection for multiple tracks.
- Keybindings remappable via config.
- ❓ Modes: just Normal + Search, or also Visual/Command (`:save name`, `:q`)?

### System integration
- **MPRIS** (`mpris-server` crate): media keys, desktop widgets, `playerctl`.
- Desktop notification on track change (optional).
- Last.fm / ListenBrainz scrobbling. (later)
- Lyrics (`.lrc` files, synced). (later)

### Config & state
- Config file in TOML (`~/.config/tuinamp/config.toml`): music folders, theme, keybindings, glyph mode.
- Restore last session: playlist, current track and position, volume, shuffle/repeat state.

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
1. Play a single local file: play/pause/stop/seek/volume, head unit with time + kbps.
2. Playlist: next/previous, shuffle, repeat.
3. Library: scan, 3-pane browser, SQLite cache. (done: scan, cache, browser, search, themes)
4. Queue + saved playlists.
5. Vim motions, config file, MPRIS.
6. Tag editor: single-track dialog, then bulk editing (needs visual selection from step 5).
7. Visualizer, EQ.
8. Radio. (done: streams, titles, station list, recording)
9. YouTube Music.
