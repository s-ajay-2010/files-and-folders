//! The Help tab: lists every shortcut and lets the user rebind them. Also
//! runs on its own from the welcome screen. Rebinding captures the real
//! keystroke, so there is no key syntax to learn. Changes are made on a copy
//! of the keymap and only take effect once saved (keymaps/NAME.ini).

use crate::app::{App, Handled, Msg};
use crate::config::Config;
use crate::keys::{description, display_key, keys_label, Keymap, ACTIONS};
use crate::screen::Style;
use crate::term::{Event, Mouse, MouseKind};
use crate::ui::{popup_list, repaint_behind, Host, Ui};
use crate::util::ljust;

const HINTS: [&str; 2] = [
    "↑↓ move   Enter rebind   a add key   d remove key   u reset key",
    "s save   S save as   l load keymap   R reset all   Esc back to files",
];

fn editor_cmd(name: &str) -> Option<&'static str> {
    Some(match name {
        "down" | "j" => "down",
        "up" | "k" => "up",
        "pgdn" => "page_down",
        "pgup" => "page_up",
        "home" | "g" => "top",
        "end" | "G" => "bottom",
        "enter" => "rebind",
        "a" => "add",
        "d" | "del" => "remove",
        "u" => "reset",
        "R" => "reset_all",
        "s" => "save",
        "S" => "save_as",
        "l" => "load",
        "esc" | "q" => "close",
        _ => return None,
    })
}

