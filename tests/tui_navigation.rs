//! Find, search inside files, bookmarks, recent folders, back / forward.
mod common;
use common::*;

fn setup() -> Tmp {
    let t = Tmp::new();
    make_tree(&t.path("proj"));
    t
}

fn fx(t: &Tmp, env: Vec<(String, String)>) -> Fx {
    Fx::start(&t.path("proj"), Opts { home: Some(t.path("home")), env, ..Default::default() })
}

#[test]
fn fuzzy_find_jumps() {
    let t = setup();
    let mut fx = fx(&t, vec![]);
    fx.press(&["<ctrl-p>"]);
    assert!(fx.wait_for("find files"));
    fx.typ("hlp");
    assert!(fx.wait_for("src/util/helpers.py"));
    fx.press(&["<enter>"]);
    assert!(fx.wait_for("/proj/src/util"));
    assert!(fx.line(1).contains("helpers.py"));
}

fn grep_and_jump(t: &Tmp, env: Vec<(String, String)>) {
    let mut fx = fx(t, env);
    fx.press(&["<ctrl-g>"]).typ("guide");
    assert!(fx.wait_for("docs/guide.txt:1: hello guide"), "{}", fx.text());
    fx.press(&["<enter>"]);
    assert!(fx.wait_for("line 1: hello guide"));
    assert!(fx.line(0).contains("/proj/docs"));
}

#[test]
fn grep() {
    let t = setup();
    grep_and_jump(&t, vec![]);
}

#[test]
fn grep_without_ripgrep() {
    let t = setup();
    let (dir, path) = no_sound_path();
    let _ = std::fs::remove_file(dir.path().join("rg"));
    grep_and_jump(&t, vec![("PATH".into(), path)]);
}

#[test]
fn bookmarks_persist_and_history() {
    let t = setup();
    {
        let mut fx = fx(&t, vec![]);
        fx.press(&["j", "l"]); // into src/
        fx.press(&["m", "w"]); // bookmark as w
        assert!(fx.wait_for("Bookmarked as w"));
        fx.press(&["h", "H"]); // parent, then back
        assert!(fx.wait_for("/proj/src"));
        fx.press(&["L"]);
        assert!(!fx.line(0).contains("/proj/src"));
    }
    let mut fx = fx(&t, vec![]); // a new run remembers it
    fx.press(&["'"]);
    assert!(fx.wait_for("w  "));
    fx.press(&["w"]);
    assert!(fx.wait_for("Jumped to"));
    assert!(fx.line(0).contains("/proj/src"));
}
