//! End-to-end checks of fx's main behaviour, so changes can't silently break it.
mod common;
use common::*;

fn setup() -> Tmp {
    let t = Tmp::new();
    make_tree(t.dir.path());
    t
}

#[test]
fn list_navigate_and_preview() {
    let t = setup();
    let mut fx = Fx::new(t.dir.path());
    assert!(fx.line(0).contains("Files"));
    assert!(fx.line(1).contains("docs/"));
    fx.press(&["G"]);
    assert!(fx.wait_for("line1")); // README preview
    fx.press(&["g", "j", "l"]); // into src/
    assert!(fx.wait_line(0, "/src"));
    assert!(fx.wait_for("main.py"));
    fx.press(&["h"]);
    assert!(fx.text().contains("src/"));
}

#[test]
fn filter_and_esc() {
    let t = setup();
    let mut fx = Fx::new(t.dir.path());
    fx.press(&["/"]).typ("read").press(&["<enter>"]);
    assert!(fx.line(0).contains("[filter: read]"));
    fx.press(&["<esc>"]);
    assert!(!fx.line(0).contains("filter"));
    assert!(fx.alive());
    fx.press(&["<esc>"]);
    assert!(fx.exited());
}

#[test]
fn create_rename_copy_paste() {
    let t = setup();
    let mut fx = Fx::new(t.dir.path());
    fx.press(&["a"]).typ("new.txt").press(&["<enter>"]);
    assert!(t.exists("new.txt"));
    fx.press(&["R", "<ctrl-u>"]).typ("renamed.txt").press(&["<enter>"]);
    assert!(t.exists("renamed.txt"));
    fx.press(&["y", "g", "l", "p"]); // copy into docs/
    assert!(fx.wait_for("Pasted 1"));
    assert!(t.exists("docs/renamed.txt"));
}

#[test]
fn mark_copy_paste_several() {
    let t = setup();
    t.write("a.txt", "a");
    t.write("b.txt", "b");
    {
        let mut fx = Fx::new(t.dir.path());
        fx.press(&["/"]).typ(".txt").press(&["<enter>"]);
        fx.press(&[" ", " "]); // mark both
        assert!(fx.line(1).contains('*'));
        fx.press(&["y", "c", "g", "l", "p"]); // copy, clear filter, into docs/, paste
        assert!(fx.wait_for("Pasted 2"));
    }
    assert!(t.exists("docs/a.txt") && t.exists("docs/b.txt"));
}

#[test]
fn tabs_help_and_settings() {
    let t = setup();
    let mut fx = Fx::new(t.dir.path());
    fx.press(&["<tab>"]);
    assert!(fx.wait_for("Keymap: vim"));
    fx.press(&["<tab>"]);
    assert!(fx.wait_for("Colours:"));
    fx.press(&["<esc>"]);
    assert!(fx.text().contains("docs/"));
}

#[test]
fn rebind_key_and_save_keymap() {
    let t = setup();
    let mut fx = Fx::new(t.dir.path());
    fx.press(&["?", "<enter>", "n"]); // "Move down" -> n
    assert!(fx.wait_for("Move down: n"));
    fx.press(&["s", "<ctrl-u>"]).typ("mine").press(&["<enter>"]);
    assert!(fx.wait_for("Saved to"));
    assert!(fx.home.join("config/fx/keymaps/mine.ini").exists());
}

#[test]
fn archive_browse() {
    let t = setup();
    make_zip(&t.path("bundle.zip"), &[("src/main.py", "print('hi')\n"), ("src/util/helpers.py", "x\n")]);
    let mut fx = Fx::new(t.dir.path());
    fx.press(&["/"]).typ("bundle").press(&["<enter>", "<enter>"]);
    assert!(fx.wait_for("read-only"));
    assert!(fx.line(0).contains("bundle.zip"));
    fx.press(&["D"]);
    assert!(fx.wait_for("Can't delete inside an archive"));
    fx.press(&["h"]);
    assert!(!fx.text().contains("read-only"));
}

#[test]
fn pdf_text_preview() {
    let t = setup();
    simple_pdf(&t.path("doc.pdf"), "Greetings from the PDF", "Test Title");
    let mut fx = Fx::new(t.dir.path());
    fx.press(&["/"]).typ("doc.pdf").press(&["<enter>"]);
    assert!(fx.wait_for("Greetings from the PDF"));
    fx.press(&["<enter>"]);
    assert!(fx.wait_for("page 1/1"));
    fx.press(&["q"]);
    assert!(fx.text().contains("doc.pdf"));
}

#[test]
fn first_run_welcome() {
    let t = setup();
    let mut fx = Fx::start(t.dir.path(), Opts { config: None, ..Default::default() }); // no config: welcome
    assert!(fx.wait_for("Welcome to fx"));
    fx.press(&["<enter>", "<enter>", "<enter>"]);
    assert!(fx.wait_for("Files"));
    assert!(fx.config_text().contains("keymap = vim"));
}

#[test]
fn starting_with_a_file_selects_it() {
    let t = Tmp::new();
    for i in 0..40 {
        t.write(&format!("f{i:02}.txt"), format!("contents of file {i}\n"));
    }
    let mut fx = Fx::start(&t.path("f33.txt"), Opts::default());
    fx.expect("contents of file 33"); // its preview: the cursor is on it
    fx.press(&["j"]);
    fx.expect("contents of file 34");
}
