//! Filesystem model and operations.

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use crate::archives::{Archive, MemberCache};

pub const SORT_MODES: &[&str] = &["name", "size", "modified", "type"];
/// The sort menu: (mode, reverse, label); dates and sizes offer the useful end first.
pub const SORT_CHOICES: &[(&str, bool, &str)] = &[
    ("name", false, "Name (A → Z)"),
    ("name", true, "Name (Z → A)"),
    ("modified", true, "Date modified (newest first)"),
    ("modified", false, "Date modified (oldest first)"),
    ("size", true, "Size (largest first)"),
    ("size", false, "Size (smallest first)"),
    ("type", false, "Type (by extension)"),
    ("type", true, "Type (by extension, reversed)"),
];

pub fn sort_label(mode: &str, reverse: bool) -> String {
    for (m, r, label) in SORT_CHOICES {
        if *m == mode && *r == reverse {
            return label.to_string();
        }
    }
    format!("{mode}{}", if reverse { " (reversed)" } else { "" })
}

pub fn human_size(n: u64) -> String {
    let mut v = n as f64;
    for unit in ["B", "K", "M", "G", "T"] {
        if v < 1024.0 {
            return if unit == "B" { format!("{:.0}{unit}", v) } else { format!("{:.1}{unit}", v) };
        }
        v /= 1024.0;
    }
    format!("{v:.1}P")
}

/// "1,234,567"
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stat {
    pub size: u64,
    pub mtime: f64,
    pub mode: u32,
}

fn stat_of(m: &fs::Metadata) -> Stat {
    Stat { size: m.len(), mtime: m.mtime() as f64 + m.mtime_nsec() as f64 / 1e9, mode: m.mode() }
}

/// Where an archive member lives.
pub struct Member {
    pub archive: Arc<Archive>,
    pub name: String, // path inside the archive
    pub cache: Arc<MemberCache>,
}

/// A file or folder in a listing (on disk, or inside an archive).
///
/// For files on disk, size, dates and mode are read (one lstat) the first
/// time something asks, so big folders list quickly.
pub struct Entry {
    pub name: String,
    pub lower: String,
    pub path: String, // for archive members: "archive::member" (an id, not a real path)
    pub is_dir: bool,
    pub is_link: bool,
    st: OnceLock<Option<Stat>>, // None: unreadable / gone
    link_broken: bool,
    size_override: AtomicU64,   // a folder's measured contents (u64::MAX: none)
    pub member: Option<Member>,
}

const NO_SIZE: u64 = u64::MAX;

impl Entry {
    pub fn from_path(path: &Path) -> Entry {
        let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let lst = fs::symlink_metadata(path).ok();
        Self::filled(name, path.to_string_lossy().into_owned(), lst)
    }

    fn filled(name: String, path: String, lst: Option<fs::Metadata>) -> Entry {
        let is_link = lst.as_ref().map_or(false, |m| m.file_type().is_symlink());
        let mut broken = lst.is_none();
        let mut st = lst.as_ref().map(stat_of);
        let mut is_dir = lst.as_ref().map_or(false, |m| m.is_dir());
        if is_link {
            match fs::metadata(&path) {
                Ok(target) => {
                    st = Some(stat_of(&target));
                    is_dir = target.is_dir();
                }
                Err(_) => broken = true,
            }
        }
        let cell = OnceLock::new();
        let _ = cell.set(st);
        Entry {
            lower: name.to_lowercase(),
            name,
            path,
            is_dir: is_dir && !broken,
            is_link,
            st: cell,
            link_broken: broken,
            size_override: AtomicU64::new(NO_SIZE),
            member: None,
        }
    }

    pub fn from_dirent(de: &fs::DirEntry) -> Entry {
        let name = de.file_name().to_string_lossy().into_owned();
        let path = de.path().to_string_lossy().into_owned();
        match de.file_type() {
            Ok(ft) if !ft.is_symlink() => Entry {
                lower: name.to_lowercase(),
                name,
                path,
                is_dir: ft.is_dir(),
                is_link: false,
                st: OnceLock::new(),
                link_broken: false,
                size_override: AtomicU64::new(NO_SIZE),
                member: None,
            },
            _ => {
                let lst = fs::symlink_metadata(de.path()).ok();
                Self::filled(name, path, lst)
            }
        }
    }

