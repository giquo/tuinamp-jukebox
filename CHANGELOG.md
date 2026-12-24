# Changelog

All notable changes to Tuinamp Jukebox. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

**1.0.0** is the feature set in [`feature-list.md`](feature-list.md). YouTube
(through yt-dlp) is in since 0.4.0 and stays optional: everything else works
without it. What's still missing is listed under [Road to 1.0.0](#road-to-100).

## [Unreleased]

## [1.2.4] - 2026-12-23

### Added
- Correct a song's lyrics (`Space L`): search lrclib.net with other words,
  paste them or read them from a file, see how they start and keep them.
  Or say none is right, and go back to the automatic ones. What you keep
  wins over the song's files and tags, which aren't touched.
- Now Playing shows the radio, dial and all, while a station plays, in the
  album art's place. Where it doesn't fit, Larry stays.

### Fixed
- Inside tmux with `allow-passthrough on`, the screen could stay blank at
  start until a key was pressed, when no terminal answered the question
  about kitty's images. It's only asked now with kitty or Ghostty attached.

### Changed
- The album view uses less CPU with a big library.
- get.sh and `tuinamp update` leave you with one copy: in `~/.cargo/bin`
  if you have Rust (not on Termux), else `~/.local/bin`. Another copy of
  yours in these folders is removed.
- `tuinamp update` of one in `~/.cargo/bin` downloads the built binary
  instead of compiling it.

## [1.2.3] - 2026-12-23

### Added
- `tuinamp import PLAYLIST...`: copy `.m3u` and `.m3u8` files from anywhere
  into your playlists. Relative paths and `file://` addresses are resolved,
  old Latin-1 files are read, and the files it can't find are listed. A
  playlist of the same name is kept, or written over with `--replace`.
- `tuinamp export NAME...`: copy saved playlists to the current folder.
- `tuinamp completions bash`: Tab completion, playlist names included.

## [1.2.2] - 2026-12-23

### Added
- Lyrics in Now Playing, in Up next's place (`L`, or the toggle by EQ):
  from a `.lrc` or `.txt` next to the song, its tags, the cache, or
  lrclib.net, asked only while they're shown. Synced ones follow the song.

### Changed
- Now Playing on a wide screen: the waveform across the bottom, with the
  track's details centered under it and a small visualizer next to them,
  in place of the large one. Up next gets the whole right column.
- The library, Online and Radio lists no longer repeat the view's name
  under the breadcrumb, which gives them one more row. The "X/Y" count is
  in the list's footer, or next to the breadcrumb.

## [1.2.1] - 2026-12-21

### Added
- Pictures for YouTube and SoundCloud songs. The one selected in Online
  shows under the results, whole, with its title, channel, length and
  link; playlists found by a search show theirs too. It needs some height,
  like the library's details.
- The same picture, its middle square, is the album art in the Player and
  Now Playing when an online song plays, where Larry stood before.
- They're fetched in the background, once the selection rests on a song,
  and kept in the cache next to the songs. Those of songs that weren't
  downloaded go after a day, at startup.

## [1.2.0] - 2026-12-21

### Added
- The track's tempo in BPM, under the sample rate and in Now Playing: from
  the file's tags, or worked out from its sound along with the waveform
  and kept in the library database. For local files and YouTube and
  SoundCloud songs, not the radio. It follows the speed, and says `— BPM`
  when there's no clear beat.
- A BPM column in the playlist, shown and hidden with `␣ b` (and kept):
  each track's tempo, worked out in the background, one after another,
  for the ones that don't have it yet.
- `tuinamp update`: the latest release, the way this one was installed
  (get.sh's binary, the .deb or .rpm, the AppImage, or crates.io). The
  update notice and Settings → About give the command to run.
- A Termux build for 32-bit Android (armv7), so those devices don't have
  to compile it; `get.sh` picks it by itself.

### Changed
- The Player takes fewer rows: the track is on the controls' row, left of
  the buttons, both in the whole Player and in the transport bar (under 100
  columns it keeps its own row), and the waveform is two rows tall instead
  of three. Now Playing's wide layout stays as it was.
- The whole Player shows on top from 36 rows (37 under 100 columns; two
  more in the Terminal theme) instead of 39. Shorter than that it shrinks
  to the transport bar, and the selected track's details stay.

### Fixed
- The selected track's (or album's) details over the transport bar show
  their third line, the file's path, in the themes without borders.

## [1.1.4] - 2026-12-19

### Fixed
- Inside tmux, an open album's cover is in real pixels with sixel too, as
  are the covers of any view of up to four albums. Longer ones stay in
  blocks, as tmux keeps only a few images at once.
- Inside tmux, a sixel cover no longer comes back over what replaced it
  (a dialog, the album grid) when tmux redraws the screen.

## [1.1.3] - 2026-12-19

### Fixed
- Inside tmux, sixel album art (foot, Termux) no longer lands in other
  panes: tmux now draws it itself, where it belongs, and
  `allow-passthrough` isn't needed for it. Where tmux or a terminal
  attached to it can't, the art is in blocks, and so are the covers in
  Album and Library, as tmux keeps only a few images at once.

## [1.1.2] - 2026-12-18

### Added
- Album art in real pixels in foot, through sixel (also any terminal
  whose TERM names sixel), and inside tmux when its `allow-passthrough`
  is on (`set -g allow-passthrough on`). kitty and Ghostty are as before.
  While a dialog is open, the art is drawn in blocks, as it already was.
- YouTube's and SoundCloud's **Playlists** fold in the sidebar (`h` / `l`,
  `Enter` or a tap), so a long list isn't in the way of what's under it.
  They stay as you left them the next time.
- **Album** (`g l`) is a grid of covers, with each album's title and
  artist. `h` `j` `k` `l` move, `Enter` opens an album and `h` or
  `Backspace` goes back to the same place; `p`, `e` and `i` work on the
  whole album.
- **Library**, in the sidebar, shows all your music, album by album, as
  Album did before.
- A tap on an arrow in the sidebar folds or unfolds its branch.

### Changed
- An album with no album artist in its tags and tracks by different
  artists (a soundtrack) is one album now, not one per artist: it goes
  under the artist of more than half its tracks, else under "Various
  Artists". Only tracks in the same folder are put together, and the
  files aren't touched.
- `Enter` on **Library**, in the sidebar, goes into its view; `h` and `l`
  fold and unfold it.

## [1.1.1] - 2026-12-14

### Added
- On crates.io: `cargo install tuinamp`.
- `get.sh`, to install the latest release in one line, no Rust needed
  (Linux x86_64 and arm64, Termux):
  `curl -fsSL https://raw.githubusercontent.com/giquo/tuinamp-jukebox/master/get.sh | sh`.
  It checks the download against the `SHA256SUMS` each release now has.
- A demo GIF in the README.

### Changed
- Updated serde and pin-project-lite, whose versions in Cargo.lock had
  been yanked.

## [1.1.0] - 2026-12-13

### Added
- A newer version is announced: once a day Tuinamp asks GitHub for its
  latest release, in the background. The status line says so once per new
  version, and Settings → About shows it with where to get it. Nothing is
  downloaded. Settings → General → Update check (`check_updates` in
  config.toml) turns it off.
