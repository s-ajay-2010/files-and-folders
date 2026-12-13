//! First-run welcome screen: choose a keymap and a theme before fx starts.
//!
//! Shown when there is no config file yet, when [options] welcome = yes, or
//! when fx is started with --welcome. Nothing is written to disk until the
//! user picks "Start fx" (or saves a custom keymap in the key editor).

use std::collections::HashMap;

use crate::config::Config;
use crate::keys::{description, keys_label, preset_info, Keymap};
use crate::term::{Event, Mouse, MouseKind};
use crate::ui::Ui;
use crate::util::{ljust, rjust};

const PREVIEW_ACTIONS: [&str; 14] = ["down", "up", "open", "parent", "filter", "mark", "copy", "cut", "paste", "delete", "rename", "edit", "help", "quit"];

const PAGES: [(&str, &[&str]); 3] = [
    ("Keys", &["Pick the keyboard layout you're most comfortable with.", "You can change any key later from the help screen."]),
    ("Theme", &["Pick a colour theme. The screen changes as you move.", "Inside fx you can switch themes at any time."]),
    ("Ready", &["Last few choices. Enter toggles an option or runs an item."]),
];

struct Welcome<'a> {
    ui: &'a mut Ui,
    cfg: &'a mut Config,
    page: usize,
    initial_keymap: String,
    keymaps: Vec<String>,
    km_index: usize,
    themes: Vec<String>,
    theme_index: usize,
    show_hidden: bool,
    always: bool,
    finish_index: usize,
    cache: HashMap<String, Keymap>,
    list_box: (i32, i32, i32, usize),
}

/// Returns true to start fx, false to quit.
pub fn run(ui: &mut Ui, cfg: &mut Config) -> bool {
    let keymaps = cfg.keymap_names();
    let themes = cfg.theme_names();
    let mut w = Welcome {
        km_index: keymaps.iter().position(|n| *n == cfg.keymap_name).unwrap_or(0),
        theme_index: themes.iter().position(|n| *n == cfg.theme).unwrap_or(0),
        initial_keymap: cfg.keymap_name.clone(),
        show_hidden: cfg.show_hidden,
        always: cfg.welcome,
        keymaps,
        themes,
        ui,
        cfg,
        page: 0,
        finish_index: 3, // "Start fx"
        cache: HashMap::new(),
        list_box: (0, 0, 0, 0),
    };
    w.run()
}

