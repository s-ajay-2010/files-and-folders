//! Move files to the trash and back, following the freedesktop.org Trash spec.
//!
//! Desktop file managers and trash-cli read the same folders, so anything fx
//! trashes shows up in your desktop's trash.
//!
//!   same filesystem as your home:  $XDG_DATA_HOME/Trash/{files,info}
//!   another filesystem:            <mount point>/.Trash/<uid>  (if the admin made one)
//!                                  or <mount point>/.Trash-<uid>

use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::util::{abspath, basename, dirname, strerror};

#[derive(Clone, Debug)]
pub struct TrashedItem {
    pub original: String,
    pub trashed: PathBuf,
    pub info: PathBuf,
}

pub fn home_trash() -> PathBuf {
    PathBuf::from(crate::util::data_home()).join("Trash")
}

fn mount_point(path: &str) -> PathBuf {
    let mut p = fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
    let dev = fs::symlink_metadata(&p).map(|m| m.dev()).unwrap_or(0);
    loop {
        let parent = match p.parent() {
            Some(x) => x.to_path_buf(),
            None => return p,
        };
        if parent == p || fs::symlink_metadata(&parent).map(|m| m.dev()).unwrap_or(0) != dev {
            return p;
        }
        p = parent;
    }
}

fn ensure(trash: PathBuf) -> std::io::Result<PathBuf> {
    for sub in ["files", "info"] {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(trash.join(sub))?;
    }
    Ok(trash)
}

/// (trash folder, top dir for another drive or None for the home trash).
fn trash_for(path: &str) -> Result<(PathBuf, Option<PathBuf>), String> {
    let home = home_trash();
    let parent = dirname(&abspath(path));
    let parent_dev = fs::symlink_metadata(&parent).map(|m| m.dev()).unwrap_or(0);
    if fs::DirBuilder::new().recursive(true).mode(0o700).create(&home).is_ok()
        && fs::symlink_metadata(&home).map(|m| m.dev()).unwrap_or(1) == parent_dev
    {
        if let Ok(t) = ensure(home) {
            return Ok((t, None));
        }
    }
    let top = mount_point(&parent);
    let uid = crate::util::uid();
    let shared = top.join(".Trash");
    if let Ok(m) = fs::symlink_metadata(&shared) {
        // spec: use $top/.Trash/$uid only if .Trash is a real, sticky folder
        if m.is_dir() && !m.file_type().is_symlink() && m.mode() & 0o1000 != 0 {
            if let Ok(t) = ensure(shared.join(uid.to_string())) {
                return Ok((t, Some(top)));
            }
        }
    }
    ensure(top.join(format!(".Trash-{uid}")))
        .map(|t| (t, Some(top.clone())))
        .map_err(|e| format!("no trash on this drive ({}); use delete permanently instead", strerror(&e)))
}

/// Percent-encode a path for .trashinfo (like urllib.parse.quote: '/' stays).
pub fn quote(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"_.-~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Move path to the trash.
pub fn trash(path: &str) -> Result<TrashedItem, String> {
    let path = abspath(path);
    if fs::symlink_metadata(&path).is_err() {
        return Err("it no longer exists".into());
    }
    let (folder, top) = trash_for(&path)?;
    let recorded = match &top {
        Some(t) => crate::util::relpath(&path, &t.to_string_lossy()),
        None => path.clone(),
    };
    let name = basename(&path);
    let (base, ext) = crate::fs::split_ext(&name);
    let mut n = 1;
    let (candidate, info, mut file) = loop {
        let candidate = if n == 1 { name.clone() } else { format!("{base}.{n}{ext}") };
        let info = folder.join("info").join(format!("{candidate}.trashinfo"));
        // creating the info file first reserves the name (spec)
        match fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&info) {
            Ok(f) => break (candidate, info, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(strerror(&e)),
        }
    };
    let when = crate::util::strftime("%Y-%m-%dT%H:%M:%S", crate::util::now());
    let _ = write!(file, "[Trash Info]\nPath={}\nDeletionDate={when}\n", quote(&recorded));
    drop(file);
    let target = folder.join("files").join(&candidate);
    if let Err(e) = fs::rename(&path, &target) {
        let _ = fs::remove_file(&info);
        return Err(strerror(&e));
    }
    Ok(TrashedItem { original: path, trashed: target, info })
}

/// Move an item back where it was (making its folder again if needed).
pub fn restore(item: &TrashedItem) -> Result<(), String> {
    if fs::symlink_metadata(&item.original).is_ok() {
        return Err(format!("{} already exists again", basename(&item.original)));
    }
    let _ = fs::create_dir_all(dirname(&item.original));
    fs::rename(&item.trashed, &item.original).map_err(|e| strerror(&e))?;
    let _ = fs::remove_file(&item.info);
    Ok(())
}

/// Undo quote(): %XX escapes back to bytes.
pub fn unquote(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// File systems on local disks: only these are searched for trash folders
/// (looking into a dead network mount can hang).
const LOCAL_FS: &[&str] = &[
    "ext2", "ext3", "ext4", "btrfs", "xfs", "f2fs", "bcachefs", "zfs", "jfs", "reiserfs", "vfat", "exfat", "ntfs", "ntfs3", "fuseblk", "hfsplus",
];

/// Mount points of local disks, from /proc/self/mountinfo text.
pub fn local_mounts(mountinfo: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in mountinfo.lines() {
        let Some((left, right)) = line.split_once(" - ") else { continue };
        let Some(point) = left.split(' ').nth(4) else { continue };
        let Some(fstype) = right.split(' ').next() else { continue };
        if LOCAL_FS.contains(&fstype) {
            // spaces and the like are written as \040 (octal)
            let b = point.as_bytes();
            let mut bytes = Vec::with_capacity(b.len());
            let mut i = 0;
            while i < b.len() {
                if b[i] == b'\\' && i + 3 < b.len() {
                    if let Ok(v) = u8::from_str_radix(&point[i + 1..i + 4], 8) {
                        bytes.push(v);
                        i += 4;
                        continue;
                    }
                }
                bytes.push(b[i]);
                i += 1;
            }
            let p = String::from_utf8_lossy(&bytes).into_owned();
            out.push(PathBuf::from(p));
        }
    }
    out
}

/// Every trash folder that exists: (folder, the drive's top for relative
/// paths; None for the home trash, whose paths are absolute).
fn trash_folders() -> Vec<(PathBuf, Option<PathBuf>)> {
    let mut out = vec![(home_trash(), None)];
    if std::env::var_os("FX_ONLY_HOME_TRASH").is_some() {
        return out; // the tests: never look at (or empty) real drives' trash
    }
    let uid = crate::util::uid();
    let mounts = fs::read_to_string("/proc/self/mountinfo").map(|t| local_mounts(&t)).unwrap_or_default();
    for top in mounts {
        for folder in [top.join(".Trash").join(uid.to_string()), top.join(format!(".Trash-{uid}"))] {
            let same = out.iter().any(|(f, _)| fs::canonicalize(f).ok() == fs::canonicalize(&folder).ok() && folder.exists());
            if !same && folder.join("info").is_dir() {
                out.push((folder, Some(top.clone())));
            }
        }
    }
    out
}

/// What one trash folder holds.
fn list_in(folder: &Path, top: Option<&Path>) -> Vec<(TrashedItem, String)> {
    let Ok(rd) = fs::read_dir(folder.join("info")) else { return Vec::new() };
    let mut items = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".trashinfo") else { continue };
        let Ok(text) = fs::read_to_string(e.path()) else { continue };
        let (mut original, mut when) = (None, String::new());
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("Path=") {
                original = Some(unquote(v.trim()));
            } else if let Some(v) = line.strip_prefix("DeletionDate=") {
                when = v.trim().to_string();
            }
        }
        let trashed = folder.join("files").join(stem);
        let Some(original) = original else { continue };
        if fs::symlink_metadata(&trashed).is_err() {
            continue;
        }
        // relative paths (other drives) are relative to the drive's top
        let original = if original.starts_with('/') {
            original
        } else {
            top.map(|t| t.join(&original)).unwrap_or_else(|| PathBuf::from("/").join(&original)).to_string_lossy().into_owned()
        };
        items.push((TrashedItem { original, trashed, info: e.path() }, when));
    }
    items
}

