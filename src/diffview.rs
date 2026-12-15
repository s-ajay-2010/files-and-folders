//! Two files side by side, with their differences: removed lines on the left,
//! added lines on the right, changed lines paired up (and the changed part
//! of each highlighted).

use similar::{DiffOp, TextDiff};

use crate::app::App;
use crate::screen::{A_BOLD, A_REVERSE};
use crate::term::{Event, MouseKind};

/// Bigger files are refused (a diff of them wouldn't be readable anyway).
const MAX_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Same,
    Removed,
    Added,
    Changed,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub left: Option<(usize, String)>, // line number (from 1), text
    pub right: Option<(usize, String)>,
    pub kind: Kind,
}

pub struct Diff {
    pub rows: Vec<Row>,
    /// row index where each run of changes starts (for n / N)
    pub changes: Vec<usize>,
    pub added: usize,
    pub removed: usize,
}

fn clean(line: &str) -> String {
    crate::util::expand_tabs(line.trim_end_matches(['\n', '\r']), 4)
}

/// Line-by-line differences between two texts.
pub fn diff(a: &str, b: &str) -> Diff {
    let td = TextDiff::from_lines(a, b);
    let old: Vec<&str> = td.old_slices().to_vec();
    let new: Vec<&str> = td.new_slices().to_vec();
    let mut rows = Vec::new();
    let mut changes = Vec::new();
    let (mut added, mut removed) = (0, 0);
    for op in td.ops() {
        match *op {
            DiffOp::Equal { old_index, new_index, len } => {
                for k in 0..len {
                    rows.push(Row {
                        left: Some((old_index + k + 1, clean(old[old_index + k]))),
                        right: Some((new_index + k + 1, clean(new[new_index + k]))),
                        kind: Kind::Same,
                    });
                }
            }
            DiffOp::Delete { old_index, old_len, .. } => {
                changes.push(rows.len());
                removed += old_len;
                for k in 0..old_len {
                    rows.push(Row { left: Some((old_index + k + 1, clean(old[old_index + k]))), right: None, kind: Kind::Removed });
                }
            }
            DiffOp::Insert { new_index, new_len, .. } => {
                changes.push(rows.len());
                added += new_len;
                for k in 0..new_len {
                    rows.push(Row { left: None, right: Some((new_index + k + 1, clean(new[new_index + k]))), kind: Kind::Added });
                }
            }
            DiffOp::Replace { old_index, old_len, new_index, new_len } => {
                changes.push(rows.len());
                removed += old_len;
                added += new_len;
                for k in 0..old_len.max(new_len) {
                    let left = (k < old_len).then(|| (old_index + k + 1, clean(old[old_index + k])));
                    let right = (k < new_len).then(|| (new_index + k + 1, clean(new[new_index + k])));
                    let kind = match (&left, &right) {
                        (Some(_), Some(_)) => Kind::Changed,
                        (Some(_), None) => Kind::Removed,
                        _ => Kind::Added,
                    };
                    rows.push(Row { left, right, kind });
                }
            }
        }
    }
    // merge runs that touch (a delete right before an insert is one change)
    changes.dedup_by(|b, a| {
        let mut i = *a;
        while i < rows.len() && rows[i].kind != Kind::Same {
            i += 1;
        }
        *b <= i
    });
    Diff { rows, changes, added, removed }
}

/// The part of a and b that differs: (start, end_in_a, end_in_b) in chars,
/// after the common prefix and suffix.
pub fn changed_span(a: &str, b: &str) -> (usize, usize, usize) {
    let (ac, bc): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut s = 0;
    while s < ac.len() && s < bc.len() && ac[s] == bc[s] {
        s += 1;
    }
    let (mut ea, mut eb) = (ac.len(), bc.len());
    while ea > s && eb > s && ac[ea - 1] == bc[eb - 1] {
        ea -= 1;
        eb -= 1;
    }
    (s, ea, eb)
}

fn read(path: &str) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| crate::util::strerror(&e))?;
    if meta.len() > MAX_BYTES {
        return Err(format!("{} is too big to compare (over 8 MB)", crate::util::basename(path)));
    }
    let data = std::fs::read(path).map_err(|e| crate::util::strerror(&e))?;
    if data[..data.len().min(8192)].contains(&0) {
        return Err("binary".into());
    }
    Ok(String::from_utf8_lossy(&data).into_owned())
}

struct View {
    names: (String, String),
    d: Diff,
    top: usize,
    hoff: usize,
    message: String,
}

