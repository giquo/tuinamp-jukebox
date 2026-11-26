# TUInamp shortcuts (for review)

Every key as of the speed / A-B repeat work. **New** marks keys added in this round.
`␣` is Space (the leader key). "Anywhere" means in NORMAL mode, whatever has focus,
unless a row says otherwise.

## Playback (anywhere)

| Keys | Does | Notes |
|---|---|---|
| `Enter` | Play the selected track / album / station | On nothing playable: play / pause |
| `c` | Play / pause | Radio tab: stop |
| `x` | Stop | Radio tab: play the station again |
| `<` `>` | Previous / next track | Radio tab: previous / next station |
| `h` `l` (Player focused) | Seek −5 s / +5 s | Elsewhere `h` `l` do other things, see the notes at the end |
| `[` `]` | Slower / faster: 0.25×, 0.5×, 0.75×, 1×, 1.25×, 1.5×, 1.75×, 2× | **New.** Same pitch. Shown under the sample rate, in the accent color when not 1×. Not on live radio |
| `Backspace` | Back to 1× | **New** |
| `b` | A-B repeat: set A here → set B here → off | **New.** `A-`/`A-B` shown next to the speed, `A` and `B` marked over the seek bar. Cleared when another track loads |
| `B` | A-B repeat: type A and B | **New.** Dialog with two fields (`1:23`, `1:23.5`, `83`). Both empty: off |
| `t` | Elapsed / remaining time | |
| `+` `=` / `-` | Volume up / down | |
| `m` | Mute | |
| `s` | Shuffle | |
| `r` | Repeat: all → one → off | |
| `E` | Equalizer | **New.** 10 bands (31 Hz to 16 kHz) and a preamp, presets, on / off. Clicking the Player's EQ opens it too |
| `␣ v` | Next visualizer look | Bars, mirror, mirror left/right, line, scope, meter, LED, dots, lumi. Clicking the visualizer does it too |

## Moving around (anywhere)

| Keys | Does | Notes |
|---|---|---|
| `j` `k` / `↓` `↑` | Move | |
| `PgDn` `PgUp` | A page | |
| `Ctrl+d` `Ctrl+u` | Half a page | |
| `g g` / `G`, `Home` / `End` | Top / bottom | |
| `Ctrl+h` `j` `k` `l` / `Ctrl+arrows` | Move between panels | |
| `1` `2` `3` | Library · Radio · Youtube tabs | |
| `7` `8` `9` | Playlist · Manage · Queue tabs | |
| `g c` | Go to the current track | Playlist row, Tracks pane, or the Youtube tab's results |
| `g p` `g m` `g q` | Go to Playlist / Manage / Queue | |
| `g r` `g l` `g t` | Go to Artists / Albums / Tracks | |
| `g 0` … `g 9` | Jump to 0 %, 10 % … 90 % of the track | The seek bar marks where while `g` waits |

## Library, search and info

| Keys | Does | Notes |
|---|---|---|
| `/` | Search the library | Playlist: find in it. Youtube tab: search YouTube |
| `Esc` | Clear the search | |
| `a` | Artist / album artist view | Manage tab: append. Radio tab: add a station |
| `u` | Rescan the library | My YouTube: reload your lists |
| `p` | Add to the playlist | Playlist tab: paste after the cursor |
| `e` | Add to the queue | Radio tab: edit the station |
| `i` | Track info · edit tags | |
| `h` `l` (Tracks pane) | Scroll the columns | |
| `o` / `O` (Tracks pane) | Sort by the next column / the other way | |
| `T` | Next theme (stays light or dark) | |
| `␣ s t` / `␣ s y` | Sort albums by title / year | |
| `␣ ,` | Settings | |
| `F1` | Cheatsheet, filtering as you type (Enter keeps the filter, then `j`/`k` scroll and `/` types again) | |
| `q` | Quit | Asks while playing |

Search terms: plain words match anywhere; `a:` artist, `aa:` album artist, `al:` album,
`t:` title, `"…"` exact phrase. `Enter` keeps the filter, `Esc` clears it.

## Visual selection (Tracks pane, and Playlist)

| Keys | Does |
|---|---|
| `v` | Start VISUAL · end the range and start a new one |
| `V` | Select all |
| `Space` | Pick / unpick a track · end the range |
| `j` `k` | Move; with a range open, extend it |
| `i` / `Enter` | Edit their tags |
| `p` | Add them to the playlist |
| `e` | Add them to the queue |
| `d` / `J` `K` (Playlist) | Cut them / move them |
| `Esc` | Cancel |

## Playlist (tab 1)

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

## Manage (tab 2)

| Keys | Does |
|---|---|
| `Enter` | Load (replaces the playlist; asks if that loses changes) |
| `a` | Append to the playlist |
| `R` | Rename |
| `d` / `Del` | Delete (asks first) |
| `e` | Queue the whole playlist |

## Queue (tab 3)

| Keys | Does |
|---|---|
| `e` (anywhere) | Queue the selection: track, album, artist, VISUAL selection, playlist |
| `Enter` | Play this one now |
| `d d` / `Del` | Take it out (the playing one: skip) |
| `J` / `K` | Move it down / up |
| `␣ q c` | Clear the queue |