#[derive(Clone, PartialEq)]
pub enum Row {
    Group(&'static str),
    Blank,
    Action(&'static str),
}

pub struct KeyEditor {
    pub heading: String,
    pub km: Keymap,
    pub saved: Keymap,
    pub rows: Vec<Row>,
    pub cursor: usize,
    pub top: usize,
    pub msg: Msg,
}

impl KeyEditor {
    pub fn new(cfg: &Config, heading: &str) -> KeyEditor {
        let mut rows = Vec::new();
        let mut group = "";
        for (a, _, g) in ACTIONS {
            if *g != group {
                if !rows.is_empty() {
                    rows.push(Row::Blank);
                }
                rows.push(Row::Group(g));
                group = g;
            }
            rows.push(Row::Action(a));
        }
        let cursor = rows.iter().position(|r| matches!(r, Row::Action(_))).unwrap_or(0);
        KeyEditor { heading: heading.into(), km: cfg.keymap.clone(), saved: cfg.keymap.clone(), rows, cursor, top: 0, msg: Msg::default() }
    }

    /// Pick up a keymap that was switched elsewhere.
    pub fn reload(&mut self, cfg: &Config) {
        self.km = cfg.keymap.clone();
        self.saved = cfg.keymap.clone();
    }

    pub fn dirty(&self) -> bool {
        self.km != self.saved
    }

    fn action(&self) -> &'static str {
        match self.rows[self.cursor] {
            Row::Action(a) => a,
            _ => "down",
        }
    }

    fn step(&mut self, step: i32) {
        let mut i = self.cursor as i32;
        loop {
            i += step;
            if i < 0 || i >= self.rows.len() as i32 {
                return;
            }
            if matches!(self.rows[i as usize], Row::Action(_)) {
                self.cursor = i as usize;
                return;
            }
        }
    }
}

/// Everything the editor needs from whoever runs it.
pub trait EditorHost: Host {
    fn ed(&mut self) -> &mut KeyEditor;
    fn cfg(&mut self) -> &mut Config;
    fn in_shell(&self) -> bool;
    /// Switch keymaps from the shell (it handles unsaved changes there).
    fn switch_keymap_shell(&mut self, _name: &str) {}
}

impl EditorHost for App {
    fn ed(&mut self) -> &mut KeyEditor {
        &mut self.help
    }
    fn cfg(&mut self) -> &mut Config {
        &mut self.cfg
    }
    fn in_shell(&self) -> bool {
        true
    }
    fn switch_keymap_shell(&mut self, name: &str) {
        self.switch_keymap(name);
    }
}

fn info<H: EditorHost>(h: &mut H, t: impl Into<String>) {
    h.ed().msg = Msg { text: t.into(), error: false };
}

fn error<H: EditorHost>(h: &mut H, t: impl Into<String>) {
    h.ed().msg = Msg { text: t.into(), error: true };
}

fn body_height(ui: &Ui) -> usize {
    (ui.size().0 - 5).max(1) as usize
}

pub fn draw<H: EditorHost>(h: &mut H) {
    let in_shell = h.in_shell();
    let name = h.cfg().keymap_name.clone();
    let kind = if Config::is_builtin(&name) { "built-in".to_string() } else { format!("keymaps/{name}.ini") };
    let bh = body_height(h.ui());
    let (rows, km, saved, cursor, top, heading, msg) = {
        let ed = h.ed();
        if ed.cursor < ed.top {
            ed.top = ed.cursor;
        } else if ed.cursor >= ed.top + bh {
            ed.top = ed.cursor + 1 - bh;
        }
        if ed.cursor >= 1 && matches!(ed.rows[ed.cursor - 1], Row::Group(_)) && ed.cursor - 1 < ed.top {
            ed.top = ed.cursor - 1; // keep the group title in view
        }
        (ed.rows.clone(), ed.km.clone(), ed.saved.clone(), ed.cursor, ed.top, ed.heading.clone(), ed.msg.clone())
    };
    let dirty = km != saved;
    let ui = h.ui();
    let (sh, w) = ui.size();
    if !in_shell {
        ui.bar(0, &format!(" {heading}"), "header"); // standalone: no top bar, so draw a title
    }
    let dim = ui.style("dim");
    let note = if dirty { "   [modified, press s to save]" } else { "" };
    ui.put(1, 2, &format!("Keymap: {name} ({kind}){note}"), dim, None);
    let desc_w = 36.min(20.max(w / 2 - 4)) as usize;
    for r in 0..bh {
        let i = top + r;
        let Some(row) = rows.get(i) else { break };
        let y = 2 + r as i32;
        match row {
            Row::Group(g) => {
                let st = ui.style("dir");
                ui.put(y, 2, g, st, None);
            }
            Row::Blank => {}
            Row::Action(a) => {
                let keys = km.keys_for(a);
                let changed = keys != saved.keys_for(a);
                let label = keys_label(&keys, "(unbound)");
                let line = format!("  {} {label}", ljust(description(a), desc_w));
                let target = format!("help:{i}");
                if i == cursor {
                    let st = ui.painter.cursor(ui.style("text"));
                    ui.put(y, 2, &ljust(&line, (w - 4).max(0) as usize), st, Some(w - 4));
                } else {
                    let role = if keys.is_empty() { "error" } else if changed { "marked" } else { "text" };
                    if ui.hover.on(&target) {
                        let st = ui.hover_style(&target, "text", None);
                        ui.put(y, 2, &ljust(&line, (w - 4).max(0) as usize), st, Some(w - 4));
                        let st2 = ui.hover_style(&target, role, None);
                        ui.put(y, 5 + desc_w as i32, &label, st2, Some(w - desc_w as i32 - 6));
                    } else {
                        let text = ui.style("text");
                        ui.put(y, 2, &format!("  {}", description(a)), text, Some(desc_w as i32 + 2));
                        let st = ui.style(role);
                        ui.put(y, 5 + desc_w as i32, &label, st, Some(w - desc_w as i32 - 6));
                    }
                    ui.hover_bar(&target, y, 2);
                }
            }
        }
    }
    for (i, hint) in HINTS.iter().enumerate() {
        let hint = if in_shell || i == 0 { hint.to_string() } else { hint.replace("back to files", "close") };
        ui.bar(sh - 3 + i as i32, &format!(" {hint}"), "status");
    }
    if !msg.text.is_empty() {
        ui.message(&msg.text, msg.error);
    }
}

pub fn handle_key<H: EditorHost>(h: &mut H, name: &str) -> Handled {
    let cmd = editor_cmd(name).or_else(|| match h.cfg().keymap.action(name) {
        Some("down") => Some("down"),
        Some("up") => Some("up"),
        _ => None,
    });
    let Some(cmd) = cmd else { return Handled::NotUsed };
    let bh = body_height(h.ui());
    match cmd {
        "close" => return Handled::Leave,
        "down" => h.ed().step(1),
        "up" => h.ed().step(-1),
        "page_down" => (0..bh).for_each(|_| h.ed().step(1)),
        "page_up" => (0..bh).for_each(|_| h.ed().step(-1)),
        "top" => {
            h.ed().cursor = 0;
            if !matches!(h.ed().rows[0], Row::Action(_)) {
                h.ed().step(1);
            }
        }
        "bottom" => {
            let n = h.ed().rows.len();
            h.ed().cursor = n - 1;
        }
        "rebind" => capture_and_bind(h, true),
        "add" => capture_and_bind(h, false),
        "remove" => remove(h),
        "reset" => {
            let a = h.ed().action();
            h.ed().km.reset(a);
            let base = h.ed().km.base.clone();
            info(h, format!("{}: back to the {base} default", description(a)));
        }
        "reset_all" => {
            repaint_behind(h);
            let base = h.ed().km.base.clone();
            if h.ui().confirm(&format!("Reset every key to the {base} preset?")) {
                h.ed().km = Keymap::new(&base);
                info(h, format!("All keys reset to {base}; press s to save"));
            }
        }
        "save" => {
            save(h, false);
        }
        "save_as" => {
            save(h, true);
        }
        "load" => load(h),
        _ => {}
    }
    Handled::Used
}

/// Click selects a row; double-click (or clicking the selected row) rebinds it.
pub fn handle_mouse<H: EditorHost>(h: &mut H, m: Mouse) -> Handled {
    if m.kind == MouseKind::Back {
        return Handled::Leave; // the mouse's back button returns to Files
    }
    let bh = body_height(h.ui()) as i32;
    let i = h.ed().top as i32 + m.y - 2;
    let on_row = 2 <= m.y && m.y < 2 + bh && i >= 0 && (i as usize) < h.ed().rows.len() && matches!(h.ed().rows[i as usize], Row::Action(_));
    match m.kind {
        MouseKind::Move => {
            h.ui().hover.set(if on_row { Some(format!("help:{i}")) } else { None });
        }
        MouseKind::WheelUp | MouseKind::WheelDown => {
            let s = if m.kind == MouseKind::WheelUp { -1 } else { 1 };
            for _ in 0..3 {
                h.ed().step(s);
            }
        }
        MouseKind::Click | MouseKind::Double if on_row => {
            let again = i as usize == h.ed().cursor;
            h.ed().cursor = i as usize;
            if m.kind == MouseKind::Double || again {
                capture_and_bind(h, true);
            }
        }
        _ => {}
    }
    Handled::Used
}

fn capture_and_bind<H: EditorHost>(h: &mut H, replace: bool) {
    let a = h.ed().action();
    let desc = description(a);
    let lines = vec![
        format!("Press the key for: {desc}"),
        format!("Current: {}", keys_label(&h.ed().km.keys_for(a), "(none)")),
        if replace { "It will replace the current keys.".into() } else { "It will be added to the current keys.".into() },
    ];
    let k = loop {
        repaint_behind(h);
        let k = h.ui().capture_key(if replace { "Rebind" } else { "Add key" }, &lines);
        if k.as_deref() != Some("resize") {
            break k;
        }
    };
    let Some(k) = k else {
        info(h, "Cancelled");
        return;
    };
    let owner = h.ed().km.action(&k).map(|s| s.to_string());
    if let Some(o) = owner.as_deref().filter(|o| *o != a) {
        repaint_behind(h);
        let q = vec![format!("{} is used by: {}", display_key(&k), description(o)), format!("Move it to: {desc}?   y = yes, any other key = no")];
        if h.ui().ask_choice("Key in use", &q, &["y", "Y"]).is_none() {
            info(h, "Cancelled");
            return;
        }
    }
    if replace {
        h.ed().km.set_keys(a, std::slice::from_ref(&k));
    } else {
        h.ed().km.add_key(a, &k);
    }
    let extra = owner.filter(|o| o != a).map(|o| format!(" (removed from {})", description(&o))).unwrap_or_default();
    let label = keys_label(&h.ed().km.keys_for(a), "(none)");
    info(h, format!("{desc}: {label}{extra}"));
}

fn remove<H: EditorHost>(h: &mut H) {
    let a = h.ed().action();
    let keys = h.ed().km.keys_for(a);
    if keys.is_empty() {
        error(h, "No keys to remove");
        return;
    }
    let k = if keys.len() == 1 {
        keys[0].clone()
    } else {
        repaint_behind(h);
        let lines = vec![format!("Which key should {} lose?", description(a)), format!("Press one of: {}", keys_label(&keys, ""))];
        match h.ui().capture_key("Remove key", &lines) {
            Some(k) if keys.contains(&k) => k,
            Some(k) if k != "resize" => {
                info(h, format!("{} isn't bound here", display_key(&k)));
                return;
            }
            _ => {
                info(h, "Cancelled");
                return;
            }
        }
    };
    h.ed().km.remove_key(a, &k);
    info(h, format!("Removed {} from {}", display_key(&k), description(a)));
}

pub fn save<H: EditorHost>(h: &mut H, ask_name: bool) -> bool {
    let missing = h.ed().km.missing_essentials();
    if !missing.is_empty() {
        let names: Vec<&str> = missing.iter().map(|a| description(a)).collect();
        error(h, format!("Bind a key to {} first", names.join(" and ")));
        return false;
    }
    let mut name = h.cfg().keymap_name.clone();
    if ask_name || Config::is_builtin(&name) {
        let default = if Config::is_builtin(&name) { "my-keys".to_string() } else { name.clone() };
        repaint_behind(h);
        let Some(entered) = h.ui().prompt("Save keymap as (keymaps/NAME.ini): ", &default) else {
            info(h, "Not saved");
            return false;
        };
        let entered = entered.trim().to_string();
        if entered.is_empty() {
            info(h, "Not saved");
            return false;
        }
        let exists = h.cfg().keymap_file(&entered).exists();
        if entered != h.cfg().keymap_name && exists && !h.ui().confirm(&format!("keymaps/{entered}.ini exists. Overwrite?")) {
            info(h, "Not saved");
            return false;
        }
        name = entered;
    }
    let km = h.ed().km.clone();
    if let Err(e) = h.cfg().save_keymap(&name, &km) {
        error(h, format!("Not saved: {e}"));
        return false;
    }
    h.ed().saved = km;
    let file = h.cfg().keymap_file(&name).display().to_string();
    info(h, format!("Saved to {file}"));
    true
}

fn load<H: EditorHost>(h: &mut H) {
    let names = h.cfg().keymap_names();
    let current_name = h.cfg().keymap_name.clone();
    let current = names.iter().position(|n| *n == current_name).unwrap_or(0);
    let labels: Vec<String> = names.iter().map(|n| format!("{n}{}", if Config::is_builtin(n) { "  (built-in)" } else { "" })).collect();
    let Some(i) = popup_list(h, "Load keymap", &labels, current, None) else { return };
    if h.in_shell() {
        h.switch_keymap_shell(&names[i]);
        return;
    }
    if h.ed().dirty() {
        repaint_behind(h);
        if !h.ui().confirm("Discard unsaved key changes?") {
            return;
        }
    }
    if let Err(e) = h.cfg().use_keymap(&names[i], None) {
        error(h, format!("Could not save config: {}", crate::util::strerror(&e)));
        return;
    }
    let cfg_km = h.cfg().keymap.clone();
    h.ed().km = cfg_km.clone();
    h.ed().saved = cfg_km;
    info(h, format!("Using keymap {}", names[i]));
}

/// True when the editor may close.
pub fn close<H: EditorHost>(h: &mut H) -> bool {
    if !h.ed().dirty() {
        return true;
    }
    repaint_behind(h);
    let lines = vec!["Save your key changes?".to_string(), "y = save   n = discard   Esc = keep editing".to_string()];
    match h.ui().ask_choice("Unsaved changes", &lines, &["y", "Y", "n", "N"]).as_deref() {
        Some("y") | Some("Y") => save(h, false),
        Some(_) => true,
        None => false,
    }
}

/// The editor on its own (from the welcome screen).
pub struct Standalone<'a> {
    pub ui: &'a mut Ui,
    pub cfg: &'a mut Config,
    pub ed: KeyEditor,
}

