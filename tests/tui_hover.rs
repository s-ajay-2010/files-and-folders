//! The animated hover highlight: the file list, tabs, Settings, Help, popups, the finder.
mod common;
use common::*;

// gruvbox: hover background 237, hover bar 214
const HOVER_BG: Color = Color::Idx(237);
const BAR_FG: Color = Color::Idx(214);

fn setup() -> Tmp {
    let t = Tmp::new();
    make_tree(t.dir.path());
    for i in 0..5 {
        t.write(&format!("f{i}.txt"), "x");
    }
    t
}

fn fx(t: &Tmp, extra: &str) -> Fx {
    Fx::start(t.dir.path(), Opts { config: Some(format!("{VIM_CONFIG}theme = gruvbox\n{extra}")), home: Some(t.path(".home")), ..Default::default() })
}

/// (bar glyph, bar colour, row background) after the animation settles.
fn bar_and_background(fx: &mut Fx, y: u16, x_bar: u16, x_text: u16) -> (String, Color, Color) {
    fx.pump(0.3);
    (fx.ch(y, x_bar), fx.cell(y, x_bar).fgcolor(), fx.cell(y, x_text).bgcolor())
}

#[test]
fn bar_grows_and_row_highlights() {
    let t = setup();
    let mut fx = fx(&t, "");
    fx.mv(10, 4, 0.01); // 4th row (f0.txt), not the cursor row
    let first = fx.ch(4, 0);
    fx.pump(0.3);
    assert!(first == "▏" || first == "▎", "{first:?}"); // starts small...
    assert_eq!(fx.ch(4, 0), "▌"); // ...ends full
    assert_eq!(fx.cell(4, 0).fgcolor(), BAR_FG);
    assert_eq!(fx.cell(4, 5).bgcolor(), HOVER_BG); // the row's hover background
    assert_eq!(fx.ch(1, 0), " "); // the cursor row is untouched
    assert!(fx.line(fx.rows - 2).contains("1/")); // hover doesn't move the selection
}

#[test]
fn leaving_animates_out() {
    let t = setup();
    let mut fx = fx(&t, "");
    fx.mv(10, 4, 0.3);
    fx.mv(10, 6, 0.01);
    fx.pump(0.4);
    assert_eq!(fx.ch(4, 0), " "); // old row: bar gone
    assert_ne!(fx.cell(4, 5).bgcolor(), HOVER_BG); // and its background
    assert_eq!(fx.ch(6, 0), "▌");
    fx.mv(60, 4, 0.4); // over the preview: no hover
    assert_eq!(fx.ch(6, 0), " ");
}

#[test]
fn hover_selects() {
    let t = setup();
    let mut fx = fx(&t, "hover_selects = yes\n");
    fx.mv(10, 5, 0.5);
    assert!(fx.line(fx.rows - 2).contains("5/"));
}

#[test]
fn motion_does_not_close_viewers() {
    let t = setup();
    simple_pdf(&t.path("doc.pdf"), "Greetings", "T");
    let mut fx = fx(&t, "");
    fx.press(&["/"]).typ("doc.pdf").press(&["<enter>", "<enter>"]);
    fx.expect("page 1/1");
    fx.mv(10, 5, 0.2).mv(20, 8, 0.2);
    assert!(fx.text().contains("page 1/1")); // still in the PDF viewer
    fx.press(&["q"]);
}

#[test]
fn motion_paused_for_editor() {
    let t = setup();
    let mut fx = fx(&t, "");
    fx.raw.clear();
    fx.press(&["G", "e"]); // EDITOR=true returns at once
    fx.pump(0.5);
    let find = |needle: &[u8], last: bool| {
        let pos: Vec<usize> = fx.raw.windows(needle.len()).enumerate().filter(|(_, w)| *w == needle).map(|(i, _)| i).collect();
        if last { pos.last().copied() } else { pos.first().copied() }
    };
    let off = find(b"\x1b[?1003l", false).expect("motion off before the editor");
    let on = find(b"\x1b[?1003h", true).expect("motion back on");
    assert!(on > off); // back on afterwards
}

