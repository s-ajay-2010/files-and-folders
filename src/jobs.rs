//! Background file jobs with progress: copy, move, extract from archives, compress.
//!
//! A Job runs on its own thread and reports bytes and files done. The UI
//! polls JobManager::finished() to reload folders and record undo steps when
//! a job ends; cancelling stops at the next chunk and removes the
//! half-written file.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::fs::{unique_dest, Entry};
use crate::util::{basename, strerror};

const CHUNK: usize = 1024 * 1024;

#[derive(Debug)]
pub enum JobError {
    Cancelled,
    Msg(String),
}

#[derive(Default)]
pub struct JobState {
    pub total_bytes: AtomicU64,
    pub done_bytes: AtomicU64,
    pub total_files: AtomicU64,
    pub done_files: AtomicU64,
    state: Mutex<String>, // waiting, counting, running, done, failed, cancelled
    cancel: AtomicBool,
    pub errors: Mutex<Vec<String>>,
    pub created: Mutex<Vec<String>>,       // paths the job created (for undo)
    pub moved: Mutex<Vec<(String, String)>>, // (from, to) for moves (for undo)
}

impl JobState {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn check(&self) -> Result<(), JobError> {
        if self.cancelled() {
            Err(JobError::Cancelled)
        } else {
            Ok(())
        }
    }

    pub fn add_bytes(&self, n: u64) {
        self.done_bytes.fetch_add(n, Ordering::Relaxed);
    }

    pub fn add_file(&self) {
        self.done_files.fetch_add(1, Ordering::Relaxed);
    }

    pub fn set_state(&self, s: &str) {
        *self.state.lock().unwrap() = s.to_string();
    }

    pub fn state(&self) -> String {
        let s = self.state.lock().unwrap().clone();
        if s.is_empty() {
            "waiting".into()
        } else {
            s
        }
    }

    pub fn error(&self, e: String) {
        self.errors.lock().unwrap().push(e);
    }
}

pub struct Job {
    pub kind: String,
    pub label: String,
    pub st: Arc<JobState>,
    pub id: u64,
}

impl Job {
    pub fn active(&self) -> bool {
        matches!(self.st.state().as_str(), "waiting" | "counting" | "running")
    }

    pub fn percent(&self) -> u64 {
        let tb = self.st.total_bytes.load(Ordering::Relaxed);
        let tf = self.st.total_files.load(Ordering::Relaxed);
        if let Some(p) = (self.st.done_bytes.load(Ordering::Relaxed) * 100).checked_div(tb) {
            return p.min(100);
        }
        if let Some(p) = (self.st.done_files.load(Ordering::Relaxed) * 100).checked_div(tf) {
            return p.min(100);
        }
        if self.active() {
            0
        } else {
            100
        }
    }

    pub fn status(&self) -> String {
        if self.st.state() == "counting" {
            return format!("{}: counting…", self.kind);
        }
        format!(
            "{} {}% {}/{}",
            self.kind,
            self.percent(),
            self.st.done_files.load(Ordering::Relaxed),
            self.st.total_files.load(Ordering::Relaxed)
        )
    }

    pub fn cancel(&self) {
        self.st.cancel.store(true, Ordering::SeqCst);
    }
}

pub type Work = Box<dyn FnOnce(&JobState) -> Result<(), JobError> + Send>;

pub struct JobManager {
    pub jobs: Vec<Job>,
    reported: Vec<u64>,
    next_id: u64,
    pub on_done: Option<crate::term::Waker>,
}

impl JobManager {
    pub fn new() -> JobManager {
        JobManager { jobs: Vec::new(), reported: Vec::new(), next_id: 1, on_done: None }
    }

