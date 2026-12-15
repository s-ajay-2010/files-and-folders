//! Video and audio: details, thumbnails, and the processes that play them.
//!
//! Everything here uses FFmpeg's programs: ffprobe for details, ffmpeg for
//! thumbnails and for decoding video frames, ffplay for sound.

use std::collections::VecDeque;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use serde_json::Value;

const VIDEO_EXTS: &[&str] = &[".mp4", ".m4v", ".mkv", ".webm", ".mov", ".avi", ".wmv", ".flv", ".mpg", ".mpeg", ".m2ts",
    ".mts", ".3gp", ".ogv", ".vob", ".divx", ".asf"];
const AUDIO_EXTS: &[&str] = &[".mp3", ".flac", ".ogg", ".oga", ".opus", ".m4a", ".aac", ".wav", ".wma", ".aiff", ".aif",
    ".alac", ".ape", ".mka", ".wv", ".mid", ".midi"];

fn ext(name: &str) -> String {
    crate::fs::split_ext(name).1.to_lowercase()
}

pub fn is_video(name: &str) -> bool {
    VIDEO_EXTS.contains(&ext(name).as_str())
}

pub fn is_audio(name: &str) -> bool {
    AUDIO_EXTS.contains(&ext(name).as_str())
}

pub fn is_media(name: &str) -> bool {
    is_video(name) || is_audio(name)
}

pub fn have_ffmpeg() -> bool {
    crate::util::which("ffmpeg").is_some() && crate::util::which("ffprobe").is_some()
}

pub fn have_ffplay() -> bool {
    crate::util::which("ffplay").is_some()
}

pub fn fmt_time(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    let (h, rest) = (s / 3600, s % 3600);
    let (m, s) = (rest / 60, rest % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[derive(Clone, Debug, Default)]
pub struct MediaInfo {
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub vcodec: String,
    pub acodec: String,
    pub has_video: bool,
    pub has_audio: bool,
    pub has_cover: bool, // an attached picture (album art)
    pub tags: Vec<(String, String)>,
}

impl MediaInfo {
    pub fn tag(&self, k: &str) -> Option<&str> {
        self.tags.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty())
    }

    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.has_video && !self.has_cover {
            parts.push(format!("{}×{}", self.width, self.height));
        }
        if self.duration > 0.0 {
            parts.push(fmt_time(self.duration));
        }
        let codecs: Vec<&str> = [if self.has_cover { "" } else { self.vcodec.as_str() }, self.acodec.as_str()]
            .into_iter()
            .filter(|c| !c.is_empty())
            .collect();
        if !codecs.is_empty() {
            parts.push(codecs.join("/"));
        }
        if self.fps > 0.0 && self.has_video && !self.has_cover {
            parts.push(format!("{} fps", fmt_num(self.fps)));
        }
        parts.join("  ·  ")
    }
}

/// 30.0 -> "30", 29.97 -> "29.97" (like Python's {:g}).
pub fn fmt_num(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// (path, size, mtime in ns): a file version.
type FileVersion = (String, u64, i64);

static PROBE_CACHE: OnceLock<Mutex<Vec<(FileVersion, MediaInfo)>>> = OnceLock::new();

/// Details from ffprobe, remembered per file version.
pub fn probe(path: &str) -> Result<MediaInfo, String> {
    use std::os::unix::fs::MetadataExt;
    let key = std::fs::metadata(path).ok().map(|m| (path.to_string(), m.size(), m.mtime_nsec() + m.mtime() * 1_000_000_000));
    let cache = PROBE_CACHE.get_or_init(|| Mutex::new(Vec::new()));
    if let Some(k) = &key {
        if let Some((_, info)) = cache.lock().unwrap().iter().find(|(kk, _)| kk == k) {
            return Ok(info.clone());
        }
    }
    let info = probe_uncached(path)?;
    if let Some(k) = key {
        let mut c = cache.lock().unwrap();
        if c.len() >= 64 {
            c.remove(0);
        }
        c.push((k, info.clone()));
    }
    Ok(info)
}

/// Containers with headers describe their streams up front: read only the
/// start (about twice as fast). Raw streams (MPEG-TS, PS) need the full look.
fn probe_speed(path: &str) -> &'static [&'static str] {
    let ext = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "ts" | "m2ts" | "mts" | "mpg" | "mpeg" | "vob" | "m2v" | "h264" | "h265" | "hevc" => &[],
        _ => &["-probesize", "1000000", "-analyzeduration", "0"],
    }
}

