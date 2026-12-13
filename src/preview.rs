//! Preview pane contents: rich lines for files, folders and archives.

use std::fs;

use crate::archives::Archive;
use crate::fs::{human_size, Entry};
use crate::ui::Line;

fn l(text: impl Into<String>, role: &str) -> Line {
    vec![(text.into(), role.to_string())]
}

/// Folders, broken links and special files (text files go through rich_preview).
pub fn build_preview(e: &Entry, height: usize, show_hidden: bool) -> Vec<Line> {
    if e.broken() {
        return match fs::read_link(&e.path) {
            Ok(t) => vec![l(format!("broken link -> {}", t.display()), "broken")],
            Err(_) => vec![l("unreadable", "error")],
        };
    }
    if e.is_dir {
        return dir_preview(&e.path, height, show_hidden);
    }
    vec![l("(special file)", "dim")]
}

fn dir_preview(path: &str, height: usize, show_hidden: bool) -> Vec<Line> {
    let mut names: Vec<(String, bool)> = match fs::read_dir(path) {
        Ok(it) => it
            .flatten()
            .map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let is_dir = fs::metadata(e.path()).map(|m| m.is_dir()).unwrap_or(false);
                (name, is_dir)
            })
            .collect(),
        Err(err) => return vec![l(crate::util::strerror(&err), "error")],
    };
    if !show_hidden {
        names.retain(|(n, _)| !n.starts_with('.'));
    }
    if names.is_empty() {
        return vec![l("(empty)", "dim")];
    }
    names.sort_by_key(|(n, _)| n.to_lowercase());
    names.into_iter().take(height).map(|(n, d)| l(format!("{n}{}", if d { "/" } else { "" }), if d { "dir" } else { "text" })).collect()
}

/// A hex dump: offset, bytes in hex, then the printable characters.
pub fn hex_lines(data: &[u8], height: usize, width: usize) -> Vec<Line> {
    let mut out = Vec::new();
    let rows = height.min((data.len() + width - 1) / width);
    for row in 0..rows {
        let chunk = &data[row * width..((row + 1) * width).min(data.len())];
        let mut hexes: String = chunk.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
        if width > 8 && hexes.len() > 3 * 8 {
            hexes.insert(3 * 8, ' ');
        }
        let text: String = chunk.iter().map(|&b| if (32..127).contains(&b) { b as char } else { '·' }).collect();
        let pad = 3 * width + if width > 8 { 1 } else { 0 };
        out.push(vec![
            (format!("{:08x}  ", row * width), "dim".into()),
            (crate::util::ljust(&hexes, pad), "text".into()),
            (text, "syn_string".into()),
        ]);
    }
    out
}

/// Rows for a file's first bytes: hex for binary data, else text that is
/// highlighted (and rendered: Markdown, JSON, CSV) unless turned off.
pub fn rich_preview(data: &[u8], size: u64, name: &str, height: usize, highlight: bool, cols: usize, rendered: bool) -> Vec<Line> {
    if data[..data.len().min(8192)].contains(&0) {
        let width = if cols >= 78 { 16 } else { 8 };
        let mut out = vec![l(format!("binary file, {} · first {} bytes", human_size(size), data.len().min(height * width)), "dim")];
        out.extend(hex_lines(data, height.saturating_sub(1), width));
        return out;
    }
    let text = String::from_utf8_lossy(data).into_owned();
    if text.is_empty() {
        return vec![l("(empty file)", "dim")];
    }
    if highlight {
        let lines = crate::highlight::render(&text, name, height, cols, rendered);
        return if lines.is_empty() { vec![l("(empty file)", "dim")] } else { lines };
    }
    crate::util::splitlines(&text).iter().take(height).map(|s| l(crate::util::expand_tabs(s, 4), "text")).collect()
}

pub fn text_lines(text: &str, height: usize, role: &str) -> Vec<Line> {
    let out: Vec<Line> = crate::util::splitlines(text).iter().take(height).map(|s| l(crate::util::expand_tabs(s, 4), role)).collect();
    if out.is_empty() {
        vec![l("(no text)", "dim")]
    } else {
        out
    }
}

/// A summary of an archive, then its top-level contents.
pub fn archive_lines(a: &Archive, height: usize) -> Vec<Line> {
    let (count, total) = a.summary();
    let mut out = vec![
        l(format!("{} archive · {count} file{} · {} unpacked", a.kind, if count == 1 { "" } else { "s" }, human_size(total)), "dim"),
        l("", "text"),
    ];
    let mut top: Vec<(bool, String)> = a.children("").iter().map(|m| (m.is_dir, m.name.clone())).collect();
    top.sort_by(|x, y| (!x.0, x.1.to_lowercase()).cmp(&(!y.0, y.1.to_lowercase())));
    let room = height.saturating_sub(3);
    for (d, n) in top.iter().take(room) {
        out.push(l(if *d { format!("{n}/") } else { n.clone() }, if *d { "dir" } else { "text" }));
    }
    if top.len() > room && room > 0 {
        out.push(l(format!("… {} more", top.len() - room), "dim"));
    }
    out.push(l("Enter to look inside", "dim"));
    out
}