impl Host for Standalone<'_> {
    fn ui(&mut self) -> &mut Ui {
        self.ui
    }
    fn repaint(&mut self) {
        self.ui.begin_frame();
        self.ui.erase();
        draw(self);
        self.ui.present();
    }
}

impl EditorHost for Standalone<'_> {
    fn ed(&mut self) -> &mut KeyEditor {
        &mut self.ed
    }
    fn cfg(&mut self) -> &mut Config {
        self.cfg
    }
    fn in_shell(&self) -> bool {
        false
    }
}

pub fn run_standalone(ui: &mut Ui, cfg: &mut Config, title: &str) {
    let ed = KeyEditor::new(cfg, title);
    let mut s = Standalone { ui, cfg, ed };
    loop {
        s.repaint();
        let wait = if s.ui.hover.animating() { Some(30) } else { None };
        let Some(ev) = s.ui.read_key(wait, true) else { continue };
        s.ed.msg.text.clear();
        let result = match ev {
            Event::Resize => continue,
            Event::Mouse(m) => handle_mouse(&mut s, m),
            Event::Key { name, .. } => {
                let r = handle_key(&mut s, &name);
                if r == Handled::NotUsed && matches!(s.cfg.keymap.action(&name), Some("help") | Some("quit")) {
                    Handled::Leave
                } else {
                    r
                }
            }
        };
        if result == Handled::Leave && close(&mut s) {
            s.ui.hover.reset();
            return;
        }
    }
}

#[allow(dead_code)]
fn unused(_: Style) {}
