//! Full-screen reader for text files, like `less`, with rendered/raw views.
//!
//! Keys: j/k ↑/↓ line · Space/f PgDn and b PgUp page · d/u half page · g/G
//! top/bottom · ←/→ (h/l) sideways when not wrapping · w wrap · r
//! rendered/raw (Markdown, JSON, CSV) · / search, n/N next/previous · e edit
//! · q/Esc back. The mouse wheel scrolls.

use std::collections::HashMap;
use std::sync::Arc;

use crate::app::App;
use crate::fs::Entry;
use crate::screen::A_REVERSE;
use crate::term::{Event, MouseKind};
use crate::ui::Line;

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_LINES: usize = 100_000;
/// A folder's tree in the reader: this deep, at most this many lines.
const TREE_DEPTH: usize = 8;
const TREE_LINES: usize = 20_000;
const READING_WIDTH: usize = 100; // rendered Markdown wraps at most this wide
const HIGHLIGHT_LIMIT: usize = 1024 * 1024; // bigger files are shown plain, to stay quick

fn plain_text(line: &Line) -> String {
    line.iter().map(|(t, _)| t.as_str()).collect()
}

/// Cut a rich line into rows of at most width characters.
fn wrap_rich(line: &Line, width: usize) -> Vec<Line> {
    let mut rows = Vec::new();
    let mut row: Line = Vec::new();
    let mut used = 0;
    for (text, role) in line {
        let mut chars: Vec<char> = text.chars().collect();
        while !chars.is_empty() {
            let mut room = width - used;
            if room == 0 {
                rows.push(std::mem::take(&mut row));
                used = 0;
                room = width;
            }
            let take = room.min(chars.len());
            row.push((chars[..take].iter().collect(), role.clone()));
            used += take;
            chars.drain(..take);
        }
    }
    rows.push(row);
    rows
}

/// Columns start..start+width of a rich line.
fn slice_rich(line: &Line, start: usize, width: usize) -> Line {
    let mut out = Vec::new();
    let mut pos = 0;
    for (text, role) in line {
        let n = text.chars().count();
        let end = pos + n;
        if end > start && pos < start + width {
            let a = start.saturating_sub(pos);
            let b = n.min(start + width - pos);
            out.push((text.chars().skip(a).take(b - a).collect(), role.clone()));
        }
        pos = end;
    }
    out
}

struct TextView {
    entry: Arc<Entry>,
    kind: Option<&'static str>,
    rendered: bool,
    top: usize,
    hoff: usize,
    query: String,
    message: String,
    cache: HashMap<(usize, bool, bool), Vec<Line>>,
    error: Option<String>,
    binary: bool,
    data: Vec<u8>,
    text: String,
    truncated: bool,
    wrap: bool,
    highlight: bool,
    /// a folder: its tree, shown instead of a file's text
    tree: Option<Vec<Line>>,
}

impl TextView {
    fn new(app: &mut App, entry: &Arc<Entry>) -> TextView {
        let kind = crate::highlight::rendered_kind(&entry.name);
        let mut tv = TextView {
            entry: entry.clone(),
            kind,
            rendered: app.files.rendered && kind.is_some(),
            top: 0,
            hoff: 0,
            query: String::new(),
            message: String::new(),
            cache: HashMap::new(),
            error: None,
            binary: false,
            data: Vec::new(),
            text: String::new(),
            truncated: false,
            wrap: false,
            highlight: app.cfg.highlight,
            tree: None,
        };
        tv.read(app);
        tv
    }

    fn read(&mut self, app: &mut App) {
        if self.entry.is_dir {
            self.tree = Some(crate::preview::tree_lines(&self.entry.path, TREE_DEPTH, TREE_LINES, app.pane().show_hidden));
            self.wrap = false;
            self.cache.clear();
            return;
        }
        let data = match app.local_copy(&self.entry) {
            Some(p) => {
                use std::io::Read;
                let mut buf = Vec::new();
                match std::fs::File::open(&p) {
                    Ok(f) => {
                        let _ = f.take(MAX_BYTES as u64 + 1).read_to_end(&mut buf);
                        buf
                    }
                    Err(e) => {
                        self.error = Some(crate::util::strerror(&e));
                        Vec::new()
                    }
                }
            }
            None => {
                self.error = Some("cannot read".into());
                Vec::new()
            }
        };
        self.truncated = data.len() > MAX_BYTES;
        let data = &data[..data.len().min(MAX_BYTES)];
        if data[..data.len().min(8192)].contains(&0) {
            self.binary = true;
            self.data = data[..data.len().min(1024 * 1024)].to_vec();
            self.text.clear();
        } else {
            self.binary = false;
            self.text = String::from_utf8_lossy(data).into_owned();
        }
        // prose reads best wrapped; code and data read best unwrapped
        self.wrap = self.kind.is_none() && !crate::highlight::is_code(&self.entry.name) && !self.binary;
        self.cache.clear();
    }

