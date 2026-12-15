//! The previews next to the cursor are built in advance, so moving to them
//! shows a finished preview at once.
mod common;
use common::*;
use std::time::Instant;

#[test]
fn next_picture_is_ready_before_moving_to_it() {
    let t = Tmp::new();
    for (i, w) in [3000u32, 2990].iter().enumerate() {
        let img = image::RgbImage::from_fn(*w, 2000, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x ^ y) % 256) as u8]));
        img.save(t.path(&format!("p{i}.jpg"))).unwrap();
    }
    let cfg = "[options]\nkeymap = vim\n".to_string();
    let mut fx = Fx::start(&t.path("p0.jpg"), Opts { config: Some(cfg), cols: 120, rows: 40, settle: 0.0, ..Default::default() });
    fx.wait_for_secs("3000×2000", 10.0);
    fx.pump(3.0); // idle: p1 is decoded meanwhile
    let t0 = Instant::now();
    fx.send("j");
    while t0.elapsed().as_secs_f64() < 5.0 && !fx.text().contains("2990×2000") {
        fx.pump(0.003);
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert!(fx.text().contains("2990×2000"), "next picture never appeared");
    // decoding a 6-megapixel JPEG takes ~100 ms here (more on slow machines); from the cache it is a few ms
    assert!(ms < 60.0, "next picture took {ms:.0} ms: it was not prepared in advance");
}
