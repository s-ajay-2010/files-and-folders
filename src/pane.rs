//! One folder list: where it is, what's in it, what's selected.
//!
//! The Files tab has one Pane, or two side by side in dual-pane mode. A pane
//! can be inside an archive (read-only): `stack` holds one Location per
//! archive entered, so archives inside archives work. `cwd` always stays a
//! real folder (the one holding the outermost archive).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::archives::Archive;
use crate::fs::{Entries, Entry, SORT_MODES};

pub struct Location {
    pub archive: Arc<Archive>,
    pub display: String, // path shown in the top bar, e.g. ~/x/a.zip
    pub prefix: String,  // folder inside the archive
    pub select: String,  // what to select when we leave it
}

pub struct Pane {
    pub cwd: String,
    pub entries: Entries,
    pub cursor: usize,
    pub top: usize,
    pub show_hidden: bool,
    pub sort_mode: usize,
    pub sort_reverse: bool,
    pub filter: String,
    pub marked: HashSet<String>,
    pub remember: HashMap<String, String>, // location -> last selected name
    pub stack: Vec<Location>,
    pub back: Vec<String>,
    pub forward: Vec<String>,
}

impl Pane {
    pub fn new(start: &str, show_hidden: bool, sort: &str, sort_reverse: bool) -> Pane {
        Pane {
            cwd: crate::util::abspath(start),
            entries: Vec::new(),
            cursor: 0,
            top: 0,
            show_hidden,
            sort_mode: SORT_MODES.iter().position(|m| *m == sort).unwrap_or(0),
            sort_reverse,
            filter: String::new(),
            marked: HashSet::new(),
            remember: HashMap::new(),
            stack: Vec::new(),
            back: Vec::new(),
            forward: Vec::new(),
        }
    }

    pub fn loc(&self) -> Option<&Location> {
        self.stack.last()
    }

    pub fn sort_name(&self) -> &'static str {
        SORT_MODES[self.sort_mode]
    }

    pub fn location_key(&self) -> String {
        match self.loc() {
            Some(l) => format!("{}\0{}", l.archive.path, l.prefix),
            None => self.cwd.clone(),
        }
    }

    pub fn location_display(&self) -> String {
        match self.loc() {
            None => self.cwd.clone(),
            Some(l) => {
                if l.prefix.is_empty() {
                    l.display.clone()
                } else {
                    format!("{}/{}", l.display, l.prefix)
                }
            }
        }
    }

    pub fn current(&self) -> Option<Arc<Entry>> {
        self.entries.get(self.cursor).cloned()
    }

    /// The marked entries, or the one under the cursor.
    pub fn selection(&self) -> Entries {
        if !self.marked.is_empty() {
            return self.entries.iter().filter(|e| self.marked.contains(&e.path)).cloned().collect();
        }
        self.current().into_iter().collect()
    }

    pub fn clamp(&mut self, lh: usize) {
        let n = self.entries.len();
        self.cursor = if n == 0 { 0 } else { self.cursor.min(n - 1) };
        let lh = lh.max(1);
        if self.cursor < self.top {
            self.top = self.cursor;
        } else if self.cursor >= self.top + lh {
            self.top = self.cursor + 1 - lh;
        }
        self.top = self.top.min(n.saturating_sub(lh));
    }

    pub fn remember_here(&mut self) {
        if let Some(cur) = self.current() {
            let key = self.location_key();
            self.remember.insert(key, cur.name.clone());
        }
    }

    pub fn reset_view(&mut self) {
        self.filter.clear();
        self.marked.clear();
        self.top = 0;
    }

    /// Put the cursor on `target` (or the remembered entry here).
    pub fn select(&mut self, target: Option<&str>) {
        let remembered = self.remember.get(&self.location_key()).cloned();
        let target = target.map(|s| s.to_string()).or(remembered);
        self.cursor = 0;
        if let Some(t) = target {
            if let Some(i) = self.entries.iter().position(|e| e.name == t) {
                self.cursor = i;
            }
        }
    }

    pub fn entry_role(&self, e: &Entry) -> &'static str {
        if self.marked.contains(&e.path) {
            "marked"
        } else if e.broken() {
            "broken"
        } else if e.is_dir {
            "dir"
        } else if e.is_link {
            "link"
        } else if e.is_exec() {
            "exec"
        } else {
            "text"
        }
    }
}