- A package for Termux on Android (aarch64) with each release:
  `tuinamp-<version>-android-aarch64.tar.gz`, no building on the phone.

### Changed
- The name is written Tuinamp now, in the app, the docs and the packages
  (Tuinamp Jukebox, the Windows ZIP's Tuinamp folder and Tuinamp.bat).
  The command, the config folder and everything else already in lower
  case stay as they are.
- Settings → General: a label longer than its column (German's "Larry
  bewegt sich") keeps a space before its value.

## [1.0.0] - 2026-12-11

### Added
- Media keys on Windows: the keyboard's play, pause, next and previous,
  and Windows' media overlay with the track, through the console window.
- `tuinamp ctl` works on Windows too: the running app listens on a local
  port (127.0.0.1, its number in a file in the temp folder), and `ctl`
  finds it there. Nothing leaves the machine.

### Fixed
- On Windows, radio recordings are named with the local time, as on
  Linux, not with seconds since 1970.

## [0.17.0] - 2026-12-11

### Added
- Now Playing on a wide screen (from 90 columns, 22 rows, no sidebar): the album
  art on the left, Up next beside it with the visualizer under it, and the
  track, the waveform seek and the controls across the bottom. Up next
  fades toward the end of the list.
- An **off** look for the visualizer (`␣ v`, after lumi): no sound, only
  the name in braille dots over the dot bars' unlit ones, and still:
  "TUInamp Jukebox", "TUInamp" when the Player is narrower, the unlit
  dots alone when even that doesn't fit. `visualizer = "off"` in the
  config.

## [0.16.0] - 2026-12-04

A SoundCloud user's likes and playlists, in the sidebar under Online.

### Added
- SoundCloud likes and playlists: set a user in Settings → Online (the
  name in `soundcloud.com/<name>`, yours or anybody's, or a link to their
  page), and their Likes and Playlists show in the sidebar under Online.
  A list's songs come in one by one, and the first plays right away: the
  heading says how far along it is (`loading… 12/87`). With a browser as
  your YouTube profile, your SoundCloud sign-in comes from it too, for
  your private playlists. The config keeps it as `[soundcloud] user`.

### Changed
- Settings → Online has both accounts under **Your accounts**: YouTube's
  profile and the SoundCloud user.

### Fixed
- Two SoundCloud songs downloading at once (playing one fetches the next
  ones too) could break each other's download, and a download cut short
  left `--Frag…` files in the folder TUInamp was started from. Each one
  now works in a temporary folder of its own.
- After choosing a YouTube profile, the status line said your lists were
  under YouTube in the sidebar: they're under Online.

## [0.15.0] - 2026-12-04

SoundCloud, next to YouTube, in a tab now called Online.

### Added
- SoundCloud, next to YouTube: `Tab` while typing a search goes from
  YouTube to YouTube's playlists to SoundCloud (the label says which).
  Its songs play while they download, add, play next and copy their link
  like YouTube's, and a pasted SoundCloud link plays. Like YouTube, it
  needs yt-dlp, and no ffmpeg. Go+ songs, a 30-second preview without a
  subscription, are left out. There's no SoundCloud playlist search (yt-dlp
  has none) nor sign-in.

### Changed
- The YouTube tab, its sidebar branch and its Settings tab are now
  **Online**. The keys stay the same (`5`, `g y`, `␣ y …`), and so do the
  config's names (`[youtube]`, `[keys.youtube]`).
- Every online song shows its site's logo: in the results, the Playlist,
  Up next and the cache in Settings.
- [`manuals/youtube.md`](manuals/online.md) is now `manuals/online.md`.

### Fixed
- The Subscriptions icon (Nerd Font) was a zip box: it's YouTube's
  subscriptions icon again.

## [0.14.2] - 2026-12-01

Nothing new to see: the source code is reorganized.

### Changed
- `main.rs`, which had grown to 9,000 lines, is split up: the app's
  state and what it does live in `src/app/`, one file per area, and the
  other modules are grouped into folders (`audio/`, `config/`,
  `playlist/`, `system/`, `ui/`).

### Fixed
- A theme test that failed now and then when run alongside another one.
- A test that checks the keys named in the cheatsheet looks for them
  where they are now.

## [0.14.1] - 2026-12-01

The documentation catches up with 0.14.0, and every track list shows its
tracks' sources.

### Changed
- Up next and a saved playlist's tracks show each track's source (a
  file of yours, or YouTube), like the playlist.
- In YouTube's results, a floppy disk (▣ / # with plain icons) marks the
  songs downloaded and kept, instead of a dot.
- The README, the manuals and `shortcuts.md` describe 0.14.0: the phone
  layout, playlist search, Subscriptions and History, the heart, long
  names.

## [0.14.0] - 2026-12-01

Phones, more of YouTube, and names that don't get lost.

### Added
- Now Playing on a phone held upright (narrow and tall): the album art
  big on top, the track centered under it, the seek bar, the buttons with
  shuffle and repeat either side, and EQ, quality and volume; Up next
  under it all when there's room.
- YouTube: `Tab` while typing a search switches it to playlists. Enter
  opens a playlist's songs, which play and add like your own lists'; Esc
  comes back to the playlists found.
- YouTube: Subscriptions (the latest 100 videos of the channels you
  follow) and History (your last 100), in the sidebar under YouTube.
- YouTube: a heart next to `>|` while a YouTube song plays: red on the
  usual background, or white on red if you've liked it. Your likes come
  from Liked videos, loaded in the background once a run (and with
  `␣ y u`) and kept for the next start. It only shows: liking is done on
  YouTube.
- Long names slide: on the selected row of the focused list, a name too
  long for its column goes back and forth like the Player's track line
  (sidebar, artists, tracks, album blocks, playlists, YouTube results,
  stations, help; in Up next, the track playing).

### Changed
- Down to 40 columns (60 before), for phones. On narrow screens the album
  view puts each album's details over its tracks, the stations hide their
  addresses, Up next its artists, the EQ puts its sliders closer with
  their names in two rows, and the help's keys column gets at most 2/5 of
  the width.
- Larry's box is as tall as album art would be.
- Names that don't fit end in `…`, measured by display width (Chinese,
  Japanese and Korean names no longer run over).
- The sidebar is 30 columns wide from 140 columns of screen (24 below).
  Rows inside a branch take one column for the arrow they don't have, and
  your YouTube playlists go without an icon.
- About 20% less memory with the library loaded: tracks of the same
  artist or album share its name. A search phrase in quotes no longer
  matches across fields (artist and album together).
- The help and messages about switching YouTube profiles say `␣ y n`.

### Removed
- The My YouTube pane's leftovers: `[keys.my_youtube]` in config.toml
  (now reported as unknown) and its keys in `tuinamp --keys`.

## [0.13.1] - 2026-12-01

The documentation catches up with the new look.

### Changed
- Shuffle, repeat and EQ are back in the column right of the
  visualizer, under the bitrate, sample rate and speed, as before 0.13.0;
  the row under the seek bar keeps the buttons and the volume. The
  transport bar at the bottom still has them in its row.
- `feature-list.md` describes the new look and its decisions (the
  sidebar, the library's views, Now Playing, play next in place of the
  Queue, the help, the keys), and the roadmap gets 0.13.0.
