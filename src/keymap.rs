//! The keys of NORMAL mode, and changing them in config.toml.
//!
//! Every key does an `Action`. Each action belongs to a context: most are
//! global, and some only work in one place (the playlist, the queue, the
//! Radio tab...). A context's keys come first there, so `p` pastes in the
//! playlist and adds to the playlist everywhere else.
//!
//! Keys can be sequences: `g g`, `d d`, `Space p s`. The first key of one
//! waits for the next (see `Keymap::resolve`), and the status line lists
//! what can follow (`Keymap::next_keys`).
//!
//! In config.toml, `[keys]` changes global actions and `[keys.playlist]`
//! (`player`, `tracks`, `manage`, `queue`, `radio`, `youtube`,
//! `my_youtube`) the others, by name: `play_pause = "z"`, or a list
//! (`next = [">", "Space n"]`), or `""` for no key. A changed key that
//! clashes with another action's in the same place is ignored (that
//! action keeps its own keys), with a message. `tuinamp --keys` prints
//! them all.
//!
//! Dialogs, the search and VISUAL mode keep their keys: they're typing
//! or picking, where letters mean themselves.

use std::collections::HashMap;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use toml_edit::{DocumentMut, Item, Value};

/// Where an action works.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Ctx {
    Global,
    /// The Player panel has focus.
    Player,
    /// The library's Tracks pane has focus.
    Tracks,
    /// The Playlist tab (1).
    Playlist,
    /// Saved playlists (2).
    Manage,
    /// The play queue (3).
    Queue,
    /// The Radio tab (5).
    Radio,
    /// The Youtube tab's results (6).
    Youtube,
    /// The Youtube tab's My YouTube pane.
    MyYoutube,
}

impl Ctx {
    pub const ALL: [Ctx; 9] = [
        Ctx::Global,
        Ctx::Player,
        Ctx::Tracks,
        Ctx::Playlist,
        Ctx::Manage,
        Ctx::Queue,
        Ctx::Radio,
        Ctx::Youtube,
        Ctx::MyYoutube,
    ];

    /// Its table in config.toml: `[keys.<name>]`; global ones are in
    /// `[keys]` itself.
    pub fn name(self) -> &'static str {
        match self {
            Ctx::Global => "",
            Ctx::Player => "player",
            Ctx::Tracks => "tracks",
            Ctx::Playlist => "playlist",
            Ctx::Manage => "manage",
            Ctx::Queue => "queue",
            Ctx::Radio => "radio",
            Ctx::Youtube => "youtube",
            Ctx::MyYoutube => "my_youtube",
        }
    }
}

/// An action, where it works, its name in config.toml, its keys unless
/// changed, and what it does (for the status line).
pub struct Def {
    pub action: Action,
    pub ctx: Ctx,
    pub name: &'static str,
    pub keys: &'static [&'static str],
    pub desc: &'static str,
}

impl Def {
    /// "play_pause", or "playlist.paste_after": how `@` names it in the
    /// cheatsheet and how messages name it.
    pub fn id(&self) -> String {
        match self.ctx {
            Ctx::Global => self.name.to_string(),
            c => format!("{}.{}", c.name(), self.name),
        }
    }
}

macro_rules! actions {
    ($( $variant:ident: $ctx:ident $name:literal [$($key:literal),*] $desc:literal; )*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
        pub enum Action { $($variant),* }

        pub const DEFS: &[Def] = &[
            $( Def { action: Action::$variant, ctx: Ctx::$ctx, name: $name, keys: &[$($key),*], desc: $desc }, )*
        ];
    };
}

