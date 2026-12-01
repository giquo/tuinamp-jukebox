# Youtube

**Contents**

- [Searching and playing](#searching-and-playing)
  - [Playlists](#playlists)
- [Your likes and playlists](#your-likes-and-playlists)
  - [Subscriptions and History](#subscriptions-and-history)
  - [The heart](#the-heart)
  - [Signing in](#signing-in)
- [The cache](#the-cache)

YouTube, in the sidebar (`5`, or `g y`), searches YouTube and plays its
songs like any other. It's optional: it needs [yt-dlp](https://github.com/yt-dlp/yt-dlp)
installed and on the `PATH`, and everything else in TUInamp works without
it.

There's no official way for a player to do this, so TUInamp asks yt-dlp,
which reads YouTube the way a browser does. When YouTube changes
something, updating yt-dlp (`yt-dlp -U`, or your package manager) usually
fixes it.

## Searching and playing

| Keys | Does |
|---|---|
| `/` | Search YouTube (on an open list: filter its songs) · `␣ y s` searches from anywhere |
| `Tab` (while typing) | Search playlists instead of songs, and back |
| `Enter` | Play the song |
| `p` | Add it to the playlist |
| `e` | Play it next |
| `y` | Copy the song's link |
| `Ctrl+v` / `␣ y v` | Play the YouTube link you copied |

Pasting a link into the terminal plays it too. `y` also copies the link
of a YouTube song in the Playlist, or the one playing.

The first time a song plays, yt-dlp downloads its sound. It starts
playing as soon as a few seconds are in; seeking works once it's all
there. While it loads, `c` says whether it should start playing when it's
ready. After that it plays from the copy on disk, like a file, even
offline.

The Playlist, saved playlists and Up next mark YouTube songs with
YouTube's logo. They can be saved in playlists like any track. In the
results, a floppy disk marks the songs already downloaded and kept, and
`…` the ones downloading.

### Playlists

`Tab` while typing a search switches it to playlists (the label says
**PLAYLISTS**). The results are playlists, with whose they are:

| Keys | Does |
|---|---|
| `Enter` | Open the playlist: its songs show, as your lists' do |
| `Esc` | From its songs, back to the playlists found |
| `/` | On its songs, filter them |

Its songs play, add (`p`) and play next (`e`) like any others, and
`Enter` on one plays the rest of the playlist after it. No sign-in is
needed for a public playlist.

## Your likes and playlists

Signed in, YouTube opens in the sidebar to the profile in use, your
**Liked videos**, **Liked music**, **Watch later**, **Subscriptions**,
**History** and, under **Playlists**, yours (asked for the first time the
branch opens).

| Keys | Does |
|---|---|
| `Enter` (in the sidebar) | Open the list: its songs show on the right |
| `Enter` on the profile | Choose another one (same as `␣ y p`) |
| `/` | On an open list, filter its songs |
| `␣ y u` | Load your lists again (also `Enter` on Playlists if they failed) |
| `␣ y n` | Switch to the next account you've used |

Lists load from the internet, so moving over them in the sidebar doesn't
open them: `Enter` does. `Enter` on a song of a list plays it, and the
rest of the list follows.

### Subscriptions and History

**Subscriptions** lists the latest videos of the channels you're
subscribed to, the newest first; **History**, what you last watched or
listened to. Each shows its latest 100. Live streams are left out, since
they can't be played.

### The heart

While a YouTube song plays, a heart sits next to `>|` in the Player:
red on the usual background if you haven't liked the song on YouTube,
white on red if you have. It only shows: liking is done on YouTube
itself.

To know your likes, TUInamp reads all of your **Liked videos** in the
background once each time it starts, and again with `␣ y u` (some 15
seconds for 1,500 likes). It keeps them in
`~/.cache/tuinamp/youtube-liked.txt`, so the heart is right as soon as
TUInamp opens. Opening Liked videos brings in the newest likes at once.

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

Several accounts: one browser profile each; `␣ y n` switches between
the last ones used. Only your lists (and your likes, for the heart) use
the sign-in: searches and downloads stay signed out, so private videos in
a list are left out.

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