    pub fn start(&mut self, kind: &str, label: String, work: Work) {
        let st = Arc::new(JobState::default());
        let id = self.next_id;
        self.next_id += 1;
        let thread_st = st.clone();
        let waker = self.on_done;
        std::thread::spawn(move || {
            // a panic must not leave the job "running" for ever
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&thread_st)))
                .unwrap_or_else(|_| Err(JobError::Msg("internal error".into())));
            let state = match result {
                Err(JobError::Cancelled) => "cancelled",
                Err(JobError::Msg(m)) => {
                    thread_st.error(m);
                    "failed"
                }
                Ok(()) => {
                    if thread_st.cancelled() {
                        "cancelled"
                    } else if !thread_st.errors.lock().unwrap().is_empty()
                        && thread_st.created.lock().unwrap().is_empty()
                        && thread_st.moved.lock().unwrap().is_empty()
                    {
                        "failed"
                    } else {
                        "done"
                    }
                }
            };
            thread_st.set_state(state);
            if let Some(w) = waker {
                w.wake();
            }
        });
        self.jobs.push(Job { kind: kind.to_string(), label, st, id });
    }

    pub fn busy(&self) -> bool {
        self.jobs.iter().any(|j| j.active())
    }

    pub fn running(&self) -> Vec<&Job> {
        self.jobs.iter().filter(|j| j.active()).collect()
    }

    /// Jobs that ended since the last call (kept in a short history).
    pub fn finished(&mut self) -> Vec<usize> {
        let mut out = Vec::new();
        for (i, j) in self.jobs.iter().enumerate() {
            if !j.active() && !self.reported.contains(&j.id) {
                out.push(i);
                self.reported.push(j.id);
            }
        }
        out
    }

    pub fn prune(&mut self) {
        let ended: Vec<u64> = self.jobs.iter().filter(|j| !j.active()).map(|j| j.id).collect();
        if ended.len() > 10 {
            let drop: Vec<u64> = ended[..ended.len() - 10].to_vec();
            self.jobs.retain(|j| !drop.contains(&j.id) || !self.reported.contains(&j.id));
        }
    }
}

// ---------------------------------------------------------------------------
// copying and moving
// ---------------------------------------------------------------------------

fn io(e: std::io::Error) -> JobError {
    JobError::Msg(strerror(&e))
}

