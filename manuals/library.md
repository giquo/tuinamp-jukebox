# Library

**Contents**

- [Your music folders](#your-music-folders)
- [Moving around](#moving-around)
- [Playing](#playing)
- [Search](#search)
- [Selecting several tracks](#selecting-several-tracks)
- [Track info and the tag editor](#track-info-and-the-tag-editor)
  - [From file names, and to them](#from-file-names-and-to-them)

The Library tab (`1`) is your music, Musicmatch style: three panes,
**Album Artist** (or **Artist**), **Album** and **Tracks**, each starting
with an **All** entry. Pick an artist and the albums narrow to theirs;
pick an album and the tracks do.

## Your music folders

TUInamp starts with your Music folder (`~/Music`). Settings (`␣ ,`) →
General → Music folders takes others: `a` adds one (`Tab` completes the
path), `d` takes one out. Or start with folders for this time:
`tuinamp ~/Music ~/Downloads/albums`.

The first scan reads every file's tags and keeps them in a database
(`library.db`), so later starts open at once, even with thousands of
tracks, and look for changes in the background. `u` rescans now.

Tags are shown exactly as they are in the files: "THE MIDNIGHT FOXES"
and "The Midnight Foxes" are two artists until you fix one with the
[tag editor](#track-info-and-the-tag-editor). Tracks with no album artist go under their
artist; compilations under "Various Artists".

## Moving around

| Keys | Does |
|---|---|
| `j` `k` / `↓` `↑` | Move |
| `PgDn` `PgUp`, `Ctrl+d` `Ctrl+u` | A page, half a page |
| `g g` / `G`, `Home` / `End` | Top / bottom |
| `Ctrl+h` `j` `k` `l` | Between panes (and the Player and Playlist) |
| `g r` `g l` `g t` | Go to Artists / Albums / Tracks |
| `g c` | Go to the track playing |
| `a` | Album artist ↔ artist |
| `␣ s t` / `␣ s y` | Albums by title / by year |
| `h` `l` (Tracks) | Scroll the columns, when they don't all fit |
| `o` / `O` (Tracks) | Sort the tracks by the next column / the other way |

The mouse works too: a tap selects, a second tap plays, the wheel scrolls.

## Playing

`Enter` on a track plays it and the rest of the Tracks pane after it (on
the track already playing, it pauses and resumes). On an album it plays
the whole album; on the album pane's **All**, everything the Tracks pane
shows, so all of an artist's albums. It stops at the end: the library
plays without touching your playlist.

To build up something to play instead:

- `p` adds the selection (track, album, artist) to the playlist.
- `e` adds it to the queue, which plays before anything else.

See [Playlists](playlists.md).

## Search

`/` searches the library as you type; `Enter` keeps the filter, `Esc`
clears it.

- Plain words match anywhere: `beatles help`.
- `a:` artist, `aa:` album artist, `al:` album, `t:` title:
  `a:queen al:opera`.
- `"…"` an exact phrase: `"bohemian rhapsody"`.

## Selecting several tracks

In the Tracks pane, `v` starts a VISUAL selection: `j` `k` stretch it,
`v` again ends the range and starts another, `Space` picks or unpicks
single tracks, `V` selects all, `Esc` cancels. Then `p` adds them to the
playlist, `e` queues them, `i` edits their tags.

## Track info and the tag editor

`i` (or `␣ t i`) opens the track's tags: title, artist, album artist,
album, year, genre, track and disc numbers with their totals, and
compilation. Below them, read only: the path, format, length, bitrate and
sample rate.

On an artist, an album or a VISUAL selection, it edits them all at once.
Fields that are the same on every track show that value; fields that
differ show `<multiple values>` and are left alone unless you type in
them. Handy to fix an album's year or album artist, or mark it a
compilation. `␣ t b` starts a selection for that in the Tracks pane.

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
fit it, before you save. Renamed files keep their play counts and
waveforms, and your playlists, queue and saved playlists follow them.

---

[README](../README.md) · [Player](player.md) · **Library** ·
[Radio](radio.md) · [Youtube](youtube.md) · [Playlists](playlists.md) ·
[Settings](settings.md)
