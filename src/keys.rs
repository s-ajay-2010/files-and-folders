//! Actions, key names, built-in keymap presets and the Keymap type.

use std::collections::HashMap;

/// (action, description, group): the order is the order shown in help.
pub const ACTIONS: &[(&str, &str, &str)] = &[
    ("down", "Move down", "Navigation"),
    ("up", "Move up", "Navigation"),
    ("top", "Go to top", "Navigation"),
    ("bottom", "Go to bottom", "Navigation"),
    ("page_down", "Page down", "Navigation"),
    ("page_up", "Page up", "Navigation"),
    ("open", "Open directory or file", "Navigation"),
    ("parent", "Go to parent directory", "Navigation"),
    ("home", "Go to home directory", "Navigation"),
    ("back", "Back to the previous folder", "Navigation"),
    ("forward", "Forward again", "Navigation"),
    ("find", "Find files by name (fuzzy)", "Navigation"),
    ("grep", "Search inside files", "Navigation"),
    ("add_bookmark", "Bookmark this folder", "Navigation"),
    ("bookmarks", "Bookmarks and recent folders", "Navigation"),
    ("jump", "Jump with zoxide (folders you use most)", "Navigation"),
    ("filter", "Filter entries", "View"),
    ("clear", "Clear filter and marks", "View"),
    ("toggle_hidden", "Show / hide hidden files", "View"),
    ("view", "Read the file full screen, or a folder as a tree (scroll, search)", "View"),
    ("toggle_render", "Markdown / JSON / CSV: rendered or raw", "View"),
    ("preview_down", "Scroll the preview down", "View"),
    ("preview_up", "Scroll the preview up", "View"),
    ("preview_page_down", "Scroll the preview a page down", "View"),
    ("preview_page_up", "Scroll the preview a page up", "View"),
    ("sort_menu", "Sort by… (name, date, size, type)", "View"),
    ("sort", "Cycle sort: name / size / modified / type", "View"),
    ("reverse", "Reverse sort order", "View"),
    ("next_theme", "Next colour theme", "View"),
    ("pick_theme", "Choose a colour theme", "View"),
    ("info", "Details about the selected item", "View"),
    ("diff", "Compare two files side by side, or two folders (two marked, or one in each pane)", "View"),
    ("gallery", "The pictures and videos in this folder as a grid of thumbnails", "View"),
    ("dir_sizes", "Calculate folder sizes", "View"),
    ("other_pane", "Switch pane (opens a second pane)", "View"),
    ("toggle_dual", "One pane / two panes", "View"),
    ("mark", "Mark / unmark entry", "Files"),
    ("mark_all", "Mark everything here (again: unmark all)", "Files"),
    ("invert_marks", "Invert the marks", "Files"),
    ("new_file", "New file", "Files"),
    ("new_dir", "New directory", "Files"),
    ("rename", "Rename", "Files"),
    ("copy", "Copy (marked or current)", "Files"),
    ("cut", "Cut (marked or current)", "Files"),
    ("paste", "Paste into current directory", "Files"),
    ("paste_link", "Paste as symbolic links", "Files"),
    ("copy_path", "Copy the full path to the clipboard", "Files"),
    ("delete", "Move to trash", "Files"),
    ("delete_forever", "Delete permanently (asks to confirm)", "Files"),
    ("undo", "Undo last change", "Files"),
    ("compress", "Compress into an archive", "Files"),
    ("jobs", "Background jobs (progress, cancel)", "Files"),
    ("trash_bin", "Trash: restore or delete items", "Files"),
    ("edit", "Open in $EDITOR", "Programs"),
    ("open_system", "Open with system default app", "Programs"),
    ("open_with", "Open with… (choose an application)", "Programs"),
    ("shell", "Run a shell in this directory", "Programs"),
    ("next_tab", "Next tab", "fx"),
    ("prev_tab", "Previous tab", "fx"),
    ("help", "Help and keybindings tab", "fx"),
    ("settings", "Settings tab (options and colours)", "fx"),
    ("quit", "Quit", "fx"),
];

pub const ESSENTIAL: &[&str] = &["quit", "help"]; // a keymap without these leaves the user stuck

pub fn description(action: &str) -> &'static str {
    ACTIONS.iter().find(|(a, _, _)| *a == action).map(|(_, d, _)| *d).unwrap_or("")
}

