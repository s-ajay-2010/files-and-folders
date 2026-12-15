//! Details about one entry, for the info popup (i): type, sizes, dates,
//! permissions, owner, link target, git state, and details for pictures,
//! PDFs, video/audio and archives.

use std::os::unix::fs::MetadataExt;
use std::process::{Command, Stdio};

use crate::app::App;
use crate::fs::{human_size, thousands, Entry};

fn when(t: f64) -> String {
    if t > 0.0 {
        crate::util::strftime("%Y-%m-%d %H:%M:%S", t)
    } else {
        "?".into()
    }
}

pub fn file_type(path: &str) -> String {
    if crate::util::which("file").is_some() {
        if let Ok(out) = Command::new("file").args(["-b", path]).stdin(Stdio::null()).stderr(Stdio::null()).output() {
            let t = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !t.is_empty() {
                return t;
            }
        }
    }
    "unknown".into()
}

pub fn describe(app: &mut App, e: &Entry) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = vec![("Name".into(), e.name.clone())];
    if let Some(m) = &e.member {
        rows.push(("Inside".into(), format!("{} archive {}", m.archive.kind, m.archive.path)));
        rows.push(("Path in archive".into(), m.name.clone()));
        rows.push(("Size".into(), format!("{} ({} bytes, unpacked)", human_size(e.size()), thousands(e.size()))));
        rows.push(("Modified".into(), when(e.mtime())));
        return rows;
    }
    let st = match std::fs::symlink_metadata(&e.path) {
        Ok(m) => m,
        Err(err) => {
            rows.push(("Error".into(), crate::util::strerror(&err)));
            return rows;
        }
    };
    rows.push(("Location".into(), crate::util::dirname(&e.path)));
    if e.is_link {
        if let Ok(t) = std::fs::read_link(&e.path) {
            rows.push(("Link to".into(), format!("{}{}", t.display(), if e.broken() { "  (missing)" } else { "" })));
        }
    }
    rows.push(("Type".into(), if e.is_dir { "folder".into() } else { file_type(&e.path) }));
    if e.is_dir {
        let total = app.files.sizer.size(&e.path, e.mtime());
        let count = std::fs::read_dir(&e.path).map(|it| it.count().to_string()).unwrap_or_else(|_| "?".into());
        rows.push(("Contains".into(), format!("{count} item(s)")));
        let keys = app.cfg.keymap.keys_for("dir_sizes");
        rows.push((
            "Size".into(),
            match (total, app.files.sizer.estimate(&e.path, e.mtime())) {
                (Some(t), _) => format!("{} ({} bytes)", human_size(t), thousands(t)),
                (None, Some(t)) => format!(
                    "about {} (measured in an earlier run{})",
                    human_size(t),
                    keys.first().map(|k| format!("; {k} in the list measures again")).unwrap_or_default()
                ),
                (None, None) => format!("not calculated yet{}", keys.first().map(|k| format!(" (press {k} in the list)")).unwrap_or_default()),
            },
        ));
    } else {
        rows.push(("Size".into(), format!("{} ({} bytes)", human_size(st.len()), thousands(st.len()))));
    }
    rows.push(("Modified".into(), when(st.mtime() as f64)));
    rows.push(("Accessed".into(), when(st.atime() as f64)));
    rows.push(("Changed".into(), when(st.ctime() as f64)));
    rows.push(("Permissions".into(), format!("{}  ({:o})", crate::fs::filemode(st.mode()), st.mode() & 0o7777)));
    rows.push(("Owner".into(), format!("{} : {}", crate::util::user_name(st.uid()), crate::util::group_name(st.gid()))));
    if let Some(g) = app.git_state(e) {
        rows.push(("Git".into(), g.into()));
    }
    rows.extend(details(e));
    rows
}

fn details(e: &Entry) -> Vec<(String, String)> {
    if crate::media::is_media(&e.name) {
        return match crate::media::probe(&e.path) {
            Ok(i) => {
                let mut out = vec![("Media".to_string(), i.summary())];
                for k in ["title", "artist", "album"] {
                    if let Some(v) = i.tag(k) {
                        out.push((format!("{}{}", k[..1].to_uppercase(), &k[1..]), v.to_string()));
                    }
                }
                out
            }
            Err(err) => vec![("Details".into(), format!("unavailable ({err})"))],
        };
    }
    if crate::pdf::is_pdf(&e.name) {
        let i = crate::pdf::info(&e.path);
        let title = if i.title.is_empty() { String::new() } else { format!(" · {}", i.title) };
        return vec![("PDF".into(), format!("{} page(s){title}", i.pages))];
    }
    if crate::archives::is_archive(&e.name) {
        return match crate::archives::open_archive(&e.path) {
            Ok(a) => {
                let (count, total) = a.summary();
                vec![("Archive".into(), format!("{}, {count} file(s), {} unpacked", a.kind, human_size(total)))]
            }
            Err(err) => vec![("Details".into(), format!("unavailable ({err})"))],
        };
    }
    if crate::images::is_image(&e.name) {
        if let Some((w, h, fmt)) = crate::images::dimensions(&e.path) {
            return vec![("Picture".into(), format!("{w}×{h} {fmt}"))];
        }
    }
    Vec::new()
}
