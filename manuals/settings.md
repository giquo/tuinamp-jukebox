# Settings

**Contents**

- [General](#general)
- [Theme](#theme)
- [Online](#online)
- [Language](#language)
- [About](#about)
- [config.toml](#configtoml)
  - [Changing keys](#changing-keys)

`␣ ,` (Space, then comma) opens Settings. It has five tabs: **General**,
**Theme**, **Online**, **Language** and **About**. `Tab` / `Shift+Tab`
or `h` `l` go from one to the next, `1`–`5` straight to one, `Esc` or
`q` closes. The bottom line of the dialog always says which keys work
where you are.

Everything you set here is saved to `config.toml` at once, and the file
can be edited by hand too (see [below](#configtoml)).

## General

Three sections, one under the other; `j` `k` go through all of them.

**Music folders**: where your [library](library.md) comes from.
`a` adds a folder (`Tab` completes the path) and rescans; `d` takes one
out (it asks first).

**Recordings**: where [radio recordings](radio.md#recording) go.

| Keys | Does |
|---|---|
| `Enter` | Type another folder |
| `d` | Back to the default (`~/Music/tuinamp-radio`) |
| `-` `+` | Minutes kept for "record from minutes back" (1 to 60) |

**Player**

| Row | Keys | Does |
|---|---|---|
| Fade out | `-` `+`, `d` | The fade when you pause or stop, 0 to 5 s in tenths (`d`: off) |
| Crossfade | `-` `+`, `d` | Between tracks, 0 to 5 s in tenths (off at first) |
| Larry moves | `Enter` | Larry's blinks and smiles on / off |
| Update check | `Enter` | Once a day, ask GitHub whether there's a newer version (on at first) |

## Theme

The colors. Built in: Terminal (your terminal's own colors), Green LCD,
Catppuccin (Mocha, Macchiato, Frappé, Latte), Tokyo Night (and Storm,
Moon, Day), Nightfox (and Duskfox, Nordfox, Terafox, Carbonfox, Dayfox,
Dawnfox), OneDark, Gruvbox Dark, Dracula, Ayu Dark, Ayu Mirage and
Synthwave '84. `T` anywhere in the app goes to the next one, staying
light or dark.

| Keys | Does |
|---|---|
| `j` `k`, `Enter` | Move, use the theme |
| `n` | New theme of yours |
| `c` | Copy the selected theme, to start from it |
| `e` / `d` | Edit / delete one of yours (built-in ones stay as they are) |
| `i` | Icons: Nerd Font → Unicode → ASCII |

The theme editor has its name, then a field per color, as `#rrggbb`,
each saying what it colors: the background; the selected row and
buttons; text; secondary text; faint text and hints; borders; and four
accents (focus and titles, search, what's playing and the seek bar, the
volume and visualizer). Each theme of yours is a file in the `themes`
folder next to `config.toml`; the editor's last field shows its path,
where `v` selects and `y` copies.

**Icons**: Tuinamp's buttons use [Nerd Font](https://www.nerdfonts.com)
icons. Without a Nerd Font in your terminal they show as boxes: switch to
Unicode symbols, or plain ASCII.

## Online

For [Online](online.md):

- **YouTube**: where yt-dlp takes your YouTube sign-in from, for your
  likes and playlists.
  `Enter` chooses (a browser profile, or a `cookies.txt`), `d` signs out.
- **SoundCloud**: the user whose likes and playlists show in the sidebar,
  as in `soundcloud.com/<name>` (yours or anybody's; a link to their
  page will do). `Enter` types it, `d` takes it out.
- **Clean up**: delete downloaded songs not played in so many days, at
  start (`-` `+`; off at first).
- **The cache**: every downloaded song, YouTube's and SoundCloud's, with
  its site's logo, its size and when it last played. `s` / `S` sort, `d` deletes one, `D` all, `u` reads the folder
  again.

## Language

English, Español, Deutsch, Français, Italiano or Português: `j` `k` and
`Enter`, and Tuinamp switches at once. The first time, it starts in your
system's language.

## About

The version, the author, the source code's home, the license, and where
this install keeps its files, plus what your terminal can do (its size,
whether it shows real-pixel art, the icons). Handy for a bug report.

When there's a newer version, About shows it under this one's, with the
command that updates it: `tuinamp update` (run it with Tuinamp closed),
which updates it the way you installed it, or `winget upgrade
giquo.Tuinamp` on Windows. The status line says so too, once per new
version, when Tuinamp starts. Nothing is downloaded until you run it.

To find out, Tuinamp asks GitHub for its latest release, at most once a
day, in the background: without a connection, it just says nothing.
GitHub sees the request come from your IP address, as with any page you
open. General → Player → Update check (or `check_updates = false` in
config.toml) turns it off.

## config.toml

Your settings, in `~/.config/tuinamp/config.toml` (see
[where things are kept](../README.md#where-things-are-kept)). Tuinamp
writes it with a comment on each setting, and keeps your own comments and
order when it saves a change. What it changes as you use it (volume,
shuffle, repeat, the equalizer's curve…) goes to `state.toml` instead,
next to the library.

Two options also work on the command line, and are remembered:

```sh
tuinamp --theme "tokyo night"     # part of the name will do
tuinamp --glyphs unicode          # nerd, unicode or ascii
```

### Changing keys

Every key outside dialogs can be changed, by its action's name: global
actions under `[keys]`, the ones for one place under `[keys.player]`,
`[keys.tracks]` (the albums and track lists), `[keys.playlist]`,
`[keys.manage]` (saved playlists), `[keys.radio]` and `[keys.youtube]`.

`tuinamp --keys` prints them all, with their keys, ready to copy:

```toml
[keys]
play_pause = "z"                 # one key
next = [">", "Space n"]          # or several; a sequence is keys with spaces
mute = ""                        # no key at all

[keys.playlist]
paste_after = "o"
```

Keys are written like `c`, `P`, `<`, `Ctrl+s`, `Space`, `Enter`, `Esc`,
`Tab`, `Backspace`, `Delete`, `Up` `Down` `Left` `Right`, `Home` `End`,
`PageUp` `PageDown`, `F1`–`F12`. Swapping two keys works. A key that's
already another action's in the same place (or starts one of its
sequences, like `g` and `g g`) is ignored, and the status line says so at
start. `F1` (or `?`) and the panel after `g` or `Space` show your keys.

Dialogs, search, VISUAL mode and Settings keep their own keys.

---

[README](../README.md) · [Player](player.md) · [Library](library.md) ·
[Radio](radio.md) · [Online](online.md) · [Playlists](playlists.md) ·
**Settings**
