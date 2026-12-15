//! Full-screen video and audio player inside fx.
//!
//! Video frames come from media::FrameReader and are written straight to the
//! terminal (kitty graphics, inline images, sixel, or half blocks in
//! true/256 colour); the title, progress bar and key hints are drawn around
//! them. Sound plays through ffplay. One clock drives both: frames that
//! arrive late are dropped so the picture keeps up with the sound.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use crate::app::App;
use crate::fs::Entry;
use crate::images::Target;
use crate::media::{fmt_time, AudioPlayer, FrameFormat, FrameReader, MediaInfo};
use crate::term::{Event, MouseKind};

const SEEK_SMALL: f64 = 5.0;
const SEEK_BIG: f64 = 30.0;
const HINTS: &str = " Space pause   ←/→ 5s   ↑/↓ 30s   m mute   -/+ volume   q back";

struct Player {
    entry: Arc<Entry>,
    path: String,
    info: MediaInfo,
    video: bool,
    audio: AudioPlayer,
    reader: Option<FrameReader>,
    volume: u32,
    muted: bool,
    paused: bool,
    ended: bool,
    clock_base: f64,
    wall_base: Instant,
    pos: f64,
    kitty_ids: (u32, u32),
    kitty_turn: usize,
    kitty_shown: Option<u32>,
    message: String,
    shm: Option<String>,
    frame_no: u64,
    last_rows: HashMap<usize, Vec<u8>>,
}

impl Player {
    fn now(&self) -> f64 {
        if self.paused || self.ended {
            self.pos
        } else {
            self.clock_base + self.wall_base.elapsed().as_secs_f64()
        }
    }