    pub fn archive_member(archive: Arc<Archive>, m: &crate::archives::MemberInfo, cache: Arc<MemberCache>) -> Entry {
        let name = m.name.rsplit('/').next().unwrap_or(&m.name).to_string();
        let cell = OnceLock::new();
        let _ = cell.set(Some(Stat { size: m.size, mtime: if m.mtime > 0.0 { m.mtime } else { archive.mtime }, mode: m.mode }));
        Entry {
            lower: name.to_lowercase(),
            name,
            path: format!("{}::{}", archive.path, m.name),
            is_dir: m.is_dir,
            is_link: false,
            st: cell,
            link_broken: false,
            size_override: AtomicU64::new(NO_SIZE),
            member: Some(Member { archive, name: m.name.clone(), cache }),
        }
    }

    pub fn in_archive(&self) -> bool {
        self.member.is_some()
    }

    fn stat(&self) -> Option<Stat> {
        *self.st.get_or_init(|| fs::symlink_metadata(&self.path).ok().map(|m| stat_of(&m)))
    }

    pub fn broken(&self) -> bool {
        self.link_broken || self.stat().is_none()
    }

    pub fn size(&self) -> u64 {
        let o = self.size_override.load(Ordering::Relaxed);
        if o != NO_SIZE {
            return o;
        }
        self.stat().map_or(0, |s| s.size)
    }

    pub fn set_size(&self, v: u64) {
        self.size_override.store(v, Ordering::Relaxed);
    }

    pub fn mtime(&self) -> f64 {
        self.stat().map_or(0.0, |s| s.mtime)
    }

    pub fn mode(&self) -> u32 {
        self.stat().map_or(0, |s| s.mode)
    }

    pub fn is_exec(&self) -> bool {
        self.mode() & 0o100 != 0 && !self.is_dir
    }

    pub fn is_regular(&self) -> bool {
        self.mode() & libc::S_IFMT == libc::S_IFREG
    }

    /// A real file with this entry's content (archive members are extracted).
    pub fn local_path(&self) -> Result<String, String> {
        match &self.member {
            None => Ok(self.path.clone()),
            Some(m) => m.cache.materialize(&m.archive, &m.name),
        }
    }

    /// The first bytes of an archive member.
    pub fn head(&self, limit: usize) -> Result<Vec<u8>, String> {
        match &self.member {
            Some(m) => m.archive.read(&m.name, Some(limit)),
            None => {
                use std::io::Read;
                let mut f = fs::File::open(&self.path).map_err(|e| crate::util::strerror(&e))?;
                let mut buf = Vec::new();
                f.by_ref().take(limit as u64).read_to_end(&mut buf).map_err(|e| crate::util::strerror(&e))?;
                Ok(buf)
            }
        }
    }
}

pub type Entries = Vec<Arc<Entry>>;

/// Every entry in directory (hidden ones too).
pub fn read_dir(directory: &str) -> Result<Entries, String> {
    match fs::read_dir(directory) {
        Ok(it) => Ok(it.filter_map(|de| de.ok()).map(|de| Arc::new(Entry::from_dirent(&de))).collect()),
        Err(e) => Err(format!("Cannot read {directory}: {}", crate::util::strerror(&e))),
    }
}

/// Recently read folders, so filtering, sorting and coming back are instant.
/// A cached listing is used while the folder's own mtime is unchanged and it
/// is younger than max_age.
pub struct DirCache {
    capacity: usize,
    max_age: f64,
    entries: Vec<(String, (i128, Instant, Entries))>,
}

impl DirCache {
    pub fn new() -> DirCache {
        DirCache { capacity: 16, max_age: 10.0, entries: Vec::new() }
    }

    pub fn get(&mut self, directory: &str, fresh: bool) -> Result<Entries, String> {
        let mtime = match fs::metadata(directory) {
            Ok(m) => m.mtime() as i128 * 1_000_000_000 + m.mtime_nsec() as i128,
            Err(e) => return Err(format!("Cannot read {directory}: {}", crate::util::strerror(&e))),
        };
        if !fresh {
            if let Some((_, (mt, at, entries))) = self.entries.iter().find(|(d, _)| d == directory) {
                if *mt == mtime && at.elapsed().as_secs_f64() < self.max_age {
                    return Ok(entries.clone());
                }
            }
        }
        let entries = read_dir(directory)?;
        self.entries.retain(|(d, _)| d != directory);
        self.entries.push((directory.to_string(), (mtime, Instant::now(), entries.clone())));
        while self.entries.len() > self.capacity {
            self.entries.remove(0);
        }
        Ok(entries)
    }
}

