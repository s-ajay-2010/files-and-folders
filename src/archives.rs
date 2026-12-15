//! Read-only access to archives, so fx can browse inside them like folders.
//!
//!   zip family   zip, jar, apk, whl, epub, cbz, docx/xlsx/pptx, odt/ods/odp …
//!   tar family   tar, tar.gz/tgz, tar.bz2, tar.xz, tar.zst
//!   single file  .gz .bz2 .xz .zst: one member, the decompressed file
//!   7-Zip        7z, rar, iso, cab, deb, rpm, cpio … when the 7z program exists
//!
//! Members are read on demand; MemberCache extracts one to a private
//! temporary folder when something needs a real file. Nothing in an archive
//! is ever changed. Creating archives (compress) is at the end.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use crate::jobs::{JobError, JobState};
use crate::util::{basename, strerror};

const ZIP_EXTS: &[&str] = &[".zip", ".jar", ".war", ".ear", ".apk", ".aar", ".whl", ".egg", ".epub", ".cbz",
    ".xpi", ".crx", ".nupkg", ".vsix", ".ipa", ".docx", ".xlsx", ".pptx", ".odt", ".ods", ".odp", ".odg", ".kmz",
    ".3mf", ".sketch"];
const TAR_EXTS: &[&str] = &[".tar", ".tgz", ".tbz", ".tbz2", ".txz", ".tzst", ".tar.gz", ".tar.bz2", ".tar.xz",
    ".tar.zst", ".tar.zstd"];
const SINGLE_EXTS: &[&str] = &[".gz", ".bz2", ".xz", ".lzma", ".zst"];
const SEVENZIP_EXTS: &[&str] = &[".7z", ".rar", ".iso", ".cab", ".deb", ".rpm", ".cpio", ".arj", ".lzh", ".wim",
    ".msi", ".dmg", ".vhd"];

pub fn ext_of(name: &str) -> String {
    let low = name.to_lowercase();
    for double in [".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tar.zstd"] {
        if low.ends_with(double) {
            return double.to_string();
        }
    }
    let (_, ext) = crate::fs::split_ext(&low);
    ext.to_string()
}

pub fn sevenzip() -> Option<PathBuf> {
    crate::util::which("7z").or_else(|| crate::util::which("7zz")).or_else(|| crate::util::which("7za"))
}

pub fn is_archive(name: &str) -> bool {
    let ext = ext_of(name);
    let e = ext.as_str();
    ZIP_EXTS.contains(&e) || TAR_EXTS.contains(&e) || SINGLE_EXTS.contains(&e)
        || (SEVENZIP_EXTS.contains(&e) && sevenzip().is_some())
}

/// Normalise a member path; drop '..', '.', empty parts and leading '/'.
pub fn clean_name(name: &str) -> String {
    name.replace('\\', "/").split('/').filter(|p| !matches!(*p, "" | "." | "..")).collect::<Vec<_>>().join("/")
}

#[derive(Clone, Debug)]
pub struct MemberInfo {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: f64,
    pub mode: u32,
    pub link: Option<String>,
    raw: String, // the backend's own name
}

