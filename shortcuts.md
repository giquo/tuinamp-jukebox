# Tuinamp shortcuts

Every key, in one place. The [manuals](README.md#manuals) explain them section by section.
`␣` is Space (the leader key). "Anywhere" means in NORMAL mode, whatever has focus,
unless a row says otherwise.

## Playback (anywhere)

| Keys | Does | Notes |
|---|---|---|
| `Enter` | Play the selected track / album / station | On nothing playable: play / pause |
| `c` | Play / pause | Radio: stop |
| `x` | Stop | Radio: play the station again |
| `<` `>` | Previous / next track | Radio: previous / next station |
| `h` `l` (Player focused) | Seek −5 s / +5 s | Elsewhere `h` `l` do other things, see the notes at the end |
| `[` `]` | Slower / faster: 0.25×, 0.5×, 0.75×, 1×, 1.25×, 1.5×, 1.75×, 2× | Same pitch. Shown under the sample rate, in the accent color when not 1×. Not on live radio |
| `Backspace` | Back to 1× | |
| `b` | A-B repeat: set A here → set B here → off | `A-`/`A-B` shown next to the speed, `A` and `B` marked over the seek bar. Cleared when another track loads |
| `B` | A-B repeat: type A and B | Dialog with two fields (`1:23`, `1:23.5`, `83`). Both empty: off |
| `t` | Elapsed / remaining time | |
| `+` `=` / `-` | Volume up / down | |
| `m` | Mute | |
| `s` | Shuffle | |
| `r` | Repeat: all → one → off | |
| `E` | Equalizer | 10 bands (31 Hz to 16 kHz) and a preamp, presets, on / off. Clicking the Player's EQ opens it too |
| `␣ b` | BPM column in the playlist | Each track's tempo, worked out in the background while it shows |
| `␣ v` | Next visualizer look | Bars, mirror, mirror left/right, line, scope, meter, LED, dots, lumi. Clicking the visualizer does it too |

## Moving around (anywhere)

| Keys | Does | Notes |
|---|---|---|
| `j` `k` / `↓` `↑` | Move | |
| `PgDn` `PgUp` | A page | |
| `Ctrl+d` `Ctrl+u` | Half a page | |
| `g g` / `G`, `Home` / `End` | Top / bottom | |
| `Ctrl+h` `j` `k` `l` / `Ctrl+arrows` | Move between the Player, the sidebar and the view | Narrow screens: `Ctrl+h` opens the sidebar over the view |
| `1` `2` `3` `4` `5` | Now Playing · Library · Radio · Playlists · Online | The sidebar's views, top to bottom |
| `g n` | Now Playing | Again (or `Esc` in it): back to where you were |
| `g a` `g l` | Artists / Albums | |
| `g w` `g h` `g u` | Recently Added / Recently Played / Never Played | |
| `g r` `g p` `g s` `g y` | Radio / Playlist / Saved playlists / Online | |
| `g c` | Go to the current track | Its album, its playlist row, the Online results, or Now Playing |
| `g 0` … `g 9` | Jump to 0 %, 10 % … 90 % of the track | The seek bar marks where while `g` waits |

After `g` or `Space`, a panel at the bottom lists every key that can follow; tap one to
do it.

## Sidebar

| Keys | Does |
|---|---|
| `j` `k` | Move; the library's views, Radio and Playlists show as you pass |
| `Enter` | Open the view and go to it (a YouTube list loads); on a heading, close / open it |
| `h` / `l` | Close / open a branch |
| `Esc` / `Ctrl+l` | Back to the view (narrow screens: the drawer closes) |

## Library, search and info

| Keys | Does | Notes |
|---|---|---|
| `/` | Search the library | Playlist: find in it. Online: search YouTube or SoundCloud, or filter the open list |
| `Esc` | Clear the search | |
| `Enter` / `l` · `h` / `Backspace` | Open an artist · back to the artists | |
| `}` / `{` | Next album / this album's start (from there, the one before) | |
| `f` / `F` + a letter | Next / previous artist or album starting with it | Accents and case don't count |
| `a` | Artist / album artist | Saved playlists: append. Radio: add a station |
| `u` | Rescan the library | |
| `p` | Add to the playlist | Playlist: paste after the cursor |
| `e` | Play next | Radio: edit the station |
| `i` | Track info · edit tags | On the artist list: all the artist's tracks |
| `h` `l` (track lists) | Scroll the columns | |
| `o` / `O` (albums, track lists) | Sort by the next column / the other way | In the albums, within each one |
| `T` | Next theme (stays light or dark) | |
| `␣ s t` / `␣ s y` | Sort albums by title / year | |
| `␣ L` | Correct the lyrics of the song playing | Search, paste, read a file, or none |
| `␣ ,` | Settings | |
| `F1` / `?` | Help: sections that fold (`h` `l`), `/` searches every key, `Enter` does it | `?` for keyboards without F1 (Termux) |
| `q`, `Ctrl+c` | Quit | Asks while playing |

Search terms: plain words match anywhere; `a:` artist, `aa:` album artist, `al:` album,
`t:` title, `"…"` exact phrase. `Enter` keeps the filter, `Esc` clears it.

## Visual selection (albums, track lists, Playlist)

| Keys | Does |
|---|---|
| `v` | Start VISUAL · end the range and start a new one |
| `V` | Select all |
| `Space` | Pick / unpick a track · end the range |
| `j` `k` | Move; with a range open, extend it |
| `i` / `Enter` | Edit their tags |
| `p` | Add them to the playlist |
| `e` | Play them next |
| `d` / `J` `K` (Playlist) | Cut them / move them |
| `Esc` | Cancel |

## Playlist (`g p`)

| Keys | Does |
|---|---|
| `d d` / `Del` | Cut the track (if it's playing, it keeps playing) |
| `p` / `P` | Paste after / before the cursor |
| `J` / `K` | Move the track down / up |
| `/` | Find a track as you type |
| `n` / `N` | Next / previous match |
| `Esc` | Clear the match colors |
| `Ctrl+s` / `␣ p s` | Save over the playlist it came from |
| `␣ p a` | Save as a new playlist |
| `␣ p c` | Clear the playlist |
| `␣ p x` | Close the playlist (back to Untitled) |

## Saved playlists (`g s`, or one in the sidebar)

| Keys | Does |
|---|---|
| `Enter` | Load (replaces the playlist; asks if that loses changes) |
| `a` | Append to the playlist |
| `R` | Rename |
| `d` / `Del` | Delete (asks first) |
| `e` | Play the whole playlist next |

## Play next

`e`, anywhere, marks the selection (a track, an artist, a VISUAL selection, a playlist row,
a saved playlist, an online song) to play right after the current track, in the order
marked. Now Playing's Up next shows them.

## Radio (`g r`)

| Keys | Does |
|---|---|
| `Enter` | Play the station · on the one playing: stop |
| `c` / `x` | Stop / play it again |
| `<` / `>` | Previous / next station |
| `a` | Add a station |
| `e` | Edit its name and URL |
| `d` / `Del` | Delete (asks first) |
| `J` / `K` | Move it down / up |
| `r` | Record from now · again: stop |
| `R` | Record from minutes back |

## Online (`g y`)

| Keys | Does | Notes |
|---|---|---|
| `/` | Search YouTube or SoundCloud | On an open list: filter its songs |
| `Tab` (typing the search) | YouTube → YouTube's playlists → SoundCloud | The label says which |
| `Enter` | Play the song | On a list's song: the rest of the list follows. On a playlist found: open it |
| `Esc` | Clear the filter | Then, on a playlist found: back to the playlists |
| `Enter` (sidebar) | Open one of your YouTube lists | On the profile: choose another |
| `p` | Add to the playlist | |
| `e` | Play next | |
| `y` | Copy the song's link | Also in the Playlist and the Player (the one playing) |
| `Ctrl+v` / `␣ y v` | Play the YouTube or SoundCloud link on the clipboard | Pasting a link plays it too |
| `c` (while loading) | Whether it starts once it's in | |
| `␣ y s` | Search online, from anywhere | |
| `␣ y p` | Choose your profile | |
| `␣ y u` | Load your lists again | |
| `␣ y n` | Next profile used | |

## Tag editor (`i`)

| Keys | Does |
|---|---|
| `Tab` / `↓` · `↑` | Next / previous field |
| `Enter` | Next field · save on the last |
| `Space` | Toggle a checkbox |
| `Ctrl+s` | Save (several tracks: asks first) |
| `Ctrl+u` | Clear the field (fields that differ: on all) · on From filename / Rename files: turn it off |
| `Ctrl+r` | Undo the field |

The last two rows take a pattern such as `%track% - %title%`. **From filename**
reads tags out of each file's name (a `/` takes folders too:
`%artist%/%album%/%track% - %title%`; `%skip%` skips a part). **Rename files**
names each file after its tags as saved, in the same folder, with the track as
01, 02… Fields: `%title%` `%artist%` `%albumartist%` `%album%` `%year%`
`%genre%` `%track%` `%tracktotal%` `%disc%` `%disctotal%`.
| `␣ t i` / `␣ t b` | Edit tags · bulk edit (select tracks first) |
| `Esc` | Close |

## Settings (`␣ ,`)

| Keys | Where | Does |
|---|---|---|
| `Tab` / `Shift+Tab`, `1`–`5` | Everywhere | Next / previous tab, or straight to one |
| `l` `→` / `h` `←` | Everywhere but an Online cache row | Next / previous tab |
| `Esc` / `q` | Everywhere | Close |
| `j` `k`, `g` `G` | General | Move, across Music folders, Recordings and Player |
| `a` / `d` | General: Music folders | Add / remove a music folder |
| `j` `k`, `Enter` | Theme | Move, apply |
| `n` / `c` / `e` / `d` | Theme | New theme · copy the selected one · edit / delete one of yours |
| `i` | Theme | Icons: Nerd Font → Unicode → ASCII |
| `↑` `↓` `Tab`, `Enter`, `Esc` | Theme editor | Field, save, cancel |
| `h` `l`, `v`, `y` | Theme editor: File | Move, select, copy the selection (or the whole path) |
| `Enter`, `d`, `-` `+` | General: Recordings | Edit the recordings folder, default folder, minutes back |
| `-` `+`, `d` | General: Player | Fade ±0.1 s, off |
| `Enter` | General: Player → Larry moves | Larry's blinks and smiles on / off |
| `Enter`, `d` | Online: Profile | Choose the profile, none |
| `-` `+` | Online: Clean up | Days unplayed |
| `d` / `D` | Online: cache | Delete the song / delete all |
| `s` / `S` | Online: cache | Sort by title → size → played / reverse |
| `h` `l` `←` `→` | Online: a cached song | Scroll its name |
| `u` | Online | Read the cache again |
| `j` `k`, `Enter` | Language | Move, switch to it |

## Dialogs

| Dialog | Keys |
|---|---|
| A-B repeat (`B`) | `Tab` / `↑` `↓` switch field, `Enter` on A: to B, on B: loop, `Ctrl+u` clear field, `Esc` cancel |
| Equalizer (`E`) | `h` `l` band, `j` `k` ±1 dB, `J` `K` ±3 dB, `0` band to 0, `r` flat, `o` on / off, `p` presets (`j` `k` try each, `Enter` keep, `Esc` back, `d` delete yours), `s` save as yours, `Esc` close. Mouse: click or drag a slider, wheel ±1 dB |
| Save as / Rename | `Enter` save, `Esc` cancel; name taken: `y` replace, `n` back |
| Yes / no questions | `y` / `Enter` yes, `n` / `Esc` no |
| Station (`a` / `e` on Radio) | `Tab` name ↔ URL, `Enter` next · save, `Ctrl+u` clear, `Esc` cancel |
| Text fields | `Ctrl+a` / `Ctrl+e` start / end, `Tab` completes paths (folders, cookies file) |

## Changing keys (config.toml)

Every key in NORMAL mode can be changed in `~/.config/tuinamp/config.toml`, by its
action's name: global actions in `[keys]`, the ones that only work in one place in
`[keys.player]`, `[keys.tracks]` (albums and track lists), `[keys.playlist]`,
`[keys.manage]` (saved playlists), `[keys.radio]` and `[keys.youtube]`. `tuinamp --keys` prints them
all with their keys, in that form, ready to copy.

```toml
[keys]
play_pause = "z"                 # one key
next = [">", "Space n"]          # or a list; sequences are keys with spaces
mute = ""                        # no key at all

[keys.playlist]
paste_after = "o"
```

Keys are written like `c`, `P`, `<`, `Ctrl+s`, `Space`, `Enter`, `Esc`, `Tab`, `Backspace`,
`Delete`, `Up` `Down` `Left` `Right`, `Home` `End`, `PageUp` `PageDown`, `F1`–`F12`.
Swapping two keys works. A changed key that's another action's already, in the same place
(or starts one of its sequences, like `g` and `g g`), is ignored and the action keeps its
own keys; the status line says so at startup. `F1`, and the panel after `g` or `Space`,
show the keys as changed.

Dialogs, search, VISUAL mode and Settings keep their keys.

## Mouse / touch

| Action | Does |
|---|---|
| Tap | Select, focus, press a button |
| Tap again | Open / play the selected row |
| Tap or drag a bar | Seek · set the volume |
| Tap the visualizer | Next visualizer look |
| Wheel / swipe | Scroll (on the seek bar: seek, on the volume: volume) |
| Tap the bar's track | Now Playing |
| Tap ☰ | Open the sidebar (narrow screens) |
| Tap a key in the bottom panel | Do it (after `g`, `Space`…) |

---

## Things worth a look in the review

Keys that do different things depending on where you are. Each is reasonable on its own,
but they're the ones most likely to surprise:

- **`h` `l`**: seek (Player), scroll columns (track lists), back to the artists / open
  one, close / open a sidebar branch, switch tabs (Settings), scroll a name (Settings →
  Online cache), back out of the profile picker.
- **`c` `x`**: play/pause and stop, but on Radio stop and play again (live radio
  can't pause).
- **`e`**: play next everywhere, but edit on Radio.
- **`a`**: artist / album artist, but append (saved playlists) and add a station (Radio).
- **`u`**: rescan the library, read the Settings cache again.
- **`s`**: shuffle, but sort in Settings → Online cache.
- **`P`**: paste before (Playlist).
- **`y`**: copy an online song's link, and "yes" in dialogs.
- **`b` / `B`** are new and global; nothing else used them. `B` is a little far from `b`
  in meaning (a dialog rather than a toggle).
- **`[` `]` `Backspace`** are new and global. `Backspace` only resets speed in NORMAL
  mode; in any text field it still deletes.
- **`Esc`**: clear the search, but back out of Now Playing and close the sidebar.
- Duplicates on purpose: `Ctrl+v` = `␣ y v`, `Ctrl+s` = `␣ p s`, `i` = `␣ t i`,
  `F1` = `?`.
- Still free for later: `w`, `z`, `\`, `A`, `C`, `D`, `H`, `L`, `M`, `Q`, `U`, `W`, `X`,
  `Y`, `Z` (in NORMAL mode).
