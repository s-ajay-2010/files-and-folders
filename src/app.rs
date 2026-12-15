//! The top bar with tabs (Files, Help, Settings) and the key loop that drives them.
//!
//! Keys go to the active view first; whatever it doesn't use is checked
//! against the global actions: next/previous tab, help, settings and quit.

use crate::caelestia::SchemeWatcher;
use crate::config::Config;
use crate::files::Files;
use crate::keyeditor::KeyEditor;
use crate::keys::display_key;
use crate::settings::Settings;
use crate::term::{Event, Mouse, MouseKind};
use crate::ui::{Host, Ui};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Files,
    Help,
    Settings,
}

const TABS: [(Tab, &str, Option<&str>); 3] = [(Tab::Files, "Files", None), (Tab::Help, "Help", Some("help")), (Tab::Settings, "Settings", Some("settings"))];

fn tab_key(t: Tab) -> &'static str {
    match t {
        Tab::Files => "files",
        Tab::Help => "help",
        Tab::Settings => "settings",
    }
}

/// A message on the bottom row of a view.
#[derive(Default, Clone)]
pub struct Msg {
    pub text: String,
    pub error: bool,
}

/// What a view did with a key.
#[derive(PartialEq, Eq, Debug)]
pub enum Handled {
    Used,
    NotUsed,
    Leave, // go back to the Files tab
}

pub struct App {
    pub ui: Ui,
    pub cfg: Config,
    pub tab: Tab,
    pub files: Files,
    pub help: KeyEditor,
    pub settings: Settings,
    tab_spans: Vec<(i32, i32, Tab)>,
    watcher: Option<SchemeWatcher>,
}

impl Host for App {
    fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }
    fn repaint(&mut self) {
        self.draw();
    }
    fn preview_theme(&mut self, name: &str) {
        let t = self.cfg.theme(name);
        self.ui.painter.apply(name, &t);
    }
}

impl App {
    pub fn new(ui: Ui, cfg: Config, start: &str, select: Option<String>) -> App {
        let files = Files::new(&ui, &cfg, start);
        let help = KeyEditor::new(&cfg, "Help & keybindings");
        let settings = Settings::new(&cfg);
        let mut app = App { ui, cfg, tab: Tab::Files, files, help, settings, tab_spans: Vec::new(), watcher: None };
        if !app.cfg.warnings.is_empty() {
            let more = if app.cfg.warnings.len() > 1 { format!(" (+{} more)", app.cfg.warnings.len() - 1) } else { String::new() };
            let w = app.cfg.warnings[0].clone() + &more;
            app.files.msg = Msg { text: w, error: true };
        }
        app.load(select, false);
        let cwd = app.pane().cwd.clone();
        app.visited(&cwd);
        app
    }

    // ---------- messages ----------
    pub fn msg_mut(&mut self) -> &mut Msg {
        match self.tab {
            Tab::Files => &mut self.files.msg,
            Tab::Help => &mut self.help.msg,
            Tab::Settings => &mut self.settings.msg,
        }
    }

    pub fn info(&mut self, text: impl Into<String>) {
        *self.msg_mut() = Msg { text: text.into(), error: false };
    }

    pub fn error(&mut self, text: impl Into<String>) {
        *self.msg_mut() = Msg { text: text.into(), error: true };
    }

    pub fn draw_message(&mut self) {
        let m = self.msg_mut().clone();
        if !m.text.is_empty() {
            self.ui.message(&m.text, m.error);
        }
    }

    // ---------- drawing ----------
    pub fn draw(&mut self) {
        self.ui.begin_frame();
        self.ui.erase();
        let (h, w) = self.ui.size();
        if h < 8 || w < 30 {
            let st = self.ui.style("text");
            self.ui.put(0, 0, "Terminal too small", st, None);
            self.ui.refresh();
            return;
        }
        self.draw_topbar(w);
        match self.tab {
            Tab::Files => self.draw_files(),
            Tab::Help => crate::keyeditor::draw(self),
            Tab::Settings => crate::settings::draw(self),
        }
        self.ui.present();
    }

    fn dirty(&self, t: Tab) -> bool {
        match t {
            Tab::Files => false,
            Tab::Help => self.help.dirty(),
            Tab::Settings => self.settings.dirty(),
        }
    }

    fn tab_label(&self, t: Tab, label: &str, action: Option<&str>) -> String {
        let keys = action.map(|a| self.cfg.keymap.keys_for(a)).unwrap_or_default();
        let hint = keys.first().map(|k| format!(" {}", display_key(k))).unwrap_or_default();
        format!(" {label}{}{hint} ", if self.dirty(t) { "*" } else { "" })
    }