    fn rows(&mut self, width: usize) -> &Vec<Line> {
        let key = (width, self.rendered, self.wrap);
        if !self.cache.contains_key(&key) {
            let rows = self.build(width);
            self.cache.insert(key, rows);
        }
        &self.cache[&key]
    }

    fn build(&self, width: usize) -> Vec<Line> {
        if let Some(e) = &self.error {
            return vec![vec![(e.clone(), "error".into())]];
        }
        if let Some(t) = &self.tree {
            return t.clone();
        }
        if self.binary {
            return crate::preview::hex_lines(&self.data, MAX_LINES, if width >= 78 { 16 } else { 8 });
        }
        let lines: Vec<Line> = if self.text.len() > HIGHLIGHT_LIMIT || !self.highlight {
            self.text.split('\n').take(MAX_LINES).map(|l| vec![(crate::util::expand_tabs(l, 4), "text".to_string())]).collect()
        } else {
            let fit = if self.rendered && self.kind == Some("Markdown") { (width - 1).min(READING_WIDTH) } else { width - 1 };
            crate::highlight::render(&self.text, &self.entry.name, MAX_LINES, fit, self.rendered)
        };
        if self.wrap && !(self.rendered && matches!(self.kind, Some("Markdown") | Some("CSV") | Some("TSV"))) {
            return lines.iter().flat_map(|l| wrap_rich(l, 10.max(width - 1))).collect();
        }
        lines
    }

    fn longest(&mut self, width: usize) -> usize {
        self.rows(width).iter().map(|r| plain_text(r).chars().count()).max().unwrap_or(0)
    }

    fn draw(&mut self, app: &mut App) {
        app.ui.begin_frame();
        app.ui.erase();
        let (h, w) = app.ui.size();
        let (h, w) = (h as usize, w as usize);
        let body = h.saturating_sub(2).max(1);
        let nrows = self.rows(w).len();
        self.top = self.top.min(nrows.saturating_sub(body));
        if !self.wrap {
            let longest = self.longest(w);
            self.hoff = self.hoff.min((longest + 1).saturating_sub(w));
        }
        let mut mode = Vec::new();
        if let Some(k) = self.kind {
            mode.push(format!("{k} {}", if self.rendered { "rendered" } else { "raw" }));
        }
        if !(self.rendered && matches!(self.kind, Some("Markdown") | Some("CSV") | Some("TSV"))) {
            mode.push(if self.wrap { "wrap".into() } else { format!("col {}", self.hoff + 1) });
        }
        let end = nrows.min(self.top + body);
        let pct = if nrows <= body { 100 } else { end * 100 / nrows };
        let mut title = format!(" {}   {}   {}–{end} of {nrows} ({pct}%)", self.entry.name, mode.join(" · "), self.top + 1);
        if self.truncated {
            title += "  · first 8 MB";
        }
        app.ui.bar(0, &title, "header");
        let smart = self.query != self.query.to_lowercase();
        let needle = if smart { self.query.clone() } else { self.query.to_lowercase() };
        let (top, wrap, hoff) = (self.top, self.wrap, self.hoff);
        let rows: Vec<Line> = self.rows(w).iter().skip(top).take(body).cloned().collect();
        let mark = app.ui.style("marked").with(A_REVERSE);
        for (r, row) in rows.iter().enumerate() {
            let line = if wrap { row.clone() } else { slice_rich(row, hoff, w) };
            app.ui.put_row(1 + r as i32, 0, &line, w as i32);
            if !needle.is_empty() {
                let text = plain_text(&line);
                let hay: Vec<char> = if smart { text.chars().collect() } else { text.to_lowercase().chars().collect() };
                let nd: Vec<char> = needle.chars().collect();
                let tc: Vec<char> = text.chars().collect();
                let mut pos = 0;
                while pos + nd.len() <= hay.len() {
                    if hay[pos..pos + nd.len()] == nd[..] {
                        let s: String = tc[pos..(pos + nd.len()).min(tc.len())].iter().collect();
                        app.ui.put(1 + r as i32, pos as i32, &s, mark, None);
                        pos += nd.len();
                    } else {
                        pos += 1;
                    }
                }
            }
        }
        let render_hint = if self.kind.is_some() { "r rendered/raw  " } else { "" };
        let hints = format!(" ↑↓ scroll  Space/b page  g/G ends  w wrap  {render_hint}/ search  n/N next  e edit  q back");
        let status = if self.message.is_empty() { hints } else { self.message.clone() };
        app.ui.bar(h as i32 - 1, &status, "status");
        app.ui.refresh();
    }

