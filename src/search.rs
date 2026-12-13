//! Finding files: a background index of names, fuzzy matching, and searching
//! inside files (ripgrep when installed, built-in otherwise).

use std::fs;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const SKIP_DIRS: &[&str] = &[".git", ".hg", ".svn", "node_modules", "__pycache__", ".venv", "venv", ".cache", ".mypy_cache",
    ".pytest_cache", ".tox", "target", "build", "dist"];
pub const MAX_ENTRIES: usize = 200_000;
const GREP_FILE_LIMIT: u64 = 5 * 1024 * 1024;

/// Relative paths under root, collected on a thread. Folders end in '/'.
pub struct Index {
    pub paths: Arc<Mutex<Vec<String>>>,
    pub done: Arc<AtomicBool>,
    pub truncated: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl Index {
    pub fn start(root: &str, show_hidden: bool, waker: Option<crate::term::Waker>) -> Index {
        let idx = Index {
            paths: Arc::default(),
            done: Arc::default(),
            truncated: Arc::default(),
            stop: Arc::default(),
        };
        let (paths, done, truncated, stop) = (idx.paths.clone(), idx.done.clone(), idx.truncated.clone(), idx.stop.clone());
        let root = root.to_string();
        std::thread::spawn(move || {
            let mut queue = std::collections::VecDeque::from([String::new()]);
            // breadth first by folder, like os.walk's top-down order per level
            let mut stack = vec![String::new()];
            queue.clear();
            while let Some(rel) = stack.pop() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let dir = if rel.is_empty() { root.clone() } else { format!("{root}/{rel}") };
                let Ok(it) = fs::read_dir(&dir) else { continue };
                let mut dirs = Vec::new();
                let mut files = Vec::new();
                for e in it.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if !show_hidden && name.starts_with('.') {
                        continue;
                    }
                    let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                    if is_dir {
                        if !SKIP_DIRS.contains(&name.as_str()) {
                            dirs.push(name);
                        }
                    } else {
                        files.push(name);
                    }
                }
                dirs.sort();
                files.sort();
                let prefix = if rel.is_empty() { String::new() } else { format!("{rel}/") };
                let mut batch: Vec<String> = dirs.iter().map(|d| format!("{prefix}{d}/")).collect();
                batch.extend(files.iter().map(|f| format!("{prefix}{f}")));
                let full = {
                    let mut p = paths.lock().unwrap();
                    p.extend(batch);
                    p.len() >= MAX_ENTRIES
                };
                if full {
                    truncated.store(true, Ordering::Relaxed);
                    break;
                }
                for d in dirs.into_iter().rev() {
                    stack.push(format!("{prefix}{d}"));
                }
            }
            done.store(true, Ordering::Relaxed);
            if let Some(w) = waker {
                w.wake();
            }
        });
        idx
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn len(&self) -> usize {
        self.paths.lock().unwrap().len()
    }

    pub fn is_done(&self) -> bool {
        self.done.load(Ordering::Relaxed)
    }
}

// ---------------------------------------------------------------------------
// fuzzy matching
// ---------------------------------------------------------------------------

fn is_sep(c: u8) -> bool {
    matches!(c, b'/' | b'_' | b'-' | b'.' | b' ')
}

fn find_from(p: &[u8], from: usize, c: u8) -> Option<usize> {
    p.get(from..)?.iter().position(|&b| b == c).map(|i| i + from)
}

/// Higher is better; None if query's letters don't all appear in order.
/// Rewards matches in the file name, at the start of words, and in runs.
pub fn score(q: &[u8], path: &str, p: &[u8]) -> Option<f64> {
    if q.is_empty() {
        return Some(0.0);
    }
    let mut end = p.len();
    while end > 0 && p[end - 1] == b'/' {
        end -= 1;
    }
    let name_start = p[..end].iter().rposition(|&b| b == b'/').map(|i| i + 1).unwrap_or(0);
    let mut best: Option<f64> = None;
    let mut tries = 0;
    let mut start = find_from(p, 0, q[0]);
    while let Some(i) = start {
        if tries >= 8 {
            break;
        }
        tries += 1;
        let mut total = 1.0;
        if i == 0 || is_sep(p[i - 1]) {
            total += 3.0; // start of a word
        }
        if i >= name_start {
            total += 2.0; // in the file name, not a folder
        }
        let (mut prev, mut pos) = (i, i + 1);
        let mut full = true;
        for &c in &q[1..] {
            match find_from(p, pos, c) {
                None => {
                    full = false;
                    break;
                }
                Some(g) => {
                    let mut bonus = 1.0;
                    if is_sep(p[g - 1]) {
                        bonus += 3.0;
                    }
                    if g >= name_start {
                        bonus += 2.0;
                    }
                    if g == prev + 1 {
                        bonus += 4.0; // consecutive letters
                    }
                    total += bonus;
                    prev = g;
                    pos = g + 1;
                }
            }
        }
        if !full {
            break; // no full match from here, so none from any later start either
        }
        if best.map_or(true, |b| total > b) {
            best = Some(total);
        }
        start = find_from(p, i + 1, q[0]);
    }
    best.map(|b| b - path.chars().count() as f64 * 0.01) // prefer shorter paths when tied
}

fn subsequence(q: &[u8], p: &[u8]) -> bool {
    let mut pos = 0;
    for &c in q {
        match find_from(p, pos, c) {
            Some(i) => pos = i + 1,
            None => return false,
        }
    }
    true
}