## Radio (tab 5)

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

## Youtube (tab 6) and My YouTube

| Keys | Does | Notes |
|---|---|---|
| `/` | Search YouTube | In My YouTube: filter your lists. On an open list: filter its songs |
| `Enter` | Play the song | On a list's song: the rest of the list follows. In My YouTube: open the list |
| `p` | Add to the playlist | |
| `e` | Add to the queue | |
| `y` | Copy the song's link | Also in Playlist, Queue, and the Player (the one playing) |
| `Ctrl+v` / `␣ y v` | Play the YouTube link on the clipboard | Pasting a link plays it too |
| `Ctrl+h` / `Ctrl+l` | My YouTube pane ↔ the results ↔ the Playlist | |
| `u` | My YouTube: load your lists again | Same as `␣ y u` |
| `P` | My YouTube: next profile used | Same as `␣ y n` |
| `c` (while loading) | Whether it starts once it's in | |
| `␣ y s` | Search YouTube, from any tab | |
| `␣ y p` | Choose your profile | |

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
| `l` `→` / `h` `←` | Everywhere but a YouTube cache row | Next / previous tab |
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
| `Enter` | General: Player → Larry moves | **New.** Larry's blinks and smiles on / off |
| `Enter`, `d` | YouTube: Profile | Choose the profile, none |
| `-` `+` | YouTube: Clean up | Days unplayed |
| `d` / `D` | YouTube: cache | Delete the song / delete all |
| `s` / `S` | YouTube: cache | Sort by title → size → played / reverse |
| `h` `l` `←` `→` | YouTube: a cached song | Scroll its name |
| `u` | YouTube | Read the cache again |
| `j` `k`, `Enter` | Language | Move, switch to it |

## Dialogs

| Dialog | Keys |
|---|---|
| A-B repeat (`B`) | **New.** `Tab` / `↑` `↓` switch field, `Enter` on A: to B, on B: loop, `Ctrl+u` clear field, `Esc` cancel |
| Equalizer (`E`) | **New.** `h` `l` band, `j` `k` ±1 dB, `J` `K` ±3 dB, `0` band to 0, `r` flat, `o` on / off, `p` presets (`j` `k` try each, `Enter` keep, `Esc` back, `d` delete yours), `s` save as yours, `Esc` close. Mouse: click or drag a slider, wheel ±1 dB |
| Save as / Rename | `Enter` save, `Esc` cancel; name taken: `y` replace, `n` back |
| Yes / no questions | `y` / `Enter` yes, `n` / `Esc` no |
| Station (`a` / `e` on Radio) | `Tab` name ↔ URL, `Enter` next · save, `Ctrl+u` clear, `Esc` cancel |
| Text fields | `Ctrl+a` / `Ctrl+e` start / end, `Tab` completes paths (folders, cookies file) |

## Changing keys (config.toml)

Every key in NORMAL mode can be changed in `~/.config/tuinamp/config.toml`, by its
action's name: global actions in `[keys]`, the ones that only work in one place in
`[keys.player]`, `[keys.tracks]`, `[keys.playlist]`, `[keys.manage]`, `[keys.queue]`,
`[keys.radio]`, `[keys.youtube]` and `[keys.my_youtube]`. `tuinamp --keys` prints them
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
own keys; the status line says so at startup. The status line, the leader menus and `F1`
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

---

## Things worth a look in the review

Keys that do different things depending on where you are. Each is reasonable on its own,
but they're the ones most likely to surprise:

- **`h` `l`**: seek (Player), scroll columns (Tracks), switch tabs (Settings), scroll a
  name (Settings → YouTube cache), back out of the profile picker.
- **`c` `x`**: play/pause and stop, but on the Radio tab stop and play again (live radio
  can't pause).
- **`e`**: queue everywhere, but edit on the Radio tab.
- **`a`**: artist view, but append (Manage) and add a station (Radio).
- **`u`**: rescan the library, reload My YouTube's lists, read the Settings cache again.
- **`s`**: shuffle, but sort in Settings → YouTube cache.
- **`P`**: paste before (Playlist), next profile (My YouTube).
- **`y`**: copy a YouTube link, and "yes" in dialogs.
- **`b` / `B`** are new and global; nothing else used them. `B` is a little far from `b`
  in meaning (a dialog rather than a toggle).
- **`[` `]` `Backspace`** are new and global. `Backspace` only resets speed in NORMAL
  mode; in any text field it still deletes.
- Duplicates on purpose: `Ctrl+v` = `␣ y v`, `u` = `␣ y u` (My YouTube), `P` = `␣ y n`,
  `Ctrl+s` = `␣ p s`, `i` = `␣ t i`.
- Still free for later: `f`, `o`, `w`, `z`, `{` `}`, `\`, `A`, `C`, `D`, `E`, `F`, `H`, `L`,
  `M`, `O`, `Q`, `U`, `W`, `X`, `Y`, `Z` (in NORMAL mode).
