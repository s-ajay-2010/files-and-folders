//! Dual pane and mouse.
mod common;
use common::*;

fn fx(t: &Tmp, extra: &str) -> Fx {
    Fx::start(t.dir.path(), Opts { config: Some(format!("{VIM_CONFIG}{extra}")), home: Some(t.path(".home")), ..Default::default() })
}

#[test]
fn two_panes_copy_across() {
    let t = Tmp::new();
    make_tree(t.dir.path());
    let mut fx = fx(&t, "");
    fx.press(&["W"]);
    assert!(fx.wait_for("Two panes"));
    assert!(fx.line(2).contains('│'));
    assert_eq!(fx.line(1).matches("docs/").count(), 2); // both panes list the folder
    fx.press(&["w", "j", "l"]); // right pane into src/
    assert!(fx.line(0).contains("/src"));
    fx.press(&["w", "G", "y", "w", "p"]); // left: copy README, right: paste
    assert!(fx.wait_for("Pasted 1"));
    assert!(t.exists("src/README.md"));
    fx.press(&["W"]);
    assert!(fx.wait_for("One pane"));
}

fn mouse_setup() -> Tmp {
    let t = Tmp::new();
    make_tree(t.dir.path());
    for i in 0..40 {
        t.write(&format!("many/f{i:02}.txt"), "x");
    }
    t
}

#[test]
fn click_double_click_and_tabs() {
    let t = mouse_setup();
    let mut fx = fx(&t, "");
    fx.click(4, 3, false); // "src/" is the third row
    assert!(fx.wait_for("main.py")); // preview of src/
    fx.click(4, 3, true);
    assert!(fx.wait_for("/src"));
    assert!(fx.line(0).contains("/src"));
    fx.click(10, 0, false); // the Help tab
    assert!(fx.wait_for("Keymap: vim"));
    fx.click(2, 0, false); // back to Files
    assert!(fx.text().contains("main.py"));
}

#[test]
fn wheel_scrolls() {
    let t = mouse_setup();
    let mut fx = fx(&t, "");
    fx.press(&["/"]).typ("many").press(&["<enter>", "l", "c"]);
    let before = fx.line(fx.rows - 2);
    fx.wheel(5, 5, true).wheel(5, 5, true);
    assert_ne!(before, fx.line(fx.rows - 2)); // status shows a new position
    assert!(fx.line(fx.rows - 2).contains("7/40"));
}

#[test]
fn mouse_off() {
    let t = mouse_setup();
    let mut fx = fx(&t, "mouse = no\n");
    fx.click(4, 3, true);
    assert!(!fx.line(0).contains("/src"));
}