- The README, the manuals and `shortcuts.md` describe the new look: the
  sidebar, the artist and album views, Now Playing and Up next, play next
  instead of the Queue, the Player on top or as a bar, the drawer on
  narrow screens, the help and the new keys. The README gets a "Getting
  around" section.

## [0.13.0] - 2026-12-01

A new look, after Winamp's media library, Musicmatch and Windows Media
Player, that also fits small screens; and the documentation. The manuals
and the README still show the tabs from before: they catch up next.

### Added
- A sidebar on the left, picking what the view on its right shows: Now
  Playing; Library (Artist, Album Artist, Album, Recently Added, Recently
  Played, Never Played); Radio; Playlists (the current one and each saved
  one, with its tracks); YouTube (the profile, Liked videos, Liked music,
  Watch later and your playlists). `h` / `l` close and open its branches.
- The library like Windows Media Player's: Artist and Album Artist list
  the artists, Enter opens one's albums (`h` / Backspace goes back);
  Album shows every album as a block, its cover, title, artist, year and
  genre, length, format and quality, and plays on the left, its tracks on
  the right, a "Disc n" row over each disc on albums with more than one.
  Covers load on a thread of their own, only for the albums on screen.
- `}` / `{`: the next album, or this one's start (the one before's from
  there). `f` / `F` and a letter: the next (or previous) artist or album
  starting with it.
- A details panel under the albums and the track lists: the selected
  track's title, artist and album, its format, length, size, plays, when
  it was added and modified, and its path.
- Now Playing: the whole Player and Up next, what plays in order (what
  played, the current track, the ones marked to play next, the rest).
  `g n` goes there and back; so does a tap on the transport bar's track;
  Esc goes back too.
- The keys that can follow `g`, Space and the rest show in a panel at the
  bottom, like Neovim's which-key, rather than in the status line, where
  they got cut off; a tap on one does it.
- `?` opens the help as well as `F1`: Android's keyboard (Termux) has no
  F1. The status bar shows both.
- Larry as pictures, in `assets/`: `larry.png` (on a dark card, for the
  README), `larry-faces.png` (his four faces) and the app icon, square,
  at every usual size and as an SVG. `assets/larry.py` draws them all
  from his art, the way a terminal draws block characters.
- A menu entry, `tuinamp.desktop`, like btop's: TUInamp Jukebox among
  your apps, with Larry as its icon, opening in a terminal.
- `install.sh`: installs the program, the entry and the icons in
  `~/.local` (or another prefix, `sudo ./install.sh /usr/local`), and
  `--uninstall` takes them out again.
- The README: what TUInamp is, with Larry on top, its features,
  installing it on Linux, Termux and Windows, where its files are kept,
  the command line and the license.
- Manuals, in `manuals/`: Player, Library, Radio, Youtube, Playlists and
  Settings, a page each, linked from the README and to each other.

### Changed
- The Player goes on top, the width of the screen, when it's tall enough
  (the Player and 20 rows under it); else it's a transport bar at the
  bottom (the track, two rows of waveform, the controls). Its controls are
  one row now, so the waveform takes the whole width. It's a row taller,
  and Larry stands centered in a square box.
- Below 90 columns the sidebar is a drawer over the view, opened with
  Ctrl+h or ☰ and closed once a view is picked (or Esc).
- The help (`F1`) is one list of sections that fold, like datarig's: the
  one for where it was opened first and in its title, a search over all
  keys, and Enter does what a key does.
- Keys: `1`-`5` go to the sidebar's views top to bottom (Now Playing,
  Library, Radio, Playlists, YouTube), and `g` + an initial to each:
  `g a` artists, `g l` albums, `g w` recently added, `g h` recently
  played, `g u` never played, `g r` radio, `g p` playlist, `g s` saved
  playlists, `g y` YouTube. `g t`, `g m`, `7` and `8` go.
- `e` plays next: the tracks marked play after the current one, in the
  order marked, before the rest goes on.

### Removed
- The Queue, its tab and its keys (`9`, `g q`, `Space q c`): `e` (play
  next) and Up next take its place.
- The tabs over the library and the playlist: the sidebar picks.

## [0.12.0] - 2026-11-25

The release candidate: a license, and Larry in two more places.

### Added
- A license: TUInamp is MIT OR Apache-2.0, at your choice, as most of
  Rust is (`LICENSE-MIT`, `LICENSE-APACHE`). Settings → About shows it,
  and the Windows ZIP carries both files.
- Larry on Settings → About, happy, over the name (where the dialog has
  room for him), and over `tuinamp --version` in a terminal; piped,
  `--version` is still the one line.

### Fixed
- No more compiler warnings: one in the Windows build (media control
  fields only Linux reads yet), a clippy one, and a deprecated call in
  the tests. The feature list is up to date (album art, the tag editor,
  Settings → General → Player).

## [0.11.0] - 2026-11-25

More radio formats: HLS, HE-AAC, Opus, and an example station of each.

### Added
- HLS stations (`.m3u8` links, as Radio France, RTL or NHK World use):
  TUInamp fetches the station's playlist every few seconds and plays
  its pieces as they come, starting a few pieces back from the live
  end. Of a playlist with several qualities it takes the best one
  without video. Pieces in MPEG-TS (`.ts`) and plain AAC (`.aac`) play;
  song titles come from the ID3 tags some stations put in them.
  Recording saves the AAC inside, as a `.aac` file. Not yet: encrypted
  streams and pieces in fragmented MP4 (2 of 120 popular HLS stations
  checked); those stop with a message saying so.
- HE-AAC (AAC+, most AAC stations under 64 kbps) and HE-AAC v2 play in
  full: before, only the core was decoded, at half the sample rate, so
  the highs were missing and v2 was mono. All AAC stations now go
  through rusty_aac, a pure Rust decoder whose output matches FFmpeg's.
- Ogg Opus stations, with opus-pure (pure Rust too). The song title
  comes from the tags of each song.
- The station's line under the radio says the codec found:
  `128 kbps · HE-AAC`, `HLS · AAC`, `Opus`, `Vorbis`, `FLAC`, `MP3`,
  instead of the MIME type.
- Example stations for every format, after the four MP3 ones: Radio
  Paradise (AAC and FLAC), SomaFM Drone Zone (HE-AAC), ČRo Plus (Opus),
  Dance Wave! (Ogg Vorbis) and FIP (HLS). A first start has them all.
  Updating adds the new ones to the end of your list, once: state.toml
  keeps which ones the list has had (`radio_examples`), so one you
  delete stays deleted, also across later updates.

### Fixed
- Recordings of Ogg stations (Opus, Vorbis) begin with the song's
  header pages, so they open: before, a file started mid-song had none
  and no player could read it. Players may show a wrong length for
  them, as the station's own sample count is kept as it was sent.

## [0.10.1] - 2026-11-25

Larry, in the album art's place.

### Added
- Larry, TUInamp's sheep (art by giquo), stands where the album art goes
  when there's none (and on the radio), in a frame the size the art
  would be. Asleep (`U U`) while nothing plays; with music he looks
  around: a pause, a blink, a pause, two blinks, a pause, and happy
  (`^ ^`). Where the frame doesn't fit he's shown without it, and where
  he doesn't fit either (11×5 cells), the dotted box with a note as
  before.