    fn draw_topbar(&mut self, w: i32) {
        self.ui.bar(0, "", "header");
        let mut x = 0;
        self.tab_spans.clear();
        for (t, label, action) in TABS {
            let text = self.tab_label(t, label, action);
            let target = format!("tab:{}", tab_key(t));
            let st = self.ui.hover_style(&target, if t == self.tab { "tab_active" } else { "tab" }, None);
            self.ui.put(0, x, &text, st, None);
            self.ui.hover_bar(&target, 0, x);
            let len = text.chars().count() as i32;
            self.tab_spans.push((x, x + len, t));
            x += len + 1;
        }
        let mut path = crate::util::short(&self.pane().location_display());
        if !self.pane().filter.is_empty() {
            path += &format!("  [filter: {}]", self.pane().filter);
        }
        let avail = w - x - 2;
        let n = path.chars().count() as i32;
        if n > avail && avail > 1 {
            let tail: String = path.chars().skip((n - (avail - 1)) as usize).collect();
            path = format!("…{tail}");
        }
        let st = self.ui.style("header");
        self.ui.put(0, x + 1, &path, st, None);
    }

    // ---------- tabs ----------
    pub fn switch_to(&mut self, t: Tab) {
        if self.ui.hover.target_kind() != Some("tab") {
            self.ui.hover.reset(); // the rows it was over are gone (the tab under the mouse stays lit)
        }
        if t != self.tab {
            self.tab = t;
        }
    }

    fn cycle(&mut self, step: i32) {
        let i = TABS.iter().position(|(t, _, _)| *t == self.tab).unwrap_or(0) as i32;
        let next = (i + step).rem_euclid(TABS.len() as i32) as usize;
        self.switch_to(TABS[next].0);
    }

    fn toggle(&mut self, t: Tab) {
        self.switch_to(if self.tab == t { Tab::Files } else { t });
    }

    // ---------- shared changes ----------
    pub fn restore_theme(&mut self) {
        let name = self.settings.theme_name.clone();
        let working = self.settings.working.clone();
        self.ui.painter.apply(&name, &working);
    }

    /// Switch to a saved theme. False if the user kept unsaved colours.
    pub fn set_theme(&mut self, name: &str) -> bool {
        if self.settings.dirty() && name != self.settings.theme_name {
            crate::ui::repaint_behind(self);
            let q = format!("Discard unsaved colour changes to {}?", self.settings.theme_name);
            if !self.ui.confirm(&q) {
                self.restore_theme();
                return false;
            }
        }
        self.preview_theme(name);
        self.settings.load_theme(&self.cfg, name);
        match self.cfg.save_options(&[("theme", name.to_string())]) {
            Ok(()) => self.info(format!("Theme: {name}")),
            Err(e) => self.error(format!("Theme: {name} (not saved: {})", crate::util::strerror(&e))),
        }
        true
    }

    pub fn switch_keymap(&mut self, name: &str) -> bool {
        if self.help.dirty() {
            crate::ui::repaint_behind(self);
            if !self.ui.confirm("Discard unsaved key changes?") {
                return false;
            }
        }
        if let Err(e) = self.cfg.use_keymap(name, None) {
            self.error(format!("Could not save config: {}", crate::util::strerror(&e)));
            return false;
        }
        self.help.reload(&self.cfg);
        self.info(format!("Keymap: {name}"));
        true
    }

    // ---------- the loop ----------
    pub fn run(&mut self) {
        if self.cfg.caelestia_live && self.cfg.shell.has_caelestia() {
            self.watcher = Some(SchemeWatcher::new());
        }
        loop {
            // draw again soon if work is running before or after this frame, or
            // if any finished *during* it (a preview can start and finish inside one draw)
            let (busy0, before) = (self.files_busy(), self.files_progress());
            self.draw();
            let busy = busy0 || self.files_busy() || self.files_progress() != before;
            let mut timeout = if busy {
                Some(150)
            } else if self.watcher.is_some() {
                Some(1000) // while idle, wake once a second to notice caelestia scheme changes
            } else {
                None
            };
            if self.ui.hover.animating() || (self.tab == Tab::Files && self.files_animating()) {
                timeout = Some(30); // next hover animation frame
            }
            let ev = self.ui.read_key(timeout, true);
            self.check_scheme();
            self.files_tick();
            let Some(ev) = ev else { continue };
            match ev {
                Event::Resize => continue,
                Event::Mouse(m) => {
                    self.msg_mut().text.clear();
                    self.handle_mouse(m);
                }
                Event::Key { name, ch } => {
                    self.msg_mut().text.clear();
                    let result = match self.tab {
                        Tab::Files => self.files_key(&name),
                        Tab::Help => crate::keyeditor::handle_key(self, &name),
                        Tab::Settings => crate::settings::handle_key(self, &name),
                    };
                    let _ = ch;
                    match result {
                        Handled::Leave => self.switch_to(Tab::Files),
                        Handled::NotUsed => {
                            if self.global_key(&name).as_deref() == Some("quit") && self.confirm_quit() {
                                return;
                            }
                        }
                        Handled::Used => {}
                    }
                }
            }
        }
    }

