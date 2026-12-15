//! The Settings tab: general options and per-role colour customisation.
//!
//! Colour edits are applied live to a working copy of the current theme.
//! Saving writes a [theme:NAME] section to config.ini holding only the roles
//! that differ from the theme it inherits from. Built-in themes are never
//! changed: saving edits to one asks for a new theme name.

use crate::app::{App, Handled, Msg};
use crate::config::Config;
use crate::fs::{sort_label, SORT_CHOICES, SORT_MODES};
use crate::term::{Mouse, MouseKind};
use crate::termcaps::{renderer_label, RENDERERS};
use crate::themes::{role_label, theme_get, theme_set, StyleSpec, Theme, ROLES};
use crate::ui::{popup_list, repaint_behind};
use crate::util::ljust;

const HINTS: [&str; 2] = [
    "↑↓ move   Enter change   f foreground   b background   x revert colour",
    "s save theme   S save as new theme   Esc back to files",
];

pub const OPTIONS: &[(&str, &str)] = &[
    ("show_hidden", "Show hidden files"),
    ("sort", "Default sort"),
    ("welcome", "Show welcome screen at startup"),
    ("trash", "Delete moves to trash"),
    ("mouse", "Mouse (off: the terminal selects text)"),
    ("highlight", "Syntax highlighting in previews"),
    ("render_previews", "Render Markdown / JSON / CSV"),
    ("caelestia_live", "Follow caelestia scheme changes live"),
    ("hover_selects", "Mouse hover selects the file"),
    ("icons", "File icons (Nerd Font, like eza)"),
    ("ls_colors", "File colours from LS_COLORS"),
    ("zoxide", "Share visited folders with zoxide"),
    ("git_status", "Git status in the file list"),
    ("image_previews", "Picture previews"),
    ("image_renderer", "Picture renderer"),
    ("pdf_preview", "PDF preview"),
    ("tree_depth", "Folder preview depth"),
    ("keymap", "Keymap"),
    ("theme", "Colour theme"),
];

const TOGGLES: &[&str] = &["show_hidden", "welcome", "image_previews", "trash", "mouse", "highlight", "git_status", "ls_colors",
    "zoxide", "render_previews", "caelestia_live", "hover_selects"];

fn option_label(key: &str) -> &'static str {
    OPTIONS.iter().find(|(k, _)| *k == key).map(|(_, l)| *l).unwrap_or("")
}

