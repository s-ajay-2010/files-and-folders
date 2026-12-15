//! Preview pane contents: rich lines for files, folders and archives.

use std::fs;

use crate::archives::Archive;
use crate::fs::{human_size, Entry};
use crate::ui::Line;

fn l(text: impl Into<String>, role: &str) -> Line {
    vec![(text.into(), role.to_string())]
}

/// Folders, broken links and special files (text files go through rich_preview).
pub fn build_preview(e: &Entry, height: usize, show_hidden: bool, depth: usize) -> Vec<Line> {
    if e.broken() {
        return match fs::read_link(&e.path) {
            Ok(t) => vec![l(format!("broken link -> {}", t.display()), "broken")],
            Err(_) => vec![l("unreadable", "error")],
        };
    }
    if e.is_dir {
        return tree_lines(&e.path, depth, height, show_hidden);
    }
    vec![l("(special file)", "dim")]
}

/// A folder as a tree: folders first, then files, by name; lines like
/// `├── name`. depth 1 is a plain list. Stops at max_lines (with a note of
/// what is left). Links to folders and `.git` are shown, not entered.
pub fn tree_lines(path: &str, depth: usize, max_lines: usize, show_hidden: bool) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    if let Err(err) = fs::read_dir(path) {
        return vec![l(crate::util::strerror(&err), "error")];
    }
    walk(std::path::Path::new(path), "", depth.max(1), max_lines, show_hidden, &mut out);
    if out.is_empty() {
        return vec![l("(empty)", "dim")];
    }
    out
}

struct Kid {
    name: String,
    path: std::path::PathBuf,
    is_dir: bool,
    is_link: bool,
    exec: bool,
}

fn kids(dir: &std::path::Path, show_hidden: bool) -> Result<Vec<Kid>, String> {
    use std::os::unix::fs::PermissionsExt;
    let rd = fs::read_dir(dir).map_err(|e| crate::util::strerror(&e))?;
    let mut v: Vec<Kid> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !show_hidden && name.starts_with('.') {
                return None;
            }
            let ft = e.file_type().ok()?;
            let is_link = ft.is_symlink();
            let meta = if is_link { fs::metadata(e.path()).ok() } else { e.metadata().ok() };
            let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
            let exec = !is_dir && meta.as_ref().is_some_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
            Some(Kid { name, path: e.path(), is_dir, is_link, exec })
        })
        .collect();
    v.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(v)
}

fn walk(dir: &std::path::Path, prefix: &str, depth: usize, max_lines: usize, show_hidden: bool, out: &mut Vec<Line>) {
    let list = match kids(dir, show_hidden) {
        Ok(v) => v,
        Err(e) => {
            out.push(vec![(format!("{prefix}└── "), "border".into()), (format!("({e})"), "error".into())]);
            return;
        }
    };
    let n = list.len();
    for (i, k) in list.iter().enumerate() {
        if out.len() >= max_lines {
            let rest = n - i;
            if let Some(last) = out.last_mut() {
                // replace the last line with a note, so the box isn't overrun
                *last = vec![(prefix.to_string(), "border".into()), (format!("… {rest} more"), "dim".into())];
            }
            return;
        }
        let last = i + 1 == n;
        let branch = if depth == 1 && prefix.is_empty() { String::new() } else { format!("{prefix}{}", if last { "└── " } else { "├── " }) };
        let role = if k.is_link { "link" } else if k.is_dir { "dir" } else if k.exec { "exec" } else { "text" };
        let mut line: Line = Vec::new();
        if !branch.is_empty() {
            line.push((branch, "border".into()));
        }
        line.push((format!("{}{}", k.name, if k.is_dir { "/" } else { "" }), role.into()));
        out.push(line);
        if k.is_dir && depth > 1 && !k.is_link && k.name != ".git" {
            let child_prefix = format!("{prefix}{}", if last { "    " } else { "│   " });
            walk(&k.path, &child_prefix, depth - 1, max_lines, show_hidden, out);
        }
    }
}

/// A hex dump: offset, bytes in hex, then the printable characters.
pub fn hex_lines(data: &[u8], height: usize, width: usize) -> Vec<Line> {
    let mut out = Vec::new();
    let rows = height.min(data.len().div_ceil(width));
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
    top.sort_by_key(|x| (!x.0, x.1.to_lowercase()));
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
