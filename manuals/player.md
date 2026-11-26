# Player

**Contents**

- [What it shows](#what-it-shows)
- [Controls](#controls)
- [Speed and A-B repeat](#speed-and-a-b-repeat)
- [Equalizer](#equalizer)
- [Fades](#fades)
- [The screen, by size](#the-screen-by-size)
- [Outside TUInamp](#outside-tuinamp)

The Player runs across the top of the screen: what's playing, how it
sounds, and the buttons to control it. Everything in it works with the
keyboard from anywhere, and with the mouse on the Player itself.

`␣` below is the Space bar: TUInamp's leader key. Press it and wait to see
what follows.

## What it shows

- **The name**, centered on top, and the track (title, artist, album)
  under the art. A line too long for its space slides back and forth.
- **The album art**: the picture embedded in the file, or a `cover.jpg` /
  `folder.jpg` next to it. In [kitty](https://sw.kovidgoyal.net/kitty/)
  and [Ghostty](https://ghostty.org) it's drawn in real pixels, elsewhere
  in colored blocks.
- **Larry**, the sheep, where a track has no art (and on the radio): in a
  frame the size the art would be. Asleep (`U U`) while nothing plays;
  with music he looks around, blinks, and now and then smiles (`^ ^`).
  Settings → General → Player → Larry moves keeps him still.

  ![Larry's four faces: normal, blink, happy, asleep](../assets/larry-faces.png)

- **The visualizer**: the sound as it plays. `␣ v`, or a click on it,
  goes to the next look: bars, mirror, mirror left/right, line, scope
  (an oscilloscope), meter (VU), LED, dots and lumi.
- **The quality**: bitrate and sample rate (`LIVE` on the radio), and the
  speed when it isn't 1×.
- **The seek bar**: the track's waveform, two rows tall, the played part
  lit. It's worked out once per track, in the background, and kept; a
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

The buttons do the same with a click: previous, play/pause, stop and next
on the left; shuffle, repeat and EQ on the right, by the volume. Click or
drag on the seek bar to go there, on the volume to set it; the mouse wheel
over them seeks and changes the volume too.

**Previous** always goes to the previous track, however far into this one
you are. With shuffle on it follows what actually played, like a
browser's back button; next after that replays the same tracks forward.

**Shuffle** plays every track once before any repeats. **Repeat one**
also works on a queued track; the queue itself is never looped (see
[Playlists](playlists.md)).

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
change is heard at once, on everything: files, YouTube and radio.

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

## The screen, by size

TUInamp fits itself to the terminal, in steps:

- **Width:** from 100 columns the Playlist sits to the right of the
  library; from 60 to 99, under it. Under 60 columns a note says what's
  needed.
- **Height:** from 41 rows the Player, the Artist and Album panes, and
  Tracks under them all show. From 33, there's one area under the Player,
  where Tracks takes Artist and Album's place (`g t`, `Ctrl+j`; `Ctrl+k`
  goes back). From 18, only the Player shows, with a taller visualizer
  and art; under 18, a compact Player with one row of controls. Going to a
  panel then (`g r`, `g l`, `g t`, `1`–`3`, `7`–`9`) shows it in the
  Player's place, and `Ctrl+k` goes back.

`Ctrl+h` `j` `k` `l` (or `Ctrl` and the arrows) move between panels;
`Ctrl+k` from any lower panel goes to the Player.

## Outside TUInamp

- **Linux desktop:** media keys and the desktop's media controls (GNOME,
  KDE) work through MPRIS, and show the track.
- **Termux:** a media notification with previous, play/pause and next,
  with the [Termux:API](https://wiki.termux.com/wiki/Termux:API) app and
  `pkg install termux-api`.
- **Anywhere:** `tuinamp ctl play-pause|play|pause|stop|next|prev`
  controls the running TUInamp: bind your media keys to it, or use it in
  scripts.

---

[README](../README.md) · **Player** · [Library](library.md) ·
[Radio](radio.md) · [Youtube](youtube.md) · [Playlists](playlists.md) ·
[Settings](settings.md)
