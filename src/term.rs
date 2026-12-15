//! The terminal itself: raw mode, size, writing, and reading keys and mouse
//! reports. Key names match fx's keymap names ("j", "ctrl-f", "pgdn", "f5" …).
//!
//! Mouse reports are SGR (mode 1006: ESC [ < b ; x ; y M|m), parsed here,
//! including the back/forward buttons (8 and 9).

use std::io::Write;
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const MOUSE_ON: &[u8] = b"\x1b[?1000h\x1b[?1003h\x1b[?1006h"; // buttons, all motion, SGR
pub const MOUSE_OFF: &[u8] = b"\x1b[?1003l\x1b[?1000l\x1b[?1006l";
const DOUBLE_CLICK: f64 = 0.3;
const ESC_DELAY: Duration = Duration::from_millis(25);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseKind {
    Click,
    Double,
    WheelUp,
    WheelDown,
    Move,
    Back,
    Forward,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub struct Mouse {
    pub x: i32,
    pub y: i32,
    pub kind: MouseKind,
}

/// One input event.
#[derive(Clone, Debug)]
pub enum Event {
    /// name: keymap name; ch: the character typed, when it is printable text
    Key { name: String, ch: Option<char> },
    Mouse(Mouse),
    Resize,
}

impl Event {
    pub fn name(&self) -> &str {
        match self {
            Event::Key { name, .. } => name,
            Event::Mouse(_) => "mouse",
            Event::Resize => "resize",
        }
    }
}

static RESIZED: AtomicBool = AtomicBool::new(false);

pub struct Term {
    saved: Option<libc::termios>,
    buf: Vec<u8>,          // bytes read but not parsed yet
    wake_r: RawFd,
    wake_w: RawFd,
    winch_r: RawFd,
    last_press: Option<(Instant, i32, i32)>,
    pub mouse_on: bool,
}

fn set_nonblock(fd: RawFd) {
    unsafe {
        let fl = libc::fcntl(fd, libc::F_GETFL);
        libc::fcntl(fd, libc::F_SETFL, fl | libc::O_NONBLOCK);
    }
}

fn pipe() -> (RawFd, RawFd) {
    let mut fds = [0; 2];
    unsafe { libc::pipe(fds.as_mut_ptr()) };
    set_nonblock(fds[0]);
    set_nonblock(fds[1]);
    (fds[0], fds[1])
}

/// A handle another thread can use to end a timed read_key early.
#[derive(Clone, Copy)]
pub struct Waker(RawFd);

impl Waker {
    pub fn wake(&self) {
        unsafe { libc::write(self.0, b"!".as_ptr() as *const _, 1) };
    }
}

pub fn size() -> (i32, i32) {
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut ws) } == 0;
    if ok && ws.ws_row > 0 && ws.ws_col > 0 {
        (ws.ws_row as i32, ws.ws_col as i32)
    } else {
        let rows = std::env::var("LINES").ok().and_then(|v| v.parse().ok()).unwrap_or(24);
        let cols = std::env::var("COLUMNS").ok().and_then(|v| v.parse().ok()).unwrap_or(80);
        (rows, cols)
    }
}

/// (width, height) of a character cell in pixels, from the kernel, if known.
pub fn ioctl_cell_px() -> Option<(u32, u32)> {
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    if unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut ws) } != 0 {
        return None;
    }
    if ws.ws_row > 0 && ws.ws_col > 0 && ws.ws_xpixel > 0 && ws.ws_ypixel > 0 {
        Some(((ws.ws_xpixel / ws.ws_col) as u32, (ws.ws_ypixel / ws.ws_row) as u32))
    } else {
        None
    }
}

/// Put the terminal back to normal from anywhere (panic hook, signal thread):
/// mouse reports off, cursor shown, main screen back, cooked mode.
pub fn emergency_restore() {
    write_all(MOUSE_OFF);
    write_all(b"\x1b[0m\x1b[?25h\x1b[?1l\x1b>\x1b[?1049l");
    let mut t: libc::termios = unsafe { std::mem::zeroed() };
    unsafe {
        if libc::tcgetattr(0, &mut t) == 0 {
            t.c_lflag |= libc::ICANON | libc::ECHO | libc::ISIG | libc::IEXTEN;
            t.c_iflag |= libc::ICRNL | libc::IXON;
            t.c_oflag |= libc::OPOST;
            libc::tcsetattr(0, libc::TCSANOW, &t);
        }
    }
}

static mut QUIT_FD: i32 = -1;