fn type_key(e: &Entry) -> (&str, &str) {
    let lower = e.lower.as_str();
    match lower.rfind('.') {
        Some(dot) if dot > 0 => (&lower[dot + 1..], lower),
        _ => ("", lower),
    }
}

/// Filter and sort entries; folders first.
pub fn arrange(entries: &Entries, show_hidden: bool, name_filter: &str, sort_mode: &str, reverse: bool) -> Entries {
    let f = name_filter.to_lowercase();
    let mut out: Entries = entries
        .iter()
        .filter(|e| show_hidden || !e.name.starts_with('.'))
        .filter(|e| f.is_empty() || e.lower.contains(&f))
        .cloned()
        .collect();
    match sort_mode {
        "size" => out.sort_by(|a, b| a.size().cmp(&b.size()).then_with(|| a.lower.cmp(&b.lower))),
        "modified" => out.sort_by(|a, b| {
            a.mtime().partial_cmp(&b.mtime()).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.lower.cmp(&b.lower))
        }),
        "type" => out.sort_by(|a, b| type_key(a).cmp(&type_key(b))),
        _ => out.sort_by(|a, b| a.lower.cmp(&b.lower)),
    }
    if reverse {
        // Python's sorted(reverse=True) keeps equal items in their original order
        out = stable_reverse(out, sort_mode);
    }
    let (dirs, files): (Entries, Entries) = out.into_iter().partition(|e| e.is_dir);
    dirs.into_iter().chain(files).collect()
}

fn stable_reverse(sorted: Entries, mode: &str) -> Entries {
    // reverse the order of groups of equal keys, keeping each group's order
    let key_eq = |a: &Entry, b: &Entry| match mode {
        "size" => a.size() == b.size() && a.lower == b.lower,
        "modified" => a.mtime() == b.mtime() && a.lower == b.lower,
        "type" => type_key(a) == type_key(b),
        _ => a.lower == b.lower,
    };
    let mut groups: Vec<Entries> = Vec::new();
    for e in sorted {
        match groups.last_mut() {
            Some(g) if key_eq(&g[0], &e) => g.push(e),
            _ => groups.push(vec![e]),
        }
    }
    groups.into_iter().rev().flatten().collect()
}

/// An error message, or None if name is usable as a file name.
pub fn check_name(name: &str) -> Option<&'static str> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') {
        Some("Invalid name")
    } else {
        None
    }
}

pub fn exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

pub fn make_file(directory: &str, name: &str) -> Result<(), String> {
    let path = Path::new(directory).join(name);
    if exists(&path) {
        return Err(format!("Already exists: {name}"));
    }
    fs::OpenOptions::new().write(true).create_new(true).open(&path).map(|_| ()).map_err(|e| format!("Error: {}", crate::util::strerror(&e)))
}

pub fn make_dir(directory: &str, name: &str) -> Result<(), String> {
    fs::create_dir(Path::new(directory).join(name)).map_err(|e| format!("Error: {}", crate::util::strerror(&e)))
}

pub fn rename(path: &str, new_name: &str) -> Result<(), String> {
    let dest = Path::new(path).parent().unwrap_or(Path::new("/")).join(new_name);
    if exists(&dest) {
        return Err(format!("Already exists: {new_name}"));
    }
    fs::rename(path, &dest).map_err(|e| format!("Error: {}", crate::util::strerror(&e)))
}

pub fn remove_any(p: &Path) -> std::io::Result<()> {
    let m = fs::symlink_metadata(p)?;
    if m.is_dir() {
        fs::remove_dir_all(p)
    } else {
        fs::remove_file(p)
    }
}

/// The number of paths that failed.
pub fn delete_paths(paths: &[String]) -> usize {
    paths.iter().filter(|p| remove_any(Path::new(p)).is_err()).count()
}