actions! {
    // Moving around.
    Down: Global "down" ["j", "Down"] "move down";
    Up: Global "up" ["k", "Up"] "move up";
    PageDown: Global "page_down" ["PageDown"] "a page down";
    PageUp: Global "page_up" ["PageUp"] "a page up";
    HalfPageDown: Global "half_page_down" ["Ctrl+d"] "half a page down";
    HalfPageUp: Global "half_page_up" ["Ctrl+u"] "half a page up";
    Top: Global "top" ["g g", "Home"] "top";
    Bottom: Global "bottom" ["G", "End"] "bottom";
    FocusLeft: Global "focus_left" ["Ctrl+h", "Ctrl+Left"] "panel to the left";
    FocusDown: Global "focus_down" ["Ctrl+j", "Ctrl+Down"] "panel below";
    FocusUp: Global "focus_up" ["Ctrl+k", "Ctrl+Up"] "panel above";
    FocusRight: Global "focus_right" ["Ctrl+l", "Ctrl+Right"] "panel to the right";
    TabLibrary: Global "tab_library" ["1"] "Library";
    TabRadio: Global "tab_radio" ["2"] "Radio";
    TabYoutube: Global "tab_youtube" ["3"] "Youtube";
    TabPlaylist: Global "tab_playlist" ["7"] "Playlist";
    TabManage: Global "tab_manage" ["8"] "Manage";
    TabQueue: Global "tab_queue" ["9"] "Queue";
    GoCurrent: Global "go_current" ["g c"] "current track";
    GoPlaylist: Global "go_playlist" ["g p"] "playlist";
    GoManage: Global "go_manage" ["g m"] "manage";
    GoQueue: Global "go_queue" ["g q"] "queue";
    GoArtist: Global "go_artist" ["g r"] "artist";
    GoAlbum: Global "go_album" ["g l"] "album";
    GoTracks: Global "go_tracks" ["g t"] "tracks";
    // g 0…g 9: a tenth of the track each, like YouTube's number keys.
    Seek0: Global "seek_0" ["g 0"] "go to 0%";
    Seek1: Global "seek_1" ["g 1"] "go to 10%";
    Seek2: Global "seek_2" ["g 2"] "go to 20%";
    Seek3: Global "seek_3" ["g 3"] "go to 30%";
    Seek4: Global "seek_4" ["g 4"] "go to 40%";
    Seek5: Global "seek_5" ["g 5"] "go to 50%";
    Seek6: Global "seek_6" ["g 6"] "go to 60%";
    Seek7: Global "seek_7" ["g 7"] "go to 70%";
    Seek8: Global "seek_8" ["g 8"] "go to 80%";
    Seek9: Global "seek_9" ["g 9"] "go to 90%";

    // Playing.
    Enter: Global "enter" ["Enter"] "play selected (else play/pause)";
    PlayPause: Global "play_pause" ["c"] "play/pause";
    Stop: Global "stop" ["x"] "stop";
    Prev: Global "prev" ["<"] "previous";
    Next: Global "next" [">"] "next";
    Slower: Global "slower" ["["] "slower";
    Faster: Global "faster" ["]"] "faster";
    NormalSpeed: Global "normal_speed" ["Backspace"] "1×";
    AbMark: Global "ab_mark" ["b"] "A-B repeat";
    AbType: Global "ab_type" ["B"] "type A-B";
    ToggleTime: Global "toggle_time" ["t"] "elapsed / remaining";
    VolumeUp: Global "volume_up" ["+", "="] "volume up";
    VolumeDown: Global "volume_down" ["-"] "volume down";
    Mute: Global "mute" ["m"] "mute";
    Shuffle: Global "shuffle" ["s"] "shuffle";
    Repeat: Global "repeat" ["r"] "repeat";
    Equalizer: Global "equalizer" ["E"] "equalizer";
    SeekBack: Player "seek_back" ["h", "Left"] "seek back";
    SeekForward: Player "seek_forward" ["l", "Right"] "seek forward";

    // The library and lists.
    AddToPlaylist: Global "add_to_playlist" ["p"] "add to playlist";
    Enqueue: Global "enqueue" ["e"] "queue";
    EditTags: Global "edit_tags" ["i", "Space t i"] "edit tags";
    BulkTags: Global "bulk_tags" ["Space t b"] "bulk: select tracks";
    Visual: Global "visual" ["v"] "select tracks";
    VisualAll: Global "visual_all" ["V"] "select all";
    Search: Global "search" ["/"] "search";
    NextMatch: Global "next_match" ["n"] "next match";
    PrevMatch: Global "prev_match" ["N"] "previous match";
    ClearSearch: Global "clear_search" ["Esc"] "clear search";
    ArtistMode: Global "artist_mode" ["a"] "artist / album artist";
    SortTitle: Global "sort_title" ["Space s t"] "title A–Z";
    SortYear: Global "sort_year" ["Space s y"] "year";
    Rescan: Global "rescan" ["u"] "rescan";
    ColumnsLeft: Tracks "columns_left" ["h", "Left"] "columns left";
    ColumnsRight: Tracks "columns_right" ["l", "Right"] "columns right";
    SortTracks: Tracks "sort_tracks" ["o"] "sort tracks by the next column";
    ReverseTracks: Tracks "reverse_tracks" ["O"] "sort tracks the other way";
    AlbumNext: Tracks "album_next" ["}"] "next album";
    AlbumPrev: Tracks "album_prev" ["{"] "previous album (or this one's start)";
    FindLetter: Global "find_letter" ["f"] "jump to a letter (artist, album)";
    FindLetterBack: Global "find_letter_back" ["F"] "jump to a letter, backwards";

    // Playlists and the queue.
    SavePlaylist: Global "save_playlist" ["Ctrl+s", "Space p s"] "save";
    SaveAs: Global "save_as" ["Space p a"] "save as";
    ClearPlaylist: Global "clear_playlist" ["Space p c"] "clear";
    ClosePlaylist: Global "close_playlist" ["Space p x"] "close";
    ClearQueue: Global "clear_queue" ["Space q c"] "clear";
    PlaylistCut: Playlist "cut" ["d d", "Delete"] "cut (p pastes)";
    PlaylistPasteAfter: Playlist "paste_after" ["p"] "paste after";
    PlaylistPasteBefore: Playlist "paste_before" ["P"] "paste before";
    PlaylistMoveDown: Playlist "move_down" ["J"] "move down";
    PlaylistMoveUp: Playlist "move_up" ["K"] "move up";
    PlaylistFind: Playlist "find" ["/"] "find";
    PlaylistClearFind: Playlist "clear_find" ["Esc"] "clear find";
    ManageLoad: Manage "load" ["Enter"] "load";
    ManageAppend: Manage "append" ["a"] "append";
    ManageRename: Manage "rename" ["R"] "rename";
    ManageDelete: Manage "delete" ["d", "Delete"] "delete";
    QueuePlay: Queue "play" ["Enter"] "play now";
    QueueRemove: Queue "remove" ["d d", "Delete"] "take out of the queue";
    QueueMoveDown: Queue "move_down" ["J"] "move down";
    QueueMoveUp: Queue "move_up" ["K"] "move up";

    // Radio.
    RadioPlay: Radio "play" ["Enter"] "play · stop";
    RadioAdd: Radio "add" ["a"] "add";
    RadioEdit: Radio "edit" ["e"] "edit";
    RadioDelete: Radio "delete" ["d", "Delete"] "delete";
    RadioMoveDown: Radio "move_down" ["J"] "move down";
    RadioMoveUp: Radio "move_up" ["K"] "move up";
    RadioRecord: Radio "record" ["r"] "record";
    RadioRecordBack: Radio "record_back" ["R"] "record from minutes back";

    // YouTube.
    CopyLink: Global "copy_link" ["y"] "copy link";
    PlayClipboard: Global "play_clipboard" ["Ctrl+v", "Space y v"] "play copied link";
    YoutubeSearch: Global "youtube_search" ["Space y s"] "search";
    YoutubeProfile: Global "youtube_profile" ["Space y p"] "profile";
    YoutubeNextProfile: Global "youtube_next_profile" ["Space y n"] "next profile";
    YoutubeReload: Global "youtube_reload" ["Space y u"] "reload lists";
    YoutubePlay: Youtube "play" ["Enter"] "play";
    YoutubeAdd: Youtube "add" ["p"] "add to playlist";
    YoutubeFilter: Youtube "filter" ["/"] "filter";
    YoutubeClearFilter: Youtube "clear_filter" ["Esc"] "clear filter";
    MyYoutubeOpen: MyYoutube "open" ["Enter"] "open the list";
    MyYoutubeReload: MyYoutube "reload" ["u"] "reload lists";
    MyYoutubeNextProfile: MyYoutube "next_profile" ["P"] "next profile";
    MyYoutubeFilter: MyYoutube "filter" ["/"] "filter";
    MyYoutubeClearFilter: MyYoutube "clear_filter" ["Esc"] "clear filter";

    // The rest.
    NextVisualizer: Global "next_visualizer" ["Space v"] "visualizer";
    Settings: Global "settings" ["Space ,"] "settings";
    NextTheme: Global "next_theme" ["T"] "theme";
    Help: Global "help" ["F1"] "help";
    Quit: Global "quit" ["q"] "quit";

    // Keys that do nothing in a place, so the global ones don't either:
    // the library's keys, where there's no library.
    RadioNothing: Radio "nothing" ["i"] "nothing";
    YoutubeNothing: Youtube "nothing" ["i", "v", "V", "a"] "nothing";
    MyYoutubeNothing: MyYoutube "nothing" ["p", "e", "i", "v", "V", "a"] "nothing";
}

