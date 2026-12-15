//! Loading and saving fx settings, themes and keymap files.
//!
//! Layout (default ~/.config/fx, or the folder holding --config):
//!   config.ini           [options], optional [keys] overrides, [theme:NAME] sections
//!   keymaps/NAME.ini     a saved keymap: [keymap] base = vim|classic, [keys] overrides

use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

use crate::fishenv::{fish_theme, ShellEnv};
use crate::fs::SORT_MODES;
use crate::ini::{self, Change};
use crate::keys::{is_action, normalize_key, Keymap, ACTIONS, NAMED_KEYS, PRESET_NAMES};
use crate::termcaps::RENDERERS;
use crate::themes::{builtin_theme, theme_get, StyleSpec, Theme, BUILTIN_THEMES, CAELESTIA_THEME, ROLES};

fn name_ok(name: &str) -> bool {
    Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_.-]{0,40}$").unwrap().is_match(name)
}

pub fn default_path() -> PathBuf {
    PathBuf::from(crate::util::config_home()).join("fx").join("config.ini")
}

fn yes_no(v: bool) -> String {
    if v { "yes" } else { "no" }.into()
}

pub struct Config {
    pub path: PathBuf,
    pub keymap_dir: PathBuf,
    pub first_run: bool,
    pub warnings: Vec<String>,
    pub theme: String,
    pub keymap_name: String,
    pub show_hidden: bool,
    pub welcome: bool,
    pub image_previews: bool,
    pub trash: bool,
    pub mouse: bool,
    pub highlight: bool,
    pub icons: String,
    pub ls_colors: bool,
    pub render_previews: bool,
    pub caelestia_live: bool,
    pub hover_selects: bool,
    pub zoxide: bool,
    pub git_status: bool,
    pub sort: String,
    pub sort_reverse: bool,
    pub pdf_preview: String,
    pub tree_depth: usize,
    pub image_renderer: String,
    pub themes: Vec<(String, Theme)>,
    pub theme_parents: Vec<(String, String)>,
    pub keymap: Keymap,
    pub inline_keys: bool,
    pub shell: ShellEnv,
}

impl Config {
    pub fn load(path: Option<&str>) -> Config {
        let path = match path {
            Some(p) => PathBuf::from(crate::util::abspath(&crate::util::expanduser(p))),
            None => default_path(),
        };
        let keymap_dir = path.parent().unwrap_or(Path::new("/")).join("keymaps");
        let mut cfg = Config {
            first_run: !path.exists(),
            path,
            keymap_dir,
            warnings: Vec::new(),
            theme: "default".into(),
            keymap_name: "vim".into(),
            show_hidden: false,
            welcome: false,
            image_previews: true,
            trash: true,
            mouse: true,
            highlight: true,
            icons: "auto".into(),
            ls_colors: true,
            render_previews: true,
            caelestia_live: true,
            hover_selects: false,
            zoxide: true,
            git_status: true,
            sort: "name".into(),
            sort_reverse: false,
            pdf_preview: "auto".into(),
            tree_depth: 2,
            image_renderer: "auto".into(),
            themes: Vec::new(),
            theme_parents: Vec::new(),
            keymap: Keymap::new("vim"),
            inline_keys: false,
            shell: ShellEnv::load(),
        };
        cfg.reload();
        cfg
    }

