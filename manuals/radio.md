# Radio

**Contents**

- [Playing a station](#playing-a-station)
- [Formats](#formats)
- [Your stations](#your-stations)
- [Recording](#recording)

Radio, in the sidebar (`3`, or `g r`), plays internet radio: a list of
stations on the left, and on the right a little tabletop radio with
what's on air: the station, the song, how long it's been on, the bitrate
and the format.

## Playing a station

| Keys | Does |
|---|---|
| `Enter` | Play the station; on the one playing, stop |
| `c` / `x` | Stop / play it again |
| `<` / `>` | Previous / next station |

Live radio can't pause, so `c` stops it and `x` plays it again, picking
up what's on now. Speed and A-B repeat don't apply either. The equalizer
does.

TUInamp gathers a second and a half of sound before it starts, so a slow
network doesn't stutter at once. If the station falls behind anyway, it
says "Buffering…" until a second has come in again.

## Formats

- **Icecast and Shoutcast** streams, the usual internet radio, in MP3,
  AAC, HE-AAC (AAC+, v1 and v2), Opus, Ogg Vorbis and FLAC.
- **Playlist links** (`.m3u`, `.pls`) that point at the stream: TUInamp
  follows them.
- **HLS** (`.m3u8`), the way Radio France, RTL or NHK World send their
  stations: in pieces of a few seconds that TUInamp fetches as they come,
  starting a few pieces back from the live end. Of a playlist with
  several qualities it takes the best one without video.

The song title is shown when the station sends one: in the stream (the
ICY titles most stations use), in each song's tags (Ogg stations), or in
ID3 tags in HLS pieces. Not every station sends titles.

The line under the radio says what TUInamp found: `128 kbps · MP3`,
`32 kbps · HE-AAC`, `Opus`, `HLS · AAC`.

Not yet: encrypted HLS streams, and HLS in fragmented MP4 pieces (rare
for radio). Those stop with a message saying so.

## Your stations

| Keys | Does |
|---|---|
| `a` | Add a station |
| `e` | Edit its name and URL |
| `d` / `Del` | Delete it (asks first) |
| `J` / `K` | Move it down / up |

In the station dialog, `Tab` goes between the name and the URL, `Enter`
to the next field and then saves, `Esc` cancels. Without a name, the
station is named after its web address.

The list starts with an example station for each format: four in MP3,
then Radio Paradise (AAC and FLAC), SomaFM Drone Zone (HE-AAC), ČRo Plus
(Opus), Dance Wave! (Ogg Vorbis) and FIP (HLS). Delete the ones you
don't want: they stay deleted, also when an update brings new examples.

The stations are kept in `stations.conf`, in the settings folder, one per
line: the web address, a space, the name. It can be edited by hand too:

```text
https://ice1.somafm.com/groovesalad-256-mp3 SomaFM Groove Salad
https://stream.radiofrance.fr/fip/fip.m3u8 FIP
```

## Recording

| Keys | Does |
|---|---|
| `r` | Record from now; again, stop |
| `R` | Record from minutes back (5 at first), so a song you're halfway into is saved from its start |

The file gets the stream exactly as the station sends it, with no
re-encoding: `.mp3`, `.aac`, `.opus`, `.ogg` or `.flac`. An HLS station is
saved as the AAC inside. Files are named after the station, the song
(when there's a title) and the time:
`SomaFM Groove Salad - Artist - Song - 2026-11-25 21.14.00.mp3`.

They go to `~/Music/tuinamp-radio/` at first. Settings → General →
Recordings changes the folder and the minutes kept for `R` (1 to 60;
about 2.4 MB a minute at 320 kbps). See [Settings](settings.md).

---

[README](../README.md) · [Player](player.md) · [Library](library.md) ·
**Radio** · [Youtube](youtube.md) · [Playlists](playlists.md) ·
[Settings](settings.md)