/// Names for the start of a sequence, shown while it waits for the rest.
const GROUPS: &[(&str, &str, &str)] = &[
    // keys, status line badge, as listed after the key before
    ("Space", " LEADER ", ""),
    ("Space p", " PLAYLIST ", "playlist…"),
    ("Space q", " QUEUE ", "queue…"),
    ("Space s", " SORT ALBUMS ", "sort albums…"),
    ("Space t", " TAGS ", "tags…"),
    ("Space y", " YOUTUBE ", "YouTube…"),
    ("g", " GO TO ", ""),
    ("d", " DELETE ", ""),
];

/// `g 0`…`g 9`, in order.
pub const SEEKS: [Action; 10] = [
    Action::Seek0,
    Action::Seek1,
    Action::Seek2,
    Action::Seek3,
    Action::Seek4,
    Action::Seek5,
    Action::Seek6,
    Action::Seek7,
    Action::Seek8,
    Action::Seek9,
];

impl Action {
    pub fn def(self) -> &'static Def {
        DEFS.iter().find(|d| d.action == self).expect("every action has a def")
    }
}

/// One key press: what key, and whether Ctrl was held. Shift is in the
/// letter itself (`P`, `<`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Key {
    pub code: KeyCode,
    pub ctrl: bool,
}

impl From<KeyEvent> for Key {
    fn from(e: KeyEvent) -> Self {
        Key { code: e.code, ctrl: e.modifiers.contains(KeyModifiers::CONTROL) }
    }
}