impl MemberInfo {
    fn new(name: &str, is_dir: bool, size: u64, mtime: f64, mode: u32, link: Option<String>) -> MemberInfo {
        let mode = if mode != 0 { mode } else if is_dir { libc::S_IFDIR | 0o755 } else { libc::S_IFREG | 0o644 };
        MemberInfo { name: name.to_string(), is_dir, size, mtime, mode, link, raw: name.to_string() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Zip,
    Tar,
    Single,
    SevenZip,
}

pub struct Archive {
    pub path: String,
    pub mtime: f64,
    pub kind: String, // shown to the user: ZIP, TAR, GZ, 7-Zip …
    backend: Kind,
    members: Vec<MemberInfo>,
    index: HashMap<String, usize>,
    kids: HashMap<String, Vec<usize>>,
}

pub fn open_archive(path: &str) -> Result<Archive, String> {
    let ext = ext_of(&basename(path));
    let e = ext.as_str();
    let (backend, kind) = if TAR_EXTS.contains(&e) {
        (Kind::Tar, "TAR".to_string())
    } else if ZIP_EXTS.contains(&e) {
        (Kind::Zip, "ZIP".to_string())
    } else if SINGLE_EXTS.contains(&e) {
        (Kind::Single, e[1..].to_uppercase())
    } else if SEVENZIP_EXTS.contains(&e) && sevenzip().is_some() {
        (Kind::SevenZip, "7-Zip".to_string())
    } else {
        return Err("not an archive fx can open".into());
    };
    let meta = fs::metadata(path).map_err(|e| strerror(&e))?;
    let mtime = meta.mtime() as f64;
    let listed = match backend {
        Kind::Zip => list_zip(path)?,
        Kind::Tar => list_tar(path)?,
        Kind::Single => list_single(path, &ext)?,
        Kind::SevenZip => list_7z(path)?,
    };
    let mut a = Archive {
        path: path.to_string(),
        mtime,
        kind,
        backend,
        members: Vec::new(),
        index: HashMap::new(),
        kids: HashMap::new(),
    };
    for mut m in listed {
        let name = clean_name(&m.name);
        if name.is_empty() {
            continue;
        }
        m.name = name.clone();
        match a.index.get(&name) {
            Some(&i) => a.members[i] = m,
            None => {
                a.index.insert(name.clone(), a.members.len());
                a.members.push(m);
            }
        }
        // folders the archive only implies
        let mut parent = crate::util::dirname(&format!("/{name}"))[1..].to_string();
        while !parent.is_empty() && !a.index.contains_key(&parent) {
            a.index.insert(parent.clone(), a.members.len());
            a.members.push(MemberInfo::new(&parent, true, 0, 0.0, 0, None));
            parent = crate::util::dirname(&format!("/{parent}"))[1..].to_string();
        }
    }
    for (i, m) in a.members.iter().enumerate() {
        let parent = crate::util::dirname(&format!("/{}", m.name))[1..].to_string();
        a.kids.entry(parent).or_default().push(i);
    }
    Ok(a)
}

impl Archive {
    /// Direct children of folder prefix ('' is the top).
    pub fn children(&self, prefix: &str) -> Vec<&MemberInfo> {
        self.kids.get(prefix.trim_matches('/')).map(|v| v.iter().map(|&i| &self.members[i]).collect()).unwrap_or_default()
    }

    pub fn get(&self, name: &str) -> Option<&MemberInfo> {
        self.index.get(name).map(|&i| &self.members[i])
    }

    pub fn files(&self) -> impl Iterator<Item = &MemberInfo> {
        self.members.iter().filter(|m| !m.is_dir)
    }

    pub fn summary(&self) -> (usize, u64) {
        let mut count = 0;
        let mut total = 0;
        for m in self.files() {
            count += 1;
            total += m.size;
        }
        (count, total)
    }

    pub fn read(&self, name: &str, limit: Option<usize>) -> Result<Vec<u8>, String> {
        let m = self.get(name).ok_or("not a file")?;
        if m.is_dir {
            return Err("not a file".into());
        }
        if let Some(l) = &m.link {
            return Err(format!("symlink to {l}"));
        }
        match self.backend {
            Kind::Zip => read_zip(&self.path, &m.raw, limit),
            Kind::Tar => read_tar(&self.path, &m.raw, limit),
            Kind::Single => read_single(&self.path, limit),
            Kind::SevenZip => read_7z(&self.path, &m.raw, limit),
        }
    }

    /// Write member name (a file, or a folder with everything in it) to dest.
    pub fn extract(&self, name: &str, dest: &Path) -> Result<(), String> {
        let m = self.get(name).ok_or("not in the archive")?;
        if !m.is_dir {
            if m.link.is_some() {
                return Ok(()); // symlinks are not recreated
            }
            let data = self.read(name, None)?;
            fs::write(dest, data).map_err(|e| strerror(&e))?;
            if m.mtime > 0.0 {
                set_mtime(dest, m.mtime);
            }
            return Ok(());
        }
        fs::create_dir_all(dest).map_err(|e| strerror(&e))?;
        for child in self.children(name) {
            self.extract(&child.name, &dest.join(basename(&child.name)))?;
        }
        Ok(())
    }
}

pub fn set_mtime(p: &Path, t: f64) {
    let times = [
        libc::timespec { tv_sec: t as libc::time_t, tv_nsec: ((t.fract()) * 1e9) as libc::c_long },
        libc::timespec { tv_sec: t as libc::time_t, tv_nsec: ((t.fract()) * 1e9) as libc::c_long },
    ];
    if let Ok(c) = std::ffi::CString::new(p.to_string_lossy().as_bytes()) {
        unsafe { libc::utimensat(libc::AT_FDCWD, c.as_ptr(), times.as_ptr(), 0) };
    }
}

// ---------------------------------------------------------------------------
// zip
// ---------------------------------------------------------------------------

fn zip_err(e: zip::result::ZipError) -> String {
    match e {
        zip::result::ZipError::Io(io) => strerror(&io),
        zip::result::ZipError::UnsupportedArchive(m) if m.contains("assword") || m.contains("ncrypt") => "encrypted".into(),
        other => other.to_string(),
    }
}

fn list_zip(path: &str) -> Result<Vec<MemberInfo>, String> {
    let f = File::open(path).map_err(|e| strerror(&e))?;
    let mut z = zip::ZipArchive::new(BufReader::new(f)).map_err(zip_err)?;
    let mut out = Vec::new();
    for i in 0..z.len() {
        let e = match z.by_index_raw(i) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let Ok(name) = e.name().map(|n| n.into_owned()) else { continue }; // a name zip can't decode
        let mode = e.unix_mode().unwrap_or(0);
        let is_link = mode & libc::S_IFMT == libc::S_IFLNK;
        let mtime = e
            .last_modified()
            .filter(|d| d.year() > 1980)
            .map(|d| zip_time(d.year() as i32, d.month() as i32, d.day() as i32, d.hour() as i32, d.minute() as i32, d.second() as i32))
            .unwrap_or(0.0);
        let mut m = MemberInfo::new(&name, e.is_dir(), e.size(), mtime, if is_link || mode == 0 { 0 } else { mode }, if is_link { Some("?".into()) } else { None });
        m.raw = name;
        out.push(m);
    }
    Ok(out)
}

/// Local time -> epoch seconds (like time.mktime).
fn zip_time(y: i32, mo: i32, d: i32, h: i32, mi: i32, s: i32) -> f64 {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = y - 1900;
    tm.tm_mon = mo - 1;
    tm.tm_mday = d;
    tm.tm_hour = h;
    tm.tm_min = mi;
    tm.tm_sec = s;
    tm.tm_isdst = -1;
    unsafe { libc::mktime(&mut tm) as f64 }
}

fn read_limited<R: Read>(mut r: R, limit: Option<usize>) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    match limit {
        Some(n) => {
            r.take(n as u64).read_to_end(&mut buf)?;
        }
        None => {
            r.read_to_end(&mut buf)?;
        }
    }
    Ok(buf)
}

fn read_zip(path: &str, raw: &str, limit: Option<usize>) -> Result<Vec<u8>, String> {
    let f = File::open(path).map_err(|e| strerror(&e))?;
    let mut z = zip::ZipArchive::new(BufReader::new(f)).map_err(zip_err)?;
    let e = z.by_name(raw).map_err(zip_err)?;
    if e.encrypted() {
        return Err("encrypted".into());
    }
    read_limited(e, limit).map_err(|e| strerror(&e))
}

// ---------------------------------------------------------------------------
// tar and single compressed files
// ---------------------------------------------------------------------------

/// A reader that decompresses whatever the file is (found from its first bytes).
fn decompressed(path: &str) -> Result<Box<dyn Read>, String> {
    let mut f = File::open(path).map_err(|e| strerror(&e))?;
    let mut magic = [0u8; 6];
    let n = f.read(&mut magic).map_err(|e| strerror(&e))?;
    drop(f);
    let f = BufReader::new(File::open(path).map_err(|e| strerror(&e))?);
    let m = &magic[..n];
    Ok(if m.starts_with(&[0x1f, 0x8b]) {
        Box::new(flate2::read::MultiGzDecoder::new(f))
    } else if m.starts_with(b"BZh") {
        Box::new(bzip2::read::MultiBzDecoder::new(f))
    } else if m.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0]) {
        Box::new(xz2::read::XzDecoder::new_multi_decoder(f))
    } else if m.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Box::new(zstd::stream::read::Decoder::new(f).map_err(|e| strerror(&e))?)
    } else if m.starts_with(&[0x5d, 0, 0]) {
        let stream = xz2::stream::Stream::new_lzma_decoder(u64::MAX).map_err(|e| e.to_string())?;
        Box::new(xz2::read::XzDecoder::new_stream(f, stream))
    } else {
        Box::new(f)
    })
}