impl Welcome<'_> {
    fn keymap_for(&mut self, name: &str) -> Keymap {
        if name == self.cfg.keymap_name {
            return self.cfg.keymap.clone();
        }
        if !self.cache.contains_key(name) {
            let km = self.cfg.load_keymap(name);
            self.cache.insert(name.to_string(), km);
        }
        self.cache[name].clone()
    }

    fn finish_items(&self) -> Vec<String> {
        let check = |on: bool| if on { "[x]" } else { "[ ]" };
        vec![
            format!("{} Show hidden files", check(self.show_hidden)),
            format!("{} Show this screen every time fx starts", check(self.always)),
            "Customize keys now…".into(),
            "Start fx  →".into(),
        ]
    }

    fn draw(&mut self) {
        self.ui.begin_frame();
        self.ui.erase();
        let (h, _) = self.ui.size();
        let (_, intro) = PAGES[self.page];
        let steps: Vec<String> = PAGES.iter().enumerate().map(|(i, (t, _))| format!("{} {t}", if i == self.page { "●" } else { "○" })).collect();
        self.ui.bar(0, &format!(" Welcome to fx   {}", steps.join("  ")), "header");
        let text = self.ui.style("text");
        for (i, line) in intro.iter().enumerate() {
            self.ui.put(2 + i as i32, 2, line, text, None);
        }
        let top = 3 + intro.len() as i32;
        match self.page {
            0 => {
                let items: Vec<String> = self.keymaps.iter().map(|n| format!("{n}{}", if Config::is_builtin(n) { "" } else { "  (saved)" })).collect();
                self.draw_list(top, &items, self.km_index, 26);
                let name = self.keymaps[self.km_index].clone();
                self.draw_keymap_preview(top, 32, &name);
            }
            1 => {
                let items = self.themes.clone();
                self.draw_list(top, &items, self.theme_index, 26);
                self.draw_theme_sample(top, 32);
            }
            _ => {
                let items = self.finish_items();
                self.draw_list(top, &items, self.finish_index, 44);
                let help = keys_label(&self.cfg.keymap.keys_for("help").into_iter().take(1).collect::<Vec<_>>(), "?");
                let summary = [
                    format!("Keymap: {}", self.cfg.keymap_name),
                    format!("Theme:  {}", self.themes[self.theme_index]),
                    String::new(),
                    format!("Later: press {help} for help and keybindings,"),
                    "or start fx with --welcome to see this screen again.".into(),
                ];
                for (i, line) in summary.iter().enumerate() {
                    let st = self.ui.style(if i > 2 { "dim" } else { "text" });
                    self.ui.put(top + 6 + i as i32, 4, line, st, None);
                }
            }
        }
        let enter = if self.page == 2 && self.finish_index == 3 { "start" } else { "select" };
        let esc = if self.page > 0 { "   Esc back" } else { "   Esc quit" };
        self.ui.bar(h - 2, &format!(" ↑↓ choose   Enter {enter}{esc}"), "status");
        self.ui.present();
    }

    fn draw_list(&mut self, top: i32, items: &[String], index: usize, width: i32) {
        self.list_box = (top, 2, width, items.len());
        for (i, item) in items.iter().enumerate() {
            let target = format!("welcome:{}:{i}", self.page);
            let st = if i == index { self.ui.painter.cursor(self.ui.style("text")) } else { self.ui.hover_style(&target, "text", None) };
            self.ui.put(top + i as i32, 2, &ljust(&format!(" {item}"), width as usize), st, Some(width));
            if i != index {
                self.ui.hover_bar(&target, top + i as i32, 2);
            }
        }
    }

    fn draw_keymap_preview(&mut self, top: i32, x: i32, name: &str) {
        let km = self.keymap_for(name);
        let info = preset_info(name).map(|s| s.to_string()).unwrap_or_else(|| format!("Saved keymap, based on {}", km.base));
        let (dim, text, dir) = (self.ui.style("dim"), self.ui.style("text"), self.ui.style("dir"));
        self.ui.put(top, x, &info, dim, None);
        for (i, a) in PREVIEW_ACTIONS.iter().enumerate() {
            self.ui.put(top + 2 + i as i32, x, &ljust(description(a), 30), text, None);
            self.ui.put(top + 2 + i as i32, x + 31, &keys_label(&km.keys_for(a), "(unbound)"), dir, None);
        }
    }

    fn draw_theme_sample(&mut self, top: i32, x: i32) {
        let w = self.ui.size().1;
        let width = 20.max(46.min(w - x - 2)) as usize;
        let st = self.ui.style("header");
        self.ui.put(top, x, &ljust(" ~/projects", width), st, None);
        let sample = [("  docs/", "", "dir"), ("  src/", "", "dir"), ("  build.sh", "1.2K", "exec"), ("  latest@", "12B", "link"),
            ("* notes.txt", "3.4K", "marked"), ("  readme.md", "860B", "text"), ("  old-link@", "9B", "broken")];
        for (i, (name, size, role)) in sample.iter().enumerate() {
            let y = top + 1 + i as i32;
            if i == 1 {
                let st = self.ui.painter.cursor(self.ui.style(role));
                self.ui.put(y, x, &format!("{}{} ", ljust(name, width - 6), rjust(size, 5)), st, None);
            } else {
                let (st, dim) = (self.ui.style(role), self.ui.style("dim"));
                self.ui.put(y, x, name, st, None);
                self.ui.put(y, x + width as i32 - 6, &rjust(size, 5), dim, None);
            }
        }
        let y = top + 1 + sample.len() as i32;
        let (status, message, error, border) = (self.ui.style("status"), self.ui.style("message"), self.ui.style("error"), self.ui.style("border"));
        self.ui.put(y, x, &ljust(" drwxr-xr-x  2026-12-11", width), status, None);
        self.ui.put(y + 1, x, "Deleted 1 item(s)", message, None);
        self.ui.put(y + 2, x, "Permission denied", error, None);
        self.ui.put(y + 3, x, &"─".repeat(width), border, None);
    }

    fn current_index(&self) -> usize {
        [self.km_index, self.theme_index, self.finish_index][self.page]
    }

    fn step(&mut self, d: i32) {
        match self.page {
            0 => self.km_index = (self.km_index as i32 + d).rem_euclid(self.keymaps.len() as i32) as usize,
            1 => {
                self.theme_index = (self.theme_index as i32 + d).rem_euclid(self.themes.len() as i32) as usize;
                let name = self.themes[self.theme_index].clone();
                let t = self.cfg.theme(&name);
                self.ui.painter.apply(&name, &t);
            }
            _ => self.finish_index = (self.finish_index as i32 + d).rem_euclid(4) as usize,
        }
    }

    fn select_keymap(&mut self, name: &str) {
        if name != self.cfg.keymap_name {
            self.cfg.keymap = self.keymap_for(name);
            self.cfg.keymap_name = name.to_string();
        }
    }

    /// True when the user chose to start fx.
    fn activate(&mut self, key: &str) -> bool {
        match self.page {
            0 => {
                if key == "space" {
                    return false;
                }
                let name = self.keymaps[self.km_index].clone();
                self.select_keymap(&name);
                self.page = 1;
            }
            1 => {
                if key != "space" {
                    self.page = 2;
                }
            }
            _ => match self.finish_index {
                0 => self.show_hidden = !self.show_hidden,
                1 => self.always = !self.always,
                2 if key != "right" => {
                    crate::keyeditor::run_standalone(self.ui, self.cfg, "Customize keys");
                    // the editor may have saved a new keymap file
                    self.keymaps = self.cfg.keymap_names();
                    if let Some(i) = self.keymaps.iter().position(|n| *n == self.cfg.keymap_name) {
                        self.km_index = i;
                    }
                    self.cache.clear();
                }
                3 if key != "space" => return true,
                _ => {}
            },
        }
        false
    }

    fn mouse(&mut self, m: Mouse) -> bool {
        let (top, left, width, count) = self.list_box;
        let i = m.y - top;
        let over = 0 <= i && (i as usize) < count && left <= m.x && m.x < left + width;
        match m.kind {
            MouseKind::Move => self.ui.hover.set(if over { Some(format!("welcome:{}:{i}", self.page)) } else { None }),
            MouseKind::Click | MouseKind::Double if over => {
                let again = i as usize == self.current_index();
                if !again {
                    self.step(i - self.current_index() as i32);
                }
                if m.kind == MouseKind::Double || again {
                    let page = self.page;
                    let started = self.activate("enter");
                    if self.page != page {
                        self.ui.hover.reset(); // a new page: different items under the mouse
                    }
                    return started;
                }
            }
            MouseKind::Back if self.page > 0 => {
                self.page -= 1;
                self.ui.hover.reset();
            }
            _ => {}
        }
        false
    }

    fn run(&mut self) -> bool {
        loop {
            self.draw();
            let wait = if self.ui.hover.animating() { Some(30) } else { None };
            let Some(ev) = self.ui.read_key(wait, true) else { continue };
            match ev {
                Event::Resize => {}
                Event::Mouse(m) => {
                    if self.mouse(m) {
                        return self.finish();
                    }
                }
                Event::Key { name, .. } => match name.as_str() {
                    "down" | "j" | "tab" => self.step(1),
                    "up" | "k" | "shift-tab" => self.step(-1),
                    "esc" | "backspace" | "left" => {
                        if self.page > 0 {
                            self.page -= 1;
                        } else if name == "esc" {
                            return false; // Esc on the first page leaves fx
                        }
                    }
                    "enter" | "right" | "space" => {
                        if self.activate(&name) {
                            return self.finish();
                        }
                    }
                    _ => {}
                },
            }
        }
    }

    fn finish(&mut self) -> bool {
        let theme = self.themes[self.theme_index].clone();
        self.cfg.theme = theme.clone();
        self.cfg.show_hidden = self.show_hidden;
        let result = (|| -> std::io::Result<()> {
            if self.cfg.keymap_name != self.initial_keymap {
                let (name, km) = (self.cfg.keymap_name.clone(), self.cfg.keymap.clone());
                self.cfg.use_keymap(&name, Some(&km))?;
            }
            let km = self.cfg.keymap_name.clone();
            self.cfg.save_options(&[
                ("theme", theme.clone()),
                ("keymap", km),
                ("show_hidden", if self.show_hidden { "yes" } else { "no" }.into()),
                ("welcome", if self.always { "yes" } else { "no" }.into()),
            ])
        })();
        if let Err(e) = result {
            self.cfg.warnings.push(format!("could not save settings: {}", crate::util::strerror(&e)));
        }
        true
    }
}
