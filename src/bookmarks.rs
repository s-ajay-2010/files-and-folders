//! Bookmarked folders and recently visited folders, kept between runs.
//!
//! Stored as JSON in $XDG_STATE_HOME/fx/state.json (default ~/.local/state).
//! A bookmark is one key (a letter or digit) pointing at a folder.

use std::fs;
use std::path::PathBuf;

use serde_json::{json, Map, Value};

const RECENT_LIMIT: usize = 50;

pub fn state_path() -> PathBuf {
    PathBuf::from(crate::util::state_home()).join("fx").join("state.json")
}

pub struct Bookmarks {
    path: PathBuf,
    pub marks: Vec<(String, String)>, // key -> folder, in file order
    pub recent: Vec<String>,          // newest first
}

impl Bookmarks {
    pub fn load() -> Bookmarks {
        let path = state_path();
        let mut b = Bookmarks { path, marks: Vec::new(), recent: Vec::new() };
        if let Ok(text) = fs::read_to_string(&b.path) {
            if let Ok(Value::Object(data)) = serde_json::from_str::<Value>(&text) {
                if let Some(Value::Object(m)) = data.get("bookmarks") {
                    b.marks = m.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect();
                }
                if let Some(Value::Array(r)) = data.get("recent") {
                    b.recent = r.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).take(RECENT_LIMIT).collect();
                }
            }
        }
        b
    }

    fn save(&self) {
        // bookmarks are a convenience; never fail the UI over them
        let _ = (|| -> std::io::Result<()> {
            fs::create_dir_all(self.path.parent().unwrap())?;
            let mut marks = Map::new();
            for (k, v) in &self.marks {
                marks.insert(k.clone(), json!(v));
            }
            let data = json!({"bookmarks": marks, "recent": self.recent});
            let tmp = self.path.with_extension("json.tmp");
            fs::write(&tmp, serde_json::to_string_pretty(&data).unwrap_or_default())?;
            fs::rename(&tmp, &self.path)
        })();
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.marks.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn set(&mut self, key: &str, folder: &str) {
        self.marks.retain(|(_, v)| v != folder); // one key per folder
        self.marks.retain(|(k, _)| k != key);
        self.marks.push((key.to_string(), folder.to_string()));
        self.save();
    }

    pub fn remove_folder(&mut self, folder: &str) -> bool {
        let before = self.marks.len();
        self.marks.retain(|(_, v)| v != folder);
        self.save();
        self.marks.len() != before
    }

    pub fn key_for(&self, folder: &str) -> Option<&str> {
        self.marks.iter().find(|(_, v)| v == folder).map(|(k, _)| k.as_str())
    }

    pub fn visit(&mut self, folder: &str) {
        if self.recent.first().map(|s| s.as_str()) == Some(folder) {
            return;
        }
        self.recent.retain(|p| p != folder);
        self.recent.insert(0, folder.to_string());
        self.recent.truncate(RECENT_LIMIT);
        self.save();
    }
}