- Settings → General → Player → Larry moves (`larry_animation` in
  config.toml): turns his blinks and smiles off; he keeps still, eyes
  open while music plays and asleep when it doesn't. The Fades section
  is called Player now.

### Changed
- Debug builds (`cargo build` / `cargo run`) are optimized: the
  dependencies fully and TUInamp's own code lightly. Playing took ~230 ms
  of CPU a second in one, 11 times a release build; now it's ~26.
  Rebuilding after a change takes as long as before.

## [0.10.0] - 2026-11-25

The equalizer: 10 bands and a preamp, presets, and your own.

### Added
- The equalizer: 10 bands an octave apart (31 Hz to 16 kHz) and a
  preamp, each ±12 dB. `E` (or a click on the Player's EQ, now lit while
  it's on) opens it: `h` `l` pick a band, `j` `k` move it 1 dB (`J` `K`
  3 dB), `0` puts it back to 0, `r` makes it all flat and `o` turns it on
  or off. Sliders can be clicked, dragged and scrolled too. Every change
  is heard at once, and on or off blends over 20 ms, so it doesn't click.
  It works on everything: files, YouTube and the radio, and the spectrum
  shows the sound as equalized.
- 12 presets (`p`): Flat, Rock, Pop, Jazz, Classical, Dance, Electronic,
  Bass boost, Treble boost, Vocals, Loudness and Soft. Moving through the
  list plays each one; `Enter` keeps it, `Esc` goes back to the curve you
  had. `s` saves the curve as a preset of your own, in config.toml's
  `[eq.presets]` (11 numbers: the preamp, then the bands), and `d` in the
  list deletes one of yours.
- The curve, the preset and whether it's on are kept in state.toml.

## [0.9.2] - 2026-11-25

A Windows ZIP to hand out.

### Added
- `build.sh` also makes `dist/tuinamp-<version>-windows-x86_64.zip`: a
  `TUInamp-<version>` folder with `tuinamp.exe`, `TUInamp.bat` and
  `LEEME.txt` (from `windows/`). The `.bat` opens the player in Windows
  Terminal when it's installed (the plain console if not), with plain
  Unicode symbols on the first start since Windows' fonts have no Nerd
  Font icons. `LEEME.txt` is a step-by-step guide in Spanish: unblocking
  and extracting the ZIP, SmartScreen, adding music folders, the basic
  keys, installing yt-dlp and what to do if something goes wrong. Both
  get Windows line endings, and the `.txt` a UTF-8 BOM for Notepad.

## [0.9.1] - 2026-11-25

A disk that goes to sleep no longer cuts the sound, and two layout
touches.

### Changed
- The Playlist's selected tab (Playlist, Manage or Queue) is a plain chip
  while the panel doesn't have focus, and takes the accent color only with
  it, the way the other panels' titles fade. The Terminal theme, whose
  borders show focus, keeps it colored.
- The Youtube tab under 160 columns (on a wide screen) splits My YouTube,
  the results and the Playlist 30% · 40% · 30%, so the side panels stay
  readable; from 160 columns it's still 20% · 60% · 20%.

### Fixed
- Songs up to 100 MB are read whole into memory when they start, so a
  hard disk that goes to sleep mid-song no longer cuts the sound out
  while it spins back up. Bigger files are still read as they play.

## [0.9.0] - 2026-11-24

The new layout: the Player across the top, the Playlist beside or under
the library, steps for every terminal size, and album art in kitty.

### Changed
- Settings: Library, Radio and Playback are one tab, General: Music
  folders, Recordings and Fades one under the other, `j` `k` going from one
  to the next. Five tabs now (`1`-`5`): General, Theme, YouTube, Language,
  About.
- New layout on wide screens: the Player across the whole top, and the
  Playlist panel moved down to the right of the main panel. On the Library
  tab, Album Artist 35% and Album 35% side by side (12 rows tall), Tracks
  under them, and the Playlist 30% the whole height; on the Youtube tab
  My YouTube 20% · results 60% · Playlist 20%.
  The Radio tab has no Playlist (it shows while it has focus, e.g. after
  `7`/`8`/`9` or `g c`).
- Tab keys: `1` `2` `3` Library · Radio · Youtube, `7` `8` `9` Playlist ·
  Manage · Queue (were `4`-`6` and `1`-`3`).
- `Ctrl+h/j/k/l` follow the new layout: `Ctrl+k` from any lower panel goes
  to the Player, `Ctrl+l` from Album or Tracks (or the YouTube results)
  to the Playlist and `Ctrl+h` back, `Ctrl+j` from Artist or Album to
  Tracks.
- The layout follows the terminal's size, in steps:
  - Width: from 100 columns the Playlist sits right of the main panel;
    from 60 to 99 it goes under it, full width. Below 60 columns, or too
    short for Tracks to show 3 tracks (13 rows, 9 without borders), a note
    says the terminal is too small and what it needs.
  - Height: Artist and Album are 12 rows tall. From 41 rows Tracks (wide)
    or the Playlist (narrow) shows under them; from 33 there's one area
    under the Player, where Tracks takes Artist and Album's place (`g t`,
    `Ctrl+j`; `Ctrl+k` goes back) and, on a narrow screen, the Playlist
    too (`7` `8` `9`, `Ctrl+j`). From 18 rows only the Player shows, with a
    taller visualizer and art; below 18, a compact Player: the title, the
    track, the seek bar and one row of controls with the volume lying
    down. Going to a panel then (`g r`/`g l`/`g t`, `1`-`3`, `7`-`9`,
    `Ctrl+j`) shows it in the Player's place, and `Ctrl+k` goes back. The
    panel that had focus gets it back when there's room again.
- A narrow Playlist panel shrinks the other tabs to their icon, drops the
  Artist column, puts its name and count on their own row above the
  buttons, and wraps its empty-list notes.
- The Player, rebuilt: its name centered on top in plain letters, a row
  from the edge; previous, play/pause, stop and next in a column on the
  left; on the right the bitrate, sample rate and speed with shuffle,
  repeat and a new EQ toggle under them, and the volume beside them as a
  bar standing the whole height (click or drag it, wheel over it). The
  album art is square and as tall as the visualizer, which gets the rest
  of the height. The seek bar's waveform is three rows tall (12 dots,
  finer loudness), with a free row above and below it. The Player is two
  rows taller (17).

### Added
- An EQ toggle in the Player. The equalizer itself isn't there yet.
- Settings → About: the name, version and platform, the author, where the
  source lives, where this install keeps its config and data, and the
  terminal's size, kitty graphics and icon set (handy for a bug report).
  A click on the Player's title opens it; the cheatsheet (F1) shows the
  version at its bottom left.
- Album art in real pixels in kitty (and Ghostty), through kitty's graphics
  protocol; other terminals keep the half blocks. Under a dialog it's
  drawn in half blocks for the moment, so the backdrop dims it.
- A visualizer look, Mirror L/R: the spectrum as bars lying down, one a
  row with the lows at the bottom, growing from the middle out to the left
  and the right (`␣ v` cycles to
  it, right after Mirror; `visualizer = "mirror-lr"` in state.toml).

## [0.8.1] - 2026-11-22

Flat panels.

