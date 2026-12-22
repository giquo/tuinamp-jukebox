# Online

**Contents**

- [Searching and playing](#searching-and-playing)
  - [Playlists](#playlists)
  - [SoundCloud](#soundcloud)
- [Your YouTube likes and playlists](#your-youtube-likes-and-playlists)
  - [Subscriptions and History](#subscriptions-and-history)
  - [The heart](#the-heart)
  - [Signing in](#signing-in)
- [SoundCloud likes and playlists](#soundcloud-likes-and-playlists)
- [The cache](#the-cache)

Online, in the sidebar (`5`, or `g y`), searches YouTube and SoundCloud
and plays their songs like any other. It's optional: it needs
[yt-dlp](https://github.com/yt-dlp/yt-dlp) installed and on the `PATH`,
and everything else in Tuinamp works without it.

There's no official way for a player to do this, so Tuinamp asks yt-dlp,
which reads both sites the way a browser does. When one of them changes
something, updating yt-dlp (`yt-dlp -U`, or your package manager) usually
fixes it.

## Searching and playing

| Keys | Does |
|---|---|
| `/` | Search (on an open list: filter its songs) · `␣ y s` searches from anywhere |
| `Tab` (while typing) | Where to search: YouTube, YouTube's playlists, SoundCloud, and round again |
| `Enter` | Play the song |
| `p` | Add it to the playlist |
| `e` | Play it next |
| `y` | Copy the song's link |
| `Ctrl+v` / `␣ y v` | Play the YouTube or SoundCloud link you copied |

The label before what you type says where it searches (**YOUTUBE**,
**YOUTUBE PLAYLISTS**, **SOUNDCLOUD**), and it stays that way for the next
search. Pasting a link into the terminal plays it too. `y` also copies
the link of an online song in the Playlist, or the one playing.

The first time a song plays, yt-dlp downloads its sound. It starts
playing as soon as a few seconds are in; seeking works once it's all
there. While it loads, `c` says whether it should start playing when it's
ready. After that it plays from the copy on disk, like a file, even
offline.

The results, the Playlist, saved playlists and Up next mark each online
song with its site's logo. They can be saved in playlists like any track. In the
results, a floppy disk marks the songs already downloaded and kept, and
`…` the ones downloading.

Under the results, if the screen is tall enough, a panel shows the
selected song's picture (YouTube's thumbnail or SoundCloud's artwork) with
its whole title, channel, length and link. It's fetched when the selection
rests on a song for a moment. When the song plays, the middle of that
picture is its album art in the Player and Now Playing.

### Playlists

`Tab` while typing a search switches it to YouTube's playlists (the label
says **YOUTUBE PLAYLISTS**). The results are playlists, with whose they
are:

| Keys | Does |
|---|---|
| `Enter` | Open the playlist: its songs show, as your lists' do |
| `Esc` | From its songs, back to the playlists found |
| `/` | On its songs, filter them |

Its songs play, add (`p`) and play next (`e`) like any others, and
`Enter` on one plays the rest of the playlist after it. No sign-in is
needed for a public playlist.

### SoundCloud

`Tab` once more while typing searches SoundCloud (the label says
**SOUNDCLOUD**). Its songs play, add and copy like YouTube's. A
SoundCloud link (`soundcloud.com/<artist>/<song>`, or a share link from
`on.soundcloud.com`) plays when pasted, like a YouTube one: Tuinamp looks
it up first, so it takes a second longer to start.

SoundCloud has no playlist search here (yt-dlp can't do one), but a
user's likes and playlists show in the sidebar (see
[below](#soundcloud-likes-and-playlists)).

Songs of SoundCloud Go+ (most of the big labels') are only a 30-second
preview without a subscription. Searches leave them out, and a link to
one says so instead of playing the preview.

## Your YouTube likes and playlists

Signed in, Online opens in the sidebar to the profile in use (after
YouTube's logo), your **Liked videos**, **Liked music**, **Watch later**,
**Subscriptions**, **History** and, under **Playlists**, yours (asked for
the first time the branch opens).

| Keys | Does |
|---|---|
| `Enter` (in the sidebar) | Open the list: its songs show on the right |
| `h` / `l` (on a playlist or **Playlists**) | Fold / unfold the playlists; `Enter` on **Playlists** does either. They stay that way the next time |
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

To know your likes, Tuinamp reads all of your **Liked videos** in the
background once each time it starts, and again with `␣ y u` (some 15
seconds for 1,500 likes). It keeps them in
`~/.cache/tuinamp/youtube-liked.txt`, so the heart is right as soon as
Tuinamp opens. Opening Liked videos brings in the newest likes at once.

### Signing in

Tuinamp never asks for your password. Settings → Online → Profile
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

## SoundCloud likes and playlists

Set a SoundCloud user in Settings → Online (`␣ ,`, then `3`): the name
in `soundcloud.com/<name>`, or paste a link to their page. Yours, or
anybody's: likes and playlists are public on SoundCloud. Their name
shows under Online in the sidebar, after YouTube's lists, and under it
their **Likes** and their **Playlists**. `Enter` on the name types
another; `Enter` on a list opens it. Their playlists fold like YouTube's.

```text
▾ Online
    ▷ Firefox · default        your YouTube profile, and its lists
    …
    ☁ hephestosmusic           the SoundCloud user
    ♥ Likes
  ▾ Playlists
      Modern Comfort (Album)
      …
```

A list's songs come in one by one: SoundCloud only gives a song's length
when it's asked about that song, some half a second each, so a list of
100 takes a minute. The first song shows (and plays) after a couple of
seconds, and the heading says how far along it is (`loading… 12/87`).
Opening another list, or searching, stops it. Playlists the user liked
are left out of their likes, and so are Go+ songs.

If your YouTube profile is a browser, yt-dlp also takes your SoundCloud
sign-in from it, so your own private playlists open too. (A cookies.txt
is YouTube's alone, so it isn't used for SoundCloud.)

## The cache

Downloaded songs are kept in `~/.cache/tuinamp/`, YouTube's in
`youtube/` and SoundCloud's in `soundcloud/` (on Windows,
`%LOCALAPPDATA%\tuinamp\`). Settings → Online lists them all, each with
its site's logo, its size and when it last played, and the total:

| Keys | Does |
|---|---|
| `s` / `S` | Sort by title, size or last played / the other way |
| `d` / `D` | Delete the song / delete them all (asks first) |
| `-` `+` (Clean up) | Delete songs not played in so many days, at start (off at first) |
| `u` | Read the folder again |

A deleted song is downloaded again the next time it plays.

The songs' pictures are kept there too, and go with their songs. Those of
songs you only looked at are deleted at startup once they're a day old.

---

[README](../README.md) · [Player](player.md) · [Library](library.md) ·
[Radio](radio.md) · **Online** · [Playlists](playlists.md) ·
[Settings](settings.md)