fn probe_uncached(path: &str) -> Result<MediaInfo, String> {
    if !have_ffmpeg() {
        return Err("install ffmpeg to preview and play videos".into());
    }
    let out = Command::new("ffprobe")
        .args(probe_speed(path))
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams", path])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("ffprobe failed ({})", crate::util::strerror(&e)))?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr).trim().lines().last().unwrap_or("not a media file").to_string();
        return Err(msg.replace(&format!("{path}: "), "").trim().to_string());
    }
    let data: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
    let mut info = MediaInfo::default();
    let fmt = &data["format"];
    info.duration = fmt["duration"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    if let Some(tags) = fmt["tags"].as_object() {
        info.tags = tags.iter().map(|(k, v)| (k.to_lowercase(), v.as_str().unwrap_or("").to_string())).collect();
    }
    for s in data["streams"].as_array().cloned().unwrap_or_default() {
        let kind = s["codec_type"].as_str().unwrap_or("");
        if kind == "video" && !info.has_video {
            info.has_video = true;
            info.has_cover = s["disposition"]["attached_pic"].as_i64().unwrap_or(0) != 0;
            info.vcodec = s["codec_name"].as_str().unwrap_or("").to_string();
            info.width = s["width"].as_u64().unwrap_or(0) as u32;
            info.height = s["height"].as_u64().unwrap_or(0) as u32;
            let rate = s["avg_frame_rate"].as_str().unwrap_or("0/1");
            let (num, den) = rate.split_once('/').unwrap_or((rate, "1"));
            let (n, d): (f64, f64) = (num.parse().unwrap_or(0.0), den.parse().unwrap_or(1.0));
            if d != 0.0 {
                info.fps = (n / d * 100.0).round() / 100.0;
            }
        } else if kind == "audio" && !info.has_audio {
            info.has_audio = true;
            info.acodec = s["codec_name"].as_str().unwrap_or("").to_string();
            if info.duration == 0.0 {
                info.duration = s["duration"].as_str().and_then(|x| x.parse().ok()).unwrap_or(0.0);
            }
        }
    }
    if !(info.has_video || info.has_audio) {
        return Err("no audio or video in this file".into());
    }
    Ok(info)
}

static TMP: OnceLock<tempfile::TempDir> = OnceLock::new();

fn tmpdir() -> Result<&'static std::path::Path, String> {
    crate::util::temp_folder(&TMP, "fx-media-")
}

/// Remove temporary files (called when fx exits).
pub fn cleanup() {
    if let Some(t) = TMP.get() {
        let _ = std::fs::remove_dir_all(t.path());
    }
}

/// A picture of a representative frame (or the album art). Returns its path.
/// PPM: nothing to compress or decompress.
pub fn thumbnail(path: &str, info: &MediaInfo, long_side: u32) -> Result<String, String> {
    use std::hash::{Hash, Hasher};
    if !info.has_video {
        return Err("no picture (audio only)".into());
    }
    let long_side = long_side.clamp(64, 1920);
    let mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (path, mtime, long_side).hash(&mut h);
    let out = tmpdir()?.join(format!("{:016x}.ppm", h.finish()));
    if out.exists() {
        return Ok(out.to_string_lossy().into_owned());
    }
    let grab = |keyframes_only: bool| {
        // Slice threads give the first frame soonest; decoding only key
        // frames skips the work of reaching an exact time (3-4x faster).
        let mut args: Vec<String> = vec!["-v".into(), "error".into(), "-y".into(), "-thread_type".into(), "slice".into()];
        if keyframes_only {
            args.extend(["-skip_frame".into(), "nokey".into()]);
        }
        if !info.has_cover && info.duration > 0.0 {
            // a frame ~10% in avoids black intros
            args.extend(["-ss".into(), format!("{:.2}", (info.duration * 0.1).min(60.0))]);
        }
        args.extend(["-i".into(), path.into(), "-map".into(), "0:v:0".into(), "-frames:v".into(), "1".into(), "-vf".into(),
            format!("scale='if(gt(iw,ih),{long_side},-2)':'if(gt(iw,ih),-2,{long_side})'"), out.to_string_lossy().into_owned()]);
        Command::new("ffmpeg").args(&args).stdin(Stdio::null()).output()
    };
    let ok = |r: &std::process::Output| r.status.success() && std::fs::metadata(&out).map(|m| m.len() > 0).unwrap_or(false);
    let mut r = grab(true).map_err(|e| format!("ffmpeg failed ({})", crate::util::strerror(&e)))?;
    if !ok(&r) {
        // no key frame after that point (or a decoder that needs every frame)
        r = grab(false).map_err(|e| format!("ffmpeg failed ({})", crate::util::strerror(&e)))?;
    }
    if !ok(&r) {
        let _ = std::fs::remove_file(&out);
        let msg = String::from_utf8_lossy(&r.stderr).trim().lines().last().unwrap_or("could not read a frame").to_string();
        return Err(msg);
    }
    Ok(out.to_string_lossy().into_owned())
}