/// Key names, as written in config.toml, then as the cheatsheet and the
/// status line show them.
const NAMES: &[(KeyCode, &str, &str, &str)] = &[
    (KeyCode::Char(' '), "Space", "␣", "␣"),
    (KeyCode::Enter, "Enter", "Enter", "⏎"),
    (KeyCode::Esc, "Esc", "Esc", "Esc"),
    (KeyCode::Tab, "Tab", "Tab", "Tab"),
    (KeyCode::BackTab, "BackTab", "Shift+Tab", "⇧Tab"),
    (KeyCode::Backspace, "Backspace", "Backspace", "⌫"),
    (KeyCode::Delete, "Delete", "Del", "Del"),
    (KeyCode::Insert, "Insert", "Ins", "Ins"),
    (KeyCode::Up, "Up", "↑", "↑"),
    (KeyCode::Down, "Down", "↓", "↓"),
    (KeyCode::Left, "Left", "←", "←"),
    (KeyCode::Right, "Right", "→", "→"),
    (KeyCode::Home, "Home", "Home", "Home"),
    (KeyCode::End, "End", "End", "End"),
    (KeyCode::PageUp, "PageUp", "PgUp", "PgUp"),
    (KeyCode::PageDown, "PageDown", "PgDn", "PgDn"),
];

/// Other spellings config.toml takes.
const ALIASES: &[(&str, &str)] = &[
    ("return", "Enter"),
    ("escape", "Esc"),
    ("del", "Delete"),
    ("ins", "Insert"),
    ("pgup", "PageUp"),
    ("pgdn", "PageDown"),
    ("pagedn", "PageDown"),
    ("shift+tab", "BackTab"),
];

impl Key {
    /// "c", "Ctrl+s", "Space", "PageDown", "F5", "C-s" → a key.
    pub fn parse(s: &str) -> Option<Key> {
        let lower = s.to_lowercase();
        if let Some((_, name)) = ALIASES.iter().find(|(a, _)| *a == lower) {
            return Key::parse(name);
        }
        let ctrl_rest = ["ctrl+", "ctrl-", "c-", "^"]
            .iter()
            .find_map(|p| lower.starts_with(p).then(|| &s[p.len()..]))
            .filter(|rest| !rest.is_empty());
        if let Some(rest) = ctrl_rest {
            let k = Key::parse(rest)?;
            return (!k.ctrl).then_some(Key { ctrl: true, ..k });
        }
        if let Some((code, ..)) = NAMES.iter().find(|(_, n, ..)| n.eq_ignore_ascii_case(s)) {
            return Some(Key { code: *code, ctrl: false });
        }
        if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok())
            && (1..=12).contains(&n)
        {
            return Some(Key { code: KeyCode::F(n), ctrl: false });
        }
        let mut chars = s.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if !c.is_whitespace() && !c.is_control() => Some(Key { code: KeyCode::Char(c), ctrl: false }),
            _ => None,
        }
    }

    /// As shown: `short` for the status line ("^s", "⏎"), else for the
    /// cheatsheet ("Ctrl+s", "Enter").
    pub fn label(self, short: bool) -> String {
        let name = match self.code {
            KeyCode::Char(c) if c != ' ' => c.to_string(),
            KeyCode::F(n) => format!("F{n}"),
            code => NAMES
                .iter()
                .find(|(c, ..)| *c == code)
                .map(|(_, _, long, sh)| if short { *sh } else { *long }.to_string())
                .unwrap_or_else(|| "?".into()),
        };
        match (self.ctrl, short) {
            (false, _) => name,
            (true, true) => format!("^{name}"),
            (true, false) => format!("Ctrl+{name}"),
        }
    }

    /// As written in config.toml.
    pub fn config_name(self) -> String {
        let name = match self.code {
            KeyCode::Char(c) if c != ' ' => c.to_string(),
            KeyCode::F(n) => format!("F{n}"),
            code => NAMES.iter().find(|(c, ..)| *c == code).map_or("?", |(_, n, ..)| *n).to_string(),
        };
        if self.ctrl { format!("Ctrl+{name}") } else { name }
    }
}

/// A sequence: "Space p s" → three keys.
pub type Seq = Vec<Key>;

pub fn parse_seq(s: &str) -> Option<Seq> {
    let seq: Option<Seq> = s.split_whitespace().map(Key::parse).collect();
    seq.filter(|s| !s.is_empty())
}

/// "␣ p s" or, short, "␣ps".
pub fn seq_label(seq: &[Key], short: bool) -> String {
    let labels: Vec<String> = seq.iter().map(|k| k.label(short)).collect();
    labels.join(if short { "" } else { " " })
}

fn seq_config(seq: &[Key]) -> String {
    seq.iter().map(|k| k.config_name()).collect::<Vec<_>>().join(" ")
}

