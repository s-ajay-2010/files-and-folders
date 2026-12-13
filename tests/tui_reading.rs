//! Scrolling previews, rendered/raw toggle and the full-screen reader.
mod common;
use common::*;

fn doc() -> String {
    let paras: Vec<String> = (1..80).map(|i| format!("Paragraph {i} with **bold** text.")).collect();
    format!("# Guide\n\n{}\n\n| a | b |\n|---|---|\n| x | y |\n\nThe very end.\n", paras.join("\n\n"))
}

fn setup() -> Tmp {
    let t = Tmp::new();
    t.write("guide.md", doc());
    let log: Vec<String> = (1..400).map(|i| format!("log line {i:03}")).collect();
    t.write("log.txt", log.join("\n"));
    t
}

fn fx(t: &Tmp) -> Fx {
    Fx::start(t.dir.path(), Opts { home: Some(t.path(".home")), ..Default::default() })
}

fn select(fx: &mut Fx, name: &str) {
    fx.press(&["/"]).typ(name).press(&["<enter>"]);
}

#[test]
fn markdown_preview_rendered_and_raw() {
    let t = setup();
    let mut fx = fx(&t);
    select(&mut fx, "guide");
    fx.expect("GUIDE"); // rendered heading
    fx.expect("Markdown · rendered (M: raw)");
    assert!(!fx.text().contains("**bold**"));
    fx.press(&["M"]);
    fx.expect("# Guide"); // raw source
    fx.expect("Markdown · raw (M: rendered)");
    assert!(fx.text().contains("**bold**"));
}

#[test]
fn preview_scrolls_with_keys_and_wheel() {
    let t = setup();
    let mut fx = fx(&t);
    select(&mut fx, "log");
    fx.expect("log line 001");
    fx.expect("1–"); // position indicator
    fx.press(&["]", "]", "]"]);
    fx.expect("4–");
    assert!(!fx.text().contains("log line 001"));
    fx.press(&["}"]);
    assert!(fx.text().contains("log line 03"));
    for _ in 0..4 {
        fx.wheel(80, 10, false);
    }
    fx.press(&["[", "[", "[", "[", "[", "{", "{"]);
    fx.expect("log line 001");
    fx.press(&["c", "g"]); // another file: scroll starts at the top
    select(&mut fx, "log");
    fx.expect("log line 001");
}

#[test]
fn reader() {
    let t = setup();
    let mut fx = fx(&t);
    select(&mut fx, "log");
    fx.press(&["v"]);
    fx.expect("log.txt");
    fx.expect("1–");
    fx.press(&["G"]);
    fx.expect("log line 399");
    fx.press(&["g", "/"]).typ("line 250").press(&["<enter>"]);
    fx.expect("log line 250");
    fx.press(&["q"]);
    fx.expect("Files");
}

#[test]
fn enter_reads_markdown_and_toggles() {
    let t = setup();
    let mut fx = fx(&t);
    select(&mut fx, "guide");
    fx.press(&["<enter>"]);
    fx.expect("Markdown rendered");
    fx.expect("GUIDE");
    fx.press(&["G"]);
    fx.expect("The very end.");
    fx.expect("│ x │ y │");
    fx.press(&["r"]);
    fx.expect("Markdown raw");
    fx.press(&["g"]);
    fx.expect("# Guide");
    fx.press(&["q"]);
    fx.expect("Files");
}

#[test]
fn unwrapped_code_scrolls_sideways() {
    let t = setup();
    t.write("wide.py", format!("x = '{}END'\n", "abcdefghij".repeat(30)));
    let mut fx = fx(&t);
    select(&mut fx, "wide");
    fx.press(&["v"]);
    fx.expect("col 1");
    assert!(!fx.text().contains("END"));
    for _ in 0..40 {
        fx.press_wait(&["l"], 0.02);
    }
    fx.pump(0.3);
    fx.expect("END");
    fx.press(&["w"]); // wrap: everything visible
    fx.expect("wrap");
    fx.press(&["q"]);
}