    fn reload(&mut self) {
        let mut warnings = Vec::new();
        let ini = ini::read(&self.path, &mut warnings);
        self.warnings.extend(warnings);
        let empty = Vec::new();
        let opts = ini.section("options").unwrap_or(&empty).clone();
        let get = |k: &str| opts.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.trim().to_string());
        self.theme = get("theme").unwrap_or_else(|| "default".into());
        self.keymap_name = get("keymap").unwrap_or_else(|| "vim".into());
        macro_rules! boolopt {
            ($field:ident, $name:literal, $default:expr) => {
                self.$field = self.parse_bool(get($name), $name, $default);
            };
        }
        boolopt!(show_hidden, "show_hidden", false);
        boolopt!(welcome, "welcome", false);
        boolopt!(image_previews, "image_previews", true);
        boolopt!(trash, "trash", true);
        boolopt!(mouse, "mouse", true);
        boolopt!(highlight, "highlight", true);
        boolopt!(ls_colors, "ls_colors", true);
        boolopt!(render_previews, "render_previews", true);
        boolopt!(caelestia_live, "caelestia_live", true);
        boolopt!(hover_selects, "hover_selects", false);
        boolopt!(zoxide, "zoxide", true);
        boolopt!(git_status, "git_status", true);
        boolopt!(sort_reverse, "sort_reverse", false);
        self.icons = get("icons").unwrap_or_else(|| "auto".into());
        if !["auto", "yes", "no"].contains(&self.icons.as_str()) {
            self.warnings.push("config: icons must be auto, yes or no".into());
            self.icons = "auto".into();
        }
        self.sort = get("sort").unwrap_or_else(|| "name".into());
        if !SORT_MODES.contains(&self.sort.as_str()) {
            self.warnings.push(format!("config: sort must be {}", SORT_MODES.join(", ")));
            self.sort = "name".into();
        }
        self.tree_depth = match get("tree_depth") {
            None => 2,
            Some(v) => match v.trim().parse::<usize>() {
                Ok(n @ 1..=TREE_DEPTH_MAX) => n,
                _ => {
                    self.warnings.push(format!("config: tree_depth must be a number from 1 to {TREE_DEPTH_MAX}"));
                    2
                }
            },
        };
        self.pdf_preview = get("pdf_preview").unwrap_or_else(|| "auto".into());
        if !["auto", "page", "text"].contains(&self.pdf_preview.as_str()) {
            self.warnings.push("config: pdf_preview must be auto, page or text".into());
            self.pdf_preview = "auto".into();
        }
        self.image_renderer = get("image_renderer").unwrap_or_else(|| "auto".into());
        if !RENDERERS.contains(&self.image_renderer.as_str()) {
            self.warnings.push(format!("config: unknown image_renderer '{}'", self.image_renderer));
            self.image_renderer = "auto".into();
        }

        self.themes = BUILTIN_THEMES.iter().map(|(n, _)| (n.to_string(), builtin_theme(n).unwrap())).collect();
        self.add_shell_themes();
        self.theme_parents.clear();
        for (section, items) in &ini.sections {
            if let Some(name) = section.strip_prefix("theme:") {
                self.load_theme(name.trim(), items);
            }
        }
        if self.theme_index(&self.theme).is_none() {
            self.warnings.push(format!("config: unknown theme '{}'", self.theme));
            self.theme = "default".into();
        }

