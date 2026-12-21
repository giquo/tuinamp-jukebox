# Playlists

**Contents**

- [In the sidebar](#in-the-sidebar)
- [Playlist](#playlist)
- [Saved playlists](#saved-playlists)
- [Play next](#play-next)
- [Shuffle and repeat](#shuffle-and-repeat)
- [Your session](#your-session)

## In the sidebar

**Playlists**, in the sidebar, opens to:

- **Current** (`g p`, or `4`): the playlist you're building and playing,
  with its name if it came from a saved one, and a `*` once it has
  changes (`Current · Road trip*`).
- **Each saved playlist**, by name: its tracks.

On the **Playlists** heading itself (`g s`), the list of your saved
playlists, with each one's number of tracks and length.

What plays next, in order:

1. **The tracks marked to play next** (`e`), if any.
2. Then what you were playing: **the playlist**, or an album or tracks
   started from the [library](library.md), going on from where it was.

[Now Playing](player.md#now-playing) shows it all in that order, in Up
next.

Every list of tracks (the playlist, a saved playlist's tracks, Up next)
shows where each one comes from: a note for a file of yours, its site's
logo for an online song (YouTube or SoundCloud).

## Playlist

The list of tracks you're playing, always editable while it plays. The
total time and number of tracks show too.

Add to it from anywhere with `p`: a track, an artist, a VISUAL
selection, an online song.

| Keys | Does |
|---|---|
| `Enter` | Play this track |
| `d d` / `Del` | Cut the track (if it's playing, it keeps playing) |
| `p` / `P` | Paste what you cut after / before the cursor |
| `J` / `K` | Move the track down / up |
| `/` | Find a track as you type; `n` / `N` next / previous, `Esc` clears |
| `v` | Select several (then `d` cuts, `J` `K` move them, `e` plays them next) |
| `Ctrl+s` / `␣ p s` | Save over the playlist it came from |
| `␣ p a` | Save as a new playlist |
| `␣ p c` | Clear the playlist |
| `␣ p x` | Close it (back to an untitled playlist) |
| `␣ b` | Show or hide the BPM column |

The buttons under the list do the same with a click.

The BPM column shows each track's tempo, before its length: the file's
own (the speed you play it at doesn't change it), `—` if it has no clear
beat. Tracks played before already have theirs; the rest are worked out
in the background, one after another in playlist order, while the column
shows, and kept, so it's done once. Until it's done the count under the
list says how far it got (`12/40 BPM`). An online song gets its tempo once
it's downloaded. See [the tempo](player.md#what-it-shows) for how it's
found.

## Saved playlists

Pick one in the sidebar and its tracks show. On it, or on the list under
the Playlists heading:

| Keys | Does |
|---|---|
| `Enter` | Load it (replaces the playlist; asks first if that loses changes) |
| `a` | Append it to the playlist |
| `e` | Play it next, whole |
| `R` | Rename it |
| `d` / `Del` | Delete it (asks first) |

They're `.m3u8` files in `~/.local/share/tuinamp/playlists/` (see
[where things are kept](../README.md#where-things-are-kept)), so other
players open them too, and a `.m3u8` you put there shows up here. When
you rename a file with the [tag editor](library.md#from-file-names-and-to-them),
your saved playlists follow it.

## Play next

`e` marks what to play right after the current track, before the rest
goes on: a track, an artist (all its tracks), a VISUAL selection, a
playlist row, a saved playlist, an online song. Several play in the order
you marked them; marking one again leaves it where it is. Each one goes
once it has played or been skipped.

Up next, in [Now Playing](player.md#now-playing), shows them with the
queue icon after the current track. They never shuffle and never loop;
repeat one does repeat the one playing.

## Shuffle and repeat

- On the playlist, **shuffle** plays every track once, in a mixed order,
  before any repeats.
- Started from the library, it mixes the tracks after the one you
  started.
- **Repeat** goes all → one → off (`r`). "All" starts the playlist over
  at its end.

## Your session

Tuinamp keeps where you were: when you open it again, the playlist, the
tracks marked to play next, the track that was playing and where in it,
the volume, shuffle and repeat are all as you left them.

---

[README](../README.md) · [Player](player.md) · [Library](library.md) ·
[Radio](radio.md) · [Online](online.md) · **Playlists** ·
[Settings](settings.md)
