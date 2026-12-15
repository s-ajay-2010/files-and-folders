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
}