/// What the keys typed so far mean.
#[derive(Debug, PartialEq)]
pub enum Found {
    Action(Action),
    /// The start of a longer sequence: wait for the next key.
    Prefix,
    Nothing,
}

/// What can follow the keys typed so far, for the status line.
pub enum Next {
    Action(Action),
    /// The start of a longer sequence, with its name if it has one.
    Group(&'static str),
}

pub struct Keymap {
    /// Each action's keys.
    keys: HashMap<Action, Vec<Seq>>,
}

impl Default for Keymap {
    fn default() -> Self {
        let keys = DEFS
            .iter()
            .map(|d| (d.action, d.keys.iter().map(|k| parse_seq(k).expect("default keys parse")).collect()))
            .collect();
        Keymap { keys }
    }
}

impl Keymap {
    /// The default keys with config.toml's `[keys]` applied, and a message
    /// for each change that couldn't be used.
    pub fn from_config(text: &str) -> (Keymap, Vec<String>) {
        let mut map = Keymap::default();
        let mut problems = Vec::new();
        let Ok(doc) = text.parse::<DocumentMut>() else { return (map, problems) };
        let Some(table) = doc.get("keys").and_then(Item::as_table_like) else { return (map, problems) };
        let mut changed: Vec<Action> = Vec::new();
        for (name, item) in table.iter() {
            // A table of a place's keys, or a global action.
            if let Some(sub) = item.as_table_like() {
                let Some(ctx) = Ctx::ALL.into_iter().find(|c| *c != Ctx::Global && c.name() == name) else {
                    problems.push(t!("Keys: there's no [keys.{name}]", name = name));
                    continue;
                };
                for (name, item) in sub.iter() {
                    map.change(ctx, name, item, &mut changed, &mut problems);
                }
            } else {
                map.change(Ctx::Global, name, item, &mut changed, &mut problems);
            }
        }
        // A changed key that clashes with another action's: back to its
        // own keys, until nothing clashes. (Swapping two keys is fine:
        // both changes are in before anything is checked.)
        while let Some((a, b)) = map.clash(&changed) {
            let (keep, undo) = if changed.contains(&a) { (b, a) } else { (a, b) };
            let shared = map.shared(undo, keep);
            let (keys, action, other) = (seq_config(&shared), undo.def().id(), keep.def().id());
            problems.push(t!("Keys: {keys} for {action} is {other}'s already, so {action} keeps its own", keys = keys, action = action, other = other));
            map.keys.insert(undo, Keymap::default().keys[&undo].clone());
            changed.retain(|c| *c != undo);
        }
        (map, problems)
    }

    /// `name = "keys"` in `[keys]` or `[keys.<ctx>]`.
    fn change(&mut self, ctx: Ctx, name: &str, item: &Item, changed: &mut Vec<Action>, problems: &mut Vec<String>) {
        let id = if ctx == Ctx::Global { name.to_string() } else { format!("{}.{name}", ctx.name()) };
        let Some(def) = DEFS.iter().find(|d| d.ctx == ctx && d.name == name) else {
            problems.push(t!("Keys: there's no action called {id}", id = id));
            return;
        };
        let texts: Vec<&str> = match item.as_value() {
            Some(Value::String(s)) => vec![s.value().as_str()],
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
            _ => {
                problems.push(t!("Keys: {id} wants a key like \"c\" or a list of them", id = id));
                return;
            }
        };
        let mut seqs = Vec::new();
        for t in texts.iter().filter(|t| !t.trim().is_empty()) {
            match parse_seq(t) {
                Some(seq) if !seqs.contains(&seq) => seqs.push(seq),
                Some(_) => {}
                None => {
                    problems.push(t!("Keys: {id}: “{key}” isn't a key", id = id, key = t));
                    return;
                }
            }
        }
        self.keys.insert(def.action, seqs);
        if !changed.contains(&def.action) {
            changed.push(def.action);
        }
    }

    /// Two actions in one place, at least one of them changed, where a key
    /// of one is (or starts) a key of the other.
    fn clash(&self, changed: &[Action]) -> Option<(Action, Action)> {
        for &a in changed {
            for d in DEFS {
                let b = d.action;
                if b != a && d.ctx == a.def().ctx && !self.shared(a, b).is_empty() {
                    return Some((a, b));
                }
            }
        }
        None
    }

    /// A key of `a` that's the same as one of `b`'s, or the start of one,
    /// or starts with one. Empty if none.
    fn shared(&self, a: Action, b: Action) -> Seq {
        let starts = |x: &Seq, y: &Seq| x.len() <= y.len() && y[..x.len()] == x[..];
        for x in &self.keys[&a] {
            for y in &self.keys[&b] {
                if starts(x, y) || starts(y, x) {
                    return x.clone();
                }
            }
        }
        Vec::new()
    }

