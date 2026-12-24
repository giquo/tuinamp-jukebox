# Player

**Contents**

- [What it shows](#what-it-shows)
- [Controls](#controls)
- [Speed and A-B repeat](#speed-and-a-b-repeat)
- [Equalizer](#equalizer)
- [Fades](#fades)
- [Now Playing](#now-playing)
- [The screen, by size](#the-screen-by-size)
- [Outside Tuinamp](#outside-tuinamp)

The Player shows what's playing, how it sounds, and the buttons to
control it. On a tall screen it runs across the top, the width of the
screen, over the sidebar and the view. On a shorter one it shrinks to a
bar at the bottom (the waveform, the track and the controls), and the
whole Player is in [Now Playing](#now-playing). Everything in it works
with the keyboard from anywhere, and with the mouse on the Player itself.

`␣` below is the Space bar: Tuinamp's leader key. Press it and wait to see
what follows.

## What it shows

- **The name**, centered on top, and the track (title, artist, album)
  left of the buttons, or over the waveform on a narrow screen. A line too long for its space slides back and forth.
- **The album art**: the picture embedded in the file, or a `cover.jpg` /
  `folder.jpg` next to it. In [kitty](https://sw.kovidgoyal.net/kitty/)
  [Ghostty](https://ghostty.org) and [foot](https://codeberg.org/dnkl/foot)
  (sixel) it's drawn in real pixels, elsewhere in colored blocks. While a
  dialog is open it's drawn in blocks. Inside tmux, kitty and Ghostty need
  `set -g allow-passthrough on` in `~/.tmux.conf` (tmux 3.3 or newer).
  Sixel needs a tmux built with it (3.4 or newer), and every terminal
  attached to the session has to support it; views of more than four
  albums have their covers in blocks, as tmux keeps only a few images. Otherwise, blocks.
- **Larry**, the sheep, where a track has no art (and on the radio):
  centered in a square frame where the art would be. Asleep (`U U`) while nothing plays;
  with music he looks around, blinks, and now and then smiles (`^ ^`).
  Settings → General → Player → Larry moves keeps him still.

  ![Larry's four faces: normal, blink, happy, asleep](../assets/larry-faces.png)

- **The visualizer**: the sound as it plays. `␣ v`, or a click on it,
  goes to the next look: bars, mirror, mirror left/right, line, scope
  (an oscilloscope), meter (VU), LED, dots, lumi and off. Off shows no
  sound, only the name, still, in braille dots: "Tuinamp Jukebox", or
  "Tuinamp" when the Player is narrower, or the unlit dots alone.
- **The quality**: bitrate and sample rate (`LIVE` on the radio), the
  tempo and the speed.
- **The tempo**, in beats per minute (`124 BPM`), at the speed it's
  playing. It's the file's BPM tag if it has a sensible one; else Tuinamp
  works it out from the sound, once per track, along with the waveform (a
  YouTube or SoundCloud song's, once it's downloaded). `— BPM` means
  there's no clear beat. It can come out as half or double what you'd
  tap, as with any detector. The radio and the bar at the bottom don't
  show it.
- **The seek bar**: the track's waveform, the width of the Player, two
  rows tall (four in a wide Now Playing), the played part lit. It's worked out once per track, in the background, and kept; a
  plain bar shows meanwhile, and on the radio. Elapsed time on the left
  (`t`, or a click on it, switches to the time left: `-2:47`), the length
  on the right.

## Controls

| Keys | Does |
|---|---|
| `Enter` | Play what's selected; on nothing playable, play / pause |
| `c` | Play / pause |
| `x` | Stop: back to the start of the track |
| `<` `>` | Previous / next track |
| `h` `l` (Player focused) | Back / forward 5 seconds |
| `g 0` … `g 9` | Jump to 0 %, 10 % … 90 % of the track (the seek bar marks where while `g` waits) |
| `+` `=` / `-` | Volume up / down |
| `m` | Mute |
| `s` | Shuffle |
| `r` | Repeat: all → one → off |
| `t` | Elapsed / remaining time |
| `E` | Equalizer |
| `␣ v` | Next visualizer look |

The buttons do the same with a click. Previous, play/pause, stop and
next are in a row under the seek bar, with the volume on its right.
Shuffle, repeat and EQ are in the column right of the visualizer, under
the quality (in the bar at the bottom, they're in its row, after the
buttons). Click or drag on the seek bar to go there, on the volume to
set it; the mouse wheel over them seeks and changes the volume too.

**Previous** always goes to the previous track, however far into this one
you are. With shuffle on it follows what actually played, like a
browser's back button; next after that replays the same tracks forward.

**Shuffle** plays every track once before any repeats. **Repeat one**
also works on a track marked to play next; those are never looped (see
[Playlists](playlists.md#play-next)).

## Speed and A-B repeat

- `[` `]` go slower and faster: 0.25×, 0.5×, 0.75×, 1×, 1.25×, 1.5×,
  1.75×, 2×. Voices keep their pitch. `Backspace` goes back to 1×. Not on
  live radio.
- `b` repeats part of a track: once sets **A** where you are, again sets
  **B** and loops between them, a third time turns it off. `A` and `B`
  are marked over the seek bar.
- `B` types them instead: two fields taking `1:23`, `1:23.5` or `83`
  seconds. Both empty turns it off. Loading another track clears A-B.

## Equalizer

`E` (or a click on the Player's EQ, lit while it's on) opens it: ten bands
an octave apart, from 31 Hz to 16 kHz, and a preamp, each ±12 dB. Every
change is heard at once, on everything: files, online songs and radio.

| Keys | Does |
|---|---|
| `h` `l` | Pick a band |
| `j` `k` | Move it 1 dB (`J` `K`, `PgUp` `PgDn`: 3 dB) |
| `0` | That band back to 0 |
| `r` | All flat |
| `o` / `Space` | On / off (blended over 20 ms, so it doesn't click) |
| `p` / `Enter` | Presets: `j` `k` try each as you move, `Enter` keeps it, `Esc` goes back to what you had, `d` deletes one of yours |
| `s` | Save the curve as a preset of yours |
| `Esc` | Close |

Sliders can be clicked, dragged and scrolled too. The presets: Flat,
Rock, Pop, Jazz, Classical, Dance, Electronic, Bass boost, Treble boost,
Vocals, Loudness and Soft. Yours are kept in `config.toml`, under
`[eq.presets]`, where you can also write them by hand:

```toml
[eq.presets]
# Preamp, then the bands from 31 Hz to 16 kHz, in dB.
"Night" = [-2, 3, 2, 0, 0, 0, 0, 0, 1, 2, 2]
```

## Fades

When you pause or stop, the sound fades out (half a second at first).
Between tracks it can crossfade, the next one coming in as the last one
goes (off at first). Both are set in Settings → General → Player, 0 to 5
seconds; see [Settings](settings.md).

## Now Playing

The sidebar's first entry. `g n` (or `1`) goes there from anywhere, and
so does a tap on the track in the bar at the bottom. `Esc`, or `g n`
again, goes back to where you were.

It has the whole Player, and under it **Up next**: what plays, in order.
What already played is dimmed, the current track is marked ▶, then come
the tracks marked to play next (`e`, marked with the queue icon), then
the rest. Its title says where it all comes from: the library, the
playlist (with its name), or the radio. With the Player already on top
of the screen, Now Playing is Up next alone. Each track shows where it
comes from: a note for a file of yours, its site's logo for an online song.

On a phone held upright (a narrow screen taller than it is wide), Now
Playing looks like a phone's music app: the album art (or Larry) big on
top, the title and the artist centered under it, the seek bar, the
buttons with shuffle and repeat either side, and a row with EQ, the
quality and the volume. Up next goes under all that when there's room.

While a station plays, the radio from the Radio view takes the album art's
place, with the station on its dial; where it doesn't fit, it's Larry.

### Lyrics

`L` (or the toggle by EQ) shows the lyrics in Up next's place: from a
`.lrc` or `.txt` file next to the song, its tags, or lrclib.net.

If they're another song's, `Space L` corrects them. It looks on
lrclib.net for the song playing; `/` changes the artist or title to look
for (with no artist, the words are looked for anywhere). Move with `j` /
`k` to see each one's lyrics, and `Enter` keeps them for this song. Also:

- `p` pastes the lyrics from the clipboard, and `f` reads them from a
  file. You see them first; `Enter` keeps them.
- `n`: none is right, so the song shows no lyrics.
- `a`: back to the automatic ones, looked up again.

What you pick is kept in Tuinamp's data folder (`lyrics/picked/`). Your
music files aren't changed.

While a YouTube song plays, a heart sits next to `>|`: red if you
haven't liked the song on YouTube, white on red if you have. It only
shows; liking is done on YouTube. See [Online](online.md#the-heart).

## The screen, by size

Tuinamp fits itself to the terminal:

- **Height:** with 39 rows or more, the whole Player goes on top, and
  the sidebar and the view under it. With fewer, the Player is a bar at
  the bottom, and Now Playing has the whole of it. Under 15 rows (13 with
  a theme without borders), only the Player shows, compact; going to a
  view then (`g a`, `1`–`5`…) shows it in the Player's place.
- **Width:** from 90 columns the sidebar is always on the left. Under
  90, the view takes the whole width, with ☰ before its name; `Ctrl+h`
  (or a tap on ☰) opens the sidebar over it, and picking a view, `Esc` or
  `Ctrl+l` closes it. Album covers show from a 70-column view; under 56
  columns an album's details go over its tracks instead of beside them.
  From 140 columns the sidebar is wider (30 columns instead of 24). It
  works down to 40 columns, for phones; narrower, a note says what's
  needed.
- **Long names:** a name that doesn't fit ends in `…`. On the row the
  cursor is on, it slides back and forth instead, so you can read it
  whole (in Up next, the track playing does).

`Ctrl+h` `j` `k` `l` (or `Ctrl` and the arrows) move between the Player,
the sidebar and the view.

## Outside Tuinamp

- **Linux desktop:** media keys and the desktop's media controls (GNOME,
  KDE) work through MPRIS, and show the track.
- **Termux:** a media notification with previous, play/pause and next,
  with the [Termux:API](https://wiki.termux.com/wiki/Termux:API) app and
  `pkg install termux-api`.
- **Anywhere:** `tuinamp ctl play-pause|play|pause|stop|next|prev`
  controls the running Tuinamp: bind your media keys to it, or use it in
  scripts.

---

[README](../README.md) · **Player** · [Library](library.md) ·
[Radio](radio.md) · [Online](online.md) · [Playlists](playlists.md) ·
[Settings](settings.md)
