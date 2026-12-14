//! Mark all / invert, paste as link, copy path, the trash browser and Open with….
mod common;
use common::*;
use std::os::unix::fs::PermissionsExt;

fn files(t: &Tmp) {
    t.write("a.txt", "alpha\n");
    t.write("b.txt", "beta\n");
    t.write("c.txt", "gamma\n");
    t.mkdir("sub");
}

#[test]
fn mark_all_then_invert() {
    let t = Tmp::new();
    files(&t);
    let mut fx = Fx::new(t.dir.path());
    fx.press(&["<ctrl-a>"]);
    fx.expect("Marked 4 item(s)");
    fx.press(&["<ctrl-a>"]);
    fx.expect("Unmarked everything");
    fx.press(&["<space>", "*"]); // mark sub/, then invert: the three files
    fx.expect("3 item(s) marked");
    fx.press(&["D"]);
    fx.wait_for("Moved 3 item(s) to trash");
    assert!(!t.exists("a.txt") && !t.exists("c.txt") && t.exists("sub"));
}

#[test]
fn paste_as_symlink_and_undo() {
    let t = Tmp::new();
    files(&t);
    let mut fx = Fx::new(t.dir.path());
    fx.press(&["c", "/"]).typ("b.txt").press(&["<enter>", "y"]);
    fx.press(&["c", "/"]).typ("sub").press(&["<enter>", "l", "P"]);
    fx.expect("Linked 1 item(s)");
    let link = t.path("sub/b.txt");
    assert_eq!(std::fs::read_link(&link).unwrap(), t.path("b.txt"));
    fx.expect("beta"); // the link is selected and previews its target
    fx.press(&["u"]);
    fx.wait_for("Undid");
    assert!(std::fs::symlink_metadata(&link).is_err());
    assert!(t.exists("b.txt"));
}

#[test]
fn copy_path_falls_back_to_osc52() {
    let t = Tmp::new();
    files(&t);
    let (_bin, path) = no_sound_path(); // no wl-copy / xclip / xsel here
    let mut fx = Fx::start(t.dir.path(), Opts { env: vec![("PATH".into(), path)], ..Default::default() });
    fx.press(&["c", "/"]).typ("c.txt").press(&["<enter>", "Y"]);
    fx.expect("Copied");
    use base64::Engine;
    let want = format!("\x1b]52;c;{}\x07", base64::engine::general_purpose::STANDARD.encode(t.path("c.txt").to_string_lossy().as_bytes()));
    assert!(String::from_utf8_lossy(&fx.raw).contains(&want), "no OSC 52 sequence sent");
}

#[test]
fn trash_browser_restores_and_empties() {
    let t = Tmp::new();
    files(&t);
    let mut fx = Fx::start(t.dir.path(), Opts { home: Some(t.path(".home")), ..Default::default() });
    fx.press(&["c", "/"]).typ("a.txt").press(&["<enter>", "D"]);
    fx.press(&["c", "/"]).typ("b.txt").press(&["<enter>", "D"]);
    assert!(!t.exists("a.txt") && !t.exists("b.txt"));
    fx.press(&["B"]);
    fx.expect("Empty the trash (2 item(s))");
    fx.expect("a.txt");
    // newest first: b.txt is selected; restore it
    fx.press(&["<enter>"]);
    fx.expect("Delete forever");
    fx.press(&["<enter>"]);
    fx.expect("Restored b.txt");
    assert_eq!(t.read("b.txt"), "beta\n");
    // empty what is left
    fx.press(&["B", "k", "<enter>"]);
    fx.expect("for good?");
    fx.press(&["y", "<enter>"]);
    fx.expect("Emptied the trash");
    fx.press(&["B"]);
    fx.expect("The trash is empty");
    assert!(!t.exists("a.txt"));
}

#[test]
fn open_with_runs_the_chosen_application() {
    let t = Tmp::new();
    files(&t);
    let home = t.path(".home");
    let out = t.path("opened.txt");
    let script = t.write("opener.sh", format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n", out.display()));
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let apps = home.join("data/applications");
    std::fs::create_dir_all(&apps).unwrap();
    std::fs::write(
        apps.join("test-opener.desktop"),
        format!("[Desktop Entry]\nType=Application\nName=Test Opener\nExec={} --flag %F\nMimeType=text/plain;\n", script.display()),
    )
    .unwrap();
    std::fs::write(apps.join("test-image.desktop"), "[Desktop Entry]\nType=Application\nName=Picture Thing\nExec=nope %f\nMimeType=image/png;\n").unwrap();
    let empty = t.mkdir(".nodata");
    let mut fx = Fx::start(t.dir.path(), Opts {
        home: Some(home),
        env: vec![("XDG_DATA_DIRS".into(), empty.to_string_lossy().into_owned())],
        ..Default::default()
    });
    fx.press(&["c", "/"]).typ("a.txt").press(&["<enter>", "O"]);
    fx.expect("Test Opener");
    assert!(!fx.text().contains("Picture Thing"), "an image app was offered for text");
    fx.press(&["<enter>"]);
    fx.expect("Opened a.txt with Test Opener");
    for _ in 0..40 {
        if out.exists() {
            break;
        }
        fx.pump(0.05);
    }
    assert_eq!(std::fs::read_to_string(&out).unwrap(), format!("--flag\n{}\n", t.path("a.txt").display()));
}