fn list_tar(path: &str) -> Result<Vec<MemberInfo>, String> {
    let mut t = tar::Archive::new(decompressed(path)?);
    let mut out = Vec::new();
    for e in t.entries().map_err(|e| strerror(&e))? {
        let e = e.map_err(|e| strerror(&e))?;
        let h = e.header();
        let et = h.entry_type();
        let name = e.path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let is_dir = et.is_dir();
        let is_sym = et.is_symlink();
        if !(et.is_file() || is_dir || is_sym || et.is_hard_link()) {
            continue; // devices, fifos: skip
        }
        let link = if is_sym { e.link_name().ok().flatten().map(|p| p.to_string_lossy().into_owned()) } else { None };
        let mode = h.mode().unwrap_or(0o644) & 0o7777;
        let kind = if is_dir { libc::S_IFDIR } else { libc::S_IFREG };
        let mut m = MemberInfo::new(&name, is_dir, h.size().unwrap_or(0), h.mtime().unwrap_or(0) as f64, kind | mode, link.or(if is_sym { Some("?".into()) } else { None }));
        m.raw = name;
        out.push(m);
    }
    Ok(out)
}

fn read_tar(path: &str, raw: &str, limit: Option<usize>) -> Result<Vec<u8>, String> {
    let mut t = tar::Archive::new(decompressed(path)?);
    for e in t.entries().map_err(|e| strerror(&e))? {
        let e = e.map_err(|e| strerror(&e))?;
        let name = e.path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        if name == raw {
            if e.header().entry_type().is_hard_link() {
                return Err("cannot read this member".into());
            }
            return read_limited(e, limit).map_err(|e| strerror(&e));
        }
    }
    Err("cannot read this member".into())
}