/// (best matches [(score, path)], every path that matched).
/// previous: the matches for a shorter query, to narrow instead of rescanning.
pub fn rank(query: &str, paths: &[String], previous: Option<&[String]>, limit: usize) -> (Vec<(f64, String)>, Option<Vec<String>>) {
    if query.is_empty() {
        return (paths.iter().take(limit).map(|p| (0.0, p.clone())).collect(), None);
    }
    let q = query.to_lowercase();
    let qb = q.as_bytes();
    let source = previous.unwrap_or(paths);
    let mut matched = Vec::new();
    let mut scored: Vec<(f64, String)> = Vec::new();
    for path in source {
        let low = path.to_lowercase();
        if !subsequence(qb, low.as_bytes()) {
            continue;
        }
        matched.push(path.clone());
        if let Some(s) = score(qb, path, low.as_bytes()) {
            scored.push((s, path.clone()));
        }
    }
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal)); // stable
    scored.truncate(limit);
    (scored, Some(matched))
}

// ---------------------------------------------------------------------------
// searching inside files
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct GrepHit {
    pub path: String,
    pub line: u64,
    pub text: String,
}

/// Lines containing query (case-insensitive unless it has capitals).
/// Returns (hits, how) where how is 'ripgrep' or 'built-in'.
pub fn grep(root: &str, query: &str, show_hidden: bool, limit: usize) -> (Vec<GrepHit>, &'static str) {
    if query.is_empty() {
        return (Vec::new(), "");
    }
    if crate::util::which("rg").is_some() {
        return (rg(root, query, show_hidden, limit), "ripgrep");
    }
    (builtin_grep(root, query, show_hidden, limit), "built-in")
}

fn rg(root: &str, query: &str, show_hidden: bool, limit: usize) -> Vec<GrepHit> {
    let mut cmd = Command::new("rg");
    cmd.args(["--json", "--fixed-strings", "--smart-case", "--max-count", "20", "--max-filesize", "5M", "--max-columns", "300"]);
    if show_hidden {
        cmd.arg("--hidden");
    }
    let mut skip: Vec<&str> = SKIP_DIRS.to_vec();
    skip.sort();
    for d in skip {
        cmd.args(["--glob", &format!("!{d}")]);
    }
    cmd.args(["--", query, "."]).current_dir(root).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let Ok(mut child) = cmd.spawn() else { return Vec::new() };
    let mut hits = Vec::new();
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            let Ok(msg) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            if msg["type"] != "match" {
                continue;
            }
            let d = &msg["data"];
            let path = d["path"]["text"].as_str().unwrap_or("");
            let text = d["lines"]["text"].as_str().unwrap_or("").trim_end_matches('\n');
            hits.push(GrepHit {
                path: path.strip_prefix("./").unwrap_or(path).to_string(),
                line: d["line_number"].as_u64().unwrap_or(0),
                text: text.to_string(),
            });
            if hits.len() >= limit {
                break;
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    hits
}

fn builtin_grep(root: &str, query: &str, show_hidden: bool, limit: usize) -> Vec<GrepHit> {
    let smart = query != query.to_lowercase();
    let needle = if smart { query.to_string() } else { query.to_lowercase() };
    let mut hits = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(root)];
    while let Some(dir) = stack.pop() {
        let Ok(it) = fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = it.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        let mut subdirs = Vec::new();
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            if !show_hidden && name.starts_with('.') {
                continue;
            }
            let ft = match e.file_type() {
                Ok(t) => t,
                Err(_) => continue,
            };
            if ft.is_dir() {
                if !SKIP_DIRS.contains(&name.as_str()) {
                    subdirs.push(e.path());
                }
                continue;
            }
            if e.metadata().map(|m| m.len() > GREP_FILE_LIMIT).unwrap_or(true) {
                continue;
            }
            let Ok(data) = fs::read(e.path()) else { continue };
            if data[..data.len().min(4096)].contains(&0) {
                continue; // binary
            }
            let text = String::from_utf8_lossy(&data);
            for (n, line) in crate::util::splitlines(&text).iter().enumerate() {
                let hay = if smart { line.to_string() } else { line.to_lowercase() };
                if hay.contains(&needle) {
                    let rel = crate::util::relpath(&e.path().to_string_lossy(), root);
                    hits.push(GrepHit { path: rel, line: n as u64 + 1, text: line.chars().take(300).collect() });
                    if hits.len() >= limit {
                        return hits;
                    }
                }
            }
        }
        for d in subdirs.into_iter().rev() {
            stack.push(d);
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranking_prefers_names_and_runs() {
        let paths: Vec<String> = ["src/main.py", "docs/maintenance.md", "src/util/helpers.py", "a/m/a/i/n"].iter().map(|s| s.to_string()).collect();
        let (best, _) = rank("main", &paths, None, 10);
        assert_eq!(best[0].1, "src/main.py");
        let (best, _) = rank("hlp", &paths, None, 10);
        assert_eq!(best[0].1, "src/util/helpers.py");
        assert!(score(b"xyz", "src/main.py", b"src/main.py").is_none());
        let (_, first) = rank("fil", &paths, None, 10);
        let (narrowed, _) = rank("file1", &paths, first.as_deref(), 10);
        let (full, _) = rank("file1", &paths, None, 10);
        assert_eq!(narrowed, full);
    }
}