        let name = self.keymap_name.clone();
        self.keymap = self.load_keymap(&name);
        // [keys] in config.ini is applied on top of the chosen keymap
        let keys = ini.section("keys").cloned().unwrap_or_default();
        self.inline_keys = !keys.is_empty();
        if self.inline_keys {
            for (action, ks) in self.parse_keys(&keys, "config") {
                self.keymap.set_keys(&action, &ks);
            }
        }
    }

    fn parse_bool(&mut self, v: Option<String>, key: &str, default: bool) -> bool {
        match v.map(|s| s.to_lowercase()) {
            None => default,
            Some(s) if ["yes", "true", "on", "1"].contains(&s.as_str()) => true,
            Some(s) if ["no", "false", "off", "0"].contains(&s.as_str()) => false,
            Some(_) => {
                self.warnings.push(format!("config: {key} must be yes or no"));
                default
            }
        }
    }

    pub fn theme_index(&self, name: &str) -> Option<usize> {
        self.themes.iter().position(|(n, _)| n == name)
    }

    pub fn theme(&self, name: &str) -> Theme {
        self.themes.iter().find(|(n, _)| n == name).map(|(_, t)| t.clone()).unwrap_or_else(|| builtin_theme("default").unwrap())
    }

    pub fn theme_names(&self) -> Vec<String> {
        self.themes.iter().map(|(n, _)| n.clone()).collect()
    }

    fn set_theme_entry(&mut self, name: &str, theme: Theme) {
        match self.theme_index(name) {
            Some(i) => self.themes[i].1 = theme,
            None => self.themes.push((name.to_string(), theme)),
        }
    }

    fn load_theme(&mut self, name: &str, items: &[(String, String)]) {
        let mut parent = items.iter().find(|(k, _)| k == "inherit").map(|(_, v)| v.trim().to_string()).unwrap_or_else(|| "default".into());
        if parent == name || self.theme_index(&parent).is_none() {
            if parent != name {
                self.warnings.push(format!("theme {name}: unknown inherit '{parent}', using default"));
            }
            parent = "default".into();
        }
        self.theme_parents.retain(|(n, _)| n != name);
        self.theme_parents.push((name.to_string(), parent.clone()));
        let mut theme = self.theme(&parent);
        for (role, spec) in items {
            if role == "inherit" {
                continue;
            }
            if !ROLES.iter().any(|(r, _)| r == role) {
                self.warnings.push(format!("theme {name}: unknown role '{role}'"));
                continue;
            }
            match StyleSpec::parse(spec) {
                Ok(_) => crate::themes::theme_set(&mut theme, role, spec),
                Err(e) => self.warnings.push(format!("theme {name}.{role}: {e}")),
            }
        }
        self.set_theme_entry(name, theme);
    }

    fn parse_keys(&mut self, items: &[(String, String)], place: &str) -> Vec<(String, Vec<String>)> {
        let mut out = Vec::new();
        for (action, value) in items {
            if !is_action(action) {
                self.warnings.push(format!("{place}: unknown action '{action}'"));
                continue;
            }
            let mut keys = Vec::new();
            if value.trim().to_lowercase() != "none" {
                for part in value.split(',') {
                    match normalize_key(part) {
                        Some(k) => keys.push(k),
                        None => self.warnings.push(format!("{place}: bad key '{}' for {action}", part.trim())),
                    }
                }
            }
            out.push((action.clone(), keys));
        }
        out
    }

    /// Themes that come from your setup rather than from fx.
    fn add_shell_themes(&mut self) {
        let caelestia = self.shell.has_caelestia();
        if caelestia {
            self.themes.push(("caelestia".into(), crate::themes::to_theme(CAELESTIA_THEME)));
        }
        let colours = self.shell.colours();
        if !colours.is_empty() {
            let base = if caelestia { crate::themes::to_theme(CAELESTIA_THEME) } else { builtin_theme("default").unwrap() };
            self.themes.push(("fish".into(), fish_theme(&colours, &base)));
        }
    }

    pub fn icons_on(&self) -> bool {
        self.icons == "yes" || (self.icons == "auto" && self.shell.uses_icons())
    }

    /// Choices the welcome screen starts from: your shell's, when it has them.
    pub fn first_run_defaults(&mut self) {
        if self.shell.vi_mode() {
            self.keymap_name = "vim".into();
            self.keymap = self.load_keymap("vim");
        }
        if self.theme_index("fish").is_some() {
            self.theme = "fish".into();
        } else if self.theme_index("caelestia").is_some() {
            self.theme = "caelestia".into();
        }
    }

    pub fn is_builtin_theme(name: &str) -> bool {
        BUILTIN_THEMES.iter().any(|(n, _)| *n == name) || name == "caelestia" || name == "fish"
    }

    /// The theme a theme's colours are compared against when saving.
    pub fn theme_parent(&self, name: &str) -> String {
        if Self::is_builtin_theme(name) {
            return name.to_string();
        }
        self.theme_parents.iter().find(|(n, _)| n == name).map(|(_, p)| p.clone()).unwrap_or_else(|| "default".into())
    }

    /// Write [theme:NAME] (only roles that differ from parent) and make it active.
    pub fn save_theme(&mut self, name: &str, parent: &str, theme: &Theme) -> Result<(), String> {
        if !name_ok(name) {
            return Err("use letters, digits, '-', '_' or '.'".into());
        }
        if Self::is_builtin_theme(name) {
            return Err(format!("'{name}' is a built-in theme, pick another name"));
        }
        let parent = if parent == name || self.theme_index(parent).is_none() { "default".to_string() } else { parent.to_string() };
        let base = self.theme(&parent);
        let mut values: Vec<(String, String)> = vec![("inherit".into(), parent.clone())];
        for (role, _) in ROLES {
            let mine = theme_get(theme, role);
            if mine != theme_get(&base, role) {
                values.push((role.to_string(), mine.unwrap_or("default").to_string()));
            }
        }
        ini::update(&self.path, &format!("theme:{name}"), Change::Replace(&values)).map_err(|e| crate::util::strerror(&e))?;
        self.set_theme_entry(name, theme.clone());
        self.theme_parents.retain(|(n, _)| n != name);
        self.theme_parents.push((name.to_string(), parent));
        self.save_options(&[("theme", name.to_string())]).map_err(|e| crate::util::strerror(&e))
    }

    // ---------- keymaps ----------
    pub fn keymap_file(&self, name: &str) -> PathBuf {
        self.keymap_dir.join(format!("{name}.ini"))
    }

    pub fn keymap_names(&self) -> Vec<String> {
        let mut names: Vec<String> = PRESET_NAMES.iter().map(|s| s.to_string()).collect();
        let mut files: Vec<String> = fs::read_dir(&self.keymap_dir)
            .map(|it| {
                it.flatten()
                    .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".ini")).map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        names.extend(files.into_iter().filter(|f| !PRESET_NAMES.contains(&f.as_str())));
        names
    }

    pub fn is_builtin(name: &str) -> bool {
        PRESET_NAMES.contains(&name)
    }

    pub fn load_keymap(&mut self, name: &str) -> Keymap {
        if Self::is_builtin(name) {
            return Keymap::new(name);
        }
        let path = self.keymap_file(name);
        if !path.exists() {
            self.warnings.push(format!("keymap '{name}' not found, using vim"));
            self.keymap_name = "vim".into();
            return Keymap::new("vim");
        }
        let mut w = Vec::new();
        let ini = ini::read(&path, &mut w);
        self.warnings.extend(w);
        let mut base = ini.get("keymap", "base").unwrap_or("vim").trim().to_string();
        if !PRESET_NAMES.contains(&base.as_str()) {
            self.warnings.push(format!("keymap {name}: unknown base '{base}', using vim"));
            base = "vim".into();
        }
        let items = ini.section("keys").cloned().unwrap_or_default();
        let overrides = self.parse_keys(&items, &format!("keymap {name}"));
        Keymap::with_overrides(&base, &overrides)
    }

    /// Write keymap to keymaps/NAME.ini and make it the active keymap.
    pub fn save_keymap(&mut self, name: &str, keymap: &Keymap) -> Result<(), String> {
        if !name_ok(name) {
            return Err("use letters, digits, '-', '_' or '.'".into());
        }
        if Self::is_builtin(name) {
            return Err(format!("'{name}' is a built-in keymap, pick another name"));
        }
        let mut lines = vec![
            format!("# fx keymap '{name}'. Keys not listed come from the '{}' preset.", keymap.base),
            "[keymap]".into(),
            format!("base = {}", keymap.base),
            String::new(),
            "[keys]".into(),
        ];
        for (action, keys) in keymap.diff() {
            lines.push(format!("{action} = {}", if keys.is_empty() { "none".into() } else { keys.join(", ") }));
        }
        fs::create_dir_all(&self.keymap_dir).map_err(|e| crate::util::strerror(&e))?;
        fs::write(self.keymap_file(name), lines.join("\n") + "\n").map_err(|e| crate::util::strerror(&e))?;
        self.use_keymap(name, Some(keymap)).map_err(|e| crate::util::strerror(&e))
    }

    /// Make a keymap active and record it in config.ini.
    pub fn use_keymap(&mut self, name: &str, keymap: Option<&Keymap>) -> std::io::Result<()> {
        self.keymap_name = name.to_string();
        self.keymap = match keymap {
            Some(k) => k.clone(),
            None => self.load_keymap(name),
        };
        self.save_options(&[("keymap", name.to_string())])?;
        if self.inline_keys {
            // the chosen keymap now holds everything; stale overrides would fight it
            ini::update(&self.path, "keys", Change::Drop)?;
            self.inline_keys = false;
        }
        Ok(())
    }

    // ---------- saving ----------
    /// Set keys under [options] in config.ini.
    pub fn save_options(&mut self, values: &[(&str, String)]) -> std::io::Result<()> {
        let pairs: Vec<(String, String)> = values.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        ini::update(&self.path, "options", Change::Set(&pairs))?;
        self.first_run = false;
        for (k, v) in values {
            self.set_field(k, v);
        }
        Ok(())
    }

    pub fn save_bool(&mut self, key: &str, v: bool) -> std::io::Result<()> {
        self.save_options(&[(key, yes_no(v))])
    }

    fn set_field(&mut self, k: &str, v: &str) {
        let b = v == "yes";
        match k {
            "theme" => self.theme = v.into(),
            "keymap" => self.keymap_name = v.into(),
            "show_hidden" => self.show_hidden = b,
            "welcome" => self.welcome = b,
            "image_previews" => self.image_previews = b,
            "trash" => self.trash = b,
            "mouse" => self.mouse = b,
            "highlight" => self.highlight = b,
            "icons" => self.icons = v.into(),
            "ls_colors" => self.ls_colors = b,
            "render_previews" => self.render_previews = b,
            "caelestia_live" => self.caelestia_live = b,
            "hover_selects" => self.hover_selects = b,
            "zoxide" => self.zoxide = b,
            "git_status" => self.git_status = b,
            "sort" => self.sort = v.into(),
            "sort_reverse" => self.sort_reverse = b,
            "pdf_preview" => self.pdf_preview = v.into(),
            "tree_depth" => self.tree_depth = v.parse().unwrap_or(2).clamp(1, TREE_DEPTH_MAX),
            "image_renderer" => self.image_renderer = v.into(),
            _ => {}
        }
    }

    pub fn get_bool(&self, k: &str) -> bool {
        match k {
            "show_hidden" => self.show_hidden,
            "welcome" => self.welcome,
            "image_previews" => self.image_previews,
            "trash" => self.trash,
            "mouse" => self.mouse,
            "highlight" => self.highlight,
            "ls_colors" => self.ls_colors,
            "render_previews" => self.render_previews,
            "caelestia_live" => self.caelestia_live,
            "hover_selects" => self.hover_selects,
            "zoxide" => self.zoxide,
            "git_status" => self.git_status,
            "sort_reverse" => self.sort_reverse,
            _ => false,
        }
    }
}