fn list_single(path: &str, ext: &str) -> Result<Vec<MemberInfo>, String> {
    let meta = fs::metadata(path).map_err(|e| strerror(&e))?;
    let base = basename(path);
    let (stem, _) = crate::fs::split_ext(&base);
    let name = if stem.is_empty() { "content".to_string() } else { stem.to_string() };
    let mut size = 0;
    if ext == ".gz" {
        // gzip stores the size (mod 4 GiB) at the end
        if let Ok(data) = fs::read(path) {
            if data.len() >= 4 {
                let t = &data[data.len() - 4..];
                size = u32::from_le_bytes([t[0], t[1], t[2], t[3]]) as u64;
            }
        }
    }
    let mut r = decompressed(path)?;
    let mut probe = [0u8; 1];
    r.read(&mut probe).map_err(|e| format!("{e}"))?; // a broken file fails now, not later
    Ok(vec![MemberInfo::new(&name, false, size, meta.mtime() as f64, 0, None)])
}

fn read_single(path: &str, limit: Option<usize>) -> Result<Vec<u8>, String> {
    read_limited(decompressed(path)?, limit).map_err(|e| format!("{e}"))
}

// ---------------------------------------------------------------------------
// 7-Zip (via the 7z program)
// ---------------------------------------------------------------------------

