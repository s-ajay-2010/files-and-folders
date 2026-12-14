//! "Open with…": the installed applications (freedesktop .desktop files) that
//! say they handle a file's type, the default one first.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub id: String, // e.g. org.gnome.Loupe.desktop
    pub name: String,
    pub exec: String,
    pub terminal: bool,
    pub mime: Vec<String>,
}

/// Folders holding .desktop files, most important first.
fn app_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from(crate::util::data_home()).join("applications")];
    let sys = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    for d in sys.split(':').filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(d).join("applications"));
    }
    dirs
}

/// Parse the [Desktop Entry] group of a .desktop file.
pub fn parse_desktop(id: &str, text: &str) -> Option<App> {
    let mut in_entry = false;
    let (mut name, mut exec, mut mime) = (None, None, Vec::new());
    let (mut terminal, mut hidden, mut is_app) = (false, false, false);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        match k.trim() {
            "Name" => name = Some(v.trim().to_string()),
            "Exec" => exec = Some(v.trim().to_string()),
            "MimeType" => mime = v.split(';').map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).collect(),
            "Terminal" => terminal = v.trim() == "true",
            "Hidden" => hidden |= v.trim() == "true",
            "Type" => is_app = v.trim() == "Application",
            _ => {}
        }
    }
    if hidden || !is_app {
        return None;
    }
    Some(App { id: id.to_string(), name: name?, exec: exec?, terminal, mime })
}

/// Every application, by desktop id (a user's file hides the system one).
pub fn all_apps() -> Vec<App> {
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for dir in app_dirs() {
        let mut stack = vec![(dir.clone(), String::new())];
        while let Some((d, prefix)) = stack.pop() {
            let Ok(rd) = fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let p = e.path();
                if p.is_dir() {
                    stack.push((p, format!("{prefix}{name}-"))); // spec: subfolders become id prefixes
                } else if name.ends_with(".desktop") {
                    let id = format!("{prefix}{name}");
                    if !seen.insert(id.clone()) {
                        continue;
                    }
                    if let Some(app) = fs::read_to_string(&p).ok().and_then(|t| parse_desktop(&id, &t)) {
                        apps.push(app);
                    }
                }
            }
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// The MIME type of a file: `file`, else a guess from the name.
pub fn mime_type(path: &str) -> Option<String> {
    if std::path::Path::new(path).is_dir() {
        return Some("inode/directory".into());
    }
    if crate::util::which("file").is_some() {
        if let Ok(out) = Command::new("file").args(["--brief", "--mime-type", "--", path]).stdin(Stdio::null()).output() {
            let m = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if out.status.success() && m.contains('/') && m != "application/octet-stream" {
                return Some(m);
            }
        }
    }
    let ext = std::path::Path::new(path).extension()?.to_string_lossy().to_lowercase();
    let m = match ext.as_str() {
        "txt" | "log" | "md" | "rs" | "py" | "c" | "h" | "js" | "ts" | "toml" | "ini" | "sh" => "text/plain",
        "json" => "application/json",
        "html" | "htm" => "text/html",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" | "opus" => "audio/ogg",
        "zip" => "application/zip",
        _ => return None,
    };
    Some(m.into())
}

fn default_app(mime: &str) -> Option<String> {
    crate::util::which("xdg-mime")?;
    let out = Command::new("xdg-mime").args(["query", "default", mime]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!id.is_empty()).then_some(id)
}

/// Applications for this MIME type: the default first, then exact matches,
/// then ones that take the whole family (image/*), then text editors for text.
pub fn apps_for(mime: &str, apps: &[App]) -> (Vec<App>, Option<String>) {
    let family = mime.split('/').next().unwrap_or("");
    let rank = |a: &App| -> Option<u8> {
        if a.mime.iter().any(|m| m == mime) {
            Some(0)
        } else if a.mime.iter().any(|m| m == &format!("{family}/*")) {
            Some(1)
        } else if family == "text" && mime != "text/plain" && a.mime.iter().any(|m| m == "text/plain") {
            Some(2)
        } else {
            None
        }
    };
    let mut found: Vec<(u8, App)> = apps.iter().filter_map(|a| rank(a).map(|r| (r, a.clone()))).collect();
    found.sort_by_key(|(r, a)| (*r, a.name.to_lowercase()));
    let mut list: Vec<App> = found.into_iter().map(|(_, a)| a).collect();
    let default = default_app(mime);
    if let Some(d) = &default {
        if let Some(i) = list.iter().position(|a| &a.id == d) {
            let a = list.remove(i);
            list.insert(0, a);
        }
    }
    (list, default)
}

/// Split an Exec line into words (desktop-entry quoting rules).
pub fn split_exec(exec: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut any) = (false, false);
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            '\\' if quoted => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    words.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        words.push(cur);
    }
    words
}

