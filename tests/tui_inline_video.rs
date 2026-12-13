//! Inline-image playback and pictures, and text-mode frames that send only changes.
mod common;
use base64::Engine;
use common::*;

fn fx(t: &Tmp, renderer: &str, path: &str) -> Fx {
    // VIM_CONFIG turns picture previews off; these tests need them
    Fx::start(t.dir.path(), Opts {
        config: Some(format!("[options]\nkeymap = vim\nimage_renderer = {renderer}\n")),
        home: Some(t.path(".home")),
        env: vec![("PATH".into(), path.into())],
        ..Default::default()
    })
}

fn frames(raw: &[u8]) -> Vec<(usize, u32, u32, Vec<u8>)> {
    let re = regex::bytes::Regex::new(r"\x1b\]1337;File=inline=1;size=(\d+);width=(\d+);height=(\d+);preserveAspectRatio=1:([A-Za-z0-9+/=]+)\x07").unwrap();
    re.captures_iter(raw)
        .map(|c| {
            let n = |i: usize| String::from_utf8_lossy(&c[i]).parse::<u64>().unwrap();
            (n(1) as usize, n(2) as u32, n(3) as u32, base64::engine::general_purpose::STANDARD.decode(&c[4]).unwrap())
        })
        .collect()
}

fn ffmpeg(args: &[&str]) {
    let ok = std::process::Command::new("ffmpeg").args(["-v", "error"]).args(args).status().unwrap();
    assert!(ok.success());
}

#[test]
fn video_frames_are_jpegs() {
    if !(has("ffmpeg") && has("ffprobe")) {
        return;
    }
    let t = Tmp::new();
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=4", "-pix_fmt", "yuv420p", t.path("clip.mp4").to_str().unwrap()]);
    let (_d, path) = no_sound_path();
    let mut fx = fx(&t, "iterm", &path);
    fx.press(&["/"]).typ("clip").press(&["<enter>"]);
    fx.pump(1.0);
    fx.raw.clear();
    fx.press(&["<enter>"]);
    fx.pump(1.5);
    let f = frames(&fx.raw);
    assert!(f.len() > 5, "{} frames", f.len());
    let (size, cols, rows, jpeg) = f.last().unwrap().clone();
    assert!(jpeg.starts_with(&[0xff, 0xd8]) && jpeg.ends_with(&[0xff, 0xd9]));
    assert_eq!(size, jpeg.len());
    let shape = cols as f64 * 8.0 / (rows as f64 * 16.0);
    assert!((shape - 16.0 / 9.0).abs() < 0.1, "{shape}"); // the video's shape
    fx.press(&["q"]);
}

#[test]
fn picture_preview_is_png() {
    let t = Tmp::new();
    make_png(&t.path("pic.png"), 40, 20, [200, 30, 40]);
    let (_d, path) = no_sound_path();
    let mut fx = fx(&t, "iterm", &path);
    fx.press(&["/"]).typ("pic").press(&["<enter>"]);
    fx.pump(1.0);
    let f = frames(&fx.raw);
    assert!(!f.is_empty());
    assert!(f.last().unwrap().3.starts_with(b"\x89PNG"));
}

#[test]
fn text_mode_sends_only_changes() {
    if !(has("ffmpeg") && has("ffprobe")) {
        return;
    }
    let t = Tmp::new();
    ffmpeg(&["-f", "lavfi", "-i", "color=c=teal:size=320x180:rate=30:duration=4", "-pix_fmt", "yuv420p", t.path("still.mp4").to_str().unwrap()]);
    let (_d, path) = no_sound_path();
    let mut fx = fx(&t, "truecolor", &path);
    fx.press(&["/"]).typ("still").press(&["<enter>"]);
    fx.pump(1.0);
    fx.press(&["<enter>"]);
    fx.pump(1.0); // first frame drawn
    fx.raw.clear();
    fx.pump(1.0); // ~30 identical frames
    let n = fx.raw.windows(7).filter(|w| *w == b"\x1b[38;2;").count();
    assert!(n <= 2, "{n} colour changes re-sent"); // nothing re-sent
    fx.press(&["q"]);
}
