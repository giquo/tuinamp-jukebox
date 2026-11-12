
#### go to (`g …`)
- `g c` - go to the current track (playlist row, or Tracks pane when played from the library)
- `g p` - go to playlist
- `g m` - go to manage
- `g q` - go to queue
- `g r` - go to artist/album artist
- `g l` - go to album 
- `g t` - go to tracks


#### tabs (number keys, like cmus)
- `1` - playlist
- `2` - manage
- `3` - queue
- `4` - library
- `5` - radio
- `6` - youtube

#### radio (tab `5`)
- `Enter` - play the selected station (on the one playing: stop)
- `c` / `x` - stop / play it again (live radio can't pause)
- `<` / `>` - previous / next station
- `a` - add a station (name, then URL; paste works)
- `e` - edit the selected station
- `d` / `Del` - delete it (asks first)
- `J` / `K` - move it down / up
- `r` - record from now; again: stop
- `R` - record from minutes back (`record_back_minutes` in settings.conf, default 5)

#### leader (`Space …`)
- `␣ p c` - clear playlist
- `␣ s t` - sort albums by title
- `␣ s y` - sort albums by year

#### settings (`S`)
- `S` - open Settings; `Tab` / `h` `l` / `1` `2` `3` switch tabs, `Esc` closes
- Library tab: `a` add a folder (`Tab` completes the path), `d` remove one (asks first)
- Theme tab: `j` / `k` move, `Enter` applies the theme
- Radio tab: `Enter` edits the recordings folder (`Tab` completes, empty = default), `d` back to
  the default; `-` / `+` set how many minutes back `R` records from
- `T` (anywhere) - next theme, staying with light or dark ones

#### help
- `?` - cheatsheet of all keys (j/k scroll, Esc closes)
- `/` (in the cheatsheet) - filter it: Enter keeps the filter, Esc clears it