fn measure(job: &JobState, paths: &[String]) -> Result<(), JobError> {
    job.set_state("counting");
    fn walk(job: &JobState, p: &Path) -> Result<(), JobError> {
        job.check()?;
        let m = match fs::symlink_metadata(p) {
            Ok(m) => m,
            Err(_) => return Ok(()),
        };
        if m.is_dir() {
            if let Ok(it) = fs::read_dir(p) {
                for e in it.flatten() {
                    walk(job, &e.path())?;
                }
            }
        } else {
            job.total_bytes.fetch_add(m.len(), Ordering::Relaxed);
            job.total_files.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    }
    for p in paths {
        walk(job, Path::new(p))?;
    }
    job.set_state("running");
    Ok(())
}

fn copy_stat(src: &fs::Metadata, dst: &Path) {
    let _ = fs::set_permissions(dst, fs::Permissions::from_mode(src.mode() & 0o7777));
    crate::archives::set_mtime(dst, src.mtime() as f64 + src.mtime_nsec() as f64 / 1e9);
}

fn copy_file(job: &JobState, src: &Path, dst: &Path) -> Result<(), JobError> {
    let m = fs::symlink_metadata(src).map_err(io)?;
    if m.file_type().is_symlink() {
        let target = fs::read_link(src).map_err(io)?;
        std::os::unix::fs::symlink(target, dst).map_err(io)?;
        job.add_file();
        return Ok(());
    }
    let result = (|| -> Result<(), JobError> {
        let mut fin = File::open(src).map_err(io)?;
        let mut fout = fs::OpenOptions::new().write(true).create_new(true).open(dst).map_err(io)?;
        let mut buf = vec![0u8; CHUNK];
        loop {
            job.check()?;
            let n = fin.read(&mut buf).map_err(io)?;
            if n == 0 {
                break;
            }
            fout.write_all(&buf[..n]).map_err(io)?;
            job.add_bytes(n as u64);
        }
        Ok(())
    })();
    if let Err(JobError::Cancelled) = result {
        let _ = fs::remove_file(dst); // no half-copied files
        return Err(JobError::Cancelled);
    }
    result?;
    copy_stat(&m, dst);
    job.add_file();
    Ok(())
}

fn copy_tree(job: &JobState, src: &Path, dst: &Path) -> Result<(), JobError> {
    let m = fs::symlink_metadata(src).map_err(io)?;
    if m.is_dir() {
        fs::create_dir(dst).map_err(io)?;
        let mut names: Vec<_> = fs::read_dir(src).map_err(io)?.flatten().map(|e| e.file_name()).collect();
        names.sort();
        for name in names {
            job.check()?;
            match copy_tree(job, &src.join(&name), &dst.join(&name)) {
                Ok(()) => {}
                Err(JobError::Cancelled) => return Err(JobError::Cancelled),
                Err(JobError::Msg(e)) => job.error(format!("{}: {e}", name.to_string_lossy())),
            }
        }
        copy_stat(&m, dst);
        Ok(())
    } else {
        copy_file(job, src, dst)
    }
}

fn into_itself(src: &str, dest_dir: &str) -> bool {
    let is_dir = fs::symlink_metadata(src).map(|m| m.is_dir()).unwrap_or(false);
    if !is_dir {
        return false;
    }
    let real = fs::canonicalize(src).unwrap_or_else(|_| src.into());
    let dest = fs::canonicalize(dest_dir).unwrap_or_else(|_| dest_dir.into());
    format!("{}/", dest.to_string_lossy()).starts_with(&format!("{}/", real.to_string_lossy()))
}

pub fn copy_job(paths: Vec<String>, dest_dir: String, mv: bool) -> (String, String, Work) {
    let verb = if mv { "move" } else { "copy" };
    let label = format!("{verb} {} item(s) to {}", paths.len(), {
        let b = basename(&dest_dir);
        if b.is_empty() {
            dest_dir.clone()
        } else {
            b
        }
    });
    let work: Work = Box::new(move |job: &JobState| {
        if !mv {
            measure(job, &paths)?;
        } else {
            job.total_files.store(paths.len() as u64, Ordering::Relaxed);
            job.set_state("running");
        }
        for src in &paths {
            job.check()?;
            let name = basename(src);
            if into_itself(src, &dest_dir) {
                job.error(format!("{name}: cannot put a folder inside itself"));
                continue;
            }
            let dst = unique_dest(&dest_dir, &name);
            let dst_s = dst.to_string_lossy().into_owned();
            let result = if mv {
                match fs::rename(src, &dst) {
                    Ok(()) => {
                        job.add_file(); // same filesystem: instant
                        Ok(())
                    }
                    Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
                        // a different filesystem: copy, then delete
                        measure(job, std::slice::from_ref(src))
                            .and_then(|_| copy_tree(job, Path::new(src), &dst))
                            .and_then(|_| crate::fs::remove_any(Path::new(src)).map_err(io))
                    }
                    Err(e) => Err(io(e)),
                }
                .map(|_| job.moved.lock().unwrap().push((src.clone(), dst_s.clone())))
            } else {
                copy_tree(job, Path::new(src), &dst).map(|_| job.created.lock().unwrap().push(dst_s.clone()))
            };
            match result {
                Ok(()) => {}
                Err(JobError::Cancelled) => {
                    if !mv && dst.is_dir() {
                        let _ = fs::remove_dir_all(&dst); // drop the half-copied folder
                    }
                    return Err(JobError::Cancelled);
                }
                Err(JobError::Msg(m)) => job.error(format!("{name}: {m}")),
            }
        }
        Ok(())
    });
    (verb.to_string(), label, work)
}

/// Copy archive members out into dest_dir.
pub fn extract_job(entries: Vec<Arc<Entry>>, dest_dir: String) -> (String, String, Work) {
    let label = format!("extract {} item(s)", entries.len());
    let work: Work = Box::new(move |job: &JobState| {
        job.set_state("running");
        for e in &entries {
            let m = e.member.as_ref().unwrap();
            let prefix = format!("{}/", m.name);
            for f in m.archive.files() {
                if f.name == m.name || f.name.starts_with(&prefix) {
                    job.total_files.fetch_add(1, Ordering::Relaxed);
                    job.total_bytes.fetch_add(f.size, Ordering::Relaxed);
                }
            }
        }
        for e in &entries {
            job.check()?;
            let m = e.member.as_ref().unwrap();
            let dst = unique_dest(&dest_dir, &e.name);
            match extract(job, &m.archive, &m.name, &dst) {
                Ok(()) => job.created.lock().unwrap().push(dst.to_string_lossy().into_owned()),
                Err(JobError::Cancelled) => {
                    let _ = crate::fs::remove_any(&dst);
                    return Err(JobError::Cancelled);
                }
                Err(JobError::Msg(msg)) => job.error(format!("{}: {msg}", e.name)),
            }
        }
        Ok(())
    });
    ("extract".into(), label, work)
}