// ---------------------------------------------------------------------------
// playback processes
// ---------------------------------------------------------------------------

/// Process groups of the ffmpeg / ffplay helpers running now, so that a
/// fatal signal (the terminal closing) can stop them too.
static GROUPS: Mutex<Vec<i32>> = Mutex::new(Vec::new());

fn track(child: &Option<Child>) {
    if let Some(c) = child {
        GROUPS.lock().unwrap_or_else(|e| e.into_inner()).push(c.id() as i32);
    }
}

/// Stop every helper at once (used when fx is told to quit by a signal).
pub fn kill_helpers() {
    let groups = std::mem::take(&mut *GROUPS.lock().unwrap_or_else(|e| e.into_inner()));
    for g in groups {
        unsafe { libc::killpg(g, libc::SIGKILL) };
    }
}

/// End a player process (and anything it started) and reap it.
fn stop_child(child: &mut Child) {
    let pid = child.id() as i32;
    GROUPS.lock().unwrap_or_else(|e| e.into_inner()).retain(|g| *g != pid);
    unsafe { libc::killpg(pid, libc::SIGTERM) };
    for _ in 0..25 {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    unsafe { libc::killpg(pid, libc::SIGKILL) };
    let _ = child.wait();
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FrameFormat {
    Rgb,
    Jpeg,
    Sixel,
}

struct Frames {
    queue: VecDeque<(f64, Arc<Vec<u8>>)>,
    done: bool,
    stopped: bool,
}

/// Decodes video with ffmpeg into frames of a fixed size on a thread.
pub struct FrameReader {
    pub width: u32,
    pub height: u32,
    shared: Arc<(Mutex<Frames>, Condvar)>,
    child: Arc<Mutex<Option<Child>>>,
}

impl FrameReader {
    pub fn start(path: &str, start: f64, width: u32, height: u32, fps: f64, fmt: FrameFormat) -> FrameReader {
        let mut vf = format!("fps={},scale={width}:{height}:flags=area", fmt_num(fps));
        let output: Vec<&str> = match fmt {
            FrameFormat::Sixel => {
                // a palette made for each frame (from a quarter-size copy: twice as
                // fast, same colours), applied with ordered dithering
                let (sw, sh) = ((width / 4).max(2), (height / 4).max(2));
                vf += &format!(
                    ",split[a][b];[a]scale={sw}:{sh}:flags=area,palettegen=stats_mode=single:max_colors=128:reserve_transparent=0[p];[b][p]paletteuse=new=1:dither=bayer:bayer_scale=3"
                );
                vec!["-f", "rawvideo", "-pix_fmt", "pal8", "-"]
            }
            FrameFormat::Jpeg => vec!["-f", "image2pipe", "-c:v", "mjpeg", "-q:v", "5", "-"],
            FrameFormat::Rgb => vec!["-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
        };
        let mut args: Vec<String> = vec!["-v".into(), "quiet".into(), "-nostdin".into()];
        if start < 0.5 {
            // From the start, fewer decoder threads show the first frame ~30-40%
            // sooner and still decode 4K at 5x real time. After a seek ffmpeg must
            // decode up to the time first, where all threads win.
            args.extend(["-threads".into(), "4".into()]);
        }
        args.extend(["-ss".into(), format!("{start:.3}"), "-i".into(), path.into()]);
        if fmt == FrameFormat::Sixel {
            args.extend(["-filter_complex".into(), format!("[0:v:0]{vf}")]);
        } else {
            args.extend(["-map".into(), "0:v:0".into(), "-vf".into(), vf]);
        }
        args.extend(output.iter().map(|s| s.to_string()));
        let shared = Arc::new((Mutex::new(Frames { queue: VecDeque::new(), done: false, stopped: false }), Condvar::new()));
        let child = Command::new("ffmpeg")
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .ok();
        track(&child);
        let child = Arc::new(Mutex::new(child));
        let stdout = child.lock().unwrap().as_mut().and_then(|c| c.stdout.take());
        let sh = shared.clone();
        std::thread::spawn(move || {
            if let Some(out) = stdout {
                read_frames(out, &sh, start, fps, width, height, fmt);
            }
            let (m, c) = &*sh;
            m.lock().unwrap().done = true;
            c.notify_all();
        });
        FrameReader { width, height, shared, child }
    }

    /// The newest frame due at time now (dropping older late ones).
    pub fn take(&self, now: f64) -> Option<(f64, Arc<Vec<u8>>)> {
        let (m, c) = &*self.shared;
        let mut f = m.lock().unwrap();
        let mut frame = None;
        while f.queue.front().is_some_and(|(t, _)| *t <= now) {
            frame = f.queue.pop_front();
        }
        c.notify_all();
        frame
    }

    pub fn next_time(&self) -> Option<f64> {
        self.shared.0.lock().unwrap().queue.front().map(|(t, _)| *t)
    }

    pub fn finished(&self) -> bool {
        let f = self.shared.0.lock().unwrap();
        f.done && f.queue.is_empty()
    }

    pub fn stop(&self) {
        {
            let (m, c) = &*self.shared;
            m.lock().unwrap().stopped = true;
            c.notify_all();
        }
        if let Some(mut ch) = self.child.lock().unwrap().take() {
            stop_child(&mut ch);
        }
    }
}

impl Drop for FrameReader {
    fn drop(&mut self) {
        self.stop();
    }
}

fn read_frames(mut out: impl Read, shared: &(Mutex<Frames>, Condvar), start: f64, fps: f64, w: u32, h: u32, fmt: FrameFormat) {
    const MAX_QUEUE: usize = 6;
    let push = |index: usize, data: Vec<u8>| -> bool {
        let (m, c) = shared;
        let mut f = m.lock().unwrap();
        while f.queue.len() >= MAX_QUEUE && !f.stopped {
            f = c.wait_timeout(f, Duration::from_millis(200)).unwrap().0;
        }
        if f.stopped {
            return false;
        }
        f.queue.push_back((start + index as f64 / fps, Arc::new(data)));
        c.notify_all();
        true
    };
    let (w, h) = (w as usize, h as usize);
    match fmt {
        FrameFormat::Rgb | FrameFormat::Sixel => {
            let size = if fmt == FrameFormat::Rgb { w * h * 3 } else { w * h + 1024 };
            let mut index = 0;
            loop {
                let mut buf = vec![0u8; size];
                if out.read_exact(&mut buf).is_err() {
                    return; // end of video
                }
                let data = if fmt == FrameFormat::Sixel {
                    let pal = &buf[w * h..];
                    let palette: Vec<(u8, u8, u8)> = (0..256).map(|i| (pal[4 * i + 2], pal[4 * i + 1], pal[4 * i])).collect();
                    crate::graphics::sixel_indexed(&buf[..w * h], &palette, w, h)
                } else {
                    buf
                };
                if !push(index, data) {
                    return;
                }
                index += 1;
            }
        }
        FrameFormat::Jpeg => {
            // split the MJPEG stream at the JPEG start/end markers
            let mut buf: Vec<u8> = Vec::new();
            let mut chunk = vec![0u8; 1 << 16];
            let mut index = 0;
            loop {
                let n = match out.read(&mut chunk) {
                    Ok(0) | Err(_) => return,
                    Ok(n) => n,
                };
                buf.extend_from_slice(&chunk[..n]);
                loop {
                    let start = buf.windows(2).position(|w| w == [0xff, 0xd8]);
                    let end = start.and_then(|s| buf[s + 2..].windows(2).position(|w| w == [0xff, 0xd9]).map(|e| e + s + 2));
                    match (start, end) {
                        (Some(s), Some(e)) => {
                            let frame = buf[s..e + 2].to_vec();
                            buf.drain(..e + 2);
                            if !push(index, frame) {
                                return;
                            }
                            index += 1;
                        }
                        (Some(s), None) if s > 0 => {
                            buf.drain(..s);
                            break;
                        }
                        _ => break,
                    }
                }
            }
        }
    }
}

/// Plays a file's sound from a position with ffplay (no window).
pub struct AudioPlayer {
    child: Option<Child>,
}

impl AudioPlayer {
    pub fn new() -> AudioPlayer {
        AudioPlayer { child: None }
    }

    pub fn play(&mut self, path: &str, start: f64, volume: u32) -> bool {
        self.stop();
        if !have_ffplay() {
            return false;
        }
        self.child = Command::new("ffplay")
            .args(["-nodisp", "-autoexit", "-loglevel", "quiet", "-ss", &format!("{start:.3}"), "-volume", &volume.to_string(), path])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .ok();
        track(&self.child);
        true
    }

    pub fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            stop_child(&mut c);
        }
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}
