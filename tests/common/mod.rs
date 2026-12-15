//! Drive fx in a pseudo-terminal and read the screen with a terminal
//! emulator (vt100). Each run gets its own config, data and state folders,
//! so tests never touch the user's settings, trash or bookmarks.
#![allow(dead_code)]

use std::fs;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[allow(unused_imports)]
pub use vt100::Color;

/// One fx at a time per test binary: the tests measure timings.
static SERIAL: Mutex<()> = Mutex::new(());

/// Quiet time that means fx has finished reacting to a key.
const QUIET: f64 = 0.06;

pub const VIM_CONFIG: &str = "[options]\nkeymap = vim\nimage_previews = no\n";

fn key(k: &str) -> String {
    let named = match k {
        "<up>" => "\x1bOA",
        "<down>" => "\x1bOB",
        "<right>" => "\x1bOC",
        "<left>" => "\x1bOD",
        "<enter>" => "\r",
        "<esc>" => "\x1b",
        "<tab>" => "\t",
        "<stab>" => "\x1b[Z",
        "<bs>" => "\x7f",
        "<space>" => " ",
        "<home>" => "\x1bOH",
        "<end>" => "\x1bOF",
        "<pgup>" => "\x1b[5~",
        "<pgdn>" => "\x1b[6~",
        "<del>" => "\x1b[3~",
        "<f1>" => "\x1bOP",
        "<f2>" => "\x1bOQ",
        "<f5>" => "\x1b[15~",
        "<f10>" => "\x1b[21~",
        "<f11>" => "\x1b[23~",
        _ => "",
    };
    if !named.is_empty() {
        return named.into();
    }
    if let Some(c) = k.strip_prefix("<ctrl-").and_then(|r| r.strip_suffix('>')) {
        let c = c.chars().next().unwrap();
        return ((c as u8 - b'a' + 1) as char).to_string();
    }
    k.into()
}

pub struct Opts {
    pub args: Vec<String>,
    pub cols: u16,
    pub rows: u16,
    pub env: Vec<(String, String)>,
    pub config: Option<String>,
    pub home: Option<PathBuf>,
    /// seconds to let fx draw before start() returns
    pub settle: f64,
}

impl Default for Opts {
    fn default() -> Opts {
        Opts { args: Vec::new(), cols: 100, rows: 30, env: Vec::new(), config: Some(VIM_CONFIG.into()), home: None, settle: 0.8 }
    }
}

pub struct Fx {
    child: Child,
    master: fs::File,
    parser: vt100::Parser,
    pub rows: u16,
    pub cols: u16,
    /// the last MB fx wrote, for byte checks
    pub raw: Vec<u8>,
    /// bytes received so far (raw keeps only the last MB)
    received: u64,
    pub home: PathBuf,
    _own_home: Option<tempfile::TempDir>,
    _guard: MutexGuard<'static, ()>,
}

fn openpty(rows: u16, cols: u16) -> (OwnedFd, OwnedFd) {
    let (mut m, mut s) = (0, 0);
    let ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
    let r = unsafe { libc::openpty(&mut m, &mut s, std::ptr::null_mut(), std::ptr::null(), &ws) };
    assert_eq!(r, 0, "openpty failed");
    unsafe { (OwnedFd::from_raw_fd(m), OwnedFd::from_raw_fd(s)) }
}

