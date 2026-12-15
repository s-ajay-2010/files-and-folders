//! Small helpers shared by everything: error text, times, paths, programs.

use std::ffi::CStr;
use std::path::{Path, PathBuf};

/// "No such file or directory" (like Python's OSError.strerror).
pub fn strerror(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => unsafe { CStr::from_ptr(libc::strerror(code)).to_string_lossy().into_owned() },
        None => e.to_string(),
    }
}

/// strftime in local time.
pub fn strftime(fmt: &str, t: f64) -> String {
    let secs = t as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&secs, &mut tm) };
    let cfmt = std::ffi::CString::new(fmt).unwrap_or_default();
    let mut buf = [0u8; 128];
    let n = unsafe { libc::strftime(buf.as_mut_ptr() as *mut _, buf.len(), cfmt.as_ptr(), &tm) };
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

pub fn home() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/".into())
}

pub fn expanduser(p: &str) -> String {
    if p == "~" {
        home()
    } else if let Some(rest) = p.strip_prefix("~/") {
        format!("{}/{}", home(), rest)
    } else {
        p.to_string()
    }
}

/// "~/x" for paths under the home folder.
pub fn short(path: &str) -> String {
    let home = home();
    if path == home {
        "~".into()
    } else if let Some(rest) = path.strip_prefix(&(home.clone() + "/")) {
        format!("~/{rest}")
    } else {
        path.to_string()
    }
}

pub fn xdg(var: &str, fallback: &str) -> String {
    match std::env::var(var) {
        Ok(v) if !v.is_empty() => v,
        _ => expanduser(fallback),
    }
}

pub fn config_home() -> String {
    xdg("XDG_CONFIG_HOME", "~/.config")
}

pub fn state_home() -> String {
    xdg("XDG_STATE_HOME", "~/.local/state")
}

pub fn cache_home() -> String {
    xdg("XDG_CACHE_HOME", "~/.cache")
}

pub fn data_home() -> String {
    xdg("XDG_DATA_HOME", "~/.local/share")
}

/// The full path of a program on PATH.
pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let cand = dir.join(name);
        if crate::fs::is_executable_file(&cand) {
            return Some(cand);
        }
    }
    None
}

/// os.path.abspath: absolute and normalised, without resolving links.
pub fn abspath(p: &str) -> String {
    let joined = if Path::new(p).is_absolute() {
        PathBuf::from(p)
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")).join(p)
    };
    normpath(&joined.to_string_lossy())
}

pub fn normpath(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in p.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            x => parts.push(x),
        }
    }
    format!("/{}", parts.join("/"))
}

pub fn dirname(p: &str) -> String {
    match p.rfind('/') {
        Some(0) => "/".into(),
        Some(i) => p[..i].to_string(),
        None => String::new(),
    }
}

pub fn basename(p: &str) -> String {
    p.rsplit('/').next().unwrap_or(p).to_string()
}

pub fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// path relative to base (both absolute and normalised).
pub fn relpath(path: &str, base: &str) -> String {
    let p: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let b: Vec<&str> = base.split('/').filter(|s| !s.is_empty()).collect();
    let common = p.iter().zip(b.iter()).take_while(|(x, y)| x == y).count();
    let mut out: Vec<&str> = vec![".."; b.len() - common];
    out.extend(&p[common..]);
    if out.is_empty() {
        ".".into()
    } else {
        out.join("/")
    }
}

/// Text cut to at most `n` characters.
pub fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Left-justify to `n` characters (like str.ljust).
pub fn ljust(s: &str, n: usize) -> String {
    let len = s.chars().count();
    if len >= n {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(n - len))
    }
}

pub fn rjust(s: &str, n: usize) -> String {
    let len = s.chars().count();
    if len >= n {
        s.to_string()
    } else {
        format!("{}{s}", " ".repeat(n - len))
    }
}

/// str.center with a fill character.
pub fn center(s: &str, n: usize, fill: char) -> String {
    let len = s.chars().count();
    if len >= n {
        return s.to_string();
    }
    let total = n - len;
    // Python puts the extra character on the right... unless both len and n are odd
    let left = total / 2 + (total & n & 1);
    let right = total - left;
    format!("{}{s}{}", fill.to_string().repeat(left), fill.to_string().repeat(right))
}