fn extract(job: &JobState, archive: &crate::archives::Archive, name: &str, dst: &Path) -> Result<(), JobError> {
    job.check()?;
    let m = archive.get(name).ok_or(JobError::Msg("missing".into()))?.clone();
    if m.is_dir {
        fs::create_dir_all(dst).map_err(io)?;
        let kids: Vec<String> = archive.children(name).iter().map(|c| c.name.clone()).collect();
        for child in kids {
            extract(job, archive, &child, &dst.join(basename(&child)))?;
        }
        return Ok(());
    }
    if m.link.is_some() {
        return Ok(());
    }
    let data = archive.read(name, None).map_err(JobError::Msg)?;
    fs::write(dst, &data).map_err(io)?;
    if m.mtime > 0.0 {
        crate::archives::set_mtime(dst, m.mtime);
    }
    job.add_bytes(m.size);
    job.add_file();
    Ok(())
}

pub fn compress_job(paths: Vec<String>, dest: String) -> (String, String, Work) {
    let label = format!("compress {} item(s) into {}", paths.len(), basename(&dest));
    let work: Work = Box::new(move |job: &JobState| {
        measure(job, &paths)?;
        match crate::archives::create(&paths, &dest, job) {
            Ok(()) => {
                job.created.lock().unwrap().push(dest.clone());
                Ok(())
            }
            Err(e) => {
                let _ = fs::remove_file(&dest);
                Err(e)
            }
        }
    });
    ("compress".into(), label, work)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(work: Work) -> JobState {
        let st = JobState::default();
        let r = work(&st);
        assert!(r.is_ok(), "{r:?}");
        st
    }

    #[test]
    fn copy_tree_and_into_itself() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        fs::create_dir_all(d.join("src/sub")).unwrap();
        fs::write(d.join("src/sub/f.txt"), "hello").unwrap();
        fs::create_dir(d.join("out")).unwrap();
        let (_, _, w) = copy_job(vec![d.join("src").to_string_lossy().into()], d.join("out").to_string_lossy().into(), false);
        let st = run(w);
        assert_eq!(fs::read_to_string(d.join("out/src/sub/f.txt")).unwrap(), "hello");
        assert_eq!(st.created.lock().unwrap().len(), 1);
        let (_, _, w) = copy_job(vec![d.join("src").to_string_lossy().into()], d.join("src/sub").to_string_lossy().into(), false);
        let st = run(w);
        assert!(st.errors.lock().unwrap()[0].contains("inside itself"));
    }

    #[test]
    fn move_and_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        fs::write(d.join("a.txt"), "x").unwrap();
        fs::create_dir(d.join("to")).unwrap();
        let (_, _, w) = copy_job(vec![d.join("a.txt").to_string_lossy().into()], d.join("to").to_string_lossy().into(), true);
        let st = run(w);
        assert!(d.join("to/a.txt").exists() && !d.join("a.txt").exists());
        assert_eq!(st.moved.lock().unwrap().len(), 1);
        let big = d.join("big.bin");
        fs::write(&big, vec![0u8; 3 * CHUNK]).unwrap();
        let st = JobState::default();
        st.cancel.store(true, Ordering::SeqCst);
        let (_, _, w) = copy_job(vec![big.to_string_lossy().into()], d.join("to").to_string_lossy().into(), false);
        assert!(matches!(w(&st), Err(JobError::Cancelled)));
        assert!(!d.join("to/big.bin").exists());
    }
}