/// Set while a program fx started (shell, editor) has the terminal: Ctrl-C
/// and Ctrl-\ then reach fx too (same process group) and are meant for it.
pub static CHILD_IN_FOREGROUND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" fn on_quit(sig: i32) {
    if (sig == libc::SIGINT || sig == libc::SIGQUIT) && CHILD_IN_FOREGROUND.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let b = sig as u8;
    unsafe { libc::write(QUIT_FD, &b as *const u8 as *const libc::c_void, 1) };
}

/// Run `handler(signal)` on a thread when fx is told to stop: the terminal
/// closing (SIGHUP), kill (SIGTERM), SIGINT or SIGQUIT from outside.
pub fn on_quit_signals(handler: fn(i32)) {
    let (r, w) = pipe();
    unsafe {
        // the thread below waits on the read end: make it blocking again
        let flags = libc::fcntl(r, libc::F_GETFL);
        libc::fcntl(r, libc::F_SETFL, flags & !libc::O_NONBLOCK);
        QUIT_FD = w;
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = on_quit as *const () as usize;
        sa.sa_flags = libc::SA_RESTART;
        for sig in [libc::SIGHUP, libc::SIGTERM, libc::SIGINT, libc::SIGQUIT] {
            libc::sigaction(sig, &sa, std::ptr::null_mut());
        }
    }
    std::thread::spawn(move || {
        let mut b = 0u8;
        loop {
            let n = unsafe { libc::read(r, &mut b as *mut u8 as *mut libc::c_void, 1) };
            if n == 1 {
                handler(b as i32);
            } else if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            } else {
                return;
            }
        }
    });
}

pub fn write_all(data: &[u8]) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(data);
    let _ = out.flush();
}

impl Term {
    pub fn new() -> Term {
        let (wake_r, wake_w) = pipe();
        let (winch_r, winch_w) = pipe();
        // SIGWINCH: note it and poke the pipe so a waiting read wakes up
        unsafe {
            WINCH_FD = winch_w;
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = on_winch as *const () as usize;
            sa.sa_flags = libc::SA_RESTART;
            libc::sigaction(libc::SIGWINCH, &sa, std::ptr::null_mut());
        }
        Term { saved: None, buf: Vec::new(), wake_r, wake_w, winch_r, last_press: None, mouse_on: false }
    }

    pub fn waker(&self) -> Waker {
        Waker(self.wake_w)
    }

