//! Highlighted previews, hex view, git marks, folder sizes, info popup.
mod common;
use common::*;

fn fx(t: &Tmp, extra: &str) -> Fx {
    Fx::start(t.dir.path(), Opts { config: Some(format!("{VIM_CONFIG}{extra}")), home: Some(t.path(".home")), ..Default::default() })
}

#[test]
fn highlighted_code_and_markdown() {
    let t = Tmp::new();
    t.write("code.py", "def greet(name):\n    return 'hi'  # say hi\n");
    t.write("notes.md", "# Heading\n- point\n");
    let mut fx = fx(&t, "");
    fx.press(&["/"]).typ("code").press(&["<enter>"]);
    assert!(fx.wait_for("# say hi"));
    fx.pump(0.3); // let the coloured frame settle
    let (y, x) = fx.find("def greet");
    let (kw, plain) = (fx.cell(y, x), fx.cell(y, x + 4));
    assert_ne!((kw.fgcolor(), kw.bold()), (plain.fgcolor(), plain.bold())); // 'def' is coloured
    fx.press(&["<esc>", "/"]).typ("notes").press(&["<enter>"]);
    fx.expect("HEADING");
    assert!(fx.text().contains("• point"));
}

#[test]
fn highlight_off() {
    let t = Tmp::new();
    t.write("code.py", "def greet(name):\n    pass\n");
    let mut fx = fx(&t, "highlight = no\n");
    fx.press(&["/"]).typ("code").press(&["<enter>"]);
    assert!(fx.wait_for("def greet"));
    let (y, x) = fx.find("def greet");
    assert_eq!(fx.cell(y, x).fgcolor(), fx.cell(y, x + 4).fgcolor());
}

#[test]
fn hex_view() {
    let t = Tmp::new();
    t.write("blob.bin", (0u8..64).collect::<Vec<u8>>());
    let mut fx = fx(&t, "");
    fx.press(&["/"]).typ("blob").press(&["<enter>"]);
    assert!(fx.wait_for("00000000  00 01 02 03"));
}

#[test]
fn git_marks_and_branch() {
    if !has("git") {
        return;
    }
    let t = Tmp::new();
    let run = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(t.dir.path())
            .args(args)
            .envs([("GIT_AUTHOR_NAME", "t"), ("GIT_AUTHOR_EMAIL", "t@t"), ("GIT_COMMITTER_NAME", "t"), ("GIT_COMMITTER_EMAIL", "t@t")])
            .output()
            .unwrap();
        assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));
    };
    run(&["init", "-q", "-b", "trunk"]);
    t.write("keep.txt", "1");
    t.write(".gitignore", ".home/\n");
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "x"]);
    t.write("keep.txt", "2");
    t.write("fresh.txt", "new");
    let mut fx = fx(&t, "");
    assert!(fx.wait_for("⎇ trunk"));
    fx.pump(1.0);
    let text = fx.text();
    assert!(regex::Regex::new(r"\?\s*fresh\.txt").unwrap().is_match(&text), "{text}");
    assert!(regex::Regex::new(r"M\s*keep\.txt").unwrap().is_match(&text), "{text}");
}

#[test]
fn folder_sizes_and_sort() {
    let t = Tmp::new();
    t.write("small/a", vec![b'x'; 1000]);
    t.write("big/a", vec![b'x'; 300_000]);
    let mut fx = fx(&t, "");
    fx.press(&["U"]);
    assert!(fx.wait_for("293.0K"));
    assert!(fx.text().contains("1000B"));
    fx.press(&["s"]); // sort by size: smallest first, folders first
    assert!(fx.wait_for("sort:size"));
    fx.pump(0.5);
    let folders: Vec<String> = fx.lines()[1..4].iter().filter(|l| !l.trim().is_empty()).map(|l| l.split_whitespace().next().unwrap().to_string()).collect();
    assert_eq!(&folders[..2], ["small/", "big/"]);
}

#[test]
fn info_popup() {
    let t = Tmp::new();
    t.write("doc.txt", "hello");
    let mut fx = fx(&t, "");
    fx.press(&["/"]).typ("doc").press(&["<enter>", "i"]);
    assert!(fx.wait_for("Permissions"));
    assert!(fx.text().contains("5 bytes"));
    assert!(fx.text().contains("Owner"));
    fx.press(&["x"]);
    assert!(!fx.text().contains("Permissions"));
}
