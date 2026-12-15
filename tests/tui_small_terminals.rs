//! Tiny windows and plain terminals must not crash fx. (vt100 itself cannot
//! emulate a 1x1 screen, so the smallest size here is 2x2.)
mod common;
use common::*;

fn folder() -> Tmp {
    let t = Tmp::new();
    t.write("notes.md", "# Title\n\nSome text that is longer than a tiny window.\n");
    t.write("code.rs", "fn main() {\n    println!(\"hi\");\n}\n");
    make_png(&t.path("pic.png"), 64, 48, [200, 40, 40]);
    t.mkdir("sub");
    t
}

#[test]
fn tiny_windows_never_crash() {
    let t = folder();
    for (cols, rows) in [(2, 2), (3, 2), (10, 3), (20, 5), (40, 4), (5, 40)] {
        let mut fx = Fx::start(t.dir.path(), Opts { cols, rows, config: Some("[options]\nkeymap = vim\n".into()), ..Default::default() });
        for keys in [&["j"][..], &["j", "j"], &["?"], &["?"], &[","], &[","], &["S"], &["<esc>"], &["i"], &["<esc>"], &["v"], &["q"], &["<ctrl-p>"], &["<esc>"]] {
            fx.press_wait(keys, 0.1);
            assert!(fx.alive(), "fx died at {cols}x{rows} after {keys:?}");
        }
    }
}

#[test]
fn dumb_and_old_terminals_work() {
    let t = folder();
    for term in ["dumb", "linux", "vt100", "xterm"] {
        let mut fx = Fx::start(t.dir.path(), Opts { env: vec![("TERM".into(), term.into()), ("COLORTERM".into(), String::new())], ..Default::default() });
        fx.expect("notes.md");
        fx.press(&["j", "j", "j"]);
        assert!(fx.alive(), "fx died with TERM={term}");
    }
}