impl Fx {
    pub fn start(dir: &Path, opts: Opts) -> Fx {
        let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (home, own) = match opts.home {
            Some(h) => (h, None),
            None => {
                let t = tempfile::Builder::new().prefix("fx-tui-").tempdir().unwrap();
                (t.path().to_path_buf(), Some(t))
            }
        };
        for d in ["config", "data", "state", "cache"] {
            fs::create_dir_all(home.join(d).join("fx")).unwrap();
        }
        if let Some(c) = &opts.config {
            fs::write(home.join("config/fx/config.ini"), c).unwrap();
        }
        let (master, slave) = openpty(opts.rows, opts.cols);
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fx"));
        cmd.arg(dir).args(&opts.args)
            .env("TERM", "xterm-256color")
            .env("COLORTERM", "truecolor")
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_STATE_HOME", home.join("state"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("FX_ONLY_HOME_TRASH", "1") // never touch real drives' trash
            .env("EDITOR", "true")
            .env("VISUAL", "")
            .env_remove("TMUX")
            .stdin(Stdio::from(slave.try_clone().unwrap()))
            .stdout(Stdio::from(slave.try_clone().unwrap()))
            .stderr(Stdio::from(slave));
        for (k, v) in &opts.env {
            cmd.env(k, v);
        }
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                libc::ioctl(0, libc::TIOCSCTTY as _, 0);
                Ok(())
            });
        }
        let child = cmd.spawn().expect("start fx");
        let mut fx = Fx {
            child,
            master: fs::File::from(master),
            parser: vt100::Parser::new(opts.rows, opts.cols, 0),
            rows: opts.rows,
            cols: opts.cols,
            raw: Vec::new(),
            received: 0,
            home,
            _own_home: own,
            _guard: guard,
        };
        if opts.settle > 0.0 {
            fx.settle(0.15, opts.settle.max(0.15), true);
        }
        fx
    }

    /// Wait until fx has drawn and then sent nothing for `quiet` seconds, at
    /// most `max` seconds. Much quicker than a fixed wait: most keys are
    /// handled and drawn in a few ms. Something that keeps drawing (a video)
    /// just takes `max`. `need_output`: don't stop before fx has drawn at all.
    pub fn settle(&mut self, quiet: f64, max: f64, need_output: bool) {
        let start = Instant::now();
        let first = self.received;
        let mut seen = self.received;
        let mut last_change = Instant::now();
        loop {
            self.pump(0.005);
            if self.received != seen {
                seen = self.received;
                last_change = Instant::now();
            }
            let elapsed = start.elapsed().as_secs_f64();
            if elapsed >= max {
                return;
            }
            let drew = !need_output || self.received != first;
            if drew && elapsed >= quiet && last_change.elapsed().as_secs_f64() >= quiet {
                return;
            }
        }
    }

    /// A fresh fx in dir with the vim config.
    pub fn new(dir: &Path) -> Fx {
        Fx::start(dir, Opts::default())
    }

    fn write(&mut self, data: &[u8]) {
        let _ = self.master.write_all(data);
    }

    pub fn pump(&mut self, seconds: f64) {
        let end = Instant::now() + Duration::from_secs_f64(seconds);
        let fd = self.master.as_raw_fd();
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            let n = unsafe { libc::poll(&mut p, 1, (left.as_millis() as i32).min(30)) };
            if n <= 0 {
                continue;
            }
            let mut buf = vec![0u8; 1 << 20];
            match self.master.read(&mut buf) {
                Ok(0) | Err(_) => return,
                Ok(n) => {
                    let data = &buf[..n];
                    // answer the terminal queries fx makes at startup (DA1)
                    if data.windows(3).any(|w| w == b"\x1b[c") {
                        self.write(b"\x1b[?62;22c");
                    }
                    self.parser.process(data);
                    self.received += data.len() as u64;
                    self.raw.extend_from_slice(data);
                    if self.raw.len() > 1 << 20 {
                        let cut = self.raw.len() - (1 << 20);
                        self.raw.drain(..cut);
                    }
                }
            }
        }
    }

    /// Press keys one by one, each time waiting until fx has finished drawing
    /// (at most 0.35 s).
    pub fn press(&mut self, keys: &[&str]) -> &mut Fx {
        for k in keys {
            let s = key(k);
            self.write(s.as_bytes());
            self.settle(QUIET, 0.35, false);
        }
        self
    }

    pub fn press_wait(&mut self, keys: &[&str], wait: f64) -> &mut Fx {
        for k in keys {
            let s = key(k);
            self.write(s.as_bytes());
            self.pump(wait);
        }
        self
    }

    #[allow(dead_code)]
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Write bytes without waiting.
    #[allow(dead_code)]
    pub fn send(&mut self, text: &str) {
        self.write(text.as_bytes());
    }

    pub fn typ(&mut self, text: &str) -> &mut Fx {
        self.write(text.as_bytes());
        self.settle(QUIET, 0.25, false);
        self
    }

    /// SGR (1006) mouse reports; x, y from 0.
    pub fn click(&mut self, x: u16, y: u16, double: bool) -> &mut Fx {
        let seq = format!("\x1b[<0;{};{}M\x1b[<0;{};{}m", x + 1, y + 1, x + 1, y + 1);
        let all = if double { seq.repeat(2) } else { seq };
        self.write(all.as_bytes());
        self.pump(0.6);
        self
    }

    pub fn side_button(&mut self, code: u16, x: u16, y: u16) -> &mut Fx {
        let s = format!("\x1b[<{code};{};{}M\x1b[<{code};{};{}m", x + 1, y + 1, x + 1, y + 1);
        self.write(s.as_bytes());
        self.pump(0.4);
        self
    }

    /// The mouse's back button (button 8, SGR code 128).
    pub fn back(&mut self, x: u16, y: u16) -> &mut Fx {
        self.side_button(128, x, y)
    }

    /// The mouse's forward button (button 9, SGR code 129).
    pub fn forward(&mut self, x: u16, y: u16) -> &mut Fx {
        self.side_button(129, x, y)
    }

    /// The mouse moves to (x, y) with no button held (SGR code 35).
    pub fn mv(&mut self, x: u16, y: u16, wait: f64) -> &mut Fx {
        let s = format!("\x1b[<35;{};{}M", x + 1, y + 1);
        self.write(s.as_bytes());
        self.pump(wait);
        self
    }

    pub fn wheel(&mut self, x: u16, y: u16, down: bool) -> &mut Fx {
        let s = format!("\x1b[<{};{};{}M", if down { 65 } else { 64 }, x + 1, y + 1);
        self.write(s.as_bytes());
        self.pump(0.35);
        self
    }

    /// Pump until text is on screen. True if it appeared.
    pub fn wait_for(&mut self, text: &str) -> bool {
        self.wait_for_secs(text, 5.0)
    }

    pub fn wait_for_secs(&mut self, text: &str, timeout: f64) -> bool {
        let end = Instant::now() + Duration::from_secs_f64(timeout);
        while Instant::now() < end {
            if self.text().contains(text) {
                return true;
            }
            self.pump(0.1);
        }
        self.text().contains(text)
    }

    /// Like wait_for, but fails with a dump of the screen.
    pub fn expect(&mut self, text: &str) {
        if !self.wait_for(text) {
            panic!("{text:?} never appeared. Screen:\n{}", self.text());
        }
    }

    pub fn wait_line(&mut self, y: u16, text: &str) -> bool {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if self.line(y).contains(text) {
                return true;
            }
            self.pump(0.1);
        }
        self.line(y).contains(text)
    }

    pub fn lines(&self) -> Vec<String> {
        (0..self.rows).map(|y| self.line(y)).collect()
    }

    pub fn text(&self) -> String {
        self.lines().join("\n")
    }

    pub fn line(&self, y: u16) -> String {
        let s = self.parser.screen();
        let mut out = String::new();
        let mut x = 0;
        while x < self.cols {
            match s.cell(y, x) {
                Some(c) if c.is_wide_continuation() => {}
                Some(c) => {
                    let t = c.contents();
                    out.push_str(if t.is_empty() { " " } else { &t });
                }
                None => out.push(' '),
            }
            x += 1;
        }
        out.trim_end().to_string()
    }

    pub fn cell(&self, y: u16, x: u16) -> vt100::Cell {
        self.parser.screen().cell(y, x).cloned().expect("cell on screen")
    }

    /// The character at (y, x).
    pub fn ch(&self, y: u16, x: u16) -> String {
        let c = self.cell(y, x).contents();
        if c.is_empty() {
            " ".into()
        } else {
            c
        }
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn exited(&mut self) -> bool {
        let end = Instant::now() + Duration::from_secs(2);
        while Instant::now() < end {
            if !self.alive() {
                return true;
            }
            self.pump(0.1);
        }
        !self.alive()
    }

    pub fn config_text(&self) -> String {
        fs::read_to_string(self.home.join("config/fx/config.ini")).unwrap_or_default()
    }

    pub fn find(&self, text: &str) -> (u16, u16) {
        for (y, line) in self.lines().iter().enumerate() {
            if let Some(b) = line.find(text) {
                return (y as u16, line[..b].chars().count() as u16);
            }
        }
        panic!("{text:?} not on screen:\n{}", self.text());
    }
}

