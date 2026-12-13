//! Follow caelestia's colour scheme while fx is running.
//!
//! When caelestia applies a scheme it saves the terminal colour sequences to
//! ~/.local/state/caelestia/sequences.txt and writes them to every open
//! terminal. SchemeWatcher notices the change so fx can re-send the
//! sequences to its own terminal (needed inside tmux) and redraw everything.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use serde_json::Value;

pub fn state_dir() -> PathBuf {
    PathBuf::from(crate::util::state_home()).join("caelestia")
}

pub struct SchemeWatcher {
    folder: PathBuf,
    seen: Vec<Option<(i64, u64)>>,
}

const FILES: [&str; 2] = ["scheme.json", "sequences.txt"];

impl SchemeWatcher {
    pub fn new() -> SchemeWatcher {
        let mut w = SchemeWatcher { folder: state_dir(), seen: Vec::new() };
        w.seen = w.stamp();
        w
    }

    fn stamp(&self) -> Vec<Option<(i64, u64)>> {
        FILES
            .iter()
            .map(|n| fs::metadata(self.folder.join(n)).ok().map(|m| (m.mtime() * 1_000_000_000 + m.mtime_nsec(), m.size())))
            .collect()
    }

    /// True once after either file changes.
    pub fn changed(&mut self) -> bool {
        let now = self.stamp();
        if now != self.seen {
            self.seen = now;
            true
        } else {
            false
        }
    }

    pub fn sequences(&self) -> Vec<u8> {
        fs::read(self.folder.join("sequences.txt")).unwrap_or_default()
    }

    /// 'name flavour (mode)' of the current scheme.
    pub fn describe(&self) -> String {
        let data: Value = match fs::read_to_string(self.folder.join("scheme.json")).ok().and_then(|t| serde_json::from_str(&t).ok()) {
            Some(d) => d,
            None => return "new scheme".into(),
        };
        let parts: Vec<String> = ["name", "flavour"]
            .iter()
            .filter_map(|k| data.get(*k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| s.to_string()))
            .collect();
        let mode = data.get("mode").and_then(|v| v.as_str()).map(|m| format!(" ({m})")).unwrap_or_default();
        parts.join(" ") + &mode
    }
}

/// The sequences wrapped for tmux's passthrough when running inside tmux.
pub fn for_terminal(seq: &[u8], in_tmux: bool) -> Vec<u8> {
    if !in_tmux || seq.is_empty() {
        return seq.to_vec();
    }
    let mut out = b"\x1bPtmux;".to_vec();
    for &b in seq {
        if b == 0x1b {
            out.push(0x1b);
        }
        out.push(b);
    }
    out.extend_from_slice(b"\x1b\\");
    out
}