    fn mode(&self, app: &App) -> &'static str {
        play_mode(app)
    }

    fn area(app: &App) -> (i32, i32, i32, i32) {
        let (h, w) = app.ui.size();
        (1, 0, w, (h - 3).max(1)) // y, x, cols, rows
    }

    fn frame_size(&self, app: &App) -> (u32, u32) {
        frame_size(app, &self.info)
    }

    fn fps(&self, app: &App) -> f64 {
        play_fps(app, &self.info)
    }

    fn stop_streams(&mut self) {
        if let Some(r) = self.reader.take() {
            r.stop();
        }
        self.audio.stop();
    }

    /// (Re)start decoding and sound from media time t.
    fn start_at(&mut self, app: &mut App, t: f64) {
        let d = self.info.duration;
        let t = if d > 0.0 { t.clamp(0.0, (d - 0.5).max(0.0)) } else { t.max(0.0) };
        self.stop_streams();
        self.pos = t;
        self.ended = false;
        if self.video {
            let (w, h) = self.frame_size(app);
            let fmt = frame_format(self.mode(app));
            let fps = self.fps(app);
            // a reader fx started while the video was selected: its first frames are ready
            let ready = if t == 0.0 { app.take_warm_player(&warm_key(&self.entry, w, h, fps, fmt)) } else { None };
            self.reader = Some(ready.unwrap_or_else(|| FrameReader::start(&self.path, t, w, h, fps, fmt)));
        }
        self.last_rows.clear(); // text mode: rows already on screen, to send only changes
        if self.info.has_audio && !self.muted && !self.paused && !self.audio.play(&self.path, t, self.volume) {
            self.message = "install ffplay (part of FFmpeg) for sound".into();
        }
        self.clock_base = t;
        self.wall_base = Instant::now();
    }

    fn draw_chrome(&mut self, app: &mut App) {
        app.ui.erase();
        app.ui.clear();
        self.last_rows.clear();
        let (h, w) = app.ui.size();
        let title = self.info.tag("title").map(|s| s.to_string()).unwrap_or_else(|| self.entry.name.clone());
        let artist = self.info.tag("artist").map(|a| format!("  —  {a}")).unwrap_or_default();
        app.ui.bar(0, &format!(" {title}{artist}   {}", self.info.summary()), "header");
        if !self.video {
            let mut lines = vec![title.clone()];
            for k in ["artist", "album", "date"] {
                if let Some(v) = self.info.tag(k) {
                    lines.push(v.to_string());
                }
            }
            let top = 2.max((h - 3 - lines.len() as i32) / 2);
            for (i, line) in lines.iter().enumerate() {
                let st = app.ui.style(if i == 0 { "dir" } else { "text" });
                app.ui.put(top + i as i32, ((w - line.chars().count() as i32) / 2).max(0), line, st, None);
            }
        }
        app.ui.bar(h - 1, HINTS, "status");
        self.draw_progress(app);
    }

    fn draw_progress(&self, app: &mut App) {
        let (h, w) = app.ui.size();
        let d = self.info.duration;
        let state = if self.paused { "⏸" } else if self.ended { "■" } else { "▶" };
        let vol = if self.muted { "muted".to_string() } else { format!("vol {}%", self.volume) };
        let left = format!(" {state} {} / {} ", fmt_time(self.now()), if d > 0.0 { fmt_time(d) } else { "?".into() });
        let right = format!(" {vol} {}", if self.message.is_empty() { String::new() } else { format!(" {} ", self.message) });
        let width = (w - left.chars().count() as i32 - right.chars().count() as i32 - 1).max(0) as usize;
        let done = if d > 0.0 { ((width as f64) * (self.now() / d).min(1.0)) as usize } else { 0 };
        let bar = format!("{}{}", "━".repeat(done), "─".repeat(width - done));
        let st = app.ui.style("status");
        app.ui.put(h - 2, 0, &crate::util::ljust(&format!("{left}{bar}{right}"), w as usize), st, None);
        app.ui.refresh();
    }

    fn show_frame(&mut self, app: &mut App, data: &[u8]) {
        let (y, x, cols, rows) = Self::area(app);
        let Some(reader) = &self.reader else { return };
        let (tw, th) = (reader.width, reader.height);
        let (cw, ch) = app.ui.caps.cell_px.unwrap_or((8, 16));
        let goto = |r: i32, c: i32| format!("\x1b[{};{}H", r + 1, c + 1).into_bytes();
        match self.mode(app) {
            "sixel" => {
                let (uc, ur) = (tw.div_ceil(cw) as i32, th.div_ceil(ch) as i32);
                let mut out = goto(y + ((rows - ur) / 2).max(0), x + ((cols - uc) / 2).max(0));
                out.extend_from_slice(data); // already sixel
                app.ui.write_raw(&out);
            }
            "iterm" => {
                // the terminal scales the JPEG itself: the largest box with the video's shape
                let mut uc = cols;
                let mut ur = ((cols as f64 * cw as f64 * th as f64 / tw as f64 / ch as f64).round() as i32).max(1);
                if ur > rows {
                    ur = rows;
                    uc = ((rows as f64 * ch as f64 * tw as f64 / th as f64 / cw as f64).round() as i32).max(1);
                }
                let mut out = goto(y + ((rows - ur) / 2).max(0), x + ((cols - uc) / 2).max(0));
                out.extend(crate::graphics::inline_image(data, uc, ur));
                app.ui.write_raw(&out);
            }
            "kitty" => {
                let (uc, ur) = (tw.div_ceil(cw) as i32, th.div_ceil(ch) as i32);
                let mut out = goto(y + ((rows - ur) / 2).max(0), x + ((cols - uc) / 2).max(0));
                let new = if self.kitty_turn == 0 { self.kitty_ids.0 } else { self.kitty_ids.1 };
                let shm = self.shm.as_ref().map(|dir| {
                    // kitty only deletes files whose name says they are for it
                    self.frame_no += 1;
                    format!("{dir}/fx-tty-graphics-protocol-{}-{}", std::process::id(), self.frame_no % 8)
                });
                out.extend(crate::graphics::kitty_frame(data, tw, th, new, self.kitty_shown, shm.as_deref()));
                app.ui.write_raw(&out);
                self.kitty_shown = Some(new);
                self.kitty_turn = 1 - self.kitty_turn;
            }
            mode => {
                let lines = crate::graphics::halfblock_lines(data, tw as usize, th as usize, mode == "truecolor");
                let top = y + ((rows - lines.len() as i32) / 2).max(0);
                let left = x + ((cols - tw as i32) / 2).max(0);
                // only rows that changed since the last frame
                let mut out = Vec::new();
                for (i, line) in lines.iter().enumerate() {
                    if self.last_rows.get(&i) != Some(line) {
                        out.extend(goto(top + i as i32, left));
                        out.extend_from_slice(line);
                    }
                }
                self.last_rows = lines.into_iter().enumerate().collect();
                if !out.is_empty() {
                    app.ui.write_raw(&out);
                }
            }
        }
    }

    fn finish(&mut self) {
        self.ended = true;
        if self.info.duration > 0.0 {
            self.pos = self.info.duration;
        }
        self.audio.stop();
        self.message = "finished · Space to replay".into();
    }

    /// False to leave the player.
    fn handle(&mut self, app: &mut App, name: &str) -> bool {
        self.message.clear();
        if matches!(name, "q" | "esc" | "Q") || app.cfg.keymap.action(name) == Some("quit") {
            return false;
        }
        match name {
            "resize" => {
                self.draw_chrome(app);
                let now = self.now();
                self.start_at(app, now);
                return true;
            }
            "space" => {
                if self.ended {
                    self.paused = false;
                    self.start_at(app, 0.0);
                } else if self.paused {
                    self.paused = false;
                    let p = self.pos;
                    self.start_at(app, p);
                } else {
                    self.pos = self.now();
                    self.paused = true;
                    self.stop_streams();
                }
            }
            "right" | "left" | "up" | "down" | "l" | "h" | "j" | "k" => {
                let step = match name {
                    "right" | "l" => SEEK_SMALL,
                    "left" | "h" => -SEEK_SMALL,
                    "up" | "k" => SEEK_BIG,
                    _ => -SEEK_BIG,
                };
                let target = self.now() + step;
                self.paused = false;
                self.start_at(app, target);
                self.message = format!("{}{}s", if step > 0.0 { "+" } else { "−" }, step.abs());
            }
            "m" => {
                self.muted = !self.muted;
                if self.muted {
                    self.audio.stop();
                } else if !self.paused && !self.ended {
                    let now = self.now();
                    self.audio.play(&self.path, now, self.volume);
                }
                self.message = if self.muted { "muted" } else { "sound on" }.into();
            }
            "+" | "=" | "-" | "_" => {
                self.volume = if matches!(name, "+" | "=") { (self.volume + 10).min(100) } else { self.volume.saturating_sub(10) };
                if !self.muted && !self.paused && !self.ended {
                    let now = self.now();
                    self.audio.play(&self.path, now, self.volume);
                }
            }
            _ => {}
        }
        self.draw_progress(app);
        true
    }

    fn run(&mut self, app: &mut App) {
        app.ui.hide_graphics();
        self.draw_chrome(app);
        self.start_at(app, 0.0);
        let mut last_bar = Instant::now();
        loop {
            let playing = self.reader.is_some() && !self.paused && !self.ended;
            if playing {
                let now = self.now();
                let frame = self.reader.as_ref().and_then(|r| r.take(now));
                if let Some((t, data)) = frame {
                    self.show_frame(app, &data);
                    self.pos = t;
                }
                if self.reader.as_ref().is_some_and(|r| r.finished()) {
                    self.finish();
                }
            } else if !self.video && !self.paused && !self.ended {
                self.pos = self.now();
                if self.info.duration > 0.0 && self.pos >= self.info.duration {
                    self.finish();
                }
            }
            if last_bar.elapsed().as_secs_f64() > 0.25 {
                self.draw_progress(app);
                last_bar = Instant::now();
            }
            let mut wait = 0.25;
            if self.reader.is_some() && !self.paused && !self.ended {
                wait = match self.reader.as_ref().and_then(|r| r.next_time()) {
                    None => 0.01,
                    Some(nxt) => (nxt - self.now()).clamp(0.001, 0.25),
                };
            }
            let Some(ev) = app.ui.read_key(Some(((wait * 1000.0) as u64).max(1)), false) else { continue };
            let name = match ev {
                Event::Mouse(m) => {
                    if m.kind == MouseKind::Back {
                        break; // the mouse's back button leaves the player
                    }
                    continue;
                }
                Event::Resize => "resize".to_string(),
                Event::Key { name, .. } => name,
            };
            if !self.handle(app, &name) {
                break;
            }
        }
        self.stop_streams();
        if self.kitty_shown.is_some() {
            app.ui.write_raw(crate::graphics::KITTY_DELETE_ALL);
        }
        if let Some(dir) = &self.shm {
            // kitty deletes frames it reads; clear any it didn't
            for i in 0..8 {
                let _ = std::fs::remove_file(format!("{dir}/fx-tty-graphics-protocol-{}-{i}", std::process::id()));
            }
        }
        app.ui.clear(); // full repaint: forget every frame we drew
        app.ui.invalidate_graphics();
    }
}