fn list_7z(path: &str) -> Result<Vec<MemberInfo>, String> {
    let exe = sevenzip().ok_or("7z not installed")?;
    let out = Command::new(exe)
        .args(["l", "-slt", "-ba", "-sccUTF-8", "-p", path])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("7z failed ({})", strerror(&e)))?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut members = Vec::new();
    let mut block: HashMap<String, String> = HashMap::new();
    for line in text.lines().chain(std::iter::once("")) {
        if line.trim().is_empty() {
            if let Some(p) = block.get("Path") {
                let attrs = block.get("Attributes").cloned().unwrap_or_default();
                let is_dir = block.get("Folder").map(|s| s == "+").unwrap_or(false) || attrs.starts_with('D');
                let size = block.get("Size").and_then(|s| s.parse().ok()).unwrap_or(0);
                let mtime = block.get("Modified").map(|m| parse_7z_time(m)).unwrap_or(0.0);
                let mut m = MemberInfo::new(p, is_dir, size, mtime, 0, None);
                m.raw = p.clone();
                members.push(m);
            }
            block.clear();
        } else if let Some((k, v)) = line.split_once(" = ") {
            block.insert(k.trim().to_string(), v.to_string());
        }
    }
    if members.is_empty() && text.trim().is_empty() {
        return Err("7z could not list it".into());
    }
    Ok(members)
}

fn parse_7z_time(s: &str) -> f64 {
    // "2024-01-31 12:34:56"
    let s: String = s.chars().take(19).collect();
    let nums: Vec<i32> = s.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect();
    if nums.len() < 6 {
        return 0.0;
    }
    zip_time(nums[0], nums[1], nums[2], nums[3], nums[4], nums[5])
}

fn read_7z(path: &str, raw: &str, limit: Option<usize>) -> Result<Vec<u8>, String> {
    let exe = sevenzip().ok_or("7z not installed")?;
    let mut child = Command::new(exe)
        .args(["x", "-so", "-sccUTF-8", "-spd", "-p", path, "--", raw])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("7z failed ({})", strerror(&e)))?;
    let data = read_limited(child.stdout.take().unwrap(), limit).map_err(|e| strerror(&e))?;
    let _ = child.kill();
    let _ = child.wait();
    Ok(data)
}

// ---------------------------------------------------------------------------
// extracted copies of members
// ---------------------------------------------------------------------------

/// Private temporary folder for extracted members, removed when fx exits.
/// Folders of extracted members, so a fatal signal can delete them too
/// (normally each is removed when its MemberCache is dropped).
static TEMP_ROOTS: Mutex<Vec<std::path::PathBuf>> = Mutex::new(Vec::new());

pub fn cleanup() {
    for p in std::mem::take(&mut *TEMP_ROOTS.lock().unwrap_or_else(|e| e.into_inner())) {
        let _ = std::fs::remove_dir_all(p);
    }
}

pub struct MemberCache {
    root: Mutex<Option<tempfile::TempDir>>,
}

const MAX_MEMBER: u64 = 512 * 1024 * 1024;

impl MemberCache {
    pub fn new() -> MemberCache {
        MemberCache { root: Mutex::new(None) }
    }

    pub fn materialize(&self, archive: &Archive, name: &str) -> Result<String, String> {
        let member = archive.get(name).ok_or("not in the archive")?;
        if member.size > MAX_MEMBER {
            return Err("too large to extract for preview".into());
        }
        let dest = {
            let mut root = self.root.lock().unwrap();
            if root.is_none() {
                let t = tempfile::Builder::new().prefix("fx-archive-").tempdir().map_err(|e| strerror(&e))?;
                TEMP_ROOTS.lock().unwrap_or_else(|e| e.into_inner()).push(t.path().to_path_buf());
                *root = Some(t);
            }
            let dir = root.as_ref().unwrap().path().to_path_buf();
            let digest = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (&archive.path, archive.mtime.to_bits(), name).hash(&mut h);
                format!("{:016x}", h.finish())
            };
            let folder = dir.join(digest);
            let base = basename(name);
            let dest = folder.join(if base.is_empty() { "member".to_string() } else { base });
            if dest.exists() {
                return Ok(dest.to_string_lossy().into_owned());
            }
            fs::create_dir_all(&folder).map_err(|e| strerror(&e))?;
            dest
        };
        let tmp = PathBuf::from(format!("{}.part", dest.to_string_lossy()));
        archive.extract(name, &tmp)?;
        if !member.is_dir {
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o400)); // a read-only copy
        }
        fs::rename(&tmp, &dest).map_err(|e| strerror(&e))?;
        Ok(dest.to_string_lossy().into_owned())
    }
}

