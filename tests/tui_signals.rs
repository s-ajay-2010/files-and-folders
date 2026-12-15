//! Closing the terminal (SIGHUP) or `kill` must stop the player's helper
//! processes and delete fx's temporary files.
mod common;
use common::*;
use std::collections::HashSet;

fn media_dirs() -> HashSet<String> {
    std::fs::read_dir(std::env::temp_dir())
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("fx-media")).collect())
        .unwrap_or_default()
}

/// pids whose parent is `parent`, from /proc
fn children(parent: u32) -> Vec<u32> {
    let mut out = Vec::new();
    for e in std::fs::read_dir("/proc").unwrap().flatten() {
        let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { continue };
        let after = &stat[stat.rfind(')').unwrap() + 2..];
        if after.split(' ').nth(1).and_then(|p| p.parse::<u32>().ok()) == Some(parent) {
            out.push(pid);
        }
    }
    out
}

fn alive(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).map(|s| !s.contains(") Z ")).unwrap_or(false)
}

fn quit_while_playing(sig: i32) {
    if !has("ffmpeg") || !has("ffplay") {
        return;
    }
    let t = Tmp::new();
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=25", "-f", "lavfi", "-i", "sine=frequency=440", "-t", "30", "-shortest"])
        .arg(t.path("clip.mp4"))
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(ok, "could not make a test video");
    let before = media_dirs();
    // the dummy audio driver keeps the test silent
    let mut fx = Fx::start(&t.path("clip.mp4"), Opts { env: vec![("SDL_AUDIODRIVER".into(), "dummy".into())], config: Some("[options]\nkeymap = vim\n".into()), ..Default::default() });
    fx.pump(1.0);
    fx.press_wait(&["<enter>"], 1.5);
    let helpers = children(fx.pid());
    assert!(!helpers.is_empty(), "no ffmpeg / ffplay running:\n{}", fx.text());
    assert!(media_dirs().difference(&before).count() > 0, "no thumbnail folder was made");
    unsafe { libc::kill(fx.pid() as i32, sig) };
    for _ in 0..100 {
        if fx.exited() {
            break;
        }
        fx.pump(0.02);
    }
    assert!(fx.exited(), "fx kept running after signal {sig}");
    if sig != libc::SIGHUP {
        // the terminal is still there: fx must hand it back in a usable state
        let raw = String::from_utf8_lossy(&fx.raw).into_owned();
        let tail = &raw[raw.rfind("\x1b[?1049h").unwrap_or(0)..];
        assert!(tail.contains("\x1b[?1049l") && tail.contains("\x1b[?25h"), "terminal not restored after signal {sig}");
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    for pid in helpers {
        assert!(!alive(pid), "helper {pid} still running after signal {sig}");
    }
    let left: Vec<_> = media_dirs().difference(&before).cloned().collect();
    assert!(left.is_empty(), "temporary folders left behind: {left:?}");
}

#[test]
fn hangup_stops_players_and_cleans_up() {
    quit_while_playing(libc::SIGHUP);
}

#[test]
fn terminate_stops_players_cleans_up_and_restores_the_terminal() {
    quit_while_playing(libc::SIGTERM);
}

fn archive_dirs() -> HashSet<String> {
    std::fs::read_dir(std::env::temp_dir())
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("fx-archive")).collect())
        .unwrap_or_default()
}

#[test]
fn terminate_deletes_files_copied_out_of_archives() {
    let t = Tmp::new();
    make_zip(&t.path("a.zip"), &[("inner.txt", "inside\n")]);
    let before = archive_dirs();
    let mut fx = Fx::new(t.dir.path());
    fx.press(&["/"]).typ("a.zip").press(&["<enter>", "l"]);
    fx.expect("inner.txt");
    fx.press_wait(&["e"], 0.6); // EDITOR=true: opens a temporary copy
    assert!(archive_dirs().difference(&before).count() > 0, "no copy was made");
    unsafe { libc::kill(fx.pid() as i32, libc::SIGTERM) };
    for _ in 0..100 {
        if fx.exited() {
            break;
        }
        fx.pump(0.02);
    }
    assert!(fx.exited());
    let left: Vec<_> = archive_dirs().difference(&before).cloned().collect();
    assert!(left.is_empty(), "archive copies left behind: {left:?}");
}

#[test]
fn ctrl_c_in_a_shell_started_from_fx_does_not_quit_fx() {
    use std::os::unix::fs::PermissionsExt;
    let t = Tmp::new();
    t.write("a.txt", "x");
    let got = t.path("child-got-int");
    // a "shell" where the user presses Ctrl-C: SIGINT to the whole foreground group
    let sh = t.write("sh.sh", format!("#!/bin/sh\ntrap 'touch \"{}\"' INT\nkill -INT 0\nsleep 0.2\nexit 0\n", got.display()));
    std::fs::set_permissions(&sh, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut fx = Fx::start(t.dir.path(), Opts { env: vec![("SHELL".into(), sh.to_string_lossy().into_owned())], ..Default::default() });
    fx.press_wait(&["!"], 1.0);
    assert!(got.exists(), "the shell did not get Ctrl-C");
    assert!(fx.alive(), "Ctrl-C meant for the shell quit fx");
    fx.expect("a.txt");
}
