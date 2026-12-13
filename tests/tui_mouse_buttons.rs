//! The mouse's back and forward buttons.
mod common;
use common::*;

fn setup() -> Tmp {
    let t = Tmp::new();
    make_tree(&t.path("top")); // docs/, src/ (src/util/), README.md
    t.write("top/notes.txt", "x");
    t
}

fn fx(t: &Tmp) -> Fx {
    Fx::start(&t.path("top"), Opts { home: Some(t.path(".home")), ..Default::default() })
}

#[test]
fn forward_under_pointer_then_back() {
    let t = setup();
    let mut fx = fx(&t);
    fx.forward(4, 2); // row 2 is src/
    assert!(fx.wait_line(0, "/top/src"));
    fx.back(5, 5);
    assert!(fx.wait_line(0, "/top"));
    assert!(!fx.line(0).contains("/src"));
    assert!(fx.line(fx.rows - 2).contains("2/")); // src/ selected again
    fx.forward(60, 10); // pointer over the preview: the selected folder
    assert!(fx.wait_line(0, "/top/src"));
}

#[test]
fn forward_on_a_file_does_nothing() {
    let t = setup();
    let mut fx = fx(&t);
    fx.press(&["G"]); // select a file
    fx.forward(4, 4); // pointer on a file row too
    fx.expect("Nothing to go into here");
    assert!(fx.line(0).trim_end().ends_with("/top"));
}

#[test]
fn back_leaves_tabs_reader_and_popups() {
    let t = setup();
    let mut fx = fx(&t);
    fx.press(&["<tab>"]);
    fx.expect("Keymap: vim");
    fx.back(5, 5);
    fx.expect("docs/"); // Help -> Files
    fx.press(&["/"]).typ("notes").press(&["<enter>", "v"]);
    fx.expect("notes.txt");
    fx.back(5, 5);
    fx.expect("Files"); // the reader closed
    fx.press(&["c", "T"]);
    fx.expect("themes");
    fx.back(5, 5);
    assert!(!fx.text().contains("themes")); // the popup was cancelled
    assert!(fx.alive());
}

#[test]
fn clicks_still_work() {
    let t = setup();
    let mut fx = fx(&t);
    fx.click(4, 2, false);
    fx.expect("util/"); // preview of src/
    fx.click(4, 2, true);
    assert!(fx.wait_line(0, "/top/src"));
}