#[test]
fn tabs() {
    let t = setup();
    let mut fx = fx(&t, "");
    let x = fx.line(0).find("Help").unwrap() as u16;
    fx.mv(x + 1, 0, 0.01);
    assert_eq!(bar_and_background(&mut fx, 0, x - 1, x + 1), ("▌".to_string(), BAR_FG, HOVER_BG));
    fx.mv(x + 1, 10, 0.4); // away again: the tab goes back
    assert_eq!(fx.ch(0, x - 1), " ");
}

#[test]
fn settings_rows() {
    let t = setup();
    let mut fx = fx(&t, "");
    fx.press(&[","]);
    let (y, x) = fx.find("Delete moves to trash");
    fx.mv(x + 3, y, 0.01);
    assert_eq!(bar_and_background(&mut fx, y, 2, x + 3), ("▌".to_string(), BAR_FG, HOVER_BG));
    fx.mv(x + 3, y + 1, 0.4);
    assert_ne!(fx.cell(y, x + 3).bgcolor(), HOVER_BG); // moved on: old row back to normal
}

#[test]
fn help_rows() {
    let t = setup();
    let mut fx = fx(&t, "");
    fx.press(&["?"]);
    let (y, x) = fx.find("Move up");
    fx.mv(x + 2, y, 0.01);
    assert_eq!(bar_and_background(&mut fx, y, 2, x + 2), ("▌".to_string(), BAR_FG, HOVER_BG));
}

#[test]
fn popup_items() {
    let t = setup();
    let mut fx = fx(&t, "");
    fx.press(&["S"]);
    let (y, x) = fx.find("Size (largest first)");
    fx.mv(x + 2, y, 0.01);
    // the box's first column holds the bar; "  " (room for ●) comes before the label
    assert_eq!(bar_and_background(&mut fx, y, x - 3, x + 2), ("▌".to_string(), BAR_FG, HOVER_BG));
    fx.press(&["<esc>"]);
    assert!(!fx.text().contains("sort by"));
}

#[test]
fn sort_label() {
    let t = setup();
    let mut fx = fx(&t, "");
    let (y, x) = fx.find("sort:name");
    fx.mv(x + 2, y, 0.01);
    fx.pump(0.3);
    assert_eq!(fx.ch(y, x - 1), "▌");
}

#[test]
fn finder_results() {
    let t = setup();
    let mut fx = fx(&t, "");
    fx.press(&["<ctrl-p>"]);
    fx.typ("f"); // f3.txt is listed, but not first (the selected result)
    fx.expect("f0.txt");
    let (y, x) = fx.find("f3.txt");
    fx.mv(x + 1, y, 0.01);
    assert_eq!(bar_and_background(&mut fx, y, x - 1, x + 1), ("▌".to_string(), BAR_FG, HOVER_BG));
    fx.click(x + 1, y, true);
    assert!(fx.text().contains("Found f3.txt") || fx.text().contains("f3.txt")); // opened: back in Files
}

/// Hovering in a popup repaints only the popup: the screen behind it (and a
/// picture there) is not sent again for every animation frame.
#[test]
fn popup_hover_does_not_flicker() {
    let t = setup();
    make_png(&t.path("a.png"), 64, 48, [200, 30, 40]);
    let cfg = "[options]\nkeymap = vim\ntheme = gruvbox\nimage_renderer = sixel\n";
    let mut fx = Fx::start(t.dir.path(), Opts { config: Some(cfg.into()), home: Some(t.path(".home")), ..Default::default() });
    fx.press(&["/"]).typ("a.png").press(&["<enter>"]);
    fx.pump(1.0);
    let has_sixel = |raw: &[u8]| raw.windows(2).any(|w| w == b"\x1bP");
    assert!(has_sixel(&fx.raw)); // the picture is up
    fx.press(&["S"]);
    let (y, x) = fx.find("Size (largest first)");
    fx.raw.clear();
    for k in 0..6 {
        fx.mv(x + 2, y + k % 3, 0.2);
    }
    assert!(!has_sixel(&fx.raw)); // not re-sent while hovering
    assert!(fx.raw.len() < 10_000, "{} bytes", fx.raw.len()); // just the popup's rows
    fx.raw.clear();
    fx.press_wait(&["<esc>"], 0.6);
    assert!(has_sixel(&fx.raw)); // back once the popup closes
}