    fn handle_mouse(&mut self, m: Mouse) {
        if m.kind == MouseKind::Move {
            if m.y == 0 {
                // over the top bar: light up the tab under the mouse
                let tab = self.tab_spans.iter().find(|(s, e, _)| *s <= m.x && m.x < *e).map(|(_, _, t)| *t);
                self.ui.hover.set(tab.map(|t| format!("tab:{}", tab_key(t))));
                return;
            }
            match self.tab {
                Tab::Files => {
                    self.files_mouse(m);
                }
                Tab::Help => {
                    crate::keyeditor::handle_mouse(self, m);
                }
                Tab::Settings => {
                    crate::settings::handle_mouse(self, m);
                }
            }
            return;
        }
        if m.y == 0 && matches!(m.kind, MouseKind::Click | MouseKind::Double) {
            if let Some(t) = self.tab_spans.iter().find(|(s, e, _)| *s <= m.x && m.x < *e).map(|(_, _, t)| *t) {
                self.switch_to(t);
            }
            return;
        }
        let r = match self.tab {
            Tab::Files => self.files_mouse(m),
            Tab::Help => crate::keyeditor::handle_mouse(self, m),
            Tab::Settings => crate::settings::handle_mouse(self, m),
        };
        if r == Handled::Leave {
            self.switch_to(Tab::Files);
        }
    }

    fn check_scheme(&mut self) {
        let Some(w) = self.watcher.as_mut() else { return };
        if !w.changed() {
            return;
        }
        let seq = w.sequences();
        let desc = w.describe();
        let in_tmux = std::env::var("TMUX").is_ok_and(|v| !v.is_empty());
        self.ui.write_raw(&crate::caelestia::for_terminal(&seq, in_tmux));
        self.ui.clear(); // repaint every cell, for terminals that only recolour new text
        self.ui.invalidate_graphics();
        self.info(format!("caelestia: {desc} applied"));
    }

    fn global_key(&mut self, name: &str) -> Option<String> {
        let action = self.cfg.keymap.action(name).map(|s| s.to_string());
        match action.as_deref() {
            Some("next_tab") => self.cycle(1),
            Some("prev_tab") => self.cycle(-1),
            Some("help") => self.toggle(Tab::Help),
            Some("settings") => self.toggle(Tab::Settings),
            _ => {}
        }
        action
    }

    fn confirm_quit(&mut self) -> bool {
        let dirty: Vec<&str> = TABS.iter().filter(|(t, _, _)| self.dirty(*t)).map(|(_, l, _)| *l).collect();
        if dirty.is_empty() {
            return true;
        }
        crate::ui::repaint_behind(self);
        let lines = vec![
            format!("{} {} unsaved changes.", dirty.join(" and "), if dirty.len() == 1 { "has" } else { "have" }),
            "Quit anyway?   y = quit, any other key = stay".to_string(),
        ];
        self.ui.ask_choice("Unsaved changes", &lines, &["y", "Y"]).is_some()
    }

    // ---------- external programs ----------
    pub fn run_external(&mut self, argv: &[String]) {
        let cwd = self.pane().cwd.clone();
        self.ui.term.suspend();
        // a handler, not SIG_IGN: the program must still get Ctrl-C itself
        crate::term::CHILD_IN_FOREGROUND.store(true, std::sync::atomic::Ordering::SeqCst);
        let status = std::process::Command::new(&argv[0]).args(&argv[1..]).current_dir(&cwd).status();
        crate::term::CHILD_IN_FOREGROUND.store(false, std::sync::atomic::Ordering::SeqCst);
        self.ui.term.resume();
        if let Err(e) = status {
            self.error(format!("Failed to run {}: {}", argv[0], crate::util::strerror(&e)));
        }
        self.ui.clear();
        self.ui.invalidate_graphics();
        for i in 0..self.files.panes.len() {
            self.reload_keep_pane(i, true); // the program may have changed files in place
        }
    }

    pub fn edit(&mut self, path: &str) {
        let editor = std::env::var("VISUAL").ok().filter(|v| !v.is_empty()).or_else(|| std::env::var("EDITOR").ok().filter(|v| !v.is_empty())).unwrap_or_else(|| "vi".into());
        let mut argv: Vec<String> = editor.split_whitespace().map(|s| s.to_string()).collect();
        argv.push(path.to_string());
        self.run_external(&argv);
    }
}
