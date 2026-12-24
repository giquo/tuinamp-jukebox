#### moving
- `j` / `k` - move, `PgUp` / `PgDn` a page, `Ctrl+d` / `Ctrl+u` half a page
- `gg` / `G` - top / bottom


#### go to (`g …`)
- `g c` - go to the current track (playlist row, or Tracks pane when played from the library)
- `g p` - go to playlist
- `g m` - go to manage
- `g q` - go to queue
- `g r` - go to artist/album artist
- `g l` - go to album 
- `g t` - go to tracks


#### tabs (number keys, like cmus)
- `1` - library
- `2` - radio
- `3` - youtube
- `7` - playlist
- `8` - manage
- `9` - queue

#### youtube (tab `3`, draft)
- `/` - type a search, `Enter` runs it, `Esc` cancels
- `Enter` - play the selected song now (the first time, it plays while it downloads)
- `p` - add it to the playlist (and start downloading it)
- `e` - add it to the queue
- `y` - copy the song's YouTube link; also on a YouTube song in the Playlist or Queue, or
  (in the Player) the one playing
- `Ctrl+v` (anywhere) - play the YouTube link on the clipboard (needs `wl-paste`, `xclip`
  or `xsel`); pasting a link with the terminal (`Ctrl+Shift+V`) plays it too, and a link
  typed in the search plays instead of searching
- `c` while it's loading - whether it starts once it's in
- `h` / `l` (Player) seek only once the song is downloaded

#### radio (tab `2`)
- `Enter` - play the selected station (on the one playing: stop)
- `c` / `x` - stop / play it again (live radio can't pause)
- `<` / `>` - previous / next station
- `a` - add a station (name, then URL; paste works)
- `e` - edit the selected station
- `d` / `Del` - delete it (asks first)
- `J` / `K` - move it down / up
- `r` - record from now; again: stop
- `R` - record from minutes back (`record_back_minutes` under `[radio]` in config.toml, default 5)

#### playlist (tab `7`)
- `dd` / `Del` - cut the track; the playing one keeps playing on its own
- `p` / `P` - paste what was cut after / before the cursor (moves it; the playing track
  takes over again from its new place)
- `J` / `K` - move the track down / up
- `v` / `V` / `Space` - VISUAL, as in the Tracks pane; then `d` cuts, `J` / `K` move the
  selection, `e` queues it, `i` edits its tags
- `/` - find a track by title, artist or album: the cursor jumps as you type, `Enter`
  keeps the search, `Esc` goes back. Matches show in the search color
- `n` / `N` - next / previous match (wraps around); `Esc` clears the match colors

#### playlists (tabs `7` and `8`)
- `Ctrl+s` / `␣ p s` - save the playlist over the one it came from (Untitled: asks for a name)
- `␣ p a` - save as a new playlist (asks before replacing one with that name)
- The bottom row shows the playlist's name, with `*` while it has unsaved changes
- Manage tab: `Enter` load (replaces the playlist; asks if that loses changes), `a` append,
  `R` rename, `d` / `Del` delete (asks first). The bottom-row buttons do the same

#### queue (tab `9`, like Rhythmbox's play queue)
- `e` (anywhere) - queue the selection: a track, an album or artist, a VISUAL selection,
  a playlist row, or a saved playlist on the Manage tab
- Queued tracks play before the playlist goes on, and leave the queue once played or skipped;
  then the playlist carries on after the track the queue interrupted
- `Enter` play this one now, `dd` / `Del` take it out (the playing one: skip), `J` / `K` move it
- `␣ q c` / Clear button - empty the queue (a queued track that's playing finishes first)

#### leader (`Space …`)
- `␣ p s` - save playlist
- `␣ p a` - save playlist as
- `␣ p c` - clear playlist
- `␣ p x` - close playlist: empty it and go back to Untitled (asks if there are unsaved changes)
- `␣ q c` - clear the queue
- `␣ t i` - edit tags (same as `i`)
- `␣ t b` - bulk edit: in Tracks starts VISUAL to pick tracks; in Artist / Album, all their tracks
- `␣ s t` - sort albums by title
- `␣ s y` - sort albums by year
- `␣ L` - correct the lyrics of the song playing
- `␣ ,` - settings

#### tags (`i`)
- `i` - tag editor for what's selected: a track (Tracks, Playlist, Player), every
  track of an album or artist (Album / Artist pane), or the VISUAL selection
- `Tab` / `↑` `↓` next / previous field, `Enter` next field (saves on the last one)
- `Space` toggles Compilation and "Number tracks"
- `Ctrl+s` save (several files: asks first, with a summary)
- `Ctrl+u` clear the field (on a field that differs per track: clears it on all)
- `Ctrl+r` undo the field, `Esc` close (asks if there are unsaved changes)
- Bulk: fields that differ show `<multiple values>` and stay as they are unless you
  type in them; Title and Track are locked, "Number tracks" sets 1…N in list order

#### visual (`v`, Tracks pane)
- `v` - start selecting from the current track; `j` / `k` extend the range
- `v` again - end the range (keeps it); once more starts a new one
- `Space` - pick / unpick one track and move down (with a range open: ends it)
- `V` - select every track in the pane
- `i` / `Enter` - edit the selection's tags, `p` - add it to the playlist
- `Esc` - cancel. Leaving the pane or searching drops the selection

#### settings (`␣ ,`)
- `␣ ,` - open Settings; `Tab` / `h` `l` / `1`-`5` switch tabs, `Esc` closes
- Library tab: `a` add a folder (`Tab` completes the path), `d` remove one (asks first)
- Theme tab: `j` / `k` move, `Enter` applies the theme
- Radio tab: `Enter` edits the recordings folder (`Tab` completes, empty = default), `d` back to
  the default; `-` / `+` set how many minutes back `R` records from
- Playback tab: `j` / `k` move, `-` / `+` change by 0.1 s (0 to 5 s), `d` off
  - Fade out: how long pause and stop fade to silence (play always starts at full volume)
  - Crossfade: how long a track that plays to its end fades into the next one
- YouTube tab: the cached songs (size, last played) and how much they take; `j` / `k` move,
  `-` / `+` on Clean up: delete songs unplayed for 7 days … 2 years at startup, or never;
  `d` deletes the selected song, `D` all of them (asks first), `u` reads the cache again
- `T` (anywhere) - next theme, staying with light or dark ones

#### help
- `?` - cheatsheet of all keys (j/k scroll, Esc closes)
- `/` (in the cheatsheet) - filter it: Enter keeps the filter, Esc clears it
