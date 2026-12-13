//! Hostile and broken files must never crash fx or hang the preview.
mod common;
use common::*;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{symlink, PermissionsExt};

fn hostile(t: &Tmp) {
    t.write("a-empty.txt", "");
    t.write("b-empty.png", "");
    t.write("c-truncated.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x10\0");
    t.write("d-fake.jpg", "this is not a jpeg");
    t.write("e-bad.zip", b"PK\x03\x04garbagegarbagegarbage");
    t.write("f-bad.tar.gz", b"\x1f\x8b\x08\0\0\0\0\0\0\x03garbage");
    t.write("g-bad.pdf", "%PDF-1.4\n1 0 obj << /Type /Pages /Kids [ 9 0 R ] >>\ntrailer << /Root 7 0 R >>\n%%EOF");
    t.write("h-one-long-line.txt", "x".repeat(2_000_000));
    t.write("i-binary.bin", (0..=255u8).cycle().take(70_000).collect::<Vec<u8>>());
    t.write("j-controls.txt", "tab\there\r\nbell\x07 esc\x1b[31m red \x1b]0;title\x07 nul\0 del\x7f\n");
    t.write("k-wide-文字-🎉-e\u{301}.txt", "全角テキスト 🎉🎉 e\u{301}\u{301}\u{301}\n");
    t.write("l-table.md", "|\n|-|\n||||\n| a |\n```\nunclosed fence\n# ##\n- \n1.\n> \n");
    t.write("m-bad.json", "{\"a\": [1, 2,, }");
    t.write("n-deep.json", format!("{}{}", "[".repeat(50_000), "]".repeat(50_000)));
    t.write("o-fake.mp4", "not a video at all");
    t.write("p-fake.svg", "<svg><<<");
    t.write("q-latin1.txt", b"caf\xe9 na\xefve \xff\xfe\n");
    t.write("r-many-lines.txt", "\n".repeat(300_000));
    let locked = t.write("s-locked.txt", "secret");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let ld = t.mkdir("t-locked-dir");
    std::fs::set_permissions(&ld, std::fs::Permissions::from_mode(0o000)).unwrap();
    symlink("u-loop", t.path("u-loop")).unwrap();
    symlink("does-not-exist", t.path("v-dangling")).unwrap();
    let fifo = std::ffi::CString::new(t.path("w-fifo").as_os_str().as_bytes()).unwrap();
    unsafe { libc::mkfifo(fifo.as_ptr(), 0o644) };
    std::fs::write(t.dir.path().join(OsStr::from_bytes(b"x-bad-name-\xff\xfe.txt")), "odd name").unwrap();
    t.write("y-new\nline.txt", "newline in name");
    t.write("z-last.txt", "the end");
}

fn unlock(t: &Tmp) {
    for p in ["s-locked.txt", "t-locked-dir"] {
        let _ = std::fs::set_permissions(t.path(p), std::fs::Permissions::from_mode(0o755));
    }
}

fn panicked(fx: &Fx) -> bool {
    let s = String::from_utf8_lossy(&fx.raw);
    s.contains("panicked") || s.contains("RUST_BACKTRACE")
}

#[test]
fn walking_over_hostile_files_never_crashes() {
    let t = Tmp::new();
    hostile(&t);
    let mut fx = Fx::start(t.dir.path(), Opts { config: Some("[options]\nkeymap = vim\n".into()), ..Default::default() });
    fx.expect("a-empty.txt");
    for _ in 0..30 {
        fx.press_wait(&["j"], 0.35);
        assert!(fx.alive() && !panicked(&fx), "fx died on:\n{}", fx.text());
    }
    fx.expect("z-last.txt");
    unlock(&t);
}

#[test]
fn opening_broken_archives_and_locked_folders_keeps_running() {
    let t = Tmp::new();
    hostile(&t);
    for name in ["e-bad.zip", "f-bad.tar.gz", "t-locked-dir", "u-loop", "v-dangling", "w-fifo", "s-locked.txt"] {
        let mut fx = Fx::start(t.dir.path(), Opts { config: Some(VIM_CONFIG.into()), ..Default::default() });
        fx.press(&["/"]).typ(name).press(&["<enter>"]);
        fx.press_wait(&["l"], 0.6);
        assert!(fx.alive() && !panicked(&fx), "fx died opening {name}:\n{}", fx.text());
        fx.press_wait(&["<esc>", "h"], 0.3);
        assert!(fx.alive() && !panicked(&fx), "fx died leaving {name}:\n{}", fx.text());
    }
    unlock(&t);
}

#[test]
fn escape_codes_inside_files_and_names_do_not_reach_the_terminal() {
    let t = Tmp::new();
    t.write("evil.txt", "before\x1b]0;PWNED\x07\x1b[2J\x1b[31mred\x1b[0m\x1bPq#0;2;0;0;0\x1b\\after\n");
    t.write("\x1b[31mname.txt", "x");
    let mut fx = Fx::start(t.dir.path(), Opts { config: Some(VIM_CONFIG.into()), ..Default::default() });
    fx.press(&["/"]).typ("evil").press(&["<enter>"]);
    fx.pump(0.6);
    let raw = String::from_utf8_lossy(&fx.raw).into_owned();
    assert!(!raw.contains("\x1b]0;PWNED"), "OSC title escape leaked");
    assert!(!raw.contains("\x1bPq"), "DCS escape leaked");
    assert!(!raw.contains("\x1b[31mname"), "escape in file name leaked");
    fx.expect("before");
    fx.expect("after");
}