### Changed
- Panels without borders: the screen behind them is a little darker than
  the theme's background, each panel is a block of that background (a
  step lighter with focus) with its title on the first row, and a free
  cell between neighbours lets the darker screen show through. The Library
  tabs sit on that screen, above their panes. Dialogs are a lighter block
  with the title and hints on their top and bottom rows. Only the Terminal
  theme keeps the rounded borders, since its colors can't be mixed.

## [0.8.0] - 2026-11-21

Finding your way around a track and the library.

### Added
- Sort the Tracks pane by any column: `o` goes to the next column (Title,
  Artist, Album, Year, Genre, Plays, Bitrate, Rate, Time, then back to play
  order), `O` sorts the other way. The header marks the column with ▲ or ▼;
  tracks with no value go last, and the selected track stays selected.
  The order is kept in `state.toml` (`track_sort`, `track_desc`).
- `g 0` … `g 9` jump to that tenth of the track, like YouTube's number keys
  (`g 5` is halfway). While `g` waits, the seek bar shows where each lands.

### Changed
- The status line shows only `F1 help` in normal mode; every key is in the
  cheatsheet, and the bar still lists what can follow `g`, Space and the
  other sequences, and the keys of dialogs, search and VISUAL.
- The cheatsheet opens with `F1` instead of `?` (`?` still closes it).
- The status message on the right is in the mode's color.

## [0.7.0] - 2026-11-20

The config milestone.

### Added
- `config.toml` and `state.toml` replace `settings.conf`. **config.toml**
  (`~/.config/tuinamp/`) holds what you'd set by hand: music folders,
  theme, icons, language, fades, radio and YouTube options, and keys.
  Changes made in Settings edit only that value, so your comments and
  order stay. **state.toml** (`~/.local/share/tuinamp/`, next to the
  library) holds what changes as you use the app: volume, shuffle,
  repeat, the visualizer… so turning the volume up never rewrites your
  config. The first start moves `settings.conf` over and keeps it as
  `settings.conf.old`. A config.toml that isn't valid TOML is kept as
  `config.toml.bad` before a new one is written.
- Icons without a Nerd Font: plain Unicode symbols, or ASCII. `i` (or a
  click) in Settings → Theme, `--glyphs nerd|unicode|ascii`, or `glyphs`
  in config.toml. In the plain sets panel titles are just their names.
- Your own themes, in Settings → Theme: `n` makes one, `c` copies the
  selected one (built in or yours), `e` edits one of yours, `d` deletes
  it. The editor has the name, the ten colors as hex with a swatch each
  and a preview, and the theme file's path, read-only: `v` selects part
  of it and `y` copies it. Each theme is a file in
  `~/.config/tuinamp/themes/`, listed under Yours. Built-in themes can't
  be changed.
- Keys can be changed in config.toml: `[keys]` for the global ones,
  `[keys.playlist]`, `[keys.queue]`, `[keys.radio]`… for the others, by
  action name: one key, a list, or `""` for none. Sequences like
  `"Space n"` work, and so does swapping two keys. A changed key that
  clashes with another action's is ignored, with a message at startup.
  The status line, the leader menus and `?` show the keys as changed.
  `tuinamp --keys` lists every action with its keys. Dialogs, search and
  VISUAL keep their own keys. See `shortcuts.md`.
- Languages: English, Español, Deutsch, Français, Italiano and
  Português. The first start picks the system's language if it's one
  of these (else English); Settings → Language changes it at once. The
  translations are new and meant for review, Spanish first. Theme and
  station names, tags, the comments in config.toml and command-line
  errors stay in English.

### Changed
- `--help` lists the options (`--theme`, `--glyphs`) and `tuinamp
  --keys`, and says Space , opens Settings (it said S).
- A message from startup (moved settings, a theme or key that couldn't
  be used) stays over the first scan's report.
- The player's controls row sizes to its buttons, which are wider with
  ASCII icons.

## [0.6.0] - 2026-11-20

### Changed
- `?` opens the cheatsheet already filtering: type straight away, no `/`
  first. The arrows scroll meanwhile; Enter keeps the filter (then `j` / `k`
  scroll and `/` types again); Esc clears it, or closes the cheatsheet when
  nothing is typed, and so does `?`.

### Added
- Tag editor: two rows for file names, on one track or many. **From
  filename** reads tags out of each file's name with a pattern like
  `%track% - %title%`; a `/` in it reads folders too
  (`%artist%/%album% (%year%)/%track% - %title%`), and `%skip%` skips a
  part. The fields it reads come from each name and can't be typed in
  meanwhile; files whose name doesn't fit keep their tags. **Rename
  files** names each file after its tags (the new ones), in its folder,
  with the track as 01, 02… (001 on albums of 100 tracks or more).
  Characters a file name can't have (`/ \ : * ? " < > |`) become `_`.
  Under each one, a preview of the first file, and how many don't fit.
- Renamed files keep their play count, date added and waveform, and the
  library, playlist, queue, session and saved playlists follow them. A
  file is never renamed over another one, nor two to the same name.

### Fixed
- Loading one of your own files changed its modified time (since 0.4.0,
  meant only for YouTube songs), so the next start read it again.

## [0.5.1] - 2026-11-20

### Fixed
- A file played after one with another sample rate (48 kHz after 44.1 kHz,
  say) played at the first one's rate: slow and low, or fast and high.
  Since 0.5.0, the speed control hid the change from the mixer. YouTube
  songs too.
- A file that changes sample rate or channels partway (chained Ogg, some
  MP3 and AAC) keeps playing right, also at a speed other than 1×.

## [0.5.0] - 2026-11-19

### Added
- Playback speed: `[` / `]` step through 0.25×, 0.5×, 0.75×, 1×, 1.25×,
  1.5×, 1.75× and 2×, keeping the pitch (time-stretching); `Backspace`
  goes back to 1×. The head unit shows the speed in the accent color when
  it isn't 1×. Not on live radio.
- A-B repeat: `b` sets A, then B, then turns it off; `B` opens a dialog
  to type both times (`1:23`, `1:23.5` or `83`). A and B are marked over
  the seek bar, and loading another track clears them. Crossfade waits
  while a part loops.
- More visualizer looks, cycled with `␣ v` or by clicking the visualizer,
  and kept in settings.conf (`visualizer`): bars with peak caps, mirrored
  bars, a line, an oscilloscope, a VU meter (RMS and peak, in dB), LED
  bars and continuous dot bars (both in braille), and luminance bars. All
  of them take the theme's colors.
- `g c` on a YouTube song goes to it in the Youtube tab's results.
- Settings → YouTube: the cache is a table (song, size, played), sorted
  with `s` (title → size → played) and `S` (reverse); `h` / `l` scroll a
  long name. The Settings dialog takes three quarters of the screen.
- `shortcuts.md`: every key, by area.

### Fixed
- Settings → YouTube: titles with wide characters (CJK) pushed the size
  and played columns out of line.

## [0.4.0] - 2026-11-19

### Added
- Fade out on pause and stop, 0.5 s by default; set it (0 to 5 s, in
  steps of 0.1) in Settings → Playback, or `fade_out` in settings.conf.
  Play and resume still start right away at full volume, and pressing
  play during a fade out cancels it.