pub fn split_ext(name: &str) -> (&str, &str) {
    // like os.path.splitext: a leading dot is not an extension
    let start = name.len() - name.trim_start_matches('.').len();
    match name[start..].rfind('.') {
        Some(i) => name.split_at(start + i),
        None => (name, ""),
    }
}

pub fn unique_dest(directory: &str, name: &str) -> PathBuf {
    let dest = Path::new(directory).join(name);
    if !exists(&dest) {
        return dest;
    }
    let (base, ext) = split_ext(name);
    let mut i = 1;
    loop {
        let label = if i == 1 { String::new() } else { format!(" {i}") };
        let cand = Path::new(directory).join(format!("{base} (copy{label}){ext}"));
        if !exists(&cand) {
            return cand;
        }
        i += 1;
    }
}

/// "drwxr-xr-x", like Python's stat.filemode.
pub fn filemode(mode: u32) -> String {
    let kind = match mode & libc::S_IFMT {
        libc::S_IFDIR => 'd',
        libc::S_IFLNK => 'l',
        libc::S_IFCHR => 'c',
        libc::S_IFBLK => 'b',
        libc::S_IFIFO => 'p',
        libc::S_IFSOCK => 's',
        _ => '-',
    };
    let mut s = String::from(kind);
    let bits = [(0o400, 'r'), (0o200, 'w'), (0o100, 'x'), (0o040, 'r'), (0o020, 'w'), (0o010, 'x'), (0o004, 'r'), (0o002, 'w'), (0o001, 'x')];
    for (i, (bit, c)) in bits.iter().enumerate() {
        let on = mode & bit != 0;
        let special = match i {
            2 => Some((0o4000, 's', 'S')),
            5 => Some((0o2000, 's', 'S')),
            8 => Some((0o1000, 't', 'T')),
            _ => None,
        };
        match special {
            Some((sb, lower, upper)) if mode & sb != 0 => s.push(if on { lower } else { upper }),
            _ => s.push(if on { *c } else { '-' }),
        }
    }
    s
}

pub fn is_executable_file(p: &Path) -> bool {
    fs::metadata(p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

#[allow(dead_code)]
pub fn is_special(m: &fs::Metadata) -> bool {
    let ft = m.file_type();
    ft.is_fifo() || ft.is_socket() || ft.is_block_device() || ft.is_char_device()
}

/// Remembered per (path -> value) for a short while.
pub type Remember = HashMap<String, String>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrange_sorts_folders_first() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["b.txt", "a.py", "Makefile", "c.md", ".hidden"] {
            fs::write(dir.path().join(n), "x").unwrap();
        }
        fs::create_dir(dir.path().join("z")).unwrap();
        let entries = read_dir(dir.path().to_str().unwrap()).unwrap();
        let names = |es: &Entries| es.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&arrange(&entries, false, "", "name", false)), ["z", "a.py", "b.txt", "c.md", "Makefile"]);
        assert_eq!(names(&arrange(&entries, false, "", "type", false)), ["z", "Makefile", "c.md", "a.py", "b.txt"]);
        assert!(names(&arrange(&entries, true, "", "name", false)).contains(&".hidden".to_string()));
        assert_eq!(names(&arrange(&entries, false, "MAKE", "name", false)), ["Makefile"]);
    }

    #[test]
    fn unique_and_names() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_str().unwrap();
        fs::write(dir.path().join("a.txt"), "x").unwrap();
        assert_eq!(unique_dest(d, "b.txt"), dir.path().join("b.txt"));
        assert_eq!(unique_dest(d, "a.txt"), dir.path().join("a (copy).txt"));
        fs::write(dir.path().join("a (copy).txt"), "x").unwrap();
        assert_eq!(unique_dest(d, "a.txt"), dir.path().join("a (copy 2).txt"));
        assert!(check_name("ok.txt").is_none());
        for bad in ["", ".", "..", "a/b"] {
            assert!(check_name(bad).is_some());
        }
        assert_eq!(split_ext(".bashrc"), (".bashrc", ""));
        assert_eq!(split_ext("a.tar.gz"), ("a.tar", ".gz"));
        assert_eq!(human_size(1000), "1000B");
        assert_eq!(human_size(300_000), "293.0K");
        assert_eq!(filemode(0o40755), "drwxr-xr-x");
    }
}
