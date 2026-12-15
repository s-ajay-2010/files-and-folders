//! Folder sizes, added up on a background thread.
//!
//! size(path) returns a total measured in this run (bytes) or None; request()
//! queues folders; results are cached by (path, folder mtime) until the
//! folder's own listing changes. Symlinks are not followed; other drives are
//! not entered.
//!
//! Totals are also saved in $XDG_CACHE_HOME/fx/dirsizes.json. The next run
//! shows them at once as estimates (estimate()): a folder's mtime only
//! changes with its own listing, so a change deeper down can make a saved
//! total out of date. Measuring again (U, or sorting by size) replaces it.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::sync::{Arc, Condvar, Mutex};

pub fn folder_size(path: &str) -> u64 {
    let dev = match fs::symlink_metadata(path) {
        Ok(m) => m.dev(),
        Err(_) => return 0,
    };
    let mut total = 0;
    let mut stack = vec![std::path::PathBuf::from(path)];
    while let Some(d) = stack.pop() {
        let Ok(it) = fs::read_dir(&d) else { continue };
        for e in it.flatten() {
            let Ok(m) = e.metadata() else { continue }; // DirEntry::metadata does not follow links
            if m.is_dir() {
                if m.dev() == dev {
                    stack.push(e.path());
                }
            } else {
                total += m.len(); // apparent size, like the sizes shown for files
            }
        }
    }
    total
}

/// How many folders' totals the cache file keeps (the most recently measured).
const SAVED_MAX: usize = 5000;

fn cache_file() -> std::path::PathBuf {
    std::path::PathBuf::from(crate::util::cache_home()).join("fx").join("dirsizes.json")
}

/// path -> (folder mtime bits, bytes, when measured)
type Saved = HashMap<String, (u64, u64, f64)>;

fn load_saved() -> Saved {
    let Ok(text) = fs::read_to_string(cache_file()) else { return Saved::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return Saved::new() };
    let mut out = Saved::new();
    if let Some(obj) = v.get("folders").and_then(|f| f.as_object()) {
        for (path, e) in obj {
            let (Some(m), Some(b), Some(t)) = (e.get(0).and_then(|x| x.as_u64()), e.get(1).and_then(|x| x.as_u64()), e.get(2).and_then(|x| x.as_f64())) else { continue };
            out.insert(path.clone(), (m, b, t));
        }
    }
    out
}

fn store_saved(saved: &Saved) {
    let mut items: Vec<(&String, &(u64, u64, f64))> = saved.iter().collect();
    items.sort_by(|a, b| b.1 .2.total_cmp(&a.1 .2));
    items.truncate(SAVED_MAX);
    let mut folders = serde_json::Map::new();
    for (path, (m, b, t)) in items {
        folders.insert(path.clone(), serde_json::json!([m, b, t]));
    }
    let doc = serde_json::json!({ "version": 1, "folders": folders });
    let file = cache_file();
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let tmp = file.with_extension("json.tmp");
    if fs::write(&tmp, doc.to_string()).is_ok() {
        let _ = fs::rename(&tmp, &file);
    }
}

#[derive(Default)]
struct State {
    sizes: HashMap<String, (u64, u64)>, // path -> (mtime bits, bytes), measured this run
    saved: Option<Saved>,               // from earlier runs (loaded on first use)
    dirty: bool,
    queue: VecDeque<(String, u64)>,
    queued: HashSet<String>,
    current: bool,
    finished: u64, // bumps when results arrive (to re-sort)
}

pub struct DirSizer {
    state: Arc<(Mutex<State>, Condvar)>,
    started: bool,
    waker: Option<crate::term::Waker>,
}

impl DirSizer {
    pub fn new(waker: Option<crate::term::Waker>) -> DirSizer {
        DirSizer { state: Arc::new((Mutex::new(State::default()), Condvar::new())), started: false, waker }
    }

    pub fn busy(&self) -> bool {
        let s = self.state.0.lock().unwrap();
        !s.queue.is_empty() || s.current
    }

    pub fn finished(&self) -> u64 {
        self.state.0.lock().unwrap().finished
    }

    pub fn size(&self, path: &str, mtime: f64) -> Option<u64> {
        let s = self.state.0.lock().unwrap();
        s.sizes.get(path).filter(|(m, _)| *m == mtime.to_bits()).map(|(_, b)| *b)
    }

    /// A total saved by an earlier run for this folder (same listing), until
    /// it is measured again.
    pub fn estimate(&self, path: &str, mtime: f64) -> Option<u64> {
        let mut s = self.state.0.lock().unwrap();
        if s.saved.is_none() {
            s.saved = Some(load_saved());
        }
        s.saved.as_ref().unwrap().get(path).filter(|(m, _, _)| *m == mtime.to_bits()).map(|(_, b, _)| *b)
    }

    /// The best total known: measured now, else an estimate.
    pub fn size_or_estimate(&self, path: &str, mtime: f64) -> Option<u64> {
        self.size(path, mtime).or_else(|| self.estimate(path, mtime))
    }

    pub fn queued(&self, path: &str) -> bool {
        self.state.0.lock().unwrap().queued.contains(path)
    }

    /// Queue (path, mtime) pairs whose size isn't known yet.
    pub fn request(&mut self, items: impl IntoIterator<Item = (String, f64)>) {
        {
            let mut s = self.state.0.lock().unwrap();
            for (path, mtime) in items {
                let known = s.sizes.get(&path).is_some_and(|(m, _)| *m == mtime.to_bits());
                if !known && !s.queued.contains(&path) {
                    s.queued.insert(path.clone());
                    s.queue.push_back((path, mtime.to_bits()));
                }
            }
        }
        if !self.started {
            self.started = true;
            let st = self.state.clone();
            let waker = self.waker;
            std::thread::spawn(move || loop {
                let job = {
                    let mut s = st.0.lock().unwrap();
                    loop {
                        if let Some(j) = s.queue.pop_front() {
                            s.current = true;
                            break j;
                        }
                        s = st.1.wait(s).unwrap();
                    }
                };
                let total = folder_size(&job.0);
                let to_store = {
                    let mut s = st.0.lock().unwrap();
                    s.queued.remove(&job.0);
                    s.current = false;
                    if s.saved.is_none() {
                        s.saved = Some(load_saved());
                    }
                    let now = crate::util::now();
                    s.saved.as_mut().unwrap().insert(job.0.clone(), (job.1, total, now));
                    s.dirty = true;
                    s.sizes.insert(job.0, (job.1, total));
                    s.finished += 1;
                    // write the cache once the queue is done, not after every folder
                    if s.queue.is_empty() && s.dirty {
                        s.dirty = false;
                        s.saved.clone()
                    } else {
                        None
                    }
                };
                if let Some(saved) = to_store {
                    store_saved(&saved);
                }
                if let Some(w) = waker {
                    w.wake();
                }
            });
        }
        self.state.1.notify_one();
    }
}
