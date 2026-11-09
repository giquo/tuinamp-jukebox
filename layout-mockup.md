# TUInamp Jukebox — Layout Mockup

## v2 — current draft (by you)

Target size: 166×35 (drawn in ASCIIFlow; the empty library rows are collapsed here).

```
┌────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│┌─TUInamp─Jukebox────────────────────────────────────────────────────────────────┐┌────────────────────────────────────────────────────────────────────────────────┐│
││┌──────────────────────────────────────────────────────────────────────────────┐││┌Playlist|Manage|Queue─────────────────────────────────────────────────────────┐││
│││                                    ┌────────────────────────────────┐ 320kbps││││                                                                              │││
│││                                    └────────────────────────────────┘        ││││                                                                              │││
│││Track name - Artist - Album                                                   ││││                                                                              │││
││└──────────────────────────────────────────────────────────────────────────────┘│││                                                                              │││
││─────────────────────────────────────────────────────────────────────────────── ││└──────────────────────────────────────────────────────────────────────────────┘││
││┌─┐┌─┐┌─┐┌─┐                                                                    ││┌─────┐┌─────┐                                              ┌Total─time────────┐││
││└─┘└─┘└─┘└─┘                                                                    ││└─────┘└─────┘────Playlist─name──────────────────────────── └──────────────────┘││
│└────────────────────────────────────────────────────────────────────────────────┘└────────────────────────────────────────────────────────────────────────────────┘│
│┌Library|Radio|Youtube─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┐│
││                                                                                                                                                                  ││
││                              (... 24 more empty rows ...)                                                                                                        ││
││                                                                                                                                                                  ││
│└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘│
└────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

Structure:
- **Top row:** Player (left 50%) | Playlist panel (right 50%).
- **Bottom:** Main panel (Library | Radio | Youtube) full width (Musicmatch style).

Open points:
- ❓ The playlist list only has ~4 visible rows. Make the top row taller, add a key to expand/collapse it, or let the user resize it.
- ❓ Volume, shuffle and repeat aren't placed yet; there's room to the right of the 4 transport buttons.
- ❓ Elapsed/remaining time isn't placed yet; the empty space left of the visualizer fits it.
- ❓ The 3 library sub-panes (Album Artist | Album | Tracks) aren't drawn yet.
- Boxes need at least 3 rows (border + content + border) to show anything inside. The 2-row boxes (buttons, visualizer, Total time) must become 3 rows, or be drawn without borders.
- Nested borders (outer frame + panel borders) cost 2 cols/rows each; consider dropping the outer frame.


## v1 — Claude's first draft

Target size: 100×31 (it should still work on smaller terminals; see notes).

```
╭─ TUInamp ────────────────────────────╮╭─ Main ───────────────────────────────────────────────────╮
│ [>]  -02:47       320 kbps · 44.1kHz ││ [Library]   Radio   YouTube Music     / search…          │
│                                      ││                                                          │
│ ▁▃▅▇▆▄▂▁▃▅▇█▇▅▃▂▁▂▄▆▇▆▄▃▁▂▃▅▆▄▂▁▃▅▇▅ ││┌─ Album Artist▾ ┬─ Album ───────┬─ [Tracks] ────────────┐│
│ ▁▁▃▅▃▂▁▁▁▃▅▆▅▃▁▁▁▁▂▄▅▄▂▁▁▁▁▃▄▂▁▁▁▃▅▃ │││  All (128)     │  All (4)      │  1 One More Time  5:20││
│                                      │││  Air           │  Homework  '97│  2 Aerodynamic    3:27││
│ Daft Punk - Digital Love  «scroll»   │││  Boards of Can…│▸ Discovery '01│  3 Digital Love   4:58││
│ ━━━━━━━━━━━━━━━━●─────────  02:11    │││▸ Daft Punk     │  Human Afte…  │  4 Harder, Bett…  3:44││
│                                      │││  Justice       │  Random Acc…  │  5 Crescendolls   3:31││
│  [|<]  [||]  [■]  [>|]   [⤨]  [↻ ALL]│││  Massive Attack│               │  6 Nightvision    1:44││
│  [♪] ━━━━━━━━━━━━━━●──────────  70%  │││  Portishead    │               │  7 Superheroes    3:57││
├─ Playlist ───────────────────────────┤││  Röyksopp      │               │  8 High Life      3:21││
│ [Playlist]  Saved   Queue            │││  Sigur Rós     │               │  9 Something Ab…  3:51││
│                                      │││  Zero 7        │               │ 10 Voyager        3:47││
│ ♪ Discovery*        14 trk · 1:01:00 │││                │               │ 11 Veridis Quo    5:45││
│ ──────────────────────────────────── │││                │               │ 12 Short Circuit  3:26││
│    1  One More Time            5:20  │││                │               │ 13 Face to Face   3:58││
│    2  Aerodynamic              3:27  │││                │               │ 14 Too Long      10:00││
│ ▶  3  Digital Love             4:58  │││                │               │                       ││
│    4  Harder, Better, Fast…    3:44  │││                │               │                       ││
│    5  Crescendolls             3:31  │││                │               │                       ││
│    6  Nightvision              1:44  │││                │               │                       ││
│    7  Superheroes              3:57  │││                │               │                       ││
│    8  High Life                3:21  │││                │               │                       ││
│    9  Something About Us       3:51  │││                │               │                       ││
│   10  Voyager                  3:47  │││                │               │                       ││
│                                      ││└────────────────┴───────────────┴───────────────────────┘│
│ ──────────────────────────────────── ││                                                          │
│ [Save]  [Save as]  [Clear]           ││ Daft Punk › Discovery · 2001 · 14 tracks · 61:00         │
╰──────────────────────────────────────╯╰──────────────────────────────────────────────────────────╯
 NORMAL │ j/k move  h/l pane  ⏎ play  a append  q queue  / search  ␣ pause  ? help                  
```

## Notes
- **Left column (fixed ~40 cols):** player head unit on top, Playlist/Saved/Queue panel below it (Musicmatch style).
- **Right column (flexible):** main panel with tabs Library / Radio / YouTube Music.
- The bracketed buttons (`[|<]`, `[||]`, `[■]`, `[>|]`, `[⤨]`, `[↻ ALL]`, `[♪]`) are placeholders for Nerd Font glyphs.
- `[Tab]` marks the active tab or focused pane; in the real UI that would be a highlight color or bold border instead of brackets.
- `▸` marks the selection in a library pane. `▶` marks the playing track.
- `*` after the playlist name means unsaved changes.
- Two visualizer rows: spectrum bars could use 2+ rows with `▁▂▃▄▅▆▇█` for more vertical resolution.
- ❓ Small terminals: below ~80 cols, maybe hide the Album pane or switch to a single-pane mode (Ratatui `Layout` constraints make this doable).
