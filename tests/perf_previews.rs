//! Timings for previews (run by hand: cargo test --release --test perf_previews -- --ignored --nocapture).
mod common;
use common::*;
use std::time::Instant;

fn until(fx: &mut Fx, what: &str, limit: f64, f: impl Fn(&Fx) -> bool) -> f64 {
    let t = Instant::now();
    while t.elapsed().as_secs_f64() < limit {
        fx.pump(0.003);
        if f(fx) {
            return t.elapsed().as_secs_f64() * 1000.0;
        }
    }
    eprintln!("TIMEOUT {what}\n{}", fx.text().lines().take(8).collect::<Vec<_>>().join("\n"));
    -1.0
}

fn fixtures(t: &Tmp) {
    let src = std::fs::read_to_string("src/files.rs").unwrap();
    t.write("big.rs", src.repeat(20));
    t.write("min.js", format!("var a={};", "[1,2,{\"k\":\"v\"},function(){return 3}],".repeat(40_000)));
    let json: Vec<String> = (0..40_000).map(|i| format!("{{\"id\":{i},\"name\":\"item {i}\",\"tags\":[\"a\",\"b\"]}}")).collect();
    t.write("data.json", format!("[{}]", json.join(",")));
    let log: Vec<String> = (0..400_000).map(|i| format!("2026-12-14 12:00:{:02} INFO request {i} done", i % 60)).collect();
    t.write("server.log", log.join("\n"));
    let md: Vec<String> = (0..3000).map(|i| format!("## Section {i}\n\nSome *text* with `code` and a [link](http://x).\n\n- a\n- b\n")).collect();
    t.write("notes.md", md.join("\n"));
    let csv: Vec<String> = (0..100_000).map(|i| format!("{i},name {i},{}", i * 3)).collect();
    t.write("table.csv", csv.join("\n"));
    let img = image::RgbImage::from_fn(4000, 3000, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8]));
    img.save(t.path("photo.jpg")).unwrap();
    img.save(t.path("shot.png")).unwrap();
    for (size, codec, out) in [("1920x1080", "libx264", "clip.mp4"), ("3840x2160", "libx265", "uhd.mkv")] {
        let _ = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", &format!("testsrc2=size={size}:rate=30"), "-t", "10", "-c:v", codec, "-preset", "ultrafast"])
            .arg(t.path(out))
            .status();
    }
    let many = t.mkdir("many");
    for i in 0..20_000 {
        std::fs::write(many.join(format!("file{i:05}.txt")), "").unwrap();
    }
}

#[test]
#[ignore]
fn preview_timings() {
    let t = Tmp::new();
    fixtures(&t);
    let images = std::env::var("FX_PERF_IMAGES").unwrap_or("yes".into());
    let cfg = format!("[options]\nkeymap = vim\nimage_previews = {images}\n");
    let cases: &[(&str, &str)] = &[
        ("big.rs", "use crate"),
        ("min.js", "function"),
        ("data.json", "\"name\""),
        ("server.log", "request 3 done"),
        ("notes.md", "Section 2"),
        ("table.csv", "name 5"),
        ("photo.jpg", "4000"),
        ("shot.png", "4000"),
        ("clip.mp4", "1920"),
        ("uhd.mkv", "3840"),
        ("many", "file00010"),
    ];
    for (name, marker) in cases {
        let t0 = Instant::now();
        let mut fx = Fx::start(&t.path(name), Opts { config: Some(cfg.clone()), cols: 160, rows: 45, settle: 0.0, ..Default::default() });
        until(&mut fx, name, 10.0, |f| f.text().contains(marker));
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let raw_before = fx.raw.len();
        if !matches!(*name, "photo.jpg" | "shot.png" | "clip.mp4" | "uhd.mkv") {
            eprintln!("{name:12} text {ms:7.1} ms");
            continue;
        }
        let pic = until(&mut fx, "picture", 5.0, |f| {
            let s = String::from_utf8_lossy(&f.raw[raw_before.min(f.raw.len())..]).into_owned();
            s.contains('▀') || s.contains('▄') || s.contains("\x1b_G") || s.contains("\x1bP")
        });
        eprintln!("{name:12} text {ms:7.1} ms   picture +{pic:7.1} ms");
    }
}

#[test]
#[ignore]
fn reader_timing() {
    let t = Tmp::new();
    fixtures(&t);
    for name in ["big.rs", "min.js", "server.log", "notes.md"] {
        let mut fx = Fx::start(&t.path(name), Opts { cols: 160, rows: 45, ..Default::default() });
        fx.pump(1.0);
        let before = fx.text();
        let t0 = Instant::now();
        fx.send("v");
        until(&mut fx, name, 10.0, |f| f.text() != before && f.text().contains(" of "));
        eprintln!("{name:12} reader {:7.1} ms", t0.elapsed().as_secs_f64() * 1000.0);
        eprintln!("{}", fx.text().lines().take(4).chain(fx.text().lines().last()).collect::<Vec<_>>().join("\n"));
    }
}
