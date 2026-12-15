//! Trash, undo, bulk rename, paste jobs and compress, end to end.
mod common;
use common::*;
use std::os::unix::fs::PermissionsExt;

fn setup() -> Tmp {
    let t = Tmp::new();
    for n in ["a.txt", "b.txt", "c.txt"] {
        t.write(&format!("work/{n}"), n);
    }
    t.mkdir("work/out");
    t
}

fn fx(t: &Tmp, env: Vec<(String, String)>) -> Fx {
    Fx::start(&t.path("work"), Opts { home: Some(t.path("home")), env, ..Default::default() })
}

fn trash_files(t: &Tmp) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(t.path("home/data/Trash/files"))
        .map(|it| it.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn trash_and_undo() {
    let t = setup();
    {
        let mut fx = fx(&t, vec![]);
        fx.press(&["/"]).typ("a.txt").press(&["<enter>", "D"]);
        assert!(fx.wait_for("Moved 1 item(s) to trash"));
        assert!(!t.exists("work/a.txt"));
        assert_eq!(trash_files(&t), ["a.txt"]);
        fx.press(&["u"]);
        assert!(fx.wait_for("Undid: trash 1 item(s)"));
    }
    assert!(t.exists("work/a.txt"));
    assert!(trash_files(&t).is_empty());
}

#[test]
fn delete_forever_asks() {
    let t = setup();
    {
        let mut fx = fx(&t, vec![]);
        fx.press(&["/"]).typ("b.txt").press(&["<enter>", "X"]);
        assert!(fx.wait_for("can't be undone"));
        fx.typ("y").press(&["<enter>"]);
        assert!(fx.wait_for("Deleted 1 item(s)"));
    }
    assert!(!t.exists("work/b.txt"));
    assert!(trash_files(&t).is_empty());
}

#[test]
fn bulk_rename_swap_and_undo() {
    let t = setup();
    let editor = t.write("swap.sh", "#!/bin/sh\nprintf 'b.txt\\na.txt\\nC.TXT\\n' > \"$1\"\n");
    std::fs::set_permissions(&editor, std::fs::Permissions::from_mode(0o755)).unwrap();
    {
        let mut fx = fx(&t, vec![("EDITOR".into(), editor.to_string_lossy().into())]);
        fx.press(&["/"]).typ(".txt").press(&["<enter>", " ", " ", " ", "R"]);
        assert!(fx.wait_for("Renamed 3 item(s)"));
        assert_eq!(t.read("work/a.txt"), "b.txt");
        assert!(t.exists("work/C.TXT"));
        fx.press(&["u"]);
        assert!(fx.wait_for("Undid: rename 3 items"));
    }
    assert_eq!(t.read("work/a.txt"), "a.txt");
    assert!(t.exists("work/c.txt"));
}

#[test]
fn paste_job_and_undo() {
    let t = setup();
    {
        let mut fx = fx(&t, vec![]);
        fx.press(&["/"]).typ("c.txt").press(&["<enter>", "y", "c", "g", "l", "p"]);
        assert!(fx.wait_for("Pasted 1 item(s)"));
        assert!(t.exists("work/out/c.txt"));
        fx.press(&["u"]);
        assert!(fx.wait_for("Undid: paste 1 item(s)"));
    }
    assert!(!t.exists("work/out/c.txt"));
}

#[test]
fn compress() {
    let t = setup();
    {
        let mut fx = fx(&t, vec![]);
        fx.press(&["/"]).typ(".txt").press(&["<enter>", " ", " ", "z", "<ctrl-u>"]).typ("pack.zip");
        fx.press(&["<enter>"]);
        assert!(fx.wait_for("Created pack.zip"));
    }
    let mut z = zip::ZipArchive::new(std::fs::File::open(t.path("work/pack.zip")).unwrap()).unwrap();
    let mut names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["a.txt", "b.txt"]);
}
