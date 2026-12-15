//! = compares two files side by side.
mod common;
use common::*;

fn files(t: &Tmp) {
    t.write("a.txt", "one\ntwo\nthree\nfour\n");
    t.write("b.txt", "one\nTWO\nthree\nfour\nfive\n");
    t.write("c.txt", "one\ntwo\nthree\nfour\n");
}

#[test]
fn two_marked_files_side_by_side() {
    let t = Tmp::new();
    files(&t);
    let mut fx = Fx::start(t.dir.path(), Opts { cols: 100, ..Default::default() });
    fx.press(&["<space>", "<space>", "="]); // marks a.txt and b.txt
    fx.expect("a.txt ⇄ b.txt");
    fx.expect("+2 −1 in 2 change(s)");
    let text = fx.text();
    let two = text.lines().find(|l| l.contains("two") && l.contains("TWO")).unwrap_or_else(|| panic!("changed line not paired:\n{text}"));
    assert!(two.find("two") < two.find("TWO"), "old on the left, new on the right: {two}");
    assert!(text.lines().any(|l| l.contains("five") && l.contains("╱")), "added line has an empty left side:\n{text}");
    fx.press(&["q"]);
    fx.expect("c.txt"); // back in the list
}

#[test]
fn identical_files_and_missing_second_file() {
    let t = Tmp::new();
    files(&t);
    let mut fx = Fx::new(t.dir.path());
    fx.press(&["="]);
    fx.expect("Mark two files with Space");
    fx.press(&["<space>", "j", "<space>"]); // a.txt and c.txt
    fx.press(&["="]);
    fx.expect("a.txt and c.txt are identical");
}

#[test]
fn one_file_in_each_pane() {
    let t = Tmp::new();
    files(&t);
    let mut fx = Fx::start(t.dir.path(), Opts { cols: 120, ..Default::default() });
    fx.press(&["W", "j", "="]); // left pane moves to b.txt, the right pane stays on a.txt
    fx.expect("b.txt ⇄ a.txt"); // left pane on the left
}

#[test]
fn two_folders() {
    let t = Tmp::new();
    t.write("v1/readme.txt", "hello\n");
    t.write("v2/readme.txt", "hello\n");
    t.write("v1/main.rs", "fn main() {}\n");
    t.write("v2/main.rs", "fn main() { run(); }\n");
    t.write("v1/gone.txt", "bye\n");
    t.write("v2/added/new.txt", "new\n");
    let mut fx = Fx::start(t.dir.path(), Opts { cols: 100, ..Default::default() });
    fx.press(&["<space>", "<space>", "="]); // v1 and v2
    fx.expect("v1 ⇄ v2");
    fx.expect("1 only left · 1 only right · 1 differ · 1 same");
    let text = fx.text();
    assert!(text.contains("added/") && text.contains("only on the right"), "{text}");
    assert!(text.contains("gone.txt") && text.contains("only on the left"), "{text}");
    assert!(!text.contains("readme.txt"), "identical files are hidden at first:\n{text}");
    // the list is sorted: added/, gone.txt, main.rs; open main.rs's diff
    fx.press(&["j", "j", "<enter>"]);
    fx.expect("v1/main.rs ⇄ v2/main.rs");
    fx.press(&["q"]);
    fx.expect("1 only left"); // back in the folder list
    fx.press(&["s"]);
    fx.expect("readme.txt");
    fx.press(&["q"]);
    fx.expect("v2/");
}

#[test]
fn identical_folders() {
    let t = Tmp::new();
    t.write("a/x.txt", "same\n");
    t.write("b/x.txt", "same\n");
    let mut fx = Fx::new(t.dir.path());
    fx.press(&["<space>", "<space>", "="]);
    fx.expect("a and b have the same contents");
}