pub fn is_action(action: &str) -> bool {
    ACTIONS.iter().any(|(a, _, _)| *a == action)
}

type Preset = &'static [(&'static str, &'static [&'static str])];

pub const PRESET_NAMES: &[&str] = &["vim", "classic"];

const VIM: Preset = &[
    ("down", &["j", "down"]), ("up", &["k", "up"]), ("top", &["g", "home"]),
    ("bottom", &["G", "end"]), ("page_down", &["pgdn", "ctrl-f", "ctrl-d"]),
    ("page_up", &["pgup", "ctrl-b", "ctrl-u"]), ("open", &["l", "enter", "right"]),
    ("parent", &["h", "left", "backspace"]), ("home", &["~"]),
    ("back", &["H"]), ("forward", &["L"]), ("find", &["ctrl-p"]), ("grep", &["ctrl-g"]),
    ("add_bookmark", &["m"]), ("bookmarks", &["'"]), ("jump", &["Z"]), ("other_pane", &["w"]), ("toggle_dual", &["W"]),
    ("info", &["i"]), ("dir_sizes", &["U"]), ("filter", &["/"]),
    ("clear", &["c"]), ("toggle_hidden", &["."]), ("view", &["v"]), ("toggle_render", &["M"]),
    ("preview_down", &["]", "ctrl-e"]), ("preview_up", &["[", "ctrl-y"]), ("preview_page_down", &["}"]),
    ("preview_page_up", &["{"]), ("sort_menu", &["S"]), ("sort", &["s"]), ("reverse", &["r"]),
    ("next_theme", &["t"]), ("pick_theme", &["T"]), ("mark", &["space"]),
    ("new_file", &["a"]), ("new_dir", &["A"]), ("rename", &["R"]), ("copy", &["y"]),
    ("cut", &["x"]), ("paste", &["p"]), ("delete", &["D"]),
    ("delete_forever", &["X"]), ("undo", &["u"]), ("compress", &["z"]), ("jobs", &["J"]), ("edit", &["e"]),
    ("open_system", &["o"]), ("shell", &["!"]), ("next_tab", &["tab"]),
    ("prev_tab", &["shift-tab"]), ("help", &["?"]), ("settings", &["comma"]), ("quit", &["esc", "q", "Q"]),
    ("mark_all", &["ctrl-a"]), ("invert_marks", &["*"]), ("paste_link", &["P"]), ("copy_path", &["Y"]), ("trash_bin", &["B"]), ("open_with", &["O"]), ("diff", &["="]), ("gallery", &["I"]),
];

const CLASSIC: Preset = &[
    ("down", &["down"]), ("up", &["up"]), ("top", &["home"]), ("bottom", &["end"]),
    ("page_down", &["pgdn"]), ("page_up", &["pgup"]), ("open", &["enter", "right"]),
    ("parent", &["backspace", "left"]), ("home", &["~"]), ("back", &["ctrl-u"]), ("forward", &["ctrl-y"]),
    ("find", &["ctrl-p"]), ("grep", &["ctrl-g"]), ("add_bookmark", &["ctrl-d"]), ("bookmarks", &["ctrl-b"]), ("jump", &["Z"]),
    ("other_pane", &["ctrl-w"]), ("toggle_dual", &["ctrl-x"]), ("info", &["i"]), ("dir_sizes", &["U"]), ("filter", &["/", "ctrl-f"]),
    ("clear", &["ctrl-l"]), ("toggle_hidden", &["."]), ("view", &["v"]), ("toggle_render", &["M"]),
    ("preview_down", &["]"]), ("preview_up", &["["]), ("preview_page_down", &["}"]), ("preview_page_up", &["{"]),
    ("sort_menu", &["S"]), ("sort", &["f9"]),
    ("reverse", &["ctrl-r"]), ("next_theme", &["ctrl-t"]), ("pick_theme", &["f12"]),
    ("mark", &["ins", "space"]), ("new_file", &["ctrl-n"]), ("new_dir", &["f7"]),
    ("rename", &["f2"]), ("copy", &["f5"]), ("cut", &["f6"]), ("paste", &["ctrl-v"]),
    ("delete", &["f8", "del"]), ("delete_forever", &["X"]), ("undo", &["u"]), ("compress", &["z"]),
    ("jobs", &["J"]), ("edit", &["f4"]), ("open_system", &["f3"]),
    ("shell", &["ctrl-o"]), ("next_tab", &["tab"]), ("prev_tab", &["shift-tab"]),
    ("help", &["f1", "?"]), ("settings", &["f11", "ctrl-k"]), ("quit", &["esc", "f10", "q"]),
    ("mark_all", &["ctrl-a"]), ("invert_marks", &["*"]), ("paste_link", &["P"]), ("copy_path", &["Y"]), ("trash_bin", &["B"]), ("open_with", &["O"]), ("diff", &["="]), ("gallery", &["I"]),
];