    /// The keys typed so far, in places `ctxs` (the most specific first,
    /// `Global` last): an action, the start of one, or nothing. A place's
    /// keys hide the same keys of the places after it.
    pub fn resolve(&self, seq: &[Key], ctxs: &[Ctx]) -> Found {
        for &ctx in ctxs {
            let mut prefix = false;
            for d in DEFS.iter().filter(|d| d.ctx == ctx) {
                for k in &self.keys[&d.action] {
                    if k[..] == *seq {
                        return Found::Action(d.action);
                    }
                    prefix |= k.len() > seq.len() && k[..seq.len()] == *seq;
                }
            }
            if prefix {
                return Found::Prefix;
            }
        }
        Found::Nothing
    }

    /// What can follow `seq`, each next key once, as `resolve` would take
    /// it. Hidden actions ("nothing") aren't listed.
    pub fn next_keys(&self, seq: &[Key], ctxs: &[Ctx]) -> Vec<(Key, Next)> {
        let mut out: Vec<(Key, Next)> = Vec::new();
        for &ctx in ctxs {
            for d in DEFS.iter().filter(|d| d.ctx == ctx && d.name != "nothing") {
                for k in &self.keys[&d.action] {
                    if k.len() <= seq.len() || k[..seq.len()] != *seq || out.iter().any(|(n, _)| *n == k[seq.len()]) {
                        continue;
                    }
                    let next = if k.len() == seq.len() + 1 {
                        Next::Action(d.action)
                    } else {
                        Next::Group(group(&k[..=seq.len()]).map_or("…", |(_, item)| item))
                    };
                    out.push((k[seq.len()], next));
                }
            }
        }
        // The groups first, in `GROUPS` order, then the actions.
        let rank = |n: &(Key, Next)| match n.1 {
            Next::Group(g) => GROUPS.iter().position(|(_, _, item)| *item == g).unwrap_or(GROUPS.len()),
            Next::Action(_) => GROUPS.len() + 1,
        };
        out.sort_by_key(rank);
        out
    }

    /// The `g 0`…`g 9` seeks that can follow `seq`, by their key: what
    /// the seek bar marks while `g` waits.
    pub fn seeks_after(&self, seq: &[Key]) -> bool {
        SEEKS.iter().any(|a| self.keys[a].iter().any(|k| k.len() == seq.len() + 1 && k.starts_with(seq)))
    }

    /// The badge for keys waiting for more (" GO TO "), or " KEYS ".
    pub fn badge(&self, seq: &[Key]) -> &'static str {
        group(seq).map_or(" KEYS ", |(badge, _)| badge)
    }

    #[cfg(test)]
    pub fn keys_of(&self, a: Action) -> &[Seq] {
        &self.keys[&a]
    }

    /// The cheatsheet's and status line's key text: each `@id` becomes
    /// that action's keys. Several (`@down @up`) show their first keys
    /// together ("j k", short "jk"), then their second ones if they all
    /// have one and it fits ("j k  ↑ ↓"). Anything else is kept as is.
    pub fn expand(&self, text: &str, short: bool) -> String {
        if !text.contains('@') {
            return text.to_string();
        }
        // A range: "@tab_library-@tab_youtube" → "1-3".
        if let Some((from, to)) = text.split_once("-@") {
            return format!("{}-{}", self.expand(from, short), self.expand(&format!("@{to}"), short));
        }
        let ids: Vec<&str> = text.split_whitespace().collect();
        let actions: Option<Vec<Action>> = ids
            .iter()
            .map(|t| t.strip_prefix('@').and_then(|id| DEFS.iter().find(|d| d.id() == id)).map(|d| d.action))
            .collect();
        let Some(actions) = actions else { return text.to_string() };
        let nth = |n: usize| -> Option<String> {
            let labels: Option<Vec<String>> =
                actions.iter().map(|a| self.keys[a].get(n).map(|s| seq_label(s, short))).collect();
            labels.map(|l| join_labels(&l, short))
        };
        match (nth(0), nth(1)) {
            (None, _) => "—".into(),
            (Some(first), Some(second)) if !short && first.chars().count() + second.chars().count() + 2 <= 14 => {
                format!("{first}  {second}")
            }
            (Some(first), _) => first,
        }
    }

    /// Every action with its keys, as config.toml's `[keys]` would set
    /// them, for `tuinamp --keys`.
    pub fn listing(&self) -> String {
        let mut out = String::from(
            "# Every key, as config.toml's [keys] takes them: copy the ones to\n\
             # change. A key or a list of them; \"\" for none.\n",
        );
        for ctx in Ctx::ALL {
            out += &match ctx {
                Ctx::Global => "\n[keys]\n".to_string(),
                c => format!("\n[keys.{}]\n", c.name()),
            };
            for d in DEFS.iter().filter(|d| d.ctx == ctx && d.name != "nothing") {
                let keys: Vec<String> = self.keys[&d.action].iter().map(|s| format!("{:?}", seq_config(s))).collect();
                let value = match keys.len() {
                    1 => keys[0].clone(),
                    _ => format!("[{}]", keys.join(", ")),
                };
                out += &format!("{:<width$} # {}\n", format!("{} = {value}", d.name), d.desc, width = 40);
            }
        }
        out
    }
}

