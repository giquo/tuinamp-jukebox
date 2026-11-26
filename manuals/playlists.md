# Playlists

**Contents**

- [Playlist](#playlist)
- [Manage: saved playlists](#manage-saved-playlists)
- [Queue](#queue)
- [Shuffle and repeat](#shuffle-and-repeat)
- [Your session](#your-session)

The Playlist panel has three tabs: **Playlist** (`7`), **Manage** (`8`,
your saved playlists) and **Queue** (`9`). On a wide screen it sits to
the right of the library; on a narrower one, under it.

What plays next, in order:

1. **The queue**, if anything's in it.
2. Then what you were playing: **the playlist**, or an album or tracks
   started from the [library](library.md), picking up on the track after
   the one the queue interrupted.

## Playlist

The list of tracks you're playing, always editable while it plays. If it
came from a saved playlist its name shows on top, with a `*` once it has
changes (`Road trip*`). The total time and number of tracks show too.

Add to it from anywhere with `p`: a track, an album, an artist, a VISUAL
selection, a YouTube song.

| Keys | Does |
|---|---|
| `Enter` | Play this track |
| `d d` / `Del` | Cut the track (if it's playing, it keeps playing) |
| `p` / `P` | Paste what you cut after / before the cursor |
| `J` / `K` | Move the track down / up |
| `/` | Find a track as you type; `n` / `N` next / previous, `Esc` clears |
| `v` | Select several (then `d` cuts, `J` `K` move them, `e` queues) |
| `Ctrl+s` / `␣ p s` | Save over the playlist it came from |
| `␣ p a` | Save as a new playlist |
| `␣ p c` | Clear the playlist |
| `␣ p x` | Close it (back to an untitled playlist) |

The buttons under the list do the same with a click.

## Manage: saved playlists

Your saved playlists, with each one's number of tracks and length.

| Keys | Does |
|---|---|
| `Enter` | Load it (replaces the playlist; asks first if that loses changes) |
| `a` | Append it to the playlist |
| `e` | Queue it whole |
| `R` | Rename it |
| `d` / `Del` | Delete it (asks first) |

They're `.m3u8` files in `~/.local/share/tuinamp/playlists/` (see
[where things are kept](../README.md#where-things-are-kept)), so other
players open them too, and a `.m3u8` you put there shows up here. When
you rename a file with the [tag editor](library.md#from-file-names-and-to-them),
your saved playlists follow it.

## Queue

Songs to play next, before the playlist goes on, like Rhythmbox's Play
Queue. Each one leaves the queue once played or skipped.

`e` adds to the end of it, from anywhere: a track, an album or an artist
(all its tracks), a VISUAL selection, a playlist row, a saved playlist, a
YouTube song.

| Keys | Does |
|---|---|
| `Enter` | Play this one now |
| `d d` / `Del` | Take it out (the one playing: skip it) |
| `J` / `K` | Move it down / up |
| `␣ q c` | Clear the queue |

The one playing is first, marked ▶; the total time shows on top. The
queue never shuffles and never loops; repeat one does repeat the queued
song playing.

## Shuffle and repeat

- On the playlist, **shuffle** plays every track once, in a mixed order,
  before any repeats.
- Started from the library's Tracks pane, it mixes the tracks after the
  one you started; from an album, the whole album.
- **Repeat** goes all → one → off (`r`). "All" starts the playlist over
  at its end.

## Your session

TUInamp keeps where you were: when you open it again, the playlist, the
queue, the track that was playing and where in it, the volume, shuffle
and repeat are all as you left them.

---

[README](../README.md) · [Player](player.md) · [Library](library.md) ·
[Radio](radio.md) · [Youtube](youtube.md) · **Playlists** ·
[Settings](settings.md)