// ---------------------------------------------------------------------------
// creating archives
// ---------------------------------------------------------------------------

const CREATE_FORMATS: &[&str] = &[".zip", ".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tar.xz", ".txz", ".tar.zst"];

/// The extension of name that fx can create, or None.
pub fn create_format(name: &str) -> Option<String> {
    let ext = ext_of(name);
    if CREATE_FORMATS.contains(&ext.as_str()) {
        Some(ext)
    } else {
        None
    }
}

/// Reads a file in chunks, counting progress and stopping when cancelled.
struct Counting<'a, R: Read> {
    inner: R,
    job: &'a JobState,
}

impl<R: Read> Read for Counting<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.job.cancelled() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        let n = self.inner.read(buf)?;
        self.job.add_bytes(n as u64);
        Ok(n)
    }
}

/// (path on disk, name in the archive) for paths and everything under them.
fn items_for(paths: &[String]) -> Vec<(PathBuf, String)> {
    let mut items = Vec::new();
    fn walk(dir: &Path, base: &Path, items: &mut Vec<(PathBuf, String)>) {
        let mut names: Vec<_> = match fs::read_dir(dir) {
            Ok(it) => it.filter_map(|e| e.ok()).collect(),
            Err(_) => return,
        };
        names.sort_by_key(|e| e.file_name());
        let (dirs, files): (Vec<_>, Vec<_>) =
            names.into_iter().partition(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false));
        for d in &dirs {
            let p = d.path();
            items.push((p.clone(), rel(&p, base)));
        }
        for f in &files {
            let p = f.path();
            items.push((p.clone(), rel(&p, base)));
        }
        for d in dirs {
            walk(&d.path(), base, items);
        }
    }
    fn rel(p: &Path, base: &Path) -> String {
        p.strip_prefix(base).map(|r| r.to_string_lossy().into_owned()).unwrap_or_else(|_| p.to_string_lossy().into_owned())
    }
    for p in paths {
        let path = PathBuf::from(p);
        let base = path.parent().unwrap_or(Path::new("/")).to_path_buf();
        items.push((path.clone(), rel(&path, &base)));
        let m = fs::symlink_metadata(&path);
        if m.map(|m| m.is_dir()).unwrap_or(false) {
            walk(&path, &base, &mut items);
        }
    }
    items
}

fn io_err(e: io::Error) -> JobError {
    if e.kind() == io::ErrorKind::Interrupted {
        JobError::Cancelled
    } else {
        JobError::Msg(strerror(&e))
    }
}