impl View {
    fn draw(&mut self, app: &mut App) {
        app.ui.begin_frame();
        app.ui.erase();
        let (h, w) = app.ui.size();
        let body = (h - 2).max(1) as usize;
        let n = self.d.rows.len();
        self.top = self.top.min(n.saturating_sub(body));
        let end = n.min(self.top + body);
        let title = format!(
            " {} ⇄ {}   +{} −{} in {} change(s)   {}–{end} of {n}",
            self.names.0,
            self.names.1,
            self.d.added,
            self.d.removed,
            self.d.changes.len(),
            self.top + 1
        );
        app.ui.bar(0, &title, "header");
        let biggest = self.d.rows.iter().flat_map(|r| [r.left.as_ref().map(|x| x.0), r.right.as_ref().map(|x| x.0)]).flatten().max().unwrap_or(1);
        let digits = biggest.to_string().len();
        let half = ((w - 1) / 2).max(1);
        let text_w = (half - digits as i32 - 2).max(1) as usize;
        let border = app.ui.style("border");
        let dim = app.ui.style("dim");
        for (i, row) in self.d.rows[self.top..end].iter().enumerate() {
            let y = 1 + i as i32;
            app.ui.put(y, half, "│", border, None);
            let span = match (&row.left, &row.right) {
                (Some(l), Some(r)) if row.kind == Kind::Changed => Some(changed_span(&l.1, &r.1)),
                _ => None,
            };
            for (side, cell) in [(0, &row.left), (1, &row.right)] {
                let x0 = if side == 0 { 0 } else { half + 1 };
                let Some((num, text)) = cell else {
                    let fill = "╱".repeat((half - 1).max(0) as usize);
                    app.ui.put(y, x0, &fill, dim, Some(half));
                    continue;
                };
                let role = match (row.kind, side) {
                    (Kind::Same, _) => "text",
                    (Kind::Removed, _) | (Kind::Changed, 0) => "broken",
                    _ => "git_new",
                };
                let mark = match (row.kind, side) {
                    (Kind::Same, _) => " ",
                    (_, 0) => "-",
                    _ => "+",
                };
                app.ui.put(y, x0, &format!("{num:>digits$}"), dim, None);
                let st = app.ui.style(role);
                app.ui.put(y, x0 + digits as i32, mark, st.with(A_BOLD), None);
                let shown: String = text.chars().skip(self.hoff).take(text_w).collect();
                let tx = x0 + digits as i32 + 2;
                app.ui.put(y, tx, &shown, st, Some(text_w as i32));
                // the part of a changed line that differs from its partner
                if let Some((s, ea, eb)) = span {
                    let e = if side == 0 { ea } else { eb };
                    let (a, b) = (s.max(self.hoff), e.min(self.hoff + text_w));
                    if a < b {
                        let part: String = text.chars().skip(a).take(b - a).collect();
                        app.ui.put(y, tx + (a - self.hoff) as i32, &part, st.with(A_REVERSE), None);
                    }
                }
            }
        }
        let hints = " ↑↓ scroll  Space/b page  g/G ends  n/N next/previous change  ←/→ sideways  q back";
        let status = if self.message.is_empty() { hints.to_string() } else { self.message.clone() };
        app.ui.bar(h - 1, &status, "status");
        app.ui.refresh();
    }

    fn jump(&mut self, forward: bool) {
        let ch = &self.d.changes;
        let here = self.top + 2; // changes are shown with two lines of context above
        let target = if forward { ch.iter().find(|&&c| c > here) } else { ch.iter().rev().find(|&&c| c < here) };
        match target {
            Some(&c) => self.top = c.saturating_sub(2),
            None => self.message = format!(" no {} change", if forward { "next" } else { "previous" }),
        }
    }

