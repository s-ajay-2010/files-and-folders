//! Folder sizes, added up on a background thread.
//!
//! size(path) returns a known total (bytes) or None; request() queues
//! folders; results are cached by (path, folder mtime) until the folder's
//! own listing changes. Symlinks are not followed; other drives are not entered.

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

#[derive(Default)]
struct State {
    sizes: HashMap<String, (u64, u64)>, // path -> (mtime bits, bytes)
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

    pub fn queued(&self, path: &str) -> bool {
        self.state.0.lock().unwrap().queued.contains(path)
    }

    /// Queue (path, mtime) pairs whose size isn't known yet.
    pub fn request(&mut self, items: impl IntoIterator<Item = (String, f64)>) {
        {
            let mut s = self.state.0.lock().unwrap();
            for (path, mtime) in items {
                let known = s.sizes.get(&path).map_or(false, |(m, _)| *m == mtime.to_bits());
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
                {
                    let mut s = st.0.lock().unwrap();
                    s.queued.remove(&job.0);
                    s.current = false;
                    s.sizes.insert(job.0, (job.1, total));
                    s.finished += 1;
                }
                if let Some(w) = waker {
                    w.wake();
                }
            });
        }
        self.state.1.notify_one();
    }
}