/// Pack paths (files or folders) into dest; the format comes from its extension.
pub fn create(paths: &[String], dest: &str, job: &JobState) -> Result<(), JobError> {
    let fmt = create_format(&basename(dest)).ok_or(JobError::Msg("unknown archive type".into()))?;
    let items = items_for(paths);
    let out = fs::OpenOptions::new().write(true).create_new(true).open(dest).map_err(io_err)?;
    if fmt == ".zip" {
        let mut z = zip::ZipWriter::new(out);
        for (path, arc) in &items {
            job.check()?;
            let m = match fs::symlink_metadata(path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if m.file_type().is_symlink() {
                continue;
            }
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .unix_permissions(m.mode() & 0o7777)
                .large_file(m.len() >= 0xFFFF_FFFF);
            if m.is_dir() {
                z.add_directory(arc.clone() + "/", opts).map_err(|e| JobError::Msg(e.to_string()))?;
                continue;
            }
            z.start_file(arc.clone(), opts).map_err(|e| JobError::Msg(e.to_string()))?;
            let src = File::open(path).map_err(io_err)?;
            io::copy(&mut Counting { inner: src, job }, &mut z).map_err(io_err)?;
            job.add_file();
        }
        z.finish().map_err(|e| JobError::Msg(e.to_string()))?;
        return Ok(());
    }
    let writer: Box<dyn Write> = match fmt.as_str() {
        ".tar" => Box::new(out),
        ".tar.gz" | ".tgz" => Box::new(flate2::write::GzEncoder::new(out, flate2::Compression::default())),
        ".tar.bz2" => Box::new(bzip2::write::BzEncoder::new(out, bzip2::Compression::default())),
        ".tar.xz" | ".txz" => Box::new(xz2::write::XzEncoder::new(out, 6)),
        ".tar.zst" => Box::new(zstd::stream::write::Encoder::new(out, 3).map_err(io_err)?.auto_finish()),
        _ => return Err(JobError::Msg("unknown archive type".into())),
    };
    let mut t = tar::Builder::new(writer);
    t.follow_symlinks(false);
    for (path, arc) in &items {
        job.check()?;
        let m = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if m.is_file() {
            let mut h = tar::Header::new_gnu();
            h.set_metadata(&m);
            let src = File::open(path).map_err(io_err)?;
            t.append_data(&mut h, arc, Counting { inner: src, job }).map_err(io_err)?;
            job.add_file();
        } else {
            t.append_path_with_name(path, arc).map_err(io_err)?;
        }
    }
    let w = t.into_inner().map_err(io_err)?;
    drop(w); // finishes the compressor
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sanitised() {
        assert_eq!(clean_name("../../etc/passwd"), "etc/passwd");
        assert_eq!(clean_name("/a/./b//c"), "a/b/c");
        assert_eq!(ext_of("x.TAR.GZ"), ".tar.gz");
        assert!(is_archive("a.zip") && is_archive("b.tar.zst") && !is_archive("c.txt"));
    }

    #[test]
    fn zip_and_tar_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("d");
        fs::create_dir_all(src.join("inner")).unwrap();
        fs::write(src.join("a.txt"), "hello").unwrap();
        fs::write(src.join("inner/b.txt"), "world").unwrap();
        for ext in [".zip", ".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tar"] {
            let dest = dir.path().join(format!("out{ext}"));
            let job = JobState::default();
            create(&[src.to_string_lossy().into_owned()], dest.to_str().unwrap(), &job).unwrap();
            let a = open_archive(dest.to_str().unwrap()).unwrap();
            assert_eq!(a.summary(), (2, 10), "{ext}");
            assert_eq!(a.read("d/inner/b.txt", None).unwrap(), b"world", "{ext}");
            let kids: Vec<_> = a.children("d").iter().map(|m| m.name.clone()).collect();
            assert!(kids.contains(&"d/inner".to_string()), "{ext}: {kids:?}");
        }
    }

    #[test]
    fn single_gz() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("notes.txt.gz");
        let mut e = flate2::write::GzEncoder::new(File::create(&p).unwrap(), flate2::Compression::default());
        e.write_all(b"plain text").unwrap();
        e.finish().unwrap();
        let a = open_archive(p.to_str().unwrap()).unwrap();
        assert_eq!(a.kind, "GZ");
        assert_eq!(a.read("notes.txt", None).unwrap(), b"plain text");
        assert_eq!(a.summary(), (1, 10));
    }

    #[test]
    fn tar_bz2_and_xz_read() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let mut tarball = Vec::new();
        {
            let mut b = tar::Builder::new(&mut tarball);
            let mut h = tar::Header::new_gnu();
            h.set_size(5);
            h.set_mode(0o644);
            h.set_cksum();
            b.append_data(&mut h, "x/hello.txt", &b"hello"[..]).unwrap();
            b.finish().unwrap();
        }
        let bz = dir.path().join("t.tar.bz2");
        let mut e = bzip2::write::BzEncoder::new(File::create(&bz).unwrap(), bzip2::Compression::default());
        e.write_all(&tarball).unwrap();
        e.finish().unwrap();
        let xz = dir.path().join("t.tar.xz");
        let mut e = xz2::write::XzEncoder::new(File::create(&xz).unwrap(), 6);
        e.write_all(&tarball).unwrap();
        e.finish().unwrap();
        for p in [bz, xz] {
            let a = open_archive(p.to_str().unwrap()).unwrap();
            assert_eq!(a.read("x/hello.txt", None).unwrap(), b"hello", "{}", p.display());
        }
    }
}