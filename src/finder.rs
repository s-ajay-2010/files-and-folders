//! The find popup: type to fuzzy-search file names below the current folder,
//! or press Tab to search inside files. Enter jumps there; Esc cancels.
//!
//! Names are indexed on a background thread and ranked as you type;
//! searching inside files runs on a thread too, a moment after you stop typing.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::app::App;
use crate::search::{grep, rank, GrepHit, Index};
use crate::term::{Event, Mouse, MouseKind};
use crate::ui::repaint_behind;
use crate::util::{basename, dirname, join, ljust};

const DEBOUNCE: f64 = 0.25;
const BIG_INDEX: usize = 50_000; // above this, ranking takes a while: wait for a pause in typing
const TYPING_PAUSE: f64 = 0.08;
const INDEXING_RERANK: f64 = 0.3; // while still indexing, re-rank at most this often


/// Search-inside-files results: the hits, how they were found, and for which query.
type HitsFor = (Vec<GrepHit>, &'static str, Option<String>);
struct Finder {
    root: String,
    mode: &'static str, // "name" or "grep"
    query: Vec<char>,
    pos: usize,
    cursor: usize,
    index: Index,
    results: Vec<(f64, String)>,
    matched: Option<Vec<String>>,
    ranked_for: Option<String>,
    ranked_count: usize,
    ranked_at: Instant,
    hits: Arc<Mutex<HitsFor>>,
    grep_for: Option<String>,
    grep_running: Arc<Mutex<bool>>,
    typed_at: Option<Instant>,
    result_box: (i32, i32, i32, usize, i32, usize),
}

impl Finder {
    fn query(&self) -> String {
        self.query.iter().collect()
    }

    fn refresh(&mut self, waker: crate::term::Waker, show_hidden: bool) {
        let q = self.query();
        if self.mode == "name" {
            let count = self.index.len();
            let now = Instant::now();
            if self.ranked_for.as_deref() != Some(&q) {
                if count > BIG_INDEX && self.typed_at.is_some_and(|t| now.duration_since(t).as_secs_f64() < TYPING_PAUSE) {
                    return; // keep typing smooth; rank once the user pauses
                }
            } else if count == self.ranked_count || (!self.index.is_done() && now.duration_since(self.ranked_at).as_secs_f64() < INDEXING_RERANK) {
                return; // nothing new, or new paths still arriving: not yet
            }
            let narrow = match (&self.ranked_for, &self.matched) {
                (Some(prev), Some(m)) if !prev.is_empty() && q.starts_with(prev.as_str()) && count == self.ranked_count => Some(m.clone()),
                _ => None,
            };
            let paths = self.index.paths.lock().unwrap().clone();
            let (results, matched) = rank(&q, &paths, narrow.as_deref(), 200);
            self.results = results;
            self.matched = matched;
            self.ranked_for = Some(q);
            self.ranked_count = count;
            self.ranked_at = now;
        } else {
            let waited = self.typed_at.is_none_or(|t| t.elapsed().as_secs_f64() > DEBOUNCE);
            if self.grep_for.as_deref() != Some(&q) && waited && !*self.grep_running.lock().unwrap() {
                self.grep_for = Some(q.clone());
                *self.grep_running.lock().unwrap() = true;
                let (root, hits, running) = (self.root.clone(), self.hits.clone(), self.grep_running.clone());
                std::thread::spawn(move || {
                    let (found, how) = grep(&root, &q, show_hidden, 500);
                    *hits.lock().unwrap() = (found, how, Some(q));
                    *running.lock().unwrap() = false;
                    waker.wake();
                });
            }
        }
    }

    fn busy(&self) -> bool {
        let q = self.query();
        if self.mode == "name" {
            return !self.index.is_done() || self.ranked_for.as_deref() != Some(&q) || self.index.len() != self.ranked_count;
        }
        *self.grep_running.lock().unwrap() || self.grep_for.as_deref() != Some(&q)
    }

    fn items(&self) -> Vec<String> {
        if self.mode == "name" {
            return self.results.iter().map(|(_, p)| p.clone()).collect();
        }
        let h = self.hits.lock().unwrap();
        h.0.iter().map(|g| format!("{}:{}: {}", g.path, g.line, g.text.trim())).collect()
    }

    fn choice(&self) -> Option<(String, Option<GrepHit>)> {
        if self.mode == "name" {
            let (_, rel) = self.results.get(self.cursor.min(self.results.len().saturating_sub(1)))?;
            return Some((join(&self.root, rel.trim_end_matches('/')), None));
        }
        let h = self.hits.lock().unwrap();
        let hit = h.0.get(self.cursor.min(h.0.len().saturating_sub(1)))?.clone();
        Some((join(&self.root, &hit.path), Some(hit)))
    }

    fn edit(&mut self, name: &str, ch: Option<char>) -> bool {
        let before = self.query.clone();
        match name {
            "backspace" => {
                if self.pos > 0 {
                    self.query.remove(self.pos - 1);
                    self.pos -= 1;
                }
            }
            "del" => {
                if self.pos < self.query.len() {
                    self.query.remove(self.pos);
                }
            }
            "left" => self.pos = self.pos.saturating_sub(1),
            "right" => self.pos = (self.pos + 1).min(self.query.len()),
            "home" | "ctrl-a" => self.pos = 0,
            "end" | "ctrl-e" => self.pos = self.query.len(),
            "ctrl-u" => {
                self.query.drain(..self.pos);
                self.pos = 0;
            }
            _ => match ch {
                Some(c) => {
                    self.query.insert(self.pos, c);
                    self.pos += 1;
                }
                None => return false,
            },
        }
        self.query != before
    }
}

fn draw(app: &mut App, f: &mut Finder) {
    repaint_behind(app); // sent together with the box below: no flashing
    let (h, w) = app.ui.size();
    let (bw, bh) = ((w - 4).min(110), 8.max(h - 4));
    let title = if f.mode == "name" { "find files" } else { "search inside files" };
    let (y, x, bh, bw) = app.ui.centered_box(bh, bw, title, "Tab: names/contents  ↑↓ move  Enter go  Esc cancel");
    let prompt = if f.mode == "name" { "name: " } else { "text: " };
    let text = app.ui.style("text");
    app.ui.put(y + 1, x + 2, &format!("{prompt}{}", f.query()), text, Some(bw - 4));
    let items = f.items();
    let status = if f.mode == "name" {
        let n = f.matched.as_ref().map(|m| m.len()).unwrap_or_else(|| f.index.len());
        let mut s = format!("{n} match(es)");
        if !f.index.is_done() {
            s += &format!(" · indexing {}…", f.index.len());
        }
        if f.index.truncated.load(std::sync::atomic::Ordering::Relaxed) {
            s += " · first 200k only";
        }
        s
    } else {
        let h = f.hits.lock().unwrap();
        let mut s = if f.busy() { "searching…".to_string() } else { format!("{} line(s)", h.0.len()) };
        if !h.1.is_empty() {
            s += &format!(" · {}", h.1);
        }
        s
    };
    let dim = app.ui.style("dim");
    app.ui.put(y + 2, x + 2, &format!("{status} · in {}", f.root), dim, Some(bw - 4));
    let rows = bh - 5;
    f.cursor = f.cursor.min(items.len().saturating_sub(1));
    let first = (f.cursor as i32 - rows + 1).max(0) as usize;
    f.result_box = (y + 3, x + 2, bw - 4, first, rows, items.len());
    for r in 0..rows.max(0) as usize {
        let i = first + r;
        let Some(item) = items.get(i) else { break };
        let role = if item.ends_with('/') { "dir" } else { "text" };
        let target = format!("finder:{i}");
        let st = if i == f.cursor { app.ui.painter.cursor(app.ui.style(role)) } else { app.ui.hover_style(&target, role, None) };
        app.ui.put(y + 3 + r as i32, x + 2, &ljust(item, (bw - 4).max(0) as usize), st, Some(bw - 4));
        if i != f.cursor {
            app.ui.hover_bar(&target, y + 3 + r as i32, x + 1);
        }
    }
    let cx = (x + 2 + prompt.chars().count() as i32 + f.pos as i32).min(x + bw - 2);
    app.ui.screen.cursor = Some((y + 1, cx));
    app.ui.refresh();
}

/// Hover lights a result, a click selects it, a double-click (or a click on
/// the selected one) opens it: true to open.
fn mouse(app: &mut App, f: &mut Finder, m: Mouse) -> bool {
    let (top, left, width, first, rows, count) = f.result_box;
    let i = first as i32 + m.y - top;
    let over = top <= m.y && m.y < top + rows && left <= m.x && m.x < left + width && i >= 0 && (i as usize) < count;
    match m.kind {
        MouseKind::Move => app.ui.hover.set(if over { Some(format!("finder:{i}")) } else { None }),
        MouseKind::WheelUp => f.cursor = f.cursor.saturating_sub(3),
        MouseKind::WheelDown => f.cursor += 3,
        MouseKind::Click | MouseKind::Double if over => {
            let again = i as usize == f.cursor;
            f.cursor = i as usize;
            return m.kind == MouseKind::Double || again;
        }
        _ => {}
    }
    false
}

fn run(app: &mut App, f: &mut Finder) -> Option<(String, Option<GrepHit>)> {
    app.ui.hover.reset();
    app.ui.hide_graphics();
    let waker = app.ui.waker();
    let show_hidden = app.pane().show_hidden;
    let result = loop {
        f.refresh(waker, show_hidden);
        let busy0 = f.busy();
        draw(app, f);
        let busy = busy0 || f.busy();
        let wait = if app.ui.hover.animating() { Some(30) } else if busy { Some(100) } else { None };
        let Some(ev) = app.ui.read_key(wait, true) else { continue };
        match ev {
            Event::Resize => {}
            Event::Mouse(m) => {
                if m.kind == MouseKind::Back {
                    break None;
                }
                if mouse(app, f, m) {
                    break f.choice();
                }
            }
            Event::Key { name, ch } => match name.as_str() {
                "esc" => break None,
                "enter" => break f.choice(),
                "tab" => {
                    f.mode = if f.mode == "name" { "grep" } else { "name" };
                    f.cursor = 0;
                    f.typed_at = None;
                }
                "down" | "ctrl-n" => f.cursor += 1,
                "up" | "ctrl-p" => f.cursor = f.cursor.saturating_sub(1),
                "pgdn" => f.cursor += 10,
                "pgup" => f.cursor = f.cursor.saturating_sub(10),
                _ => {
                    if f.edit(&name, ch) {
                        f.cursor = 0;
                        f.typed_at = Some(Instant::now());
                    }
                }
            },
        }
    };
    app.ui.screen.cursor = None;
    f.index.stop();
    app.ui.hover.reset();
    result
}

pub fn find(app: &mut App, mode: &'static str) {
    if app.pane().loc().is_some() {
        app.files_error("Search works in real folders, not inside archives");
        return;
    }
    let root = app.pane().cwd.clone();
    let mut f = Finder {
        index: Index::start(&root, app.pane().show_hidden, Some(app.ui.waker())),
        root,
        mode,
        query: Vec::new(),
        pos: 0,
        cursor: 0,
        results: Vec::new(),
        matched: None,
        ranked_for: None,
        ranked_count: usize::MAX,
        ranked_at: Instant::now(),
        hits: Arc::new(Mutex::new((Vec::new(), "", None))),
        grep_for: None,
        grep_running: Arc::default(),
        typed_at: None,
        result_box: (0, 0, 0, 0, 0, 0),
    };
    let picked = run(app, &mut f);
    app.ui.invalidate_graphics();
    let Some((path, hit)) = picked else { return };
    let name = basename(&path);
    if app.chdir(&dirname(&path), Some(name.clone()), true) {
        match hit {
            Some(h) => {
                let snippet: String = h.text.trim().chars().take(120).collect();
                app.files_info(format!("{name}, line {}: {snippet}", h.line));
            }
            None => {
                let parent = dirname(&dirname(&path));
                let base = if parent.is_empty() { "/".to_string() } else { parent };
                app.files_info(format!("Found {}", crate::util::relpath(&path, &base)));
            }
        }
    }
}
