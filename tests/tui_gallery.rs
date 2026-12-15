//! I shows the folder's pictures and videos as a grid of thumbnails.
mod common;
use common::*;

fn photos(t: &Tmp) {
    let colours = [[200, 40, 40], [40, 200, 40], [40, 40, 200], [200, 200, 40], [200, 40, 200]];
    for (i, c) in colours.iter().enumerate() {
        make_png(&t.path(&format!("photo{i}.png")), 120 + i as u32 * 10, 90, *c);
    }
    t.write("notes.txt", "not a picture\n");
}

#[test]
fn grid_moves_opens_and_returns_with_the_choice() {
    let t = Tmp::new();
    photos(&t);
    let cfg = "[options]\nkeymap = vim\n".to_string();
    let mut fx = Fx::start(t.dir.path(), Opts { cols: 120, rows: 30, config: Some(cfg), ..Default::default() });
    fx.press(&["I"]);
    fx.expect("1 of 5"); // the text file isn't in the grid
    fx.expect("photo4.png");
    assert!(!fx.text().contains("notes.txt"));
    // thumbnails arrive: colour blocks drawn in the tiles
    fx.pump(1.5);
    let coloured = (2..9).any(|y| (2..20).any(|x| !matches!(fx.cell(y, x).bgcolor(), vt100::Color::Default)));
    assert!(coloured, "no thumbnail drawn:\n{}", fx.text());
    fx.press(&["l", "l"]);
    fx.expect("3 of 5");
    fx.press(&["<enter>"]);
    fx.expect("photo2.png   (3/5)"); // the full-screen viewer
    fx.press(&["l"]);
    fx.expect("(4/5)");
    fx.press(&["x"]); // any other key: back to the grid, on the picture we ended on
    fx.expect("4 of 5");
    fx.press(&["q"]);
    fx.expect("150×90 PNG"); // back in the list: photo3.png selected and previewed
}

#[test]
fn folder_without_pictures() {
    let t = Tmp::new();
    t.write("a.txt", "x");
    let mut fx = Fx::new(t.dir.path());
    fx.press(&["I"]);
    fx.expect("No pictures or videos in this folder");
}

#[test]
fn videos_get_a_frame_and_enter_plays_them() {
    if !has("ffmpeg") {
        return;
    }
    let t = Tmp::new();
    make_png(&t.path("a.png"), 100, 80, [200, 40, 40]);
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=25", "-t", "4", "-c:v", "libx264", "-preset", "ultrafast"])
        .arg(t.path("b.mp4"))
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(ok);
    let (_bin, path) = no_sound_path();
    let cfg = "[options]\nkeymap = vim\n".to_string();
    let mut fx = Fx::start(t.dir.path(), Opts { cols: 120, rows: 30, config: Some(cfg), env: vec![("PATH".into(), path)], ..Default::default() });
    fx.press(&["I"]);
    fx.expect("1 of 2");
    fx.expect("▶ b.mp4");
    fx.pump(2.0);
    // the video's tile (second column) has a picture in it
    let coloured = (2..9).any(|y| (26..46).any(|x| !matches!(fx.cell(y, x).bgcolor(), vt100::Color::Default)));
    assert!(coloured, "no video frame drawn:\n{}", fx.text());
    fx.press(&["l", "<enter>"]);
    fx.expect("Space pause"); // the player
    fx.press(&["q"]);
    fx.expect("2 of 2"); // back in the grid
}