/// The renderer the player uses (pictures' renderer, or colour blocks).
fn play_mode(app: &App) -> &'static str {
    match app.picture_mode() {
        Some("kitty") => "kitty",
        Some("iterm") => "iterm",
        Some("sixel") => "sixel",
        Some("truecolor") => "truecolor",
        _ if app.ui.caps.truecolor => "truecolor",
        _ => "256",
    }
}

fn frame_format(mode: &str) -> FrameFormat {
    match mode {
        "iterm" => FrameFormat::Jpeg,
        "sixel" => FrameFormat::Sixel,
        _ => FrameFormat::Rgb,
    }
}

fn play_fps(app: &App, info: &MediaInfo) -> f64 {
    let src = if info.fps > 0.0 { info.fps } else { 25.0 };
    src.min(if play_mode(app) == "kitty" { 24.0 } else { 30.0 })
}

/// Pixel size to decode frames at, for the current renderer and screen.
fn frame_size(app: &App, info: &MediaInfo) -> (u32, u32) {
    let (_, _, cols, rows) = Player::area(app);
    let (cw, ch) = app.ui.caps.cell_px.unwrap_or((8, 16));
    let (vw, vh) = (info.width.max(16), info.height.max(9));
    let (cols, rows) = (cols as u32, rows as u32);
    let (tw, th) = match play_mode(app) {
        "kitty" => Target::new((cols * cw).min(800), (rows * ch).min(450)).size(vw, vh),
        "sixel" => {
            // real pixels at the terminal's own size (sixel isn't scaled), capped
            // so the encoder keeps up with 30 fps
            let (w, h) = Target::new((cols * cw).min(960), (rows * ch).min(540)).size(vw, vh);
            (w - w % 2, (h - h % 6).max(6))
        }
        "iterm" => {
            let (w, h) = Target::new((cols * cw).min(960), (rows * ch).min(540)).size(vw, vh);
            (w - w % 2, h - h % 2) // MJPEG wants even sizes
        }
        _ => {
            let t = Target { px_aspect: (ch as f64 / cw as f64) / 2.0, ..Target::new(cols, rows * 2) };
            let (w, h) = t.size(vw, vh);
            (w, h - h % 2) // half blocks need pairs of rows
        }
    };
    (tw.max(2), th.max(2))
}

