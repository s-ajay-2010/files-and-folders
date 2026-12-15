//! Folder previews as a tree, and the full-screen tree (v on a folder).
mod common;
use common::*;

fn project(t: &Tmp) {
    t.write("proj/README.md", "hi\n");
    t.write("proj/src/main.rs", "fn main() {}\n");
    t.write("proj/src/util/mod.rs", "\n");
    t.write("proj/src/util/deep/leaf.rs", "\n");
    t.write("proj/.git/HEAD", "ref\n");
    t.write("proj/docs/guide.md", "\n");
}

#[test]
fn folder_preview_is_a_tree() {
    let t = Tmp::new();
    project(&t);
    let mut fx = Fx::start(t.dir.path(), Opts::default());
    let text = fx.text();
    // folders first, then files; two levels by default
    assert!(text.contains("├── docs/"), "{text}");
    assert!(text.contains("│   └── guide.md"), "{text}");
    assert!(text.contains("├── src/"), "{text}");
    assert!(text.contains("│   ├── util/"), "{text}");
    assert!(text.contains("└── README.md"), "{text}");
    assert!(!text.contains("mod.rs"), "deeper than two levels: {text}");
    assert!(!text.contains(".git"), "hidden folder shown: {text}");
    drop(fx);

    // depth 1: the old flat list
    let mut fx = Fx::start(t.dir.path(), Opts { config: Some(format!("{VIM_CONFIG}tree_depth = 1\n")), ..Default::default() });
    let text = fx.text();
    assert!(text.contains("docs/") && !text.contains("├──") && !text.contains("guide.md"), "{text}");
    drop(fx);
}

#[test]
fn v_on_a_folder_shows_the_whole_tree() {
    let t = Tmp::new();
    project(&t);
    let mut fx = Fx::start(t.dir.path(), Opts::default());
    fx.press(&["v"]);
    fx.expect("leaf.rs"); // all levels
    fx.expect("│   │   ├── deep/");
    fx.expect("│   │   │   └── leaf.rs");
    fx.press(&["/"]).typ("leaf").press(&["<enter>"]);
    assert!(fx.alive());
    fx.press(&["q"]);
    fx.expect("├── docs/"); // back to the list
}

#[test]
fn long_folders_end_with_a_note() {
    let t = Tmp::new();
    for i in 0..200 {
        t.write(&format!("many/f{i:03}.txt"), "");
    }
    let mut fx = Fx::start(t.dir.path(), Opts { rows: 20, ..Default::default() });
    fx.expect("more");
    assert!(fx.text().contains("f000.txt"));
}
