//! Find out what the terminal can draw, before the UI starts.
//!
//! fx asks the terminal three questions at once and waits briefly for answers:
//!   - kitty graphics query    (kitty, Ghostty, WezTerm, Konsole answer OK)
//!   - cell size in pixels     (CSI 16 t)
//!   - primary device attributes (DA1; a '4' in the reply means sixel support).
//!     Almost every terminal answers DA1, so its reply also ends the wait.
//! Environment variables fill in the rest (COLORTERM for 24-bit colour).

use std::time::{Duration, Instant};

use regex::bytes::Regex;

pub const RENDERERS: &[&str] = &["auto", "kitty", "iterm", "sixel", "truecolor", "256"];

pub fn renderer_label(r: &str) -> &'static str {
    match r {
        "auto" => "Automatic",
        "kitty" => "kitty graphics (full resolution)",
        "iterm" => "inline images (full resolution: VS Code, iTerm2, WezTerm)",
        "sixel" => "sixel (full resolution)",
        "truecolor" => "true-colour blocks",
        _ => "256-colour blocks",
    }
}

#[derive(Clone, Debug, Default)]
pub struct TermCaps {
    pub kitty: bool,
    pub iterm: bool, // iTerm2 inline images (OSC 1337 File=…)
    pub sixel: bool,
    pub truecolor: bool,
    pub cell_px: Option<(u32, u32)>, // (width, height) of one cell in pixels
    pub multiplexer: bool,
    pub colors: i32,
}

impl TermCaps {
    pub fn best(&self) -> &'static str {
        if self.kitty {
            "kitty"
        } else if self.iterm {
            "iterm"
        } else if self.sixel {
            "sixel"
        } else if self.truecolor {
            "truecolor"
        } else {
            "256"
        }
    }

    pub fn summary(&self) -> String {
        let found: Vec<&str> = [("kitty", self.kitty), ("inline images", self.iterm), ("sixel", self.sixel), ("24-bit colour", self.truecolor)]
            .iter()
            .filter(|(_, ok)| *ok)
            .map(|(n, _)| *n)
            .collect();
        let cell = self.cell_px.map(|(w, h)| format!(", cell {w}×{h}px")).unwrap_or_default();
        let found = if found.is_empty() { "basic colours only".to_string() } else { found.join(", ") };
        found + &cell
    }

    /// Re-read the cell size (after a resize or font change).
    pub fn refresh_cell_size(&mut self) {
        if let Some(px) = crate::term::ioctl_cell_px() {
            self.cell_px = Some(px);
        }
    }
}

/// How many colours the terminal can show, from TERM.
pub fn color_count() -> i32 {
    let term = std::env::var("TERM").unwrap_or_default();
    let colorterm = std::env::var("COLORTERM").unwrap_or_default().to_lowercase();
    if term == "dumb" || term.is_empty() {
        return 0;
    }
    if term.contains("256") || term.ends_with("-direct") || !colorterm.is_empty()
        || ["kitty", "foot", "alacritty", "ghostty", "wezterm", "tmux", "rio", "contour"].iter().any(|t| term.contains(t))
    {
        return 256;
    }
    if term.contains("88color") {
        return 88;
    }
    8
}

pub fn detect() -> TermCaps {
    let mut caps = TermCaps { colors: color_count(), ..Default::default() };
    let term = std::env::var("TERM").unwrap_or_default();
    let colorterm = std::env::var("COLORTERM").unwrap_or_default().to_lowercase();
    caps.truecolor = colorterm == "truecolor" || colorterm == "24bit" || term.ends_with("-direct") || term.contains("kitty") || term.contains("ghostty");
    caps.multiplexer = std::env::var("TMUX").map_or(false, |v| !v.is_empty()) || term.starts_with("screen") || term.starts_with("tmux");
    caps.cell_px = crate::term::ioctl_cell_px();
    let tty = unsafe { libc::isatty(0) == 1 && libc::isatty(1) == 1 };
    if caps.multiplexer || !tty {
        return caps; // graphics don't pass through tmux/screen reliably
    }
    let reply = query(b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\\x1b[16t\x1b[c", Duration::from_millis(500));
    if reply.windows(9).any(|w| w == b"_Gi=31;OK") {
        caps.kitty = true;
    }
    if let Some(c) = Regex::new(r"\x1b\[\?([\d;]*)c").unwrap().captures(&reply) {
        let params = String::from_utf8_lossy(&c[1]).into_owned();
        caps.sixel = params.split(';').any(|p| p == "4");
    }
    // inline images: VS Code supports them exactly when it also reports sixel
    let program = std::env::var("TERM_PROGRAM").unwrap_or_default();
    caps.iterm = program == "iTerm.app" || program == "WezTerm" || std::env::var("LC_TERMINAL").map_or(false, |v| v == "iTerm2")
        || (program == "vscode" && caps.sixel);
    if let Some(c) = Regex::new(r"\x1b\[6;(\d+);(\d+)t").unwrap().captures(&reply) {
        let h: u32 = String::from_utf8_lossy(&c[1]).parse().unwrap_or(0);
        let w: u32 = String::from_utf8_lossy(&c[2]).parse().unwrap_or(0);
        if h > 0 && w > 0 {
            caps.cell_px = Some((w, h));
        }
    }
    caps
}

/// Write seq to the terminal and collect the reply until DA1 or timeout.
fn query(seq: &[u8], timeout: Duration) -> Vec<u8> {
    let path = std::ffi::CString::new("/dev/tty").unwrap();
    let fd = unsafe { libc::open(path.as_ptr(), libc::O_RDWR | libc::O_NOCTTY) };
    if fd < 0 {
        return Vec::new();
    }
    let mut reply = Vec::new();
    unsafe {
        let mut old: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut old) == 0 {
            let mut new = old;
            new.c_lflag &= !(libc::ICANON | libc::ECHO); // no line buffering, no echo
            libc::tcsetattr(fd, libc::TCSANOW, &new);
            libc::write(fd, seq.as_ptr() as *const _, seq.len());
            let end = Instant::now() + timeout;
            let done = Regex::new(r"\x1b\[\?[\d;]*c").unwrap();
            loop {
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
                if libc::poll(&mut pfd, 1, left.as_millis() as i32) <= 0 {
                    break;
                }
                let mut buf = [0u8; 4096];
                let n = libc::read(fd, buf.as_mut_ptr() as *mut _, buf.len());
                if n <= 0 {
                    break;
                }
                reply.extend_from_slice(&buf[..n as usize]);
                if done.is_match(&reply) {
                    break;
                }
            }
            libc::tcsetattr(fd, libc::TCSAFLUSH, &old);
        }
        libc::close(fd);
    }
    reply
}