pub const TREE_DEPTH_MAX: usize = 4;

pub fn default_config_text() -> String {
    let mut out: Vec<String> = vec![
        format!("# fx config - save as {}", default_path().display()),
        String::new(),
        "[options]".into(),
        "; colour theme: built-in or a [theme:NAME] below".into(),
        "theme = default".into(),
        "; keymap: vim, classic, or a file saved in keymaps/NAME.ini".into(),
        "keymap = vim".into(),
        "show_hidden = no".into(),
        "; how folders are sorted when fx starts: name, size, modified or type (extension);".into(),
        ";   sort_reverse = yes flips it (Z → A, largest first, newest first)".into(),
        "sort = name".into(),
        "sort_reverse = no".into(),
        "; show pictures in the preview pane".into(),
        "image_previews = yes".into(),
        "; delete moves files to the trash (undo with u); no = delete permanently".into(),
        "trash = yes".into(),
        "; clicks and the mouse wheel; no = leave the mouse to the terminal (text selection)".into(),
        "mouse = yes".into(),
        "; colour code, pretty-print JSON and render Markdown in previews".into(),
        "highlight = yes".into(),
        "; show git status marks in the file list and the branch in the status bar".into(),
        "git_status = yes".into(),
        "; Nerd Font file icons: auto (on when fish uses eza/lsd --icons), yes or no".into(),
        "icons = auto".into(),
        "; colour file names using LS_COLORS when it is set".into(),
        "ls_colors = yes".into(),
        "; show Markdown rendered, JSON pretty-printed and CSV as a table (M toggles raw)".into(),
        "render_previews = yes".into(),
        "; follow caelestia scheme changes while fx is open (re-send colours, redraw)".into(),
        "caelestia_live = yes".into(),
        "; resting the mouse on a row selects it (the hover highlight is always on with the mouse)".into(),
        "hover_selects = no".into(),
        "; tell zoxide about folders you visit in fx (Z jumps with zoxide)".into(),
        "zoxide = yes".into(),
        "; how pictures are drawn: auto, kitty, iterm (inline images), sixel, truecolor or 256".into(),
        "image_renderer = auto".into(),
        "; folder previews: a tree this many levels deep (1 = a plain list, up to 4)".into(),
        "tree_depth = 2".into(),
        "; PDF preview: auto (page pictures on kitty/sixel terminals, text elsewhere),".into(),
        ";   page (always a picture of page 1, needs poppler) or text".into(),
        "pdf_preview = auto".into(),
        "; show the welcome screen every time fx starts".into(),
        "welcome = no".into(),
        String::new(),
        "; Extra keybindings on top of the keymap: action = key, key, ...".into(),
        "; Keys: single characters (case-sensitive), ctrl-<letter>, comma, semicolon,".into(),
    ];
    let mut named: Vec<&str> = NAMED_KEYS.iter().copied().filter(|k| *k != "comma" && *k != "semicolon").collect();
    named.sort();
    out.push(format!(";   {}", named.join(", ")));
    out.push("; Setting an action replaces its keys. Use 'none' to unbind.".into());
    out.push("; Easier: press the help key in fx and rebind keys there.".into());
    out.push("[keys]".into());
    for (action, desc, _) in ACTIONS {
        out.push(format!("; {action} = {}    ({desc})", crate::keys::preset_keys("vim", action).join(", ")));
    }
    out.push(String::new());
    out.push("; Custom themes: [theme:NAME]. 'inherit' picks a theme to start from.".into());
    out.push("; Style: [bold|dim|underline|reverse|italic] [FG] [on BG]".into());
    out.push("; Colours: default, black, red, green, yellow, blue, magenta, cyan, white,".into());
    out.push(format!(";   bright-<color>, or 0-255. Built-in themes: {}", BUILTIN_THEMES.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")));
    out.push("[theme:mine]".into());
    out.push("inherit = default".into());
    for (role, spec) in builtin_theme("default").unwrap() {
        out.push(format!("{role} = {spec}    ; {}", crate::themes::role_label(&role)));
    }
    out.join("\n")
}