/// The command lines that open paths with app: one for apps that take many
/// files (%F, %U), one per file for the rest.
pub fn command_lines(app: &App, paths: &[String]) -> Vec<Vec<String>> {
    let words = split_exec(&app.exec);
    let many = words.iter().any(|w| w == "%F" || w == "%U");
    let one = words.iter().any(|w| w.contains("%f") || w.contains("%u"));
    let build = |files: &[String]| -> Vec<String> {
        let mut out = Vec::new();
        for w in &words {
            match w.as_str() {
                "%F" | "%U" => out.extend(files.iter().cloned()),
                "%i" | "%c" | "%k" => {}
                _ => {
                    let mut s = String::new();
                    let mut it = w.chars().peekable();
                    while let Some(c) = it.next() {
                        if c == '%' {
                            match it.next() {
                                Some('f') | Some('u') => s.push_str(files.first().map(|f| f.as_str()).unwrap_or("")),
                                Some('%') => s.push('%'),
                                Some('c') => s.push_str(&app.name),
                                _ => {} // deprecated codes: dropped
                            }
                        } else {
                            s.push(c);
                        }
                    }
                    if !s.is_empty() {
                        out.push(s);
                    }
                }
            }
        }
        if !many && !one {
            out.extend(files.iter().cloned()); // no field code: files go at the end
        }
        out
    };
    if many || !one {
        vec![build(paths)]
    } else {
        paths.iter().map(|p| build(std::slice::from_ref(p))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_files_and_exec_lines() {
        let a = parse_desktop("v.desktop", "[Desktop Entry]\nType=Application\nName=Viewer\nExec=viewer --new \"my arg\" %F\nMimeType=image/png;image/*;\n[Desktop Action x]\nName=Other\n").unwrap();
        assert_eq!(a.name, "Viewer");
        assert_eq!(a.mime, vec!["image/png", "image/*"]);
        assert_eq!(command_lines(&a, &["/a b.png".into(), "/c.png".into()]), vec![vec!["viewer", "--new", "my arg", "/a b.png", "/c.png"]]);
        let b = parse_desktop("e.desktop", "[Desktop Entry]\nType=Application\nName=Ed\nExec=ed --file=%f\n").unwrap();
        assert_eq!(command_lines(&b, &["/x".into(), "/y".into()]), vec![vec!["ed", "--file=/x"], vec!["ed", "--file=/y"]]);
        let c = parse_desktop("p.desktop", "[Desktop Entry]\nType=Application\nName=P\nExec=p\n").unwrap();
        assert_eq!(command_lines(&c, &["/x".into()]), vec![vec!["p", "/x"]]);
        assert!(parse_desktop("h.desktop", "[Desktop Entry]\nType=Application\nName=H\nExec=h\nHidden=true\n").is_none());
    }

    #[test]
    fn ranking() {
        let mk = |id: &str, mime: &[&str]| App { id: id.into(), name: id.into(), exec: "x".into(), terminal: false, mime: mime.iter().map(|s| s.to_string()).collect() };
        let apps = vec![mk("b", &["image/*"]), mk("a", &["image/png"]), mk("c", &["text/plain"])];
        let (l, _) = apps_for("image/png", &apps);
        assert_eq!(l.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["a", "b"]);
        let (l, _) = apps_for("text/x-rust", &apps);
        assert_eq!(l.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["c"]);
    }
}