    fn run(&mut self, app: &mut App) {
        app.ui.hide_graphics();
        if let Some(&first) = self.d.changes.first() {
            self.top = first.saturating_sub(2);
        }
        loop {
            self.draw(app);
            let Some(ev) = app.ui.read_key(None, false) else { continue };
            let (h, _) = app.ui.size();
            let body = (h - 2).max(1) as usize;
            self.message.clear();
            let name = match ev {
                Event::Resize => continue,
                Event::Mouse(m) => {
                    match m.kind {
                        MouseKind::WheelUp => self.top = self.top.saturating_sub(3),
                        MouseKind::WheelDown => self.top += 3,
                        MouseKind::Back => break,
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
                "j" | "down" | "enter" => self.top += 1,
                "k" | "up" => self.top = self.top.saturating_sub(1),
                "space" | "f" | "pgdn" | "ctrl-f" => self.top += body.saturating_sub(1),
                "b" | "pgup" | "ctrl-b" => self.top = self.top.saturating_sub(body.saturating_sub(1)),
                "d" | "ctrl-d" => self.top += body / 2,
                "u" | "ctrl-u" => self.top = self.top.saturating_sub(body / 2),
                "g" | "home" => self.top = 0,
                "G" | "end" => self.top = self.d.rows.len(),
                "n" => self.jump(true),
                "N" => self.jump(false),
                "right" | "l" => self.hoff += 8,
                "left" | "h" => self.hoff = self.hoff.saturating_sub(8),
                _ => {}
            }
        }
        app.ui.clear();
        app.ui.invalidate_graphics();
    }
}

/// Compare two files (paths on disk; names for the title).
pub fn compare(app: &mut App, a: (&str, &str), b: (&str, &str)) {
    let (ta, tb) = match (read(a.0), read(b.0)) {
        (Ok(x), Ok(y)) => (x, y),
        (Err(e), _) | (_, Err(e)) if e == "binary" => {
            let same = std::fs::read(a.0).ok() == std::fs::read(b.0).ok();
            app.files_info(format!("{} and {} are binary files and {}", a.1, b.1, if same { "identical" } else { "differ" }));
            return;
        }
        (Err(e), _) | (_, Err(e)) => {
            app.files_error(format!("Can't compare: {e}"));
            return;
        }
    };
    if ta == tb {
        app.files_info(format!("{} and {} are identical", a.1, b.1));
        return;
    }
    let mut v = View { names: (a.1.to_string(), b.1.to_string()), d: diff(&ta, &tb), top: 0, hoff: 0, message: String::new() };
    v.run(app);
}

// ---------------------------------------------------------------------------
// folders
// ---------------------------------------------------------------------------

/// How one path differs between two folders.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    OnlyLeft,
    OnlyRight,
    Differs,
    KindDiffers, // a folder on one side, a file on the other
    Same,
}

/// Folders compared at most this many entries per side.
const MAX_ENTRIES: usize = 50_000;
/// Bigger files are compared by size only.
const MAX_READ: u64 = 256 * 1024 * 1024;

/// rel path -> (is_dir, size); folders only on one side aren't entered.
fn walk(root: &std::path::Path) -> Result<std::collections::BTreeMap<String, (bool, u64)>, String> {
    let mut out = std::collections::BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let rd = std::fs::read_dir(&dir).map_err(|e| format!("{}: {}", dir.display(), crate::util::strerror(&e)))?;
        for e in rd.flatten() {
            let Ok(meta) = std::fs::symlink_metadata(e.path()) else { continue };
            let rel = e.path().strip_prefix(root).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let is_dir = meta.is_dir();
            if is_dir && e.file_name() == ".git" {
                continue;
            }
            out.insert(rel, (is_dir, meta.len()));
            if out.len() > MAX_ENTRIES {
                return Err(format!("{} has more than {MAX_ENTRIES} entries", root.display()));
            }
            if is_dir {
                stack.push(e.path());
            }
        }
    }
    Ok(out)
}

fn same_content(a: &std::path::Path, b: &std::path::Path, size: u64) -> bool {
    use std::io::Read;
    if size > MAX_READ {
        return true; // same size; not read
    }
    let (Ok(mut fa), Ok(mut fb)) = (std::fs::File::open(a), std::fs::File::open(b)) else { return false };
    let (mut ba, mut bb) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let na = fa.read(&mut ba).unwrap_or(0);
        let mut nb = 0;
        while nb < na {
            match fb.read(&mut bb[nb..na]) {
                Ok(0) | Err(_) => return false,
                Ok(n) => nb += n,
            }
        }
        if na == 0 {
            return fb.read(&mut bb[..1]).map(|n| n == 0).unwrap_or(false);
        }
        if ba[..na] != bb[..na] {
            return false;
        }
    }
}