pub fn preset(name: &str) -> Option<Preset> {
    match name {
        "vim" => Some(VIM),
        "classic" => Some(CLASSIC),
        _ => None,
    }
}

pub fn preset_keys(base: &str, action: &str) -> Vec<String> {
    preset(base)
        .and_then(|p| p.iter().find(|(a, _)| *a == action))
        .map(|(_, ks)| ks.iter().map(|k| k.to_string()).collect())
        .unwrap_or_default()
}

pub fn preset_info(name: &str) -> Option<&'static str> {
    match name {
        "vim" => Some("Letter keys: hjkl to move, single letters for commands"),
        "classic" => Some("Arrow keys and F-keys (F5 copy, F6 cut, F8 trash, F10 quit)"),
        _ => None,
    }
}

/// Key names a config file may use besides single characters and ctrl-<letter>.
pub const NAMED_KEYS: &[&str] = &[
    "up", "down", "left", "right", "home", "end", "pgdn", "pgup", "del", "ins", "backspace", "enter",
    "shift-tab", "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "space",
    "esc", "tab", "comma", "semicolon",
];

/// Normalize a key as written in a config file. None if invalid.
pub fn normalize_key(spec: &str) -> Option<String> {
    let spec = spec.trim();
    if spec.is_empty() {
        return None;
    }
    if spec.chars().count() == 1 {
        let c = spec.chars().next().unwrap();
        return Some(match c {
            '\n' | '\r' => "enter".into(),
            ' ' => "space".into(),
            '\x1b' => "esc".into(),
            '\x7f' | '\x08' => "backspace".into(),
            '\t' => "tab".into(),
            ',' => "comma".into(),
            ';' => "semicolon".into(),
            c => c.to_string(),
        });
    }
    let low = spec.to_lowercase();
    let low = match low.as_str() {
        "return" => "enter".to_string(),
        "escape" => "esc".into(),
        "pagedown" => "pgdn".into(),
        "pageup" => "pgup".into(),
        "delete" => "del".into(),
        "insert" => "ins".into(),
        "bs" => "backspace".into(),
        _ => low,
    };
    if NAMED_KEYS.contains(&low.as_str()) {
        return Some(low);
    }
    for prefix in ["ctrl-", "c-"] {
        if let Some(rest) = low.strip_prefix(prefix) {
            if rest.len() == 1 && rest.chars().all(|c| c.is_ascii_lowercase()) {
                return Some(format!("ctrl-{rest}"));
            }
        }
    }
    None
}

/// How a key name is shown to the user.
pub fn display_key(k: &str) -> String {
    let pretty = match k {
        "pgdn" => "PgDn",
        "pgup" => "PgUp",
        "del" => "Del",
        "ins" => "Ins",
        "esc" => "Esc",
        "enter" => "Enter",
        "space" => "Space",
        "tab" => "Tab",
        "shift-tab" => "Shift-Tab",
        "backspace" => "Backspace",
        "home" => "Home",
        "end" => "End",
        "up" => "↑",
        "down" => "↓",
        "left" => "←",
        "right" => "→",
        "comma" => ",",
        "semicolon" => ";",
        _ => "",
    };
    if !pretty.is_empty() {
        return pretty.into();
    }
    if let Some(rest) = k.strip_prefix("ctrl-") {
        return format!("Ctrl-{}", rest.to_uppercase());
    }
    if k.len() > 1 && k.starts_with('f') && k[1..].chars().all(|c| c.is_ascii_digit()) {
        return k.to_uppercase();
    }
    k.to_string()
}

pub fn keys_label(keys: &[String], empty: &str) -> String {
    if keys.is_empty() {
        empty.to_string()
    } else {
        keys.iter().map(|k| display_key(k)).collect::<Vec<_>>().join("  ")
    }
}

/// Bindings for every action: a preset plus overrides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymap {
    pub base: String,
    bindings: Vec<(String, Vec<String>)>, // in ACTIONS order
    lookup: HashMap<String, String>,
}