/// What is in the trash (your home trash and the trash folders on other
/// local drives), newest first: (item, deletion date as written).
pub fn list() -> Vec<(TrashedItem, String)> {
    let mut items: Vec<(TrashedItem, String)> = trash_folders().iter().flat_map(|(f, top)| list_in(f, top.as_deref())).collect();
    items.sort_by(|a, b| b.1.cmp(&a.1));
    items
}

/// Remove an item from the trash for good.
pub fn purge(item: &TrashedItem) -> Result<(), String> {
    crate::fs::remove_any(&item.trashed).map_err(|e| strerror(&e))?;
    let _ = fs::remove_file(&item.info);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_and_restore() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("XDG_DATA_HOME", dir.path().join("data"));
        std::env::set_var("FX_ONLY_HOME_TRASH", "1"); // not this machine's other drives
        let f = dir.path().join("a b.txt");
        fs::write(&f, "x").unwrap();
        let item = trash(f.to_str().unwrap()).unwrap();
        assert!(!f.exists() && item.trashed.exists());
        let info = fs::read_to_string(&item.info).unwrap();
        assert!(info.contains("Path=") && info.contains("a%20b.txt"), "{info}");
        fs::write(&f, "again").unwrap();
        assert!(restore(&item).is_err());
        fs::remove_file(&f).unwrap();
        let listed = list();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].0.original, item.original);
        restore(&item).unwrap();
        assert!(f.exists() && !item.info.exists());
        assert!(list().is_empty());
        assert_eq!(unquote("a%20b%2"), "a b%2");
    }

    #[test]
    fn mounts_and_other_drive_trash() {
        let info = "28 34 0:26 / /proc rw - proc proc rw\n\
                    40 34 8:2 / / rw - btrfs /dev/sda2 rw\n\
                    41 34 8:3 / /mnt/My\\040Disk rw - ext4 /dev/sdb1 rw\n\
                    43 34 8:4 / /mnt/Fotos-Müller rw - exfat /dev/sdc1 rw\n\
                    42 34 0:50 / /net/share rw - nfs4 server:/x rw\n";
        assert_eq!(local_mounts(info), vec![PathBuf::from("/"), PathBuf::from("/mnt/My Disk"), PathBuf::from("/mnt/Fotos-Müller")]);

        // another drive's trash: paths relative to the drive's top
        let drive = tempfile::tempdir().unwrap();
        let folder = drive.path().join(".Trash-1000");
        fs::create_dir_all(folder.join("info")).unwrap();
        fs::create_dir_all(folder.join("files")).unwrap();
        fs::write(folder.join("files/photo.jpg"), "x").unwrap();
        fs::write(folder.join("info/photo.jpg.trashinfo"), "[Trash Info]\nPath=pics/photo%201.jpg\nDeletionDate=2026-12-15T10:00:00\n").unwrap();
        let items = list_in(&folder, Some(drive.path()));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].0.original, drive.path().join("pics/photo 1.jpg").to_string_lossy());
        // restoring puts it back on that drive, making the folder again
        restore(&items[0].0).unwrap();
        assert!(drive.path().join("pics/photo 1.jpg").exists());
    }
}