- Crossfade between tracks, 0 to 5 s in steps of 0.1 (off by default),
  in Settings → Playback or `crossfade` in settings.conf. It applies when
  a track plays to its end and another follows; the last track of the
  playlist (with repeat off) plays out as it is.
- `␣ ,` opens Settings.
- Shuffle also applies to tracks played from the library: Enter on a track
  in the Tracks pane shuffles the ones after it, and Enter on an album
  plays the whole album shuffled. Turning shuffle off mid-way puts the
  upcoming tracks back in order; Previous goes back through what played.
- YouTube, a first draft (tab `6`): `/` searches YouTube's public
  catalogue (no account), Enter plays a song, `p` adds it to the
  playlist, `e` queues it. Needs `yt-dlp` on the PATH. A song plays
  while it downloads (it starts after a few seconds) and is saved to
  `~/.cache/tuinamp/youtube/`; adding one starts its download too. Seeking
  works once the download is done; from then on it plays like any file.
  Playlists, saved playlists and the session keep YouTube songs; if the
  cache is cleared they're fetched again.
- The Playlist and Queue show where each track comes from: a note for
  your own files, the YouTube logo for YouTube songs.
- YouTube links: `Ctrl+v` plays the link on the clipboard, and so does
  pasting one into the terminal or typing it in the search (youtube.com,
  youtu.be, Shorts and YouTube Music links). `y` copies the link of the
  selected result, of a YouTube song in the Playlist or Queue, or of the
  one playing. The clipboard goes through `wl-copy` / `xclip` / `xsel`
  (or Termux's, macOS's, Windows'), else the terminal (OSC 52).
- Settings → YouTube (tab 5): what's in the YouTube cache, each song with
  its size and when it last played, and how much it all takes. `d`
  deletes a song, `D` empties the cache (asks first). Clean up (`-` / `+`)
  deletes, at startup, the songs not played in 7 days to 2 years; it's off
  by default (`youtube_clean_days` in settings.conf; 0 = never). The song
  playing or downloading is never deleted, and a deleted song downloads
  again if it plays. Songs fetched before this get their titles from the
  playlists that have them, or else from YouTube (looked up with yt-dlp
  when the tab opens).
- My YouTube, a pane on the left of the Youtube tab (a quarter of it;
  `Ctrl+h` / `Ctrl+l` move between it and the results): your Liked
  videos, Liked music, Watch later and playlists. Enter shows a list's
  songs in the results, where Enter / `p` / `e` work as on search results;
  `u` loads the lists again, `y` copies a list's link. It needs a profile,
  chosen in Settings → YouTube (`youtube_profile` in settings.conf): the
  picker lists the Firefox and Chrome / Chromium / Brave / Edge / Vivaldi
  profiles on the machine by the names the browsers show, Firefox's
  profile manager's too (yt-dlp reads that profile's cookies), takes a `cookies.txt` exported from one
  (Termux), or a profile typed as yt-dlp takes it. Without one the pane
  lists the steps. Several accounts: one browser profile each, and `P` in
  My YouTube switches to the next one used (the last 5 are kept,
  `youtube_recent_profile` in settings.conf); the pane shows whose lists
  they are. A bare browser name (`firefox`) is pinned to the profile it
  stands for then, the one used last, so the account can't change when
  another profile of that browser gets used; a list whose playlist isn't
  among the reloaded ones is cleared. Only the lists use the profile:
  searches and downloads stay signed out, so private videos in a list are
  left out.
- Enter on a song of one of your lists plays the rest of the list after
  it, like the Tracks pane (filtered: the songs shown; shuffle mixes
  them); a search's result still plays alone. The next YouTube song
  downloads while one plays, so it starts right away. While it shows a
  search (typed, or its results) the results pane takes the search color
  for everything the accent colors elsewhere: border (thick while typing,
  as in the library), title, icons and selection. Your lists keep the
  usual accent.
- `/` filters in the Youtube tab, as it does in the library: in My
  YouTube it filters your lists by name, and on a list's songs it filters
  them by title or channel, as you type (Enter keeps the filter, Esc
  clears it). With no list open, `/` searches YouTube as before.