impl Drop for Fx {
    fn drop(&mut self) {
        // SIGTERM first, so fx deletes its temporary files; then make sure
        unsafe { libc::kill(self.child.id() as i32, libc::SIGTERM) };
        for _ in 0..50 {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ---------------------------------------------------------------------------
// fixtures (always in fresh temporary folders)
// ---------------------------------------------------------------------------

pub struct Tmp {
    pub dir: tempfile::TempDir,
}

impl Tmp {
    pub fn new() -> Tmp {
        Tmp { dir: tempfile::Builder::new().prefix("fx-test-").tempdir().unwrap() }
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        if rel.is_empty() {
            self.dir.path().to_path_buf()
        } else {
            self.dir.path().join(rel)
        }
    }

    pub fn write(&self, rel: &str, data: impl AsRef<[u8]>) -> PathBuf {
        let p = self.path(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, data).unwrap();
        p
    }

    pub fn mkdir(&self, rel: &str) -> PathBuf {
        let p = self.path(rel);
        fs::create_dir_all(&p).unwrap();
        p
    }

    pub fn exists(&self, rel: &str) -> bool {
        fs::symlink_metadata(self.path(rel)).is_ok()
    }

    pub fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.path(rel)).unwrap_or_default()
    }
}

/// A small folder tree used by several tests.
pub fn make_tree(base: &Path) {
    for (rel, text) in [
        ("README.md", "line1\nline2\n"),
        ("src/main.py", "print(\"hi\")\n"),
        ("src/util/helpers.py", "def f():\n    return 1\n"),
        ("docs/guide.txt", "hello guide\n"),
        (".hidden/secret.txt", "shh\n"),
    ] {
        let p = base.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
}

/// A tiny RGB PNG.
pub fn make_png(path: &Path, w: u32, h: u32, color: [u8; 3]) {
    let img = image::RgbImage::from_pixel(w, h, image::Rgb(color));
    img.save(path).unwrap();
}

pub fn make_zip(path: &Path, members: &[(&str, &str)]) {
    let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, data) in members {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(data.as_bytes()).unwrap();
    }
    z.finish().unwrap();
}

/// A one-page PDF with uncompressed text, readable by the built-in parser.
pub fn simple_pdf(path: &Path, text: &str, title: &str) {
    let content = format!("BT /F1 14 Tf 20 150 Td ({text}) Tj ET");
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".into(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        format!("<< /Title ({title}) >>"),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut offs = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offs.push(out.len());
        out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let x = out.len();
    out += &format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1);
    for o in offs {
        out += &format!("{o:010} 00000 n \n");
    }
    out += &format!("trailer\n<< /Size {} /Root 1 0 R /Info 6 0 R >>\nstartxref\n{x}\n%%EOF\n", objs.len() + 1);
    fs::write(path, out).unwrap();
}

pub fn has(program: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
        .unwrap_or(false)
}

/// A PATH with FFmpeg's decoders and other helpers but not ffplay (silent tests).
pub fn no_sound_path() -> (tempfile::TempDir, String) {
    let d = tempfile::Builder::new().prefix("fx-path-").tempdir().unwrap();
    for prog in ["env", "ffmpeg", "ffprobe", "git", "rg", "file", "7z", "pdftotext", "pdfinfo", "pdftoppm", "true", "sh"] {
        if let Some(found) = std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|x| x.join(prog)).find(|x| x.is_file())) {
            let _ = std::os::unix::fs::symlink(found, d.path().join(prog));
        }
    }
    let p = d.path().to_string_lossy().into_owned();
    (d, p)
}