pub fn expand_tabs(s: &str, size: usize) -> String {
    if !s.contains('\t') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut col = 0;
    for c in s.chars() {
        match c {
            '\t' => {
                let n = size - col % size;
                out.push_str(&" ".repeat(n));
                col += n;
            }
            '\n' | '\r' => {
                out.push(c);
                col = 0;
            }
            _ => {
                out.push(c);
                col += 1;
            }
        }
    }
    out
}

/// Python's str.splitlines (on \n, \r\n and \r).
pub fn splitlines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' || b == b'\r' {
            out.push(&s[start..i]);
            if b == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 1;
            }
            start = i + 1;
        }
        i += 1;
    }
    if start < bytes.len() {
        out.push(&s[start..]);
    }
    out
}

pub fn uid() -> u32 {
    unsafe { libc::getuid() }
}

pub fn user_name(uid: u32) -> String {
    unsafe {
        let pw = libc::getpwuid(uid);
        if pw.is_null() {
            uid.to_string()
        } else {
            CStr::from_ptr((*pw).pw_name).to_string_lossy().into_owned()
        }
    }
}

pub fn group_name(gid: u32) -> String {
    unsafe {
        let gr = libc::getgrgid(gid);
        if gr.is_null() {
            gid.to_string()
        } else {
            CStr::from_ptr((*gr).gr_name).to_string_lossy().into_owned()
        }
    }
}

/// Start a program in the background, detached, with no output.
pub fn spawn_detached(argv: &[String], cwd: Option<&str>) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    let mut cmd = std::process::Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0);
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    cmd.spawn().map(|_| ())
}

/// Put text on the system clipboard with wl-copy, xclip or xsel. Returns the
/// program used, or None when there is none (then use OSC 52).
pub fn copy_to_clipboard(text: &str) -> Option<&'static str> {
    use std::io::Write;
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let x11 = std::env::var_os("DISPLAY").is_some();
    let tools: [(&str, &[&str], bool); 3] = [
        ("wl-copy", &[], wayland),
        ("xclip", &["-selection", "clipboard"], x11),
        ("xsel", &["--clipboard", "--input"], x11),
    ];
    for (prog, args, usable) in tools {
        if !usable || which(prog).is_none() {
            continue;
        }
        let child = std::process::Command::new(prog)
            .args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        let Ok(mut child) = child else { continue };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        if child.wait().map(|s| s.success()).unwrap_or(false) {
            return Some(prog);
        }
    }
    None
}

/// A private temporary folder made on first use, or why it can't be made
/// (TMPDIR missing or read-only).
pub fn temp_folder(cell: &'static std::sync::OnceLock<tempfile::TempDir>, prefix: &str) -> Result<&'static std::path::Path, String> {
    if let Some(t) = cell.get() {
        return Ok(t.path());
    }
    let t = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .map_err(|e| format!("can't make a temporary folder in {} ({})", std::env::temp_dir().display(), strerror(&e)))?;
    Ok(cell.get_or_init(|| t).path())
}

/// The OSC 52 sequence that asks the terminal itself to set the clipboard.
pub fn osc52(text: &str) -> String {
    use base64::Engine;
    format!("\x1b]52;c;{}\x07", base64::engine::general_purpose::STANDARD.encode(text))
}

/// Quote a path for a shell when it needs it.
pub fn shell_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+,:@%=".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_text() {
        assert_eq!(normpath("/a/./b/../c/"), "/a/c");
        assert_eq!(relpath("/a/b/c", "/a"), "b/c");
        assert_eq!(relpath("/a", "/a/b"), "..");
        assert_eq!(dirname("/a/b"), "/a");
        assert_eq!(dirname("/a"), "/");
        assert_eq!(center(" x ", 9, '─'), "───" .to_string() + " x " + "───");
        assert_eq!(center("ab", 7, '-'), "---ab--"); // like Python's str.center
        assert_eq!(splitlines("a\r\nb\rc\n"), vec!["a", "b", "c"]);
        assert_eq!(expand_tabs("a\tb", 4), "a   b");
        assert_eq!(shell_quote("/a/b.txt"), "/a/b.txt");
        assert_eq!(shell_quote("it's here"), "'it'\\''s here'");
        assert_eq!(osc52("hi"), "\x1b]52;c;aGk=\x07");
    }
}