- `Space y …` holds the YouTube commands, from any tab: `s` search
  YouTube (also from a list's songs, where `/` now filters), `p` the
  profile picker on its own (it closes once a profile is chosen), `n` the
  next profile used (`P`), `u` load My YouTube again, `v` play the copied
  link (`Ctrl+v`).

### Changed
- Playing from the library and from the playlist no longer mix. Enter on
  a track plays it and the rest of the Tracks pane after it, whatever is
  in the playlist (before, with a playlist, only that one track played),
  and Enter on an album plays the album; either way playback stops when
  they're done (repeat goes round them again) instead of carrying on with
  the playlist. The same goes for Enter on a YouTube result. Enter in the
  playlist plays the playlist.
- `S` no longer opens Settings; it's `␣ ,` now.
- Uses less memory: about 29 MB instead of 37 MB while playing, with a
  library of ~7,800 tracks, and a startup peak of 33 MB instead of 44 MB.
  The library isn't read and rebuilt a second time at startup when the
  scan finds nothing changed. A YouTube song that's downloading is read
  back from its file, not kept in memory. On Linux, freed memory goes back
  to the system after a scan and a few seconds after each track change.
  Release builds are smaller (12.6 MB instead of 18.5 MB).
- Uses much less CPU while paused or stopped (about 85% less): the screen
  is only redrawn when something on it changes, instead of 20 times a
  second all the time. Keys respond as fast as before, and whatever moves
  (playback, spectrum bars falling, a long title sliding, the radio's
  needle) still moves smoothly.
- Moving through the Album pane is much faster (about 5 ms a step to
  0.03 ms, with ~7,800 tracks): it only works out the Track pane again,
  and the panes sort by the names the library already keeps normalized
  instead of normalizing every name again on each step. Searching gains
  too.
- At most 3 YouTube songs download at once; the rest wait their turn.
  Queueing a long list of YouTube songs started a yt-dlp for each of
  them. The song about to play never waits.

### Fixed
- Termux: the media notification has its buttons again (previous,
  play/pause, next), in the notification shade and on the lock screen.
  It showed only the title, as Termux:API leaves the buttons out unless
  it's given all four. Pause (the one in the compact view) toggles, so it
  also resumes; the title starts with ⏸ while paused.

## [0.3.0] - 2026-11-12

### Added
- Shuffle works (the button and `s` only toggled it before): the playlist
  plays in a shuffled order where every track plays once before any
  repeats, then a new round starts (with repeat all) or playback stops.
  Previous follows what actually played, and Next after that replays it
  forward. Editing the playlist while shuffling is fine: tracks are
  followed wherever they move. Shuffle only applies to the playlist, not
  the queue or tracks played from the library.
- The play queue is kept with the session (`session-queue.m3u8`): it's
  back after a restart, and a queued track that was playing comes back
  loaded at the same spot.

## [0.2.0] - 2026-11-12

### Added
- Playlist editing, vim style: `dd` (or `Del`) cuts a track and `p` / `P`
  pastes it after / before the cursor, so cut and paste moves tracks; `J` /
  `K` move one a row down / up. `v` / `V` / `Space` select tracks like in
  the Tracks pane, then `d` cuts them, `J` / `K` move them, `e` queues them
  and `i` edits their tags. Cutting the track that's playing doesn't stop
  it, and pasting it back puts it in charge again from its new place.
- Find in the playlist (`/` while it's focused): the cursor jumps to the
  first title, artist or album that matches as you type, matches show in
  the search color, and `n` / `N` go to the next / previous one.
- `Ctrl+d` / `Ctrl+u` move half a page.
- `tuinamp --version` (`-V`) prints the version and platform, e.g.
  `tuinamp 0.1.0 (linux-x86_64)`.
- `build.sh`: release builds named after the version and platform in
  `dist/` (`tuinamp-0.1.0-linux-x86_64`, `…-windows-x86_64.exe`); `all`
  builds this machine's platform and Windows.
- The session survives quitting: the playlist (and the saved playlist it
  came from), its current track and the position are written to
  `session.m3u8` / `session.conf` next to the library database, every few
  seconds and on quit, and restored paused at startup.
- Close the playlist (`␣ p x`): empties it and goes back to Untitled, unlike
  `␣ p c`, which keeps it the same saved playlist. Asks first if that loses
  unsaved changes.
- Player: a blank row under the title, dropped first when the screen is short.
- Settings dialog (`S`). Library tab: add and remove music folders
  (Tab-completes paths, asks before removing, rescans right away), saved as
  `music_dir` lines in `settings.conf`. Theme tab: the themes grouped into
  Dark and Light, each with a color preview, applied with Enter. Radio tab:
  the recordings folder (Tab-completes, `d` for the default, created on the
  first recording) and how many minutes back `R` records from.
- Dark themes: Green LCD (TUInamp's own), Gruvbox Dark, Dracula, Ayu Dark,
  Ayu Mirage and Synthwave '84.
- Tag editor (`i`, or `␣ t i`): title, artist, album artist, album, year,
  genre, track and disc numbers with totals, and the compilation flag, plus
  the file's format, length, bitrate and play count. Works on a track in the
  Tracks pane, the Playlist or the Player.
- Bulk tag editing: `i` on an album or artist edits all its tracks; in the
  Tracks pane, `v` / `Space` / `V` select tracks first (VISUAL mode, also
  `␣ t b`). Fields that differ show `<multiple values>` and are only changed
  if you type in them; "Number tracks" sets 1…N in list order. Asks before
  writing, lists files it couldn't write, and keeps cover art and other tags.
  The library, playlist and player update right away, without a rescan, and
  a track that's playing keeps playing.
- VISUAL selection can also be added to the playlist with `p`.
- Play queue, like Rhythmbox's (tab 3): `e` queues a track, an album or
  artist, a VISUAL selection, a playlist row or a saved playlist. Queued
  tracks play before the playlist goes on and leave the queue once played or
  skipped; then playback goes back to the playlist on the track after the
  one it interrupted. On the Queue tab: Enter plays one now, `d` takes one
  out (the playing one: skips it), `J` / `K` reorder, `␣ q c` or the Clear
  button empties it.
- Saved playlists, as `.m3u8` files in `~/.local/share/tuinamp/playlists/`
  (other players can open them). Playlist tab: Save (`Ctrl+s`, `␣ p s`)
  writes over the playlist it came from, Save as (`␣ p a`) asks for a name
  and asks before replacing another one; the bottom row shows the name with
  a `*` while there are unsaved changes. Manage tab: the real list with
  track counts and lengths; Enter loads (asks first if that would lose
  unsaved changes), `a` appends, `R` renames, `d` deletes (asks first). The
  buttons on the bottom row do the same with a tap. Tracks that aren't in
  the library keep the title and length the file gives.

### Changed
- In the playlist and the queue, removing a track is `dd` (like vim) or
  `Del`; a single `d` waits for the second one. In the playlist, removing
  the track that's playing no longer stops it.
- The seek bar's waveform is drawn in braille, like btop's graphs: two bars
  per cell, so twice the detail across (8 dots tall instead of 16 steps).
- Enter on an album plays the whole album from its first track (on "All",
  everything the Tracks pane shows). The playlist is left alone and takes
  over again when the album ends.
- `T` cycles only through themes of the same kind (light or dark).
- Pane titles (Album Artist, Album, Tracks, Stations, On air) use the theme's
  accent color, and the played part of the seek bar its 3rd accent (the
  playing-track color) instead of the main one.
- The screen behind an open dialog is dimmed.
- The `?` cheatsheet keeps the same size and position while you filter it.
- Folders given on the command line are used for that session only; without
  any, the folders from Settings are scanned.
- The Queue tab no longer previews the playlist's next tracks; it's the play
  queue now.
- Radio tab: on wide screens the stations list sits on the left with the
  radio beside it; on narrower ones the radio is on top with a 4-row stations
  list under it.

### Fixed
- The Next button was cut off the player controls.

## [0.1.0] - 2026-11-11

The first working version: a local-music player with a library, a playlist
and internet radio, usable on desktop Linux and on Android (Termux).

### Player
- Plays local files with rodio and every Symphonia decoder: play/pause, stop,
  previous/next, seeking, volume and mute, shuffle, and repeat all / one / off.
  Files that can't be decoded are skipped.
- Head unit: album art (embedded cover, or `cover`/`folder.jpg` next to the
  track) drawn with blocks, a spectrum analyzer (2048-point FFT, log-spaced
  bars, Winamp-style falloff), and the quality: bitrate, sample rate and
  playback speed.
- If the title, artist and album don't fit, the line slides back and forth.
- Seek bar as a two-row waveform, computed once per track in the background
  and cached in the library database. Elapsed time on the left (or remaining,
  shown as `-mm:ss`, toggled with `t`), length on the right.
- Volume bar at the right edge, with a speaker button to mute.
- A track's play count goes up after half the track or 4 minutes.

### Library
- Scans music folders in the background (follows symlinks, reads tags in
  parallel) and caches them in SQLite (`~/.local/share/tuinamp/library.db`).
  Rescans (`u`) skip unchanged files and keep tracks under folders that
  couldn't be read, such as an unmounted drive.
- `tuinamp scan [FOLDER...]` scans without opening the TUI.
- Musicmatch-style Album Artist → Album → Tracks browser, each with an "All"
  entry. `a` switches to Artist; albums sort by title or by year.
- Tags are shown exactly as they are in the files. Different spellings of the
  same artist or album are never merged.
- Track table with play counts and columns that scroll sideways (`h`/`l`),
  with `#`, Title and Time pinned.
- Search with `/`, ignoring case and accents, with field prefixes
  (`a:`, `aa:`, `al:`, `t:`) and quoted phrases. Enter keeps the filter. Esc
  clears it and keeps the selected artist, album and track.

### Playlist
- Add tracks, whole albums or whole artists from the library (`p`), remove
  them (`d`), clear the playlist (`Space p c`). A track is only added once.
- Enter plays the selected track. With an empty playlist, the rest of the
  Tracks pane plays after it.

### Radio
- Station list: add, edit, delete and reorder, saved to
  `~/.config/tuinamp/stations.conf`.
- Icecast/Shoutcast HTTP streams (MP3, AAC-LC, Ogg Vorbis), also through
  `.m3u`/`.pls` links, with prebuffering and song titles from ICY metadata.
  The radio uses the same decoder as local files, so the spectrum works on it.
- Recording like radio-tui: `r` records from now, `R` from minutes back.
  The stream is saved as it was sent, without re-encoding.
- An animated ASCII tabletop radio under the station list.

### Interface
- Layout with Player, Playlist and Library panels. Tabs work like nvim
  buffers, and the panels stack when the terminal is narrow or short.
- Themes: Terminal, OneDark, Catppuccin (Mocha, Macchiato, Frappé, Latte),
  Tokyo Night (Night, Storm, Moon, Day) and Nightfox (all seven variants).
  `T` cycles them. `--theme NAME` matches part of a name.
- Keyboard first: vim motions, `Ctrl+h/j/k/l` between panels, number keys for
  tabs (like cmus views), `g` go-to and `Space` leader key sequences.
- `?` cheatsheet, filterable with `/`. Context-aware key hints in the
  status bar.
- Mouse and touch: tabs, panels, rows, buttons, seek and volume bars, wheel
  and swipe scrolling.
- If music is playing, `q` asks before quitting.
- Theme, sorting, artist mode, volume, shuffle, repeat and time display are
  saved to `~/.config/tuinamp/settings.conf`.
- Only the visible rows are drawn, and memory is returned after a scan.
  With a ~7,800-track library, memory use is about 28 MB.

### System integration
- MPRIS on desktop Linux: media keys and GNOME/KDE media controls.
- `tuinamp ctl play-pause|play|pause|stop|next|prev` controls the running app.
- Termux: plays through AAudio directly, with a media notification
  (Termux:API).

### Fixed
- After switching stations, the radio played at the previous station's
  sample rate (too slow or too fast).

## Road to 1.0.0

Planned milestones, ordered by what builds on what. Each one is a minor
release; fixes in between bump the patch number (0.5.1, 0.5.2, ...).

Saved playlists, restoring the session (0.2.0) and the play queue with
shuffle (0.2.0, 0.3.0) were milestones of their own and are done. YouTube,
fades and crossfade, and the memory and CPU work came first and made
0.4.0; speed, A-B repeat and the visualizer looks made 0.5.0. The tag
editor was finished in 0.6.0 with the file-name helpers (the form and bulk
editing came in 0.2.0), and the config file, icons, user themes, keys and
languages made 0.7.0. Sorting the tracks by any column, jumping to a tenth
of the track and a quieter status line made 0.8.0. The new layout (the
Player on top, steps for every terminal size, kitty album art, Settings →
General and About) wasn't planned and made 0.9.0, so the milestones after
it moved one number up. The equalizer, behind the Player's EQ toggle,
made 0.10.0, and HLS, HE-AAC and Opus radio 0.11.0. The license and
Larry on About and `--version` made 0.12.0, the release candidate.

### 0.13.0 - Documentation
- The README: what TUInamp is (with Larry as a picture), installing it,
  the features, the license, and links to the manuals.
- `manuals/`, one page per part: Player, Library, Radio, Youtube,
  Playlists and Settings, each ending with links to the others.
- The repository made public, with the README in place (Settings →
  About links to it).
- Small screens, a second look: how the steps feel in daily use (the jump
  from one area to the Player alone at 33 rows, Tracks' height on a
  narrow screen).
- Polish and fixes from everyday use, then 1.0.0.

### 1.0.0 - Distribution
Built by GitHub Actions on every release tag and attached to the GitHub
release:
- Linux x86_64 and arm64: a `.deb` (Debian, Ubuntu), an `.rpm` (Fedora,
  openSUSE) and a plain `.tar.gz` binary for any other distribution, all
  with the menu entry and Larry's icon (`assets/`, as `install.sh` puts
  them).
- Termux: an Android arm64 binary (`aarch64-linux-android`, built with the
  NDK; a regular Linux arm64 binary doesn't run there). Later maybe a
  package in the Termux repository.
- Windows x86_64: a `.zip` with `tuinamp.exe` (`build.sh` makes it since
  0.9.2). Still to port: `tuinamp ctl` uses a Unix socket, so there's no
  remote control on Windows yet, and recording file names there are
  seconds since 1970 instead of the local time (no `libc`).
- macOS: one universal binary for Apple Silicon and Intel, as a `.tar.gz`
  and through a Homebrew tap (`brew install giquo/tap/tuinamp`). Unsigned,
  as signing needs a paid Apple developer account.
- Media keys on Windows and macOS: souvlaki, which already does MPRIS here,
  also does Windows' and macOS' media controls.

Marked as *later* in the feature list, not needed for 1.0.0: gapless
playback, ReplayGain, a history of what the queue played,
file watching, station discovery,
scrobbling, lyrics and desktop notifications.

[Unreleased]: https://github.com/giquo/tuinamp-jukebox/compare/v1.2.4...HEAD
[1.2.4]: https://github.com/giquo/tuinamp-jukebox/compare/v1.2.3...v1.2.4
[1.2.3]: https://github.com/giquo/tuinamp-jukebox/compare/v1.2.2...v1.2.3
[1.2.2]: https://github.com/giquo/tuinamp-jukebox/compare/v1.2.1...v1.2.2
[1.2.1]: https://github.com/giquo/tuinamp-jukebox/compare/v1.2.0...v1.2.1
[1.2.0]: https://github.com/giquo/tuinamp-jukebox/compare/v1.1.4...v1.2.0
[1.1.4]: https://github.com/giquo/tuinamp-jukebox/compare/v1.1.3...v1.1.4
[1.1.3]: https://github.com/giquo/tuinamp-jukebox/compare/v1.1.2...v1.1.3
[1.1.2]: https://github.com/giquo/tuinamp-jukebox/compare/v1.1.1...v1.1.2
[1.1.1]: https://github.com/giquo/tuinamp-jukebox/compare/v1.1.0...v1.1.1
[1.1.0]: https://github.com/giquo/tuinamp-jukebox/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.17.0...v1.0.0
[0.17.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.16.0...v0.17.0
[0.16.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.15.0...v0.16.0
[0.15.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.14.2...v0.15.0
[0.14.2]: https://github.com/giquo/tuinamp-jukebox/compare/v0.14.1...v0.14.2
[0.14.1]: https://github.com/giquo/tuinamp-jukebox/compare/v0.14.0...v0.14.1
[0.14.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.13.1...v0.14.0
[0.13.1]: https://github.com/giquo/tuinamp-jukebox/compare/v0.13.0...v0.13.1
[0.13.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.10.1...v0.11.0
[0.10.1]: https://github.com/giquo/tuinamp-jukebox/compare/v0.10.0...v0.10.1
[0.10.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.9.2...v0.10.0
[0.9.2]: https://github.com/giquo/tuinamp-jukebox/compare/v0.9.1...v0.9.2
[0.9.1]: https://github.com/giquo/tuinamp-jukebox/compare/v0.9.0...v0.9.1
[0.9.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.8.1...v0.9.0
[0.8.1]: https://github.com/giquo/tuinamp-jukebox/compare/v0.8.0...v0.8.1
[0.8.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.5.1...v0.6.0
[0.5.1]: https://github.com/giquo/tuinamp-jukebox/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/giquo/tuinamp-jukebox/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/giquo/tuinamp-jukebox/releases/tag/v0.1.0