    /// Raw mode, alternate screen, keypad mode, hidden cursor.
    pub fn enter(&mut self) {
        unsafe {
            let mut t: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut t) == 0 {
                self.saved = Some(t);
                let mut raw = t;
                raw.c_iflag &= !(libc::IXON | libc::ICRNL | libc::INLCR | libc::IGNCR | libc::ISTRIP);
                raw.c_oflag &= !libc::OPOST;
                raw.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ISIG | libc::IEXTEN);
                raw.c_cc[libc::VMIN] = 1;
                raw.c_cc[libc::VTIME] = 0;
                libc::tcsetattr(0, libc::TCSANOW, &raw);
            }
        }
        write_all(b"\x1b[?1049h\x1b[22;0;0t\x1b[?1h\x1b=\x1b[?25l\x1b[H\x1b[2J");
    }

    pub fn leave(&mut self) {
        if self.mouse_on {
            write_all(MOUSE_OFF);
        }
        write_all(b"\x1b[0m\x1b[?25h\x1b[?1l\x1b>\x1b[?1049l\x1b[23;0;0t");
        if let Some(t) = self.saved {
            unsafe { libc::tcsetattr(0, libc::TCSANOW, &t) };
        }
    }

    /// Hand the terminal to another program (editor, shell) and back.
    pub fn suspend(&mut self) {
        if self.mouse_on {
            write_all(MOUSE_OFF);
        }
        write_all(b"\x1b[0m\x1b[?25h\x1b[?1l\x1b>\x1b[?1049l");
        if let Some(t) = self.saved {
            unsafe { libc::tcsetattr(0, libc::TCSANOW, &t) };
        }
    }

    pub fn resume(&mut self) {
        let on = self.mouse_on;
        self.enter();
        if on {
            write_all(MOUSE_ON);
        }
        self.buf.clear();
    }

    pub fn set_mouse(&mut self, on: bool) {
        self.mouse_on = on;
        write_all(if on { MOUSE_ON } else { MOUSE_OFF });
    }

    // ---------- reading ----------
    /// Wait for input (or a wake-up / resize) for up to `ms` (None: forever).
    /// Returns which fds are ready: (stdin, woken, resized).
    fn wait(&self, ms: Option<i64>) -> (bool, bool, bool) {
        let mut fds = [
            libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: self.wake_r, events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: self.winch_r, events: libc::POLLIN, revents: 0 },
        ];
        let timeout = ms.map(|m| m.clamp(0, i32::MAX as i64) as i32).unwrap_or(-1);
        let n = unsafe { libc::poll(fds.as_mut_ptr(), 3, timeout) };
        if n <= 0 {
            return (false, false, RESIZED.load(Ordering::SeqCst));
        }
        let ready = |i: usize| fds[i].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0;
        (ready(0), ready(1), ready(2))
    }

    fn drain(fd: RawFd) {
        let mut tmp = [0u8; 256];
        while unsafe { libc::read(fd, tmp.as_mut_ptr() as *mut _, tmp.len()) } > 0 {}
    }

    fn fill(&mut self) -> bool {
        let mut tmp = [0u8; 4096];
        let n = unsafe { libc::read(0, tmp.as_mut_ptr() as *mut _, tmp.len()) };
        if n > 0 {
            self.buf.extend_from_slice(&tmp[..n as usize]);
            true
        } else {
            false
        }
    }

    /// The next event, or None when the time runs out (or another thread
    /// calls Waker::wake). `motion`: report mouse movement too.
    pub fn read_event(&mut self, timeout_ms: Option<u64>, motion: bool) -> Option<Event> {
        // a deadline, not a fresh timeout per event: skipped input (mouse
        // movement nobody asked for) must not postpone the caller
        let deadline = timeout_ms.map(|ms| Instant::now() + Duration::from_millis(ms));
        loop {
            if RESIZED.swap(false, Ordering::SeqCst) {
                Self::drain(self.winch_r);
                return Some(Event::Resize);
            }
            if self.buf.is_empty() {
                let left = deadline.map(|d| d.saturating_duration_since(Instant::now()).as_millis() as i64);
                if left == Some(0) {
                    return None;
                }
                let (stdin, woken, resized) = self.wait(left);
                if resized {
                    continue;
                }
                if woken {
                    Self::drain(self.wake_r);
                    if !stdin && deadline.is_some() {
                        return None;
                    }
                }
                if stdin {
                    if !self.fill() {
                        // stdin closed: behave like a quit key so fx never spins
                        std::thread::sleep(Duration::from_millis(10));
                        return Some(Event::Key { name: "esc".into(), ch: None });
                    }
                } else {
                    if deadline.is_some_and(|d| Instant::now() >= d) {
                        return None;
                    }
                    continue;
                }
            }
            if let Some(ev) = self.parse() {
                match ev {
                    Event::Mouse(m) => {
                        if !self.mouse_on || (m.kind == MouseKind::Move && !motion) {
                            continue; // the mouse is off, or movement isn't wanted
                        }
                        return Some(ev);
                    }
                    _ => return Some(ev),
                }
            }
        }
    }

    fn take(&mut self, n: usize) {
        self.buf.drain(..n.min(self.buf.len()));
    }

    /// Parse one event from the buffer (reading more bytes of an escape
    /// sequence when they are on their way). None: nothing usable.
    fn parse(&mut self) -> Option<Event> {
        if self.buf.is_empty() {
            return None;
        }
        let b = self.buf[0];
        if b == 0x1b {
            if self.buf.len() == 1 && !self.more_wait() {
                self.take(1);
                return Some(key("esc"));
            }
            if self.buf.len() == 1 {
                self.take(1);
                return Some(key("esc"));
            }
            let b1 = self.buf[1];
            if b1 == b'[' {
                return self.parse_csi();
            }
            if b1 == b'O' {
                if self.buf.len() < 3 && !self.more_wait() {
                    self.take(2);
                    return Some(key("esc"));
                }
                let c = *self.buf.get(2)?;
                self.take(3);
                let name = match c {
                    b'A' => "up",
                    b'B' => "down",
                    b'C' => "right",
                    b'D' => "left",
                    b'H' => "home",
                    b'F' => "end",
                    b'P' => "f1",
                    b'Q' => "f2",
                    b'R' => "f3",
                    b'S' => "f4",
                    b'M' => "enter",
                    _ => return None,
                };
                return Some(key(name));
            }
            // ESC followed by something else: an Esc key, then that
            self.take(1);
            return Some(key("esc"));
        }
        // UTF-8 text or a control character
        let len = utf8_len(b);
        while self.buf.len() < len {
            if !self.more_wait() {
                self.take(1);
                return None;
            }
        }
        let s = String::from_utf8_lossy(&self.buf[..len]).into_owned();
        self.take(len);
        let c = s.chars().next()?;
        Some(char_event(c))
    }

    /// Wait briefly for the rest of an escape sequence.
    fn more_wait(&mut self) -> bool {
        let before = self.buf.len();
        let (stdin, _, _) = self.wait(Some(ESC_DELAY.as_millis() as i64));
        if stdin {
            self.fill();
        }
        self.buf.len() > before
    }

    fn parse_csi(&mut self) -> Option<Event> {
        // ESC [ params final
        let mut i = 2;
        loop {
            while i >= self.buf.len() {
                if !self.more_wait() {
                    // incomplete: treat as Esc and drop the rest
                    let n = self.buf.len();
                    self.take(n);
                    return Some(key("esc"));
                }
            }
            let c = self.buf[i];
            if (0x40..=0x7e).contains(&c) && !(i == 2 && c == b'<') {
                break;
            }
            i += 1;
            if i > 64 {
                self.take(i);
                return None;
            }
        }
        let fin = self.buf[i];
        let params: Vec<u8> = self.buf[2..i].to_vec();
        self.take(i + 1);
        if params.first() == Some(&b'<') {
            return self.mouse(&params[1..], fin == b'M');
        }
        let text = String::from_utf8_lossy(&params).into_owned();
        let name = match fin {
            b'A' => "up",
            b'B' => "down",
            b'C' => "right",
            b'D' => "left",
            b'H' => "home",
            b'F' => "end",
            b'Z' => "shift-tab",
            b'P' => "f1",
            b'Q' => "f2",
            b'R' => "f3",
            b'S' => "f4",
            b'~' => match text.split(';').next().unwrap_or("") {
                "1" | "7" => "home",
                "2" => "ins",
                "3" => "del",
                "4" | "8" => "end",
                "5" => "pgup",
                "6" => "pgdn",
                "11" => "f1",
                "12" => "f2",
                "13" => "f3",
                "14" => "f4",
                "15" => "f5",
                "17" => "f6",
                "18" => "f7",
                "19" => "f8",
                "20" => "f9",
                "21" => "f10",
                "23" => "f11",
                "24" => "f12",
                _ => return None,
            },
            _ => return None, // replies to queries and the like
        };
        Some(key(name))
    }

    fn mouse(&mut self, params: &[u8], pressed: bool) -> Option<Event> {
        let text = String::from_utf8_lossy(params);
        let v: Vec<i64> = text.split(';').filter_map(|s| s.parse().ok()).collect();
        if v.len() != 3 {
            return None;
        }
        let (mut b, x, y) = (v[0], (v[1] - 1) as i32, (v[2] - 1) as i32);
        b &= !(4 | 8 | 16); // shift / alt / ctrl don't matter here
        let kind = if b & 32 != 0 {
            if !pressed {
                return None;
            }
            MouseKind::Move
        } else if b & 64 != 0 {
            match b {
                64 => MouseKind::WheelUp,
                65 => MouseKind::WheelDown,
                _ => return None,
            }
        } else if !pressed {
            return None; // act on presses; releases carry nothing new
        } else if b & 128 != 0 {
            match b {
                128 => MouseKind::Back,
                129 => MouseKind::Forward,
                _ => return None,
            }
        } else if b == 0 {
            let now = Instant::now();
            let last = self.last_press.take();
            if let Some((t, lx, ly)) = last {
                if now.duration_since(t).as_secs_f64() < DOUBLE_CLICK && (lx, ly) == (x, y) {
                    return Some(Event::Mouse(Mouse { x, y, kind: MouseKind::Double }));
                }
            }
            self.last_press = Some((now, x, y));
            MouseKind::Click
        } else {
            match b {
                1 => MouseKind::Middle,
                2 => MouseKind::Right,
                _ => MouseKind::Click,
            }
        };
        Some(Event::Mouse(Mouse { x, y, kind }))
    }

}

static mut WINCH_FD: RawFd = -1;

extern "C" fn on_winch(_: libc::c_int) {
    RESIZED.store(true, Ordering::SeqCst);
    unsafe {
        if WINCH_FD >= 0 {
            libc::write(WINCH_FD, b"!".as_ptr() as *const _, 1);
        }
    }
}

fn utf8_len(b: u8) -> usize {
    match b {
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => 1,
    }
}

fn key(name: &str) -> Event {
    Event::Key { name: name.to_string(), ch: None }
}

/// A typed character -> its key name, like fx's key_name().
pub fn char_event(c: char) -> Event {
    let name = match c {
        '\n' | '\r' => "enter".to_string(),
        ' ' => "space".to_string(),
        '\x1b' => "esc".to_string(),
        '\x7f' | '\x08' => "backspace".to_string(),
        '\t' => "tab".to_string(),
        ',' => "comma".to_string(),
        ';' => "semicolon".to_string(),
        c if (c as u32) < 32 => format!("ctrl-{}", ((c as u8) + 96) as char),
        c => c.to_string(),
    };
    let printable = !c.is_control();
    Event::Key { name, ch: if printable { Some(c) } else { None } }
}