#[derive(Clone, PartialEq)]
pub enum Row {
    Group(&'static str),
    Blank,
    Opt(&'static str),
    Role(&'static str),
}

pub struct Settings {
    pub rows: Vec<Row>,
    pub cursor: usize,
    pub top: usize,
    pub theme_name: String,
    pub saved: Theme,
    pub working: Theme,
    pub msg: Msg,
}

impl Settings {
    pub fn new(cfg: &Config) -> Settings {
        let mut rows = vec![Row::Group("General")];
        rows.extend(OPTIONS.iter().map(|(k, _)| Row::Opt(k)));
        rows.push(Row::Blank);
        rows.push(Row::Group("Colours"));
        rows.extend(ROLES.iter().map(|(r, _)| Row::Role(r)));
        let mut s = Settings { rows, cursor: 1, top: 0, theme_name: String::new(), saved: Vec::new(), working: Vec::new(), msg: Msg::default() };
        s.load_theme(cfg, &cfg.theme.clone());
        s
    }

    pub fn load_theme(&mut self, cfg: &Config, name: &str) {
        self.theme_name = name.to_string();
        self.saved = cfg.theme(name);
        self.working = self.saved.clone();
    }

    pub fn dirty(&self) -> bool {
        self.working != self.saved
    }

    fn step(&mut self, step: i32) {
        let mut i = self.cursor as i32;
        while i + step >= 0 && ((i + step) as usize) < self.rows.len() {
            i += step;
            if matches!(self.rows[i as usize], Row::Opt(_) | Row::Role(_)) {
                self.cursor = i as usize;
                return;
            }
        }
    }
}

fn body_height(app: &App) -> usize {
    (app.ui.size().0 - 5).max(1) as usize
}

fn option_value(app: &App, key: &str) -> String {
    let cfg = &app.cfg;
    if TOGGLES.contains(&key) {
        return if cfg.get_bool(key) { "[x]" } else { "[ ]" }.into();
    }
    match key {
        "icons" => {
            let note = if cfg.icons != "auto" { "" } else if cfg.icons_on() { " → on" } else { " → off" };
            format!("{}{note} ▸", cfg.icons)
        }
        "keymap" => format!("{} ▸", cfg.keymap_name),
        "sort" => format!("{} ▸", sort_label(&cfg.sort, cfg.sort_reverse)),
        "tree_depth" => match cfg.tree_depth {
            1 => "1 level (a plain list) ▸".into(),
            n => format!("{n} levels (a tree) ▸"),
        },
        "pdf_preview" => match cfg.pdf_preview.as_str() {
            "page" => "page picture ▸".into(),
            "text" => "text ▸".into(),
            _ => "auto (pages on kitty/sixel, else text) ▸".into(),
        },
        "image_renderer" => {
            let r = &cfg.image_renderer;
            let shown = if r == "auto" { format!("auto → {}", renderer_label(app.ui.caps.best())) } else { renderer_label(r).to_string() };
            format!("{shown} ▸")
        }
        _ => format!("{} ▸", app.settings.theme_name),
    }
}

pub fn draw(app: &mut App) {
    let (h, w) = app.ui.size();
    let builtin = Config::is_builtin_theme(&app.settings.theme_name);
    let note = if builtin { "built-in: saving asks for a new name".to_string() } else { format!("custom, based on {}", app.cfg.theme_parent(&app.settings.theme_name)) };
    let dim = app.ui.style("dim");
    app.ui.put(1, 2, &format!("Config: {}", app.cfg.path.display()), dim, Some(w - 4));
    let bh = body_height(app);
    let s = &mut app.settings;
    if s.cursor < s.top {
        s.top = s.cursor;
    } else if s.cursor >= s.top + bh {
        s.top = s.cursor + 1 - bh;
    }
    if s.cursor >= 1 && matches!(s.rows[s.cursor - 1], Row::Group(_)) && s.cursor - 1 < s.top {
        s.top = s.cursor - 1;
    }
    let label_w = 32.max(OPTIONS.iter().map(|(_, l)| l.chars().count()).max().unwrap_or(0) + 2);
    let (top, cursor) = (s.top, s.cursor);
    let rows = s.rows.clone();
    let dirty = s.dirty();
    for r in 0..bh {
        let i = top + r;
        let Some(row) = rows.get(i) else { break };
        let y = 2 + r as i32;
        let selected = i == cursor;
        let target = format!("settings:{i}");
        let text_st = if selected { app.ui.painter.cursor(app.ui.style("text")) } else { app.ui.hover_style(&target, "text", None) };
        match row {
            Row::Group(g) => {
                let mut title = if *g == "Colours" { format!("Colours: {} ({note})", app.settings.theme_name) } else { g.to_string() };
                if *g == "Colours" && dirty {
                    title += "  [modified, press s to save]";
                }
                let st = app.ui.style("dir");
                app.ui.put(y, 2, &title, st, Some(w - 4));
            }
            Row::Blank => {}
            Row::Opt(key) => {
                let line = format!("  {}{}", ljust(option_label(key), label_w), option_value(app, key));
                app.ui.put(y, 2, &ljust(&line, (w - 4).max(0) as usize), text_st, Some(w - 4));
            }
            Row::Role(role) => {
                let spec = theme_get(&app.settings.working, role).unwrap_or("default").to_string();
                let changed = Some(spec.as_str()) != theme_get(&app.settings.saved, role);
                app.ui.put(y, 2, &ljust(&format!("  {}", role_label(role)), label_w + 2), text_st, None);
                let sample = app.ui.style(role);
                app.ui.put(y, 4 + label_w as i32, "  Sample  ", sample, None);
                let st = app.ui.style(if changed { "marked" } else { "dim" });
                app.ui.put(y, 16 + label_w as i32, &format!("{}{spec}", if changed { "* " } else { "  " }), st, Some(w - label_w as i32 - 18));
            }
        }
        if matches!(row, Row::Opt(_) | Row::Role(_)) && !selected {
            app.ui.hover_bar(&target, y, 2);
        }
    }
    for (i, hint) in HINTS.iter().enumerate() {
        app.ui.bar(h - 3 + i as i32, &format!(" {hint}"), "status");
    }
    app.draw_message();
}

fn cmd(name: &str) -> Option<&'static str> {
    Some(match name {
        "down" | "j" => "down",
        "up" | "k" => "up",
        "pgdn" => "page_down",
        "pgup" => "page_up",
        "home" | "g" => "top",
        "end" | "G" => "bottom",
        "enter" | "space" => "activate",
        "f" => "foreground",
        "b" => "background",
        "x" => "revert",
        "s" => "save",
        "S" => "save_as",
        "esc" | "q" => "close",
        _ => return None,
    })
}

pub fn handle_key(app: &mut App, name: &str) -> Handled {
    let c = cmd(name).or_else(|| match app.cfg.keymap.action(name) {
        Some("down") => Some("down"),
        Some("up") => Some("up"),
        _ => None,
    });
    let Some(c) = c else { return Handled::NotUsed };
    let bh = body_height(app);
    match c {
        "close" => return Handled::Leave,
        "down" => app.settings.step(1),
        "up" => app.settings.step(-1),
        "page_down" => (0..bh).for_each(|_| app.settings.step(1)),
        "page_up" => (0..bh).for_each(|_| app.settings.step(-1)),
        "top" => {
            app.settings.cursor = 0;
            app.settings.step(1);
        }
        "bottom" => app.settings.cursor = app.settings.rows.len() - 1,
        "activate" => activate(app),
        "foreground" => pick(app, true),
        "background" => pick(app, false),
        "revert" => {
            if let Row::Role(role) = app.settings.rows[app.settings.cursor] {
                let saved = theme_get(&app.settings.saved, role).unwrap_or("default").to_string();
                set_role(app, role, &saved);
                app.info(format!("{}: back to {saved}", role_label(role)));
            }
        }
        "save" => save(app, false),
        "save_as" => save(app, true),
        _ => {}
    }
    Handled::Used
}

/// Click selects a row; double-click (or clicking the selected row) acts on it.
pub fn handle_mouse(app: &mut App, m: Mouse) -> Handled {
    if m.kind == MouseKind::Back {
        return Handled::Leave;
    }
    let bh = body_height(app) as i32;
    let i = app.settings.top as i32 + m.y - 2;
    let on_row = 2 <= m.y && m.y < 2 + bh && i >= 0 && (i as usize) < app.settings.rows.len()
        && matches!(app.settings.rows[i as usize], Row::Opt(_) | Row::Role(_));
    match m.kind {
        MouseKind::Move => app.ui.hover.set(if on_row { Some(format!("settings:{i}")) } else { None }),
        MouseKind::WheelUp | MouseKind::WheelDown => {
            let s = if m.kind == MouseKind::WheelUp { -1 } else { 1 };
            for _ in 0..3 {
                app.settings.step(s);
            }
        }
        MouseKind::Click | MouseKind::Double if on_row => {
            let again = i as usize == app.settings.cursor;
            app.settings.cursor = i as usize;
            if m.kind == MouseKind::Double || again {
                activate(app);
            }
        }
        _ => {}
    }
    Handled::Used
}

fn report<T>(app: &mut App, r: std::io::Result<T>) -> bool {
    match r {
        Ok(_) => true,
        Err(e) => {
            app.error(format!("Not saved: {}", crate::util::strerror(&e)));
            false
        }
    }
}

fn activate(app: &mut App) {
    let row = app.settings.rows[app.settings.cursor].clone();
    let key = match row {
        Row::Role(role) => {
            edit_role(app, role);
            return;
        }
        Row::Opt(k) => k,
        _ => return,
    };
    if TOGGLES.contains(&key) {
        let value = !app.cfg.get_bool(key);
        let r = app.cfg.save_bool(key, value);
        if !report(app, r) {
            return;
        }
        match key {
            "mouse" => app.ui.set_mouse(value),
            "render_previews" => app.files.rendered = value,
            "show_hidden" => {
                app.pane_mut().show_hidden = value;
                app.reload_keep();
            }
            _ => {}
        }
        app.info(format!("{}: {}", option_label(key), if value { "on" } else { "off" }));
        return;
    }
    match key {
        "icons" => {
            let order = ["auto", "yes", "no"];
            let i = order.iter().position(|o| *o == app.cfg.icons).unwrap_or(0);
            let value = order[(i + 1) % 3];
            let r = app.cfg.save_options(&[("icons", value.into())]);
            if !report(app, r) {
                return;
            }
            crate::markdown::use_nerd_font(app.cfg.icons_on());
            let shown = option_value(app, "icons").trim_end_matches(" ▸").to_string();
            let extra = if value == "auto" { " (auto: on when your shell uses eza/lsd icons)" } else { "" };
            app.info(format!("Icons: {shown}{extra}"));
        }
        "sort" => {
            let labels: Vec<String> = SORT_CHOICES.iter().map(|(_, _, l)| l.to_string()).collect();
            let current = SORT_CHOICES.iter().position(|(m, r, _)| *m == app.cfg.sort && *r == app.cfg.sort_reverse).unwrap_or(0);
            let Some(i) = popup_list(app, "default sort", &labels, current, None) else { return };
            let (mode, reverse, label) = SORT_CHOICES[i];
            let r = app.cfg.save_options(&[("sort", mode.into()), ("sort_reverse", if reverse { "yes" } else { "no" }.into())]);
            if !report(app, r) {
                return;
            }
            for pi in 0..app.files.panes.len() {
                // the open folders follow the new default
                let p = &mut app.files.panes[pi];
                p.sort_mode = SORT_MODES.iter().position(|m| *m == mode).unwrap_or(0);
                p.sort_reverse = reverse;
                app.reload_keep_pane(pi, false);
            }
            app.info(format!("Default sort: {label}"));
        }
        "tree_depth" => {
            let value = app.cfg.tree_depth % crate::config::TREE_DEPTH_MAX + 1;
            let r = app.cfg.save_options(&[("tree_depth", value.to_string())]);
            if !report(app, r) {
                return;
            }
            let shown = option_value(app, "tree_depth").trim_end_matches(" ▸").to_string();
            app.info(format!("Folder previews: {shown}"));
        }
        "pdf_preview" => {
            let order = ["auto", "page", "text"];
            let i = order.iter().position(|o| *o == app.cfg.pdf_preview).unwrap_or(0);
            let value = order[(i + 1) % 3];
            let r = app.cfg.save_options(&[("pdf_preview", value.into())]);
            if !report(app, r) {
                return;
            }
            let note = if value == "text" || crate::pdf::can_render() { "" } else { " (install poppler to render pages; showing text until then)" };
            let shown = option_value(app, "pdf_preview").trim_end_matches(" ▸").to_string();
            app.info(format!("PDF preview: {shown}{note}"));
        }
        "image_renderer" => {
            let mut labels: Vec<String> = RENDERERS
                .iter()
                .map(|r| format!("{}{}", renderer_label(r), if renderer_supported(app, r) { "  ✓ supported" } else { "" }))
                .collect();
            labels[0] = format!("Automatic (best here: {})", renderer_label(app.ui.caps.best()));
            let current = RENDERERS.iter().position(|r| *r == app.cfg.image_renderer).unwrap_or(0);
            if let Some(i) = popup_list(app, "picture renderer", &labels, current, None) {
                let r = app.cfg.save_options(&[("image_renderer", RENDERERS[i].into())]);
                if report(app, r) {
                    let summary = app.ui.caps.summary();
                    app.info(format!("Picture renderer: {}. Terminal: {summary}", renderer_label(RENDERERS[i])));
                }
            }
        }
        "keymap" => {
            let names = app.cfg.keymap_names();
            let labels: Vec<String> = names.iter().map(|n| format!("{n}{}", if Config::is_builtin(n) { "  (built-in)" } else { "" })).collect();
            let current = names.iter().position(|n| *n == app.cfg.keymap_name).unwrap_or(0);
            if let Some(i) = popup_list(app, "keymap", &labels, current, None) {
                app.switch_keymap(&names[i]);
            }
        }
        _ => {
            // theme
            let names = app.cfg.theme_names();
            let current = names.iter().position(|n| *n == app.settings.theme_name).unwrap_or(0);
            match popup_list(app, "theme", &names, current, Some(&names.clone())) {
                None => app.restore_theme(),
                Some(i) => {
                    app.set_theme(&names[i]);
                }
            }
        }
    }
}

fn renderer_supported(app: &App, r: &str) -> bool {
    let caps = &app.ui.caps;
    match r {
        "kitty" => caps.kitty,
        "iterm" => caps.iterm,
        "sixel" => caps.sixel,
        "truecolor" => caps.truecolor,
        "256" => app.ui.painter.colors() > 0,
        _ => false,
    }
}

// ---------- colours ----------
fn apply_working(app: &mut App) {
    let (name, working) = (app.settings.theme_name.clone(), app.settings.working.clone());
    app.ui.painter.apply(&name, &working);
}

pub fn set_role(app: &mut App, role: &str, spec: &str) {
    theme_set(&mut app.settings.working, role, spec);
    apply_working(app);
}

fn edit_role(app: &mut App, role: &'static str) {
    let before = theme_get(&app.settings.working, role).unwrap_or("default").to_string();
    match crate::coloredit::edit_style(app, role, role_label(role), &before) {
        None => {
            set_role(app, role, &before);
            app.info("Cancelled");
        }
        Some(result) if result != before => app.info(format!("{}: {result}  (press s to save)", role_label(role))),
        _ => {}
    }
}

fn pick(app: &mut App, fg: bool) {
    let Row::Role(role) = app.settings.rows[app.settings.cursor] else {
        app.error("Select a colour row first");
        return;
    };
    if app.ui.painter.colors() == 0 {
        app.error("This terminal has no colours");
        return;
    }
    let mut spec = StyleSpec::parse(theme_get(&app.settings.working, role).unwrap_or("default")).unwrap_or_default();
    let current = if fg { spec.fg } else { spec.bg };
    let title = format!("{}: {}", role_label(role), if fg { "foreground" } else { "background" });
    let Some(picked) = crate::coloredit::pick_color(app, &title, current) else { return };
    if fg {
        spec.fg = picked;
    } else {
        spec.bg = picked;
    }
    set_role(app, role, &spec.to_string());
    app.info(format!("{}: {spec}  (press s to save)", role_label(role)));
}

fn save(app: &mut App, ask_name: bool) {
    let mut name = app.settings.theme_name.clone();
    let builtin = Config::is_builtin_theme(&name);
    if !app.settings.dirty() && !ask_name {
        app.info("No colour changes to save");
        return;
    }
    if ask_name || builtin {
        let default = if builtin { format!("my-{name}") } else { name.clone() };
        repaint_behind(app);
        let entered = app.ui.prompt("Save colours as theme: ", &default).map(|s| s.trim().to_string()).unwrap_or_default();
        if entered.is_empty() {
            app.info("Not saved");
            return;
        }
        if entered != name && app.cfg.theme_index(&entered).is_some() && !app.ui.confirm(&format!("Theme {entered} exists. Overwrite?")) {
            app.info("Not saved");
            return;
        }
        name = entered;
    }
    let parent = app.cfg.theme_parent(&app.settings.theme_name);
    let working = app.settings.working.clone();
    if let Err(e) = app.cfg.save_theme(&name, &parent, &working) {
        app.error(format!("Not saved: {e}"));
        return;
    }
    let cfg_snapshot = app.cfg.theme(&name);
    app.settings.theme_name = name.clone();
    app.settings.saved = cfg_snapshot.clone();
    app.settings.working = cfg_snapshot;
    apply_working(app);
    app.info(format!("Saved theme {name} to {}", app.cfg.path.display()));
}
