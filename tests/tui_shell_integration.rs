//! Fish, caelestia, zoxide, icons and LS_COLORS, using fake setups in private folders.
mod common;
use common::*;

const SRC_ICON: &str = "\u{f121}";

fn setup() -> Tmp {
    let t = Tmp::new();
    make_tree(&t.path("work"));
    t.mkdir("home/config/fish");
    t
}

fn fx(t: &Tmp, config: &str, env: Vec<(String, String)>) -> Fx {
    Fx::start(&t.path("work"), Opts { config: Some(config.into()), home: Some(t.path("home")), env, ..Default::default() })
}

#[test]
fn icons_on() {
    let t = setup();
    let fx = fx(&t, &format!("{VIM_CONFIG}icons = yes\n"), vec![]);
    assert!(fx.text().contains(&format!("{SRC_ICON} src/")), "{}", fx.text());
}

#[test]
fn icons_auto_follows_eza() {
    let t = setup();
    t.write("home/config/fish/config.fish", "alias ls='eza --icons --group-directories-first -1'\n");
    {
        let fx = fx(&t, VIM_CONFIG, vec![]);
        assert!(fx.text().contains(&format!("{SRC_ICON} src/")));
    }
    std::fs::remove_file(t.path("home/config/fish/config.fish")).unwrap();
    let fx = fx(&t, VIM_CONFIG, vec![]);
    assert!(fx.text().contains("  src/")); // no icon without eza --icons
}

#[test]
fn ls_colors() {
    let t = setup();
    t.write("work/song.mp3", "x");
    {
        let fx = fx(&t, VIM_CONFIG, vec![("LS_COLORS".into(), "di=01;34:*.mp3=38;5;208".into())]);
        let (y, x) = fx.find("song.mp3");
        assert_eq!(fx.cell(y, x).fgcolor(), Color::Idx(208));
    }
    let fx = fx(&t, &format!("{VIM_CONFIG}ls_colors = no\n"), vec![("LS_COLORS".into(), "*.mp3=38;5;208".into())]);
    let (y, x) = fx.find("song.mp3");
    assert_ne!(fx.cell(y, x).fgcolor(), Color::Idx(208));
}

#[test]
fn first_run_uses_fish_and_caelestia() {
    let t = setup();
    t.write("home/config/fish/fish_variables", "SETUVAR fish_key_bindings:fish_vi_key_bindings\n");
    t.write("home/state/caelestia/scheme.json", "");
    let text = {
        let mut fx = Fx::start(&t.path("work"), Opts { config: None, home: Some(t.path("home")), ..Default::default() });
        fx.expect("Welcome to fx");
        fx.press(&["<enter>"]); // keys: vim (preselected)
        fx.expect("caelestia");
        fx.press(&["<enter>", "<enter>"]); // theme: preselected, then start
        fx.expect("Files");
        fx.config_text()
    };
    assert!(text.contains("theme = caelestia"), "{text}");
    assert!(text.contains("keymap = vim"));
}

#[test]
fn fish_colours_make_a_theme() {
    let t = setup();
    t.write("home/config/fish/fish_variables", "SETUVAR fish_color_command:green\\x1e\\x2d\\x2dbold\n");
    let fx = fx(&t, &format!("{VIM_CONFIG}theme = fish\n"), vec![]);
    assert!(fx.line(fx.rows - 2).contains("fish")); // theme name in the status bar
}

#[test]
fn zoxide_jump() {
    if !has("zoxide") {
        return;
    }
    let t = setup();
    let env = vec![("_ZO_DATA_DIR".to_string(), t.path("home/zoxide").to_string_lossy().into_owned())]; // a private database
    let mut fx = fx(&t, VIM_CONFIG, env);
    fx.press(&["g", "j", "l"]); // visit src/ (zoxide add)
    fx.wait_line(0, "/src");
    fx.press(&["l"]); // src/util (first entry) too
    fx.wait_line(0, "/util");
    fx.press(&["~"]);
    fx.pump(0.5);
    fx.press(&["Z"]).typ("util").press(&["<enter>"]);
    assert!(fx.wait_line(0, "/work/src/util"));
}