/// Every path in either folder with how it differs, sorted by path. Inside a
/// folder that exists on one side only, nothing more is listed.
pub fn compare_trees(a: &std::path::Path, b: &std::path::Path) -> Result<Vec<(String, State)>, String> {
    let (la, lb) = (walk(a)?, walk(b)?);
    let mut keys: Vec<&String> = la.keys().chain(lb.keys()).collect();
    keys.sort();
    keys.dedup();
    let mut out: Vec<(String, State)> = Vec::new();
    let mut skip: Option<String> = None; // a one-sided folder: its contents are implied
    for k in keys {
        if let Some(prefix) = &skip {
            if k.starts_with(prefix.as_str()) {
                continue;
            }
            skip = None;
        }
        let state = match (la.get(k), lb.get(k)) {
            (Some(&(da, _)), None) => {
                if da {
                    skip = Some(format!("{k}/"));
                }
                State::OnlyLeft
            }
            (None, Some(&(db, _))) => {
                if db {
                    skip = Some(format!("{k}/"));
                }
                State::OnlyRight
            }
            (Some(&(da, sa)), Some(&(db, sb))) => {
                if da != db {
                    skip = Some(format!("{k}/")); // what's inside the folder side is implied
                    State::KindDiffers
                } else if da {
                    continue; // folders on both sides: their contents speak
                } else if sa != sb || !same_content(&a.join(k), &b.join(k), sa) {
                    State::Differs
                } else {
                    State::Same
                }
            }
            (None, None) => continue,
        };
        let shown = if la.get(k).or(lb.get(k)).is_some_and(|x| x.0) { format!("{k}/") } else { k.clone() };
        out.push((shown, state));
    }
    Ok(out)
}

struct FolderView {
    left: std::path::PathBuf,
    right: std::path::PathBuf,
    names: (String, String),
    rows: Vec<(String, State)>,
    show_same: bool,
    index: usize,
    top: usize,
    message: String,
}

impl FolderView {
    fn visible(&self) -> Vec<usize> {
        (0..self.rows.len()).filter(|&i| self.show_same || self.rows[i].1 != State::Same).collect()
    }

    fn draw(&mut self, app: &mut App) {
        app.ui.begin_frame();
        app.ui.erase();
        let (h, w) = app.ui.size();
        let count = |s: State| self.rows.iter().filter(|r| r.1 == s).count();
        let title = format!(
            " {} ⇄ {}   {} only left · {} only right · {} differ · {} same",
            self.names.0,
            self.names.1,
            count(State::OnlyLeft),
            count(State::OnlyRight),
            count(State::Differs) + count(State::KindDiffers),
            count(State::Same)
        );
        app.ui.bar(0, &title, "header");
        let vis = self.visible();
        let body = (h - 2).max(1) as usize;
        if vis.is_empty() {
            let dim = app.ui.style("dim");
            app.ui.put(2, 2, "No differences (s shows the identical files)", dim, None);
        }
        self.index = self.index.min(vis.len().saturating_sub(1));
        if self.index < self.top {
            self.top = self.index;
        } else if self.index >= self.top + body {
            self.top = self.index + 1 - body;
        }
        for (row, &i) in vis.iter().skip(self.top).take(body).enumerate() {
            let (path, state) = &self.rows[i];
            let (mark, what, role) = match state {
                State::OnlyLeft => ("<", "only on the left", "broken"),
                State::OnlyRight => (">", "only on the right", "git_new"),
                State::Differs => ("≠", "differs", "git_modified"),
                State::KindDiffers => ("≠", "folder on one side, file on the other", "git_modified"),
                State::Same => ("=", "same", "dim"),
            };
            let mut st = app.ui.style(role);
            if self.top + row == self.index {
                st = app.ui.painter.cursor(st);
            }
            let line = format!(" {mark}  {path}");
            let y = 1 + row as i32;
            app.ui.put(y, 0, &crate::util::ljust(&line, w as usize), st, Some(w));
            let dim = app.ui.style("dim");
            let wx = (w - what.chars().count() as i32 - 2).max(line.chars().count() as i32 + 2);
            if wx < w {
                app.ui.put(y, wx, what, dim, None);
            }
        }
        let hints = " ↑↓ move   Enter compare the two files   s show identical files   q back";
        let status = if self.message.is_empty() { hints.to_string() } else { self.message.clone() };
        app.ui.bar(h - 1, &status, "status");
        app.ui.refresh();
    }

