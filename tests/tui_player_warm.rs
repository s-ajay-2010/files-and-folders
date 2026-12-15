//! Resting on a video starts its decoder, so Enter shows the first frame at
//! once; moving away stops it.
mod common;
use common::*;
use std::time::Instant;

fn ffmpeg_children(parent: u32) -> usize {
    std::fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().to_string_lossy().parse::<u32>().ok())
        .filter(|pid| {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            let Some(close) = stat.rfind(')') else { return false };
            let comm = stat.get(stat.find('(').unwrap_or(0) + 1..close).unwrap_or("");
            let ppid = stat[close + 2..].split(' ').nth(1).and_then(|p| p.parse::<u32>().ok());
            comm == "ffmpeg" && ppid == Some(parent) && !stat[close..].starts_with(") Z")
        })
        .count()
}

#[test]
fn first_frame_is_ready_and_leaving_stops_the_decoder() {
    if !has("ffmpeg") {
        return;
    }
    let t = Tmp::new();
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30", "-t", "6", "-c:v", "libx264", "-preset", "ultrafast"])
        .arg(t.path("a.mp4"))
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(ok);
    t.write("b.txt", "not a video\n");
    let (_bin, path) = no_sound_path();
    let opts = || Opts { cols: 120, rows: 40, env: vec![("PATH".into(), path.clone())], ..Default::default() };

    // leaving the video stops its decoder
    let mut fx = Fx::start(&t.path("a.mp4"), opts());
    fx.pump(1.5);
    assert_eq!(ffmpeg_children(fx.pid()), 1, "no decoder was started for the selected video");
    fx.press_wait(&["j"], 0.8);
    fx.expect("not a video");
    assert_eq!(ffmpeg_children(fx.pid()), 0, "the decoder kept running after moving away");
    drop(fx);

    // Enter after resting on it: the first frame is already decoded
    let mut fx = Fx::start(&t.path("a.mp4"), opts());
    fx.pump(1.5);
    let mark = fx.raw.len();
    let t0 = Instant::now();
    fx.send("\r");
    loop {
        fx.pump(0.002);
        let s = String::from_utf8_lossy(&fx.raw[mark.min(fx.raw.len())..]).into_owned();
        if s.find("Space pause").is_some_and(|i| s[i..].contains('▀')) || t0.elapsed().as_secs_f64() > 5.0 {
            break;
        }
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    // started cold this takes 60-160 ms here (more on slow machines)
    assert!(ms < 40.0, "first frame took {ms:.0} ms: the decoder was not ready");
}
