# Youtube

**Contents**

- [Searching and playing](#searching-and-playing)
- [My YouTube: your likes and playlists](#my-youtube-your-likes-and-playlists)
  - [Signing in](#signing-in)
- [The cache](#the-cache)

The Youtube tab (`3`) searches YouTube and plays its songs like any
other. It's optional: it needs [yt-dlp](https://github.com/yt-dlp/yt-dlp)
installed and on the `PATH`, and everything else in TUInamp works without
it.

There's no official way for a player to do this, so TUInamp asks yt-dlp,
which reads YouTube the way a browser does. When YouTube changes
something, updating yt-dlp (`yt-dlp -U`, or your package manager) usually
fixes it.

## Searching and playing

| Keys | Does |
|---|---|
| `/` | Search YouTube (`␣ y s` does it from any tab) |
| `Enter` | Play the song |
| `p` | Add it to the playlist |
| `e` | Add it to the queue |
| `y` | Copy the song's link |
| `Ctrl+v` / `␣ y v` | Play the YouTube link you copied |

Pasting a link into the terminal plays it too. `y` also copies the link
of a YouTube song in the Playlist, the Queue, or the one playing.

The first time a song plays, yt-dlp downloads its sound. It starts
playing as soon as a few seconds are in; seeking works once it's all
there. While it loads, `c` says whether it should start playing when it's
ready. After that it plays from the copy on disk, like a file, even
offline.

The Playlist and Queue mark YouTube songs with YouTube's logo. They can
be saved in playlists like any track.

## My YouTube: your likes and playlists

Signed in, the pane on the left of the tab lists your **Liked videos**,
**Liked music**, **Watch later** and your **playlists**.

| Keys | Does |
|---|---|
| `Enter` | Open the list: its songs show in the results |
| `/` | Filter your lists; on an open list, its songs |
| `u` / `␣ y u` | Load your lists again |
| `P` / `␣ y n` | Switch to the next account you've used |
| `Ctrl+h` / `Ctrl+l` | My YouTube ↔ results ↔ Playlist |

`Enter` on a song of a list plays it, and the rest of the list follows.

### Signing in

TUInamp never asks for your password. Settings → YouTube → Profile
(`␣ y p` from anywhere) picks where yt-dlp takes your sign-in from:

- **A browser** you're signed in to YouTube with: the picker lists the
  Firefox, Chrome, Chromium, Brave, Edge and Vivaldi profiles on your
  computer by the names the browsers show. yt-dlp reads that profile's
  cookies.
- **A `cookies.txt`**, for a device with no browser, like a phone with
  Termux:
  1. On a computer, add the browser add-on "Get cookies.txt LOCALLY",
     allowed in private windows.
  2. In a private window, sign in to youtube.com, then the add-on →
     Export (`youtube.com_cookies.txt`).
  3. Close the window, without signing out.
  4. Copy the file to the phone, and in the picker choose "A cookies.txt
     file…" (`Tab` completes the path).

Several accounts: one browser profile each; `P` in My YouTube switches
between the last ones used. Only your lists use the sign-in: searches and
downloads stay signed out, so private videos in a list are left out.

## The cache

Downloaded songs are kept in `~/.cache/tuinamp/youtube/` (on Windows,
`%LOCALAPPDATA%\tuinamp\youtube\`). Settings → YouTube lists them, with
their size and when each last played, and the total:

| Keys | Does |
|---|---|
| `s` / `S` | Sort by title, size or last played / the other way |
| `d` / `D` | Delete the song / delete them all (asks first) |
| `-` `+` (Clean up) | Delete songs not played in so many days, at start (off at first) |
| `u` | Read the folder again |

A deleted song is downloaded again the next time it plays.

---

[README](../README.md) · [Player](player.md) · [Library](library.md) ·
[Radio](radio.md) · **Youtube** · [Playlists](playlists.md) ·
[Settings](settings.md)