    fn find(&mut self, step: i64, width: usize) {
        if self.query.is_empty() {
            return;
        }
        let smart = self.query != self.query.to_lowercase();
        let needle = if smart { self.query.clone() } else { self.query.to_lowercase() };
        let top = self.top;
        let rows = self.rows(width).clone();
        let n = rows.len() as i64;
        if n == 0 {
            return;
        }
        let start = top as i64 + step;
        for k in 0..n {
            let i = (start + k * step).rem_euclid(n) as usize;
            let text = plain_text(&rows[i]);
            let hay = if smart { text.clone() } else { text.to_lowercase() };
            if let Some(col) = hay.find(&needle) {
                if ((i < top) == (step > 0)) && k > 0 {
                    self.message = " search wrapped around".into();
                }
                self.top = i.saturating_sub(2);
                if !self.wrap {
                    let col = hay[..col].chars().count();
                    let nl = needle.chars().count();
                    if !(self.hoff <= col && col + nl < self.hoff + width) {
                        self.hoff = col.saturating_sub(width / 3);
                    }
                }
                return;
            }
        }
        self.message = format!(" not found: {}", self.query);
    }

    fn run(&mut self, app: &mut App) {
        app.ui.hide_graphics();
        loop {
            self.draw(app);
            let Some(ev) = app.ui.read_key(None, false) else { continue };
            let (h, w) = app.ui.size();
            let body = (h - 2).max(1) as usize;
            let w = w as usize;
            self.message.clear();
            let name = match ev {
                Event::Resize => continue,
                Event::Mouse(m) => {
                    match m.kind {
                        MouseKind::WheelUp => self.top = self.top.saturating_sub(3),
                        MouseKind::WheelDown => self.top += 3,
                        MouseKind::Back => break, // the mouse's back button closes the reader
                        _ => {}
                    }
                    continue;
                }
                Event::Key { name, .. } => name,
            };
            if matches!(name.as_str(), "q" | "esc" | "Q") || app.cfg.keymap.action(&name) == Some("quit") {
                break;
            }
            match name.as_str() {
                "j" | "down" | "enter" | "ctrl-e" => self.top += 1,
                "k" | "up" | "ctrl-y" => self.top = self.top.saturating_sub(1),
                "space" | "f" | "pgdn" | "ctrl-f" => self.top += body.saturating_sub(1),
                "b" | "pgup" | "ctrl-b" => self.top = self.top.saturating_sub(body.saturating_sub(1)),
                "d" | "ctrl-d" => self.top += body / 2,
                "u" | "ctrl-u" => self.top = self.top.saturating_sub(body / 2),
                "g" | "home" => self.top = 0,
                "G" | "end" => self.top = self.rows(w).len(),
                "right" | "l" if !self.wrap => self.hoff += 8,
                "left" | "h" if !self.wrap => self.hoff = self.hoff.saturating_sub(8),
                "w" => {
                    let top = self.top;
                    let rows = self.rows(w);
                    let first = rows.get(top.min(rows.len().saturating_sub(1))).map(plain_text).unwrap_or_default();
                    self.wrap = !self.wrap;
                    self.hoff = 0;
                    // after rewrapping, show the row that starts with the old top text
                    let key: String = first.chars().take(20).collect();
                    if let Some(i) = self.rows(w).iter().position(|r| !key.is_empty() && plain_text(r).starts_with(&key)) {
                        self.top = i;
                    }
                }
                "r" if self.kind.is_some() => {
                    self.rendered = !self.rendered;
                    self.top = 0;
                    self.message = format!(" {}: {}", self.kind.unwrap(), if self.rendered { "rendered" } else { "raw source" });
                }
                "/" => {
                    if let Some(q) = app.ui.prompt("/", &self.query) {
                        self.query = q;
                        self.find(1, w);
                    }
                }
                "n" => self.find(1, w),
                "N" => self.find(-1, w),
                "e" => {
                    if let Some(p) = app.local_copy(&self.entry) {
                        app.edit(&p);
                        self.read(app); // re-read what the editor saved
                    }
                }
                _ => {}
            }
        }
        app.ui.clear();
        app.ui.invalidate_graphics();
    }
}

pub fn view(app: &mut App, entry: &Arc<Entry>) {
    let mut tv = TextView::new(app, entry);
    tv.run(app);
}