/// Labels of several actions together: "^h ^j ^k ^l" → "^hjkl" short,
/// "Ctrl+h j k l" long, as the Ctrl is the same.
fn join_labels(labels: &[String], short: bool) -> String {
    let ctrl = if short { "^" } else { "Ctrl+" };
    let all_ctrl = labels.len() > 1 && labels.iter().all(|l| l.starts_with(ctrl) && l.len() > ctrl.len());
    let parts: Vec<&str> = labels
        .iter()
        .enumerate()
        .map(|(i, l)| if all_ctrl && i > 0 { &l[ctrl.len()..] } else { l.as_str() })
        .collect();
    parts.join(if short { "" } else { " " })
}

/// The groups' names, for the translation tests.
#[cfg(test)]
pub fn group_names() -> Vec<&'static str> {
    let mut v: Vec<&str> = GROUPS.iter().flat_map(|(_, badge, item)| [*badge, *item]).filter(|s| !s.is_empty()).collect();
    v.push(" KEYS ");
    v
}

/// The named group these keys start, if any.
fn group(seq: &[Key]) -> Option<(&'static str, &'static str)> {
    GROUPS.iter().find(|(keys, ..)| parse_seq(keys).as_deref() == Some(seq)).map(|(_, b, i)| (*b, *i))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seq(s: &str) -> Seq {
        parse_seq(s).unwrap()
    }

    #[test]
    fn keys_parse() {
        assert_eq!(Key::parse("c"), Some(Key { code: KeyCode::Char('c'), ctrl: false }));
        assert_eq!(Key::parse("Ctrl+s"), Some(Key { code: KeyCode::Char('s'), ctrl: true }));
        assert_eq!(Key::parse("C-s"), Key::parse("ctrl+s"));
        assert_eq!(Key::parse("^s"), Key::parse("Ctrl+s"));
        assert_eq!(Key::parse("^"), Some(Key { code: KeyCode::Char('^'), ctrl: false }));
        assert_eq!(Key::parse("pgdn"), Some(Key { code: KeyCode::PageDown, ctrl: false }));
        assert_eq!(Key::parse("F5"), Some(Key { code: KeyCode::F(5), ctrl: false }));
        assert_eq!(Key::parse("Ctrl+Left"), Some(Key { code: KeyCode::Left, ctrl: true }));
        assert_eq!(Key::parse("cc"), None);
        assert_eq!(Key::parse("Ctrl+Ctrl+a"), None);
        assert_eq!(seq("Space p s").len(), 3);
        assert!(parse_seq("  ").is_none());
    }

    #[test]
    fn names_round_trip() {
        for d in DEFS {
            for k in d.keys {
                let s = seq(k);
                assert_eq!(parse_seq(&seq_config(&s)), Some(s.clone()), "{k}");
            }
        }
    }

    /// `g` is followed by the ten seeks, in order; nothing else is.
    #[test]
    fn seeks_follow_g() {
        let map = Keymap::default();
        assert!(map.seeks_after(&seq("g")));
        assert!(!map.seeks_after(&seq("Space")));
        for (n, a) in SEEKS.iter().enumerate() {
            assert_eq!(map.resolve(&seq(&format!("g {n}")), &[Ctx::Global]), Found::Action(*a));
        }
        assert_eq!(map.resolve(&seq("F1"), &[Ctx::Global]), Found::Action(Action::Help));
    }

    #[test]
    fn defaults_dont_clash_and_ids_are_unique() {
        let map = Keymap::default();
        let all: Vec<Action> = DEFS.iter().map(|d| d.action).collect();
        assert!(map.clash(&all).is_none(), "{:?}", map.clash(&all));
        for (i, d) in DEFS.iter().enumerate() {
            assert!(DEFS[..i].iter().all(|e| e.id() != d.id()), "{}", d.id());
        }
    }

    #[test]
    fn sequences_wait_and_places_come_first() {
        let map = Keymap::default();
        let pl = [Ctx::Playlist, Ctx::Global];
        assert_eq!(map.resolve(&seq("g"), &pl), Found::Prefix);
        assert_eq!(map.resolve(&seq("g g"), &pl), Found::Action(Action::Top));
        assert_eq!(map.resolve(&seq("d"), &pl), Found::Prefix);
        assert_eq!(map.resolve(&seq("d d"), &pl), Found::Action(Action::PlaylistCut));
        assert_eq!(map.resolve(&seq("p"), &pl), Found::Action(Action::PlaylistPasteAfter));
        assert_eq!(map.resolve(&seq("p"), &[Ctx::Global]), Found::Action(Action::AddToPlaylist));
        assert_eq!(map.resolve(&seq("d"), &[Ctx::Global]), Found::Nothing);
        assert_eq!(map.resolve(&seq("Ctrl+p"), &pl), Found::Nothing);
        assert_eq!(map.resolve(&seq("Space p z"), &pl), Found::Nothing);
        assert_eq!(map.resolve(&seq("i"), &[Ctx::Radio, Ctx::Global]), Found::Action(Action::RadioNothing));
    }

    #[test]
    fn config_changes_keys() {
        let (map, problems) = Keymap::from_config(
            "[keys]\nplay_pause = \"z\"\nnext = [\">\", \"Space n\"]\nmute = \"\"\n\
             [keys.playlist]\npaste_after = \"o\"\n",
        );
        assert!(problems.is_empty(), "{problems:?}");
        let g = [Ctx::Global];
        assert_eq!(map.resolve(&seq("z"), &g), Found::Action(Action::PlayPause));
        assert_eq!(map.resolve(&seq("c"), &g), Found::Nothing);
        assert_eq!(map.resolve(&seq("Space n"), &g), Found::Action(Action::Next));
        assert_eq!(map.resolve(&seq("m"), &g), Found::Nothing);
        assert_eq!(map.resolve(&seq("o"), &[Ctx::Playlist, Ctx::Global]), Found::Action(Action::PlaylistPasteAfter));
    }

    #[test]
    fn swapping_works_and_clashes_keep_the_old_keys() {
        let (map, problems) = Keymap::from_config("[keys]\nplay_pause = \"x\"\nstop = \"c\"\n");
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(map.resolve(&seq("x"), &[Ctx::Global]), Found::Action(Action::PlayPause));
        let (map, problems) = Keymap::from_config("[keys]\nplay_pause = \"x\"\nrescan = \"g\"\n");
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("play_pause") && problems[0].contains("stop"), "{problems:?}");
        assert_eq!(map.resolve(&seq("c"), &[Ctx::Global]), Found::Action(Action::PlayPause));
        assert_eq!(map.resolve(&seq("u"), &[Ctx::Global]), Found::Action(Action::Rescan));
        let (_, problems) = Keymap::from_config("[keys]\nnope = \"x\"\nstop = \"xx\"\nnext = 3\n[keys.moon]\n");
        assert_eq!(problems.len(), 4, "{problems:?}");
    }

    #[test]
    fn labels_for_the_cheatsheet_and_status_line() {
        let map = Keymap::default();
        assert_eq!(map.expand("@down @up", false), "j k  ↓ ↑");
        assert_eq!(map.expand("@down @up", true), "jk");
        assert_eq!(map.expand("@focus_left @focus_down @focus_up @focus_right", true), "^hjkl");
        assert_eq!(map.expand("@focus_left @focus_right", false), "Ctrl+h l");
        assert_eq!(map.expand("@settings", false), "␣ ,");
        assert_eq!(map.expand("@playlist.cut", false), "d d  Del");
        assert_eq!(map.expand("name*", false), "name*");
        assert_eq!(map.expand("@tab_library-@tab_youtube", true), "1-3");
        assert_eq!(map.expand("@nope", false), "@nope");
        let (map, _) = Keymap::from_config("[keys]\nmute = \"\"\n");
        assert_eq!(map.expand("@mute", true), "—");
    }

    #[test]
    fn what_can_follow() {
        let map = Keymap::default();
        let next = map.next_keys(&seq("Space"), &[Ctx::Global]);
        let p = next.iter().find(|(k, _)| *k == Key::parse("p").unwrap()).unwrap();
        assert!(matches!(p.1, Next::Group("playlist…")));
        assert!(next.iter().any(|(k, n)| *k == Key::parse(",").unwrap() && matches!(n, Next::Action(Action::Settings))));
        let order: Vec<String> = next.iter().map(|(k, _)| k.label(true)).collect();
        assert_eq!(order, ["p", "q", "s", "t", "y", "v", ","]);
        assert_eq!(map.badge(&seq("Space y")), " YOUTUBE ");
        assert_eq!(map.badge(&seq("z")), " KEYS ");
    }

    #[test]
    fn every_key_reference_names_an_action() {
        // `@id`s in the cheatsheet and status line (see `Keymap::expand`).
        let src = include_str!("main.rs");
        for (i, _) in src.match_indices("\"@") {
            let text: String = src[i + 1..].chars().take_while(|c| *c != '"').collect();
            for id in text.split(|c: char| c.is_whitespace() || c == '-').filter(|w| !w.is_empty()) {
                let id = id.trim_start_matches('@');
                assert!(DEFS.iter().any(|d| d.id() == id), "no action {id} (in {text:?})");
            }
        }
    }

    #[test]
    fn listing_reads_back() {
        let text = Keymap::default().listing();
        let (map, problems) = Keymap::from_config(&text);
        assert!(problems.is_empty(), "{problems:?}");
        for d in DEFS {
            assert_eq!(map.keys_of(d.action), Keymap::default().keys_of(d.action), "{}", d.id());
        }
    }
}