fn warm_key(e: &Entry, w: u32, h: u32, fps: f64, fmt: FrameFormat) -> String {
    format!("{}\0{}\0{w}x{h}\0{fps}\0{fmt:?}", e.path, e.mtime())
}

/// Start decoding e from the beginning, as the player would, so pressing
/// Enter shows the first frame at once. None if it isn't a playable video.
pub fn warm_reader(app: &App, e: &Entry, info: &MediaInfo) -> Option<(String, FrameReader)> {
    if !info.has_video || info.has_cover || !crate::media::have_ffmpeg() {
        return None;
    }
    let path = e.local_path().ok()?;
    let (w, h) = frame_size(app, info);
    let fps = play_fps(app, info);
    let fmt = frame_format(play_mode(app));
    Some((warm_key(e, w, h, fps, fmt), FrameReader::start(&path, 0.0, w, h, fps, fmt)))
}

/// Delete the frames this process left in shared memory for kitty.
pub fn remove_shm_frames() {
    let prefix = format!("fx-tty-graphics-protocol-{}-", std::process::id());
    if let Ok(rd) = std::fs::read_dir("/dev/shm") {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

pub fn play(app: &mut App, entry: &Arc<Entry>) {
    if !crate::media::have_ffmpeg() {
        app.files_error("Install ffmpeg to play videos and audio (or press o to use your desktop player)");
        return;
    }
    let path = match entry.local_path() {
        Ok(p) => p,
        Err(e) => {
            app.files_error(format!("Cannot play {}: {e}", entry.name));
            return;
        }
    };
    let info = match crate::media::probe(&path) {
        Ok(i) => i,
        Err(e) => {
            app.files_error(format!("Cannot play {}: {e}", entry.name));
            return;
        }
    };
    // kitty can read frames from shared memory when it runs on this machine
    let local = std::env::var_os("SSH_CONNECTION").is_none() && std::env::var_os("SSH_TTY").is_none();
    let shm = if local && std::path::Path::new("/dev/shm").is_dir() { Some("/dev/shm".to_string()) } else { None };
    let mut p = Player {
        entry: entry.clone(),
        path,
        video: info.has_video && !info.has_cover,
        info,
        audio: AudioPlayer::new(),
        reader: None,
        volume: 100,
        muted: false,
        paused: false,
        ended: false,
        clock_base: 0.0,
        wall_base: Instant::now(),
        pos: 0.0,
        kitty_ids: (90001, 90002),
        kitty_turn: 0,
        kitty_shown: None,
        message: String::new(),
        shm,
        frame_no: 0,
        last_rows: HashMap::new(),
    };
    p.run(app);
}
