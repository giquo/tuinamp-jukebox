# Library

**Contents**

- [Your music folders](#your-music-folders)
- [Artists and albums](#artists-and-albums)
- [Recently added, recently played, never played](#recently-added-recently-played-never-played)
- [Moving around](#moving-around)
- [Playing](#playing)
- [Search](#search)
- [Selecting several tracks](#selecting-several-tracks)
- [Track info and the tag editor](#track-info-and-the-tag-editor)
  - [From file names, and to them](#from-file-names-and-to-them)

Library, in the sidebar (`2`, or `Ctrl+h` and `Enter`), is your music.
Like Windows Media Player's, **Library** itself is all of it, album by
album, and under it are its views: **Artist**, **Album Artist**,
**Album**, **Recently Added**, **Recently Played** and **Never Played**.
Moving over them in the sidebar shows each one at once. `h` and `l` (or a
tap on the arrow) fold and unfold them.

## Your music folders

Tuinamp starts with your Music folder (`~/Music`). Settings (`␣ ,`) →
General → Music folders takes others: `a` adds one (`Tab` completes the
path), `d` takes one out. Or start with folders for this time:
`tuinamp ~/Music ~/Downloads/albums`.

The first scan reads every file's tags and keeps them in a database
(`library.db`), so later starts open at once, even with thousands of
tracks, and look for changes in the background. `u` rescans now.

Tags are shown exactly as they are in the files: "THE MIDNIGHT FOXES"
and "The Midnight Foxes" are two artists until you fix one with the
[tag editor](#track-info-and-the-tag-editor). Tracks with no album artist go under their
artist; compilations under "Various Artists". When an album has no album
artist and its tracks (in the same folder) are by different artists, it
goes under the artist of more than half of them, or else under "Various
Artists".

## Artists and albums

**Artist** and **Album Artist** (`g a`; `a` switches between the two)
list the artists, with **All** on top. `Enter` (or `l`, or a second tap)
opens one: its albums. `h` or `Backspace` goes back to the list.

**Library** goes straight to every album. Either way each album is a
block, one under the other:

```text
 ▀▀▀▀▀▀▀▀▀▀▀▀ Discovery                1  One More Time      5:20
 ▀▀▀▀▀▀▀▀▀▀▀▀ Daft Punk                2  Aerodynamic        3:27
 ▀▀▀▀▀▀▀▀▀▀▀▀ 2001 · Electronic        3  Digital Love       4:58
 ▀▀▀▀▀▀▀▀▀▀▀▀ 14 tracks · 61:00        …
 ▀▀▀▀▀▀▀▀▀▀▀▀ FLAC · 44.1 kHz
 ▀▀▀▀▀▀▀▀▀▀▀▀ ▶ 42 · 3 days ago
```

- **On the left**, the cover (the one in the files or a `cover.jpg`
  next to them; from a 70-column view), the title, the album artist, the
  year and genre, the tracks and length, the format and quality
  (`FLAC · 44.1 kHz`, `MP3 · 320 kbps`, a range when the tracks differ),
  and how many times it played and when last.
- **On the right**, its tracks. A track's artist shows only where it
  isn't the album's. An album on more than one disc has a **Disc n** row
  over each disc's tracks.

On a narrow screen (a view under 56 columns, a phone) the details go over
the tracks instead, in two rows: the title, then the album artist, year,
tracks and length.

A name too long for its column ends in `…`; the one under the cursor
slides back and forth so you can read it.

Covers are read in the background, only for the albums on screen.

### The covers

**Album** (`g l`) shows every album's cover, with its title and album
artist, as many to a row as fit (bigger covers on a big screen):

```text
 ▀▀▀▀▀▀▀▀▀▀▀▀   ▀▀▀▀▀▀▀▀▀▀▀▀   ▀▀▀▀▀▀▀▀▀▀▀▀
 ▀▀▀▀▀▀▀▀▀▀▀▀   ▀▀▀▀▀▀▀▀▀▀▀▀   ▀▀▀▀▀▀▀▀▀▀▀▀
 Discovery      Homework       Ninja Tuna
 Daft Punk      Daft Punk      Mr. Scruff
```

| Keys | Does |
|---|---|
| `h` `j` `k` `l` / arrows | Move |
| `Enter` (or a second tap) | Open the album: its block, with its tracks |
| `h` / `Backspace` (in an album) | Back to the covers, where you were |
| `}` / `{` (in an album) | Open the next album / the one before |
| `p` · `e` · `i` | Add the whole album to the playlist · play it next · edit its tags |

Under the covers, the details panel shows the selected album's: its whole
title and artist, the year, genre, tracks, length and quality, how much it
played, and its folder.

## Recently added, recently played, never played

Three lists of tracks, the newest first: **Recently Added** (`g w`, by
when each track came into the library), **Recently Played** (`g h`) and
**Never Played** (`g u`). They have the track table's columns: `h` `l`
scroll them when they don't all fit, `o` / `O` sort by the next column /
the other way.

Under the albums and these lists, a **details** panel shows the selected
track: its title, artist and album, the format, length and size, how many
times it played and when last, when it was added and when the file
changed, and where it is.

## Moving around

| Keys | Does |
|---|---|
| `j` `k` / `↓` `↑` | Move |
| `PgDn` `PgUp`, `Ctrl+d` `Ctrl+u` | A page, half a page |
| `g g` / `G`, `Home` / `End` | Top / bottom |
| `}` / `{` | Next album / this album's start (from there, the one before) |
| `f` + a letter | Next artist or album starting with it (again: the one after); `F` backwards |
| `Enter` / `l` · `h` / `Backspace` | Open an artist · back to the artists |
| `g a` `g l` `g w` `g h` `g u` | Artists / Albums / Recently Added / Recently Played / Never Played |
| `g c` | Go to the track playing |
| `a` | Artist ↔ album artist |
| `␣ s t` / `␣ s y` | Albums by title / by year |
| `o` / `O` | Sort tracks by the next column / the other way (in the albums, within each one) |
| `Ctrl+h` · `Ctrl+l` | To the sidebar · back |

`f` ignores accents, case and signs: `f a` finds "¡Aviva el Fuego!" and
"Ádám". The mouse works too: a tap selects, a second tap opens or plays,
the wheel scrolls.

## Playing

`Enter` on a track plays it and goes on with what the view shows after
it: the rest of the album and then the next albums (opened from its cover,
just the album), or the rest of a list (on the track already playing, it pauses and resumes). It stops at
the end: the library plays without touching your playlist.

To build up something to play instead:

- `p` adds the selection (a track, all of an artist on the artist list,
  a VISUAL selection) to the playlist.
- `e` plays it next, right after the current track.

See [Playlists](playlists.md).

## Search

`/` searches the library as you type; `Enter` keeps the filter, `Esc`
clears it.

- Plain words match anywhere: `beatles help`.
- `a:` artist, `aa:` album artist, `al:` album, `t:` title:
  `a:queen al:opera`.
- `"…"` an exact phrase: `"bohemian rhapsody"`.

## Selecting several tracks

In the albums and the lists, `v` starts a VISUAL selection: `j` `k`
stretch it (`}` `{` a whole album at a time), `v` again ends the range
and starts another, `Space` picks or unpicks single tracks, `V` selects
all, `Esc` cancels. Then `p` adds them to the playlist, `e` plays them
next, `i` edits their tags.

## Track info and the tag editor

`i` (or `␣ t i`) opens the track's tags: title, artist, album artist,
album, year, genre, track and disc numbers with their totals, and
compilation. Below them, read only: the path, format, length, bitrate and
sample rate.

On an artist (in the artist list) or a VISUAL selection, it edits them
all at once: for an album, `v` on its first track, `}` and `k`.
Fields that are the same on every track show that value; fields that
differ show `<multiple values>` and are left alone unless you type in
them. Handy to fix an album's year or album artist, or mark it a
compilation. `␣ t b` starts a selection for that.

| Keys | Does |
|---|---|
| `Tab` / `↓` · `↑` | Next / previous field |
| `Enter` | Next field; on the last, save |
| `Space` | Tick or untick a checkbox |
| `Ctrl+s` | Save (several tracks: it asks first, saying what changes) |
| `Ctrl+u` | Clear the field |
| `Ctrl+r` | Undo the field |
| `Esc` | Close |

Files that can't be written (WMA, damaged tags, read-only folders) are
listed with the reason.

### From file names, and to them

The last two rows take a pattern of fields:

- **From filename** fills tags from each file's name. `%track% - %title%`
  reads `03 - Help.mp3`; a `/` takes folders too:
  `%artist%/%album%/%track% - %title%`. `%skip%` skips a part.
- **Rename files** names each file after its tags, in the same folder,
  with the track as 01, 02… `%track% - %title%` gives `03 - Help.mp3`.

Fields: `%title%` `%artist%` `%albumartist%` `%album%` `%year%` `%genre%`
`%track%` `%tracktotal%` `%disc%` `%disctotal%`. Under the pattern, the
editor shows what comes out for the first file, and how many names don't
fit it, before you save. Renamed files keep their play counts,
waveforms and tempos, and your playlist, the tracks marked to play next and your
saved playlists follow them.

---

[README](../README.md) · [Player](player.md) · **Library** ·
[Radio](radio.md) · [Online](online.md) · [Playlists](playlists.md) ·
[Settings](settings.md)