impl Keymap {
    pub fn new(base: &str) -> Keymap {
        let base = if preset(base).is_some() { base } else { "vim" };
        let bindings = ACTIONS.iter().map(|(a, _, _)| (a.to_string(), preset_keys(base, a))).collect();
        let mut km = Keymap { base: base.to_string(), bindings, lookup: HashMap::new() };
        km.index();
        km
    }

    pub fn with_overrides(base: &str, overrides: &[(String, Vec<String>)]) -> Keymap {
        let mut km = Keymap::new(base);
        for (action, keys) in overrides {
            km.set_keys(action, keys);
        }
        km
    }

    fn index(&mut self) {
        self.lookup.clear();
        for (a, ks) in &self.bindings {
            for k in ks {
                self.lookup.entry(k.clone()).or_insert_with(|| a.clone());
            }
        }
    }

    pub fn action(&self, key: &str) -> Option<&str> {
        self.lookup.get(key).map(|s| s.as_str())
    }

    pub fn keys_for(&self, action: &str) -> Vec<String> {
        self.bindings.iter().find(|(a, _)| a == action).map(|(_, k)| k.clone()).unwrap_or_default()
    }

    /// Bind exactly these keys to action, taking them from any other action.
    pub fn set_keys(&mut self, action: &str, keys: &[String]) {
        let mut unique: Vec<String> = Vec::new();
        for k in keys {
            if !unique.contains(k) {
                unique.push(k.clone());
            }
        }
        for (a, ks) in self.bindings.iter_mut() {
            if a != action {
                ks.retain(|k| !unique.contains(k));
            }
        }
        if let Some(slot) = self.bindings.iter_mut().find(|(a, _)| a == action) {
            slot.1 = unique;
        }
        self.index();
    }

    pub fn add_key(&mut self, action: &str, key: &str) {
        let mut keys = self.keys_for(action);
        keys.push(key.to_string());
        self.set_keys(action, &keys);
    }

    pub fn remove_key(&mut self, action: &str, key: &str) {
        if let Some(slot) = self.bindings.iter_mut().find(|(a, _)| a == action) {
            slot.1.retain(|k| k != key);
        }
        self.index();
    }

    pub fn reset(&mut self, action: &str) {
        let keys = preset_keys(&self.base, action);
        self.set_keys(action, &keys);
    }

    /// Actions whose keys differ from the base preset.
    pub fn diff(&self) -> Vec<(String, Vec<String>)> {
        self.bindings
            .iter()
            .filter(|(a, ks)| *ks != preset_keys(&self.base, a))
            .cloned()
            .collect()
    }

    pub fn missing_essentials(&self) -> Vec<&'static str> {
        ESSENTIAL.iter().copied().filter(|a| self.keys_for(a).is_empty()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_have_no_conflicts() {
        for name in PRESET_NAMES {
            let mut seen: HashMap<&str, &str> = HashMap::new();
            for (a, ks) in preset(name).unwrap().iter() {
                assert!(is_action(a), "{a}");
                for k in ks.iter() {
                    assert!(seen.insert(k, a).is_none(), "{name}: {k} bound twice");
                }
            }
            for (a, _, _) in ACTIONS {
                assert!(preset(name).unwrap().iter().any(|(x, _)| x == a), "{name} lacks {a}");
            }
        }
    }

    #[test]
    fn set_keys_moves_keys() {
        let mut km = Keymap::new("vim");
        km.set_keys("quit", &["j".to_string()]);
        assert_eq!(km.action("j"), Some("quit"));
        assert_eq!(km.keys_for("down"), vec!["down".to_string()]);
        assert_eq!(km.diff().len(), 2);
        km.reset("down");
        assert_eq!(km.action("j"), Some("down"));
    }

    #[test]
    fn normalize() {
        assert_eq!(normalize_key("Ctrl-F").as_deref(), Some("ctrl-f"));
        assert_eq!(normalize_key("PageDown").as_deref(), Some("pgdn"));
        assert_eq!(normalize_key(",").as_deref(), Some("comma"));
        assert_eq!(normalize_key("G").as_deref(), Some("G"));
        assert_eq!(normalize_key("ctrl-1"), None);
        assert_eq!(display_key("ctrl-f"), "Ctrl-F");
        assert_eq!(display_key("f5"), "F5");
    }
}
