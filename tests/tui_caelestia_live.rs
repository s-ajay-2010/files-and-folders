//! Following caelestia scheme changes while fx is open (fake caelestia state).
mod common;
use common::*;

const OLD: &[u8] = b"\x1b]4;16;rgb:ca/c1/eb\x1b\\";
const NEW: &[u8] = b"\x1b]4;16;rgb:12/34/56\x1b\\";

fn setup() -> Tmp {
    let t = Tmp::new();
    make_tree(&t.path("work"));
    set_scheme(&t, r#"{"name": "dynamic", "flavour": "default", "mode": "dark"}"#, OLD);
    t
}

fn set_scheme(t: &Tmp, scheme: &str, seq: &[u8]) {
    t.write("home/state/caelestia/scheme.json", scheme);
    t.write("home/state/caelestia/sequences.txt", seq);
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn scheme_change_is_applied() {
    let t = setup();
    let mut fx = Fx::start(&t.path("work"), Opts { home: Some(t.path("home")), config: Some(format!("{VIM_CONFIG}theme = caelestia\n")), ..Default::default() });
    assert!(fx.line(fx.rows - 2).contains("caelestia"));
    fx.pump(0.5);
    fx.raw.clear();
    std::thread::sleep(std::time::Duration::from_millis(50));
    set_scheme(&t, r#"{"name": "catppuccin", "flavour": "latte", "mode": "light"}"#, NEW);
    assert!(fx.wait_for_secs("caelestia: catppuccin latte (light) applied", 4.0));
    assert!(contains(&fx.raw, NEW)); // the new colours were sent to the terminal
    assert!(fx.alive());
}

#[test]
fn off() {
    let t = setup();
    let mut fx = Fx::start(&t.path("work"), Opts { home: Some(t.path("home")), config: Some(format!("{VIM_CONFIG}theme = caelestia\ncaelestia_live = no\n")), ..Default::default() });
    fx.pump(0.5);
    fx.raw.clear();
    set_scheme(&t, r#"{"name": "x", "mode": "light"}"#, NEW);
    fx.pump(2.5);
    assert!(!contains(&fx.raw, NEW));
    assert!(!fx.text().contains("applied"));
}