    fn run(&mut self, app: &mut App) {
        app.ui.hide_graphics();
        loop {
            self.draw(app);
            let Some(ev) = app.ui.read_key(None, false) else { continue };
            let (h, _) = app.ui.size();
            let body = (h - 2).max(1) as usize;
            self.message.clear();
            let n = self.visible().len();
            let name = match ev {
                Event::Resize => continue,
                Event::Mouse(m) => {
                    match m.kind {
                        MouseKind::WheelUp => self.index = self.index.saturating_sub(3),
                        MouseKind::WheelDown => self.index += 3,
                        MouseKind::Back => break,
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
                "j" | "down" => self.index = (self.index + 1).min(n.saturating_sub(1)),
                "k" | "up" => self.index = self.index.saturating_sub(1),
                "space" | "pgdn" | "ctrl-f" => self.index = (self.index + body).min(n.saturating_sub(1)),
                "b" | "pgup" | "ctrl-b" => self.index = self.index.saturating_sub(body),
                "g" | "home" => self.index = 0,
                "G" | "end" => self.index = n.saturating_sub(1),
                "s" => {
                    let current = self.visible().get(self.index).copied();
                    self.show_same = !self.show_same;
                    self.index = current.and_then(|c| self.visible().iter().position(|&i| i == c)).unwrap_or(0);
                }
                "enter" | "l" | "right" => {
                    let Some(&i) = self.visible().get(self.index) else { continue };
                    let (rel, state) = self.rows[i].clone();
                    if state == State::Differs || state == State::Same {
                        let (pa, pb) = (self.left.join(&rel), self.right.join(&rel));
                        let (na, nb) = (format!("{}/{rel}", self.names.0), format!("{}/{rel}", self.names.1));
                        compare(app, (&pa.to_string_lossy(), &na), (&pb.to_string_lossy(), &nb));
                        // "identical" / "binary" come back as the Files message
                        let note = std::mem::take(&mut app.files.msg.text);
                        self.message = if note.is_empty() { String::new() } else { format!(" {note}") };
                        app.ui.clear();
                    } else {
                        self.message = " only files on both sides can be compared".into();
                    }
                }
                _ => {}
            }
        }
        app.ui.clear();
        app.ui.invalidate_graphics();
    }
}

/// Compare two folders (their contents, recursively).
pub fn compare_folders(app: &mut App, a: (&str, &str), b: (&str, &str)) {
    let (pa, pb) = (std::path::PathBuf::from(a.0), std::path::PathBuf::from(b.0));
    let rows = match compare_trees(&pa, &pb) {
        Ok(r) => r,
        Err(e) => {
            app.files_error(format!("Can't compare: {e}"));
            return;
        }
    };
    if rows.iter().all(|r| r.1 == State::Same) {
        app.files_info(format!("{} and {} have the same contents ({} files)", a.1, b.1, rows.len()));
        return;
    }
    let mut v = FolderView { left: pa, right: pb, names: (a.1.to_string(), b.1.to_string()), rows, show_same: false, index: 0, top: 0, message: String::new() };
    v.run(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_changes_and_counts() {
        let d = diff("a\nb\nc\nd\n", "a\nB\nc\nd\ne\n");
        let kinds: Vec<Kind> = d.rows.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, vec![Kind::Same, Kind::Changed, Kind::Same, Kind::Same, Kind::Added]);
        assert_eq!((d.added, d.removed), (2, 1));
        assert_eq!(d.changes, vec![1, 4]);
        assert_eq!(d.rows[4].right.as_ref().unwrap(), &(5, "e".to_string()));
        assert!(d.rows[4].left.is_none());
    }

    #[test]
    fn changed_part_of_a_line() {
        assert_eq!(changed_span("let x = 1;", "let x = 42;"), (8, 9, 10));
        assert_eq!(changed_span("same", "same"), (4, 4, 4));
    }

    #[test]
    fn folders_differences() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let w = |d: &tempfile::TempDir, p: &str, t: &str| {
            let f = d.path().join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, t).unwrap();
        };
        w(&a, "same.txt", "x");
        w(&b, "same.txt", "x");
        w(&a, "edit.txt", "one");
        w(&b, "edit.txt", "two"); // same size, different bytes
        w(&a, "old/a.txt", "1");
        w(&a, "old/b.txt", "2");
        w(&b, "new.txt", "n");
        w(&a, "sub/deep.txt", "d");
        w(&b, "sub/deep.txt", "dd");
        w(&a, ".git/HEAD", "ignored");
        w(&a, "kind", "file");
        w(&b, "kind/inside.txt", "i"); // not listed: implied by the kind difference
        let rows = compare_trees(a.path(), b.path()).unwrap();
        let got: Vec<(&str, State)> = rows.iter().map(|(p, s)| (p.as_str(), *s)).collect();
        assert_eq!(
            got,
            vec![
                ("edit.txt", State::Differs),
                ("kind", State::KindDiffers), // a file on the left, a folder (with a file) on the right
                ("new.txt", State::OnlyRight),
                ("old/", State::OnlyLeft), // its files aren't listed one by one
                ("same.txt", State::Same),
                ("sub/deep.txt", State::Differs),
            ]
        );
    }
}
