//! Git status marks for the file list, read in the background.
//!
//! lookup(folder) returns the latest known status of the repository holding
//! folder (or None), and starts a refresh when it's older than a few
//! seconds; the old result stays visible meanwhile, so marks don't flicker.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const REFRESH: f64 = 3.0;
const RANK: &[&str] = &["conflict", "modified", "renamed", "deleted", "added", "new", "ignored"];

/// The mark shown in the list, and its theme role.
pub fn mark(state: &str) -> Option<(&'static str, &'static str)> {
    Some(match state {
        "conflict" => ("U", "error"),
        "modified" => ("M", "git_modified"),
        "added" => ("A", "git_new"),
        "renamed" => ("R", "git_modified"),
        "deleted" => ("D", "error"),
        "new" => ("?", "git_new"),
        "ignored" => ("!", "git_ignored"),
        _ => return None,
    })
}

pub fn classify(xy: &str) -> &'static str {
    match xy {
        "??" => "new",
        "!!" => "ignored",
        _ if xy.contains('U') || xy == "AA" || xy == "DD" => "conflict",
        _ if xy.contains('R') || xy.contains('C') => "renamed",
        _ if xy.contains('D') => "deleted",
        _ if xy.contains('A') => "added",
        _ => "modified",
    }
}

fn rank(s: &str) -> usize {
    RANK.iter().position(|r| *r == s).unwrap_or(RANK.len())
}

pub struct RepoStatus {
    pub root: String,
    pub branch: String,
    files: HashMap<String, &'static str>, // relative path (folders end in '/') -> state
    dirs: HashMap<String, &'static str>,  // folder -> most important state inside
}

impl RepoStatus {
    fn new(root: String, branch: String, files: HashMap<String, &'static str>) -> RepoStatus {
        let mut dirs: HashMap<String, &'static str> = HashMap::new();
        for (path, state) in &files {
            if *state == "ignored" {
                continue; // an ignored file doesn't make the folders above it look ignored
            }
            let parts: Vec<&str> = path.trim_end_matches('/').split('/').collect();
            for i in 1..parts.len() {
                let d = parts[..i].join("/");
                let better = dirs.get(&d).map_or(true, |old| rank(state) < rank(old));
                if better {
                    dirs.insert(d, state);
                }
            }
        }
        RepoStatus { root, branch, files, dirs }
    }

    pub fn state_of(&self, abs_path: &str, is_dir: bool) -> Option<&'static str> {
        let rel = crate::util::relpath(abs_path, &self.root);
        if rel.starts_with("..") {
            return None;
        }
        if is_dir {
            return self.files.get(&format!("{rel}/")).or_else(|| self.dirs.get(&rel)).copied();
        }
        if let Some(s) = self.files.get(&rel) {
            return Some(s);
        }
        // inside an untracked or ignored folder
        let parts: Vec<&str> = rel.split('/').collect();
        for i in (1..parts.len()).rev() {
            if let Some(s) = self.files.get(&format!("{}/", parts[..i].join("/"))) {
                if *s == "new" || *s == "ignored" {
                    return Some(s);
                }
            }
        }
        None
    }
}

fn git(root: &str, args: &[&str]) -> Option<std::process::Output> {
    Command::new("git").arg("-C").arg(root).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()
}

pub fn read_status(root: &str) -> Option<RepoStatus> {
    let out = git(root, &["status", "--porcelain=v1", "-z", "--ignored", "--untracked-files=normal"])?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let parts: Vec<&str> = text.split('\0').collect();
    let mut files = HashMap::new();
    let mut i = 0;
    while i < parts.len() {
        let entry = parts[i];
        i += 1;
        if entry.len() < 4 {
            continue;
        }
        let (xy, path) = (&entry[..2], &entry[3..]);
        if xy.starts_with('R') || xy.starts_with('C') {
            i += 1; // the old name follows
        }
        files.insert(path.to_string(), classify(xy));
    }
    let mut branch = git(root, &["rev-parse", "--abbrev-ref", "HEAD"]).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    if branch == "HEAD" {
        let sha = git(root, &["rev-parse", "--short", "HEAD"]).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        branch = if sha.is_empty() { "no commits yet".into() } else { format!("detached {sha}") };
    }
    if branch.is_empty() {
        branch = "no commits yet".into();
    }
    Some(RepoStatus::new(root.to_string(), branch, files))
}

/// The repository holding folder, found by looking for .git upwards.
pub fn find_root(folder: &str) -> Option<String> {
    let mut d = Path::new(folder).to_path_buf();
    loop {
        if d.join(".git").exists() {
            return Some(d.to_string_lossy().into_owned());
        }
        if !d.pop() {
            return None;
        }
    }
}

#[derive(Default)]
struct Shared {
    status: HashMap<String, (Arc<RepoStatus>, Option<Instant>)>,
    running: HashSet<String>,
    version: u64,
}

pub struct GitTracker {
    available: bool,
    roots: HashMap<String, Option<String>>,
    shared: Arc<Mutex<Shared>>,
    waker: Option<crate::term::Waker>,
}

impl GitTracker {
    pub fn new(waker: Option<crate::term::Waker>) -> GitTracker {
        GitTracker { available: crate::util::which("git").is_some(), roots: HashMap::new(), shared: Arc::default(), waker }
    }

    pub fn busy(&self) -> bool {
        !self.shared.lock().unwrap().running.is_empty()
    }

    pub fn version(&self) -> u64 {
        self.shared.lock().unwrap().version
    }

    pub fn lookup(&mut self, folder: &str) -> Option<Arc<RepoStatus>> {
        if !self.available {
            return None;
        }
        let root = self.roots.entry(folder.to_string()).or_insert_with(|| find_root(folder)).clone()?;
        let mut s = self.shared.lock().unwrap();
        let known = s.status.get(&root).cloned();
        let stale = known.as_ref().map_or(true, |(_, t)| t.map_or(true, |t| t.elapsed().as_secs_f64() > REFRESH));
        if stale && !s.running.contains(&root) {
            s.running.insert(root.clone());
            let shared = self.shared.clone();
            let waker = self.waker;
            let r = root.clone();
            std::thread::spawn(move || {
                let result = read_status(&r);
                let mut s = shared.lock().unwrap();
                s.running.remove(&r);
                s.version += 1;
                if let Some(st) = result {
                    s.status.insert(r, (Arc::new(st), Some(Instant::now())));
                }
                drop(s);
                if let Some(w) = waker {
                    w.wake();
                }
            });
        }
        known.map(|(st, _)| st)
    }

    /// After fx changed files: refresh on the next lookup.
    pub fn invalidate(&mut self) {
        for v in self.shared.lock().unwrap().status.values_mut() {
            v.1 = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks() {
        assert_eq!(classify("??"), "new");
        assert_eq!(classify(" M"), "modified");
        assert_eq!(classify("UU"), "conflict");
        let mut files = HashMap::new();
        files.insert("src/a.rs".to_string(), "modified");
        files.insert("new/".to_string(), "new");
        let st = RepoStatus::new("/r".into(), "main".into(), files);
        assert_eq!(st.state_of("/r/src", true), Some("modified"));
        assert_eq!(st.state_of("/r/new/x.txt", false), Some("new"));
        assert_eq!(st.state_of("/r/other", false), None);
    }
}
