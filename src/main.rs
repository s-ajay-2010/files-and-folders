//! fx: a terminal file explorer.
//!
//! Command line entry point: parse arguments, then the welcome screen, then
//! the tabbed UI.

mod app;
mod archives;
mod bookmarks;
mod bulkrename;
mod caelestia;
mod coloredit;
mod colors;
mod config;
mod diffview;
mod dirsize;
mod files;
mod finder;
mod fishenv;
mod fs;
mod gitstatus;
mod gallery;
mod graphics;
mod highlight;
mod hover;
mod icons;
mod images;
mod info;
mod ini;
mod jobs;
mod keyeditor;
mod keys;
mod manpage;
mod markdown;
mod media;
mod pane;
mod pdf;
mod pdfview;
mod player;
mod preview;
mod screen;
mod search;
mod settings;
mod term;
mod termcaps;
mod textview;
mod themes;
mod trash;
mod ui;
mod openwith;
mod util;
mod welcome;

use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: fx [-h] [--config FILE] [--welcome] [--choosedir FILE] [--dump-config] [directory]

A small terminal file explorer.

positional arguments:
  directory          where to start (default: here); a file opens its
                     folder with that file selected

options:
  -h, --help         show this help message and exit
  --config FILE      config file to use (default: ~/.config/fx/config.ini);
                     keymaps are kept in a keymaps/ folder next to it
  --welcome          show the welcome / setup screen
  --choosedir FILE   on quit, write the last directory to FILE (for a shell cd wrapper)
  --dump-config      print a commented config file to start from, then exit
  --version          print the version and exit";

struct Args {
    directory: String,
    config: Option<String>,
    welcome: bool,
    choosedir: Option<String>,
    dump_config: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args { directory: ".".into(), config: None, welcome: false, choosedir: None, dump_config: false };
    let mut it = std::env::args().skip(1);
    let mut positional = Vec::new();
    while let Some(arg) = it.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (arg.clone(), None),
        };
        let mut value = |name: &str| inline.clone().or_else(|| it.next()).ok_or(format!("argument {name}: expected one argument"));
        match flag.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "--man" => {
                print!("{}", manpage::render()); // fx --man > docs/fx.1
                std::process::exit(0);
            }
            "--version" => {
                println!("fx {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--config" => a.config = Some(value("--config FILE")?),
            "--choosedir" => a.choosedir = Some(value("--choosedir FILE")?),
            "--welcome" => a.welcome = true,
            "--dump-config" => a.dump_config = true,
            "--" => positional.extend(it.by_ref()),
            s if s.starts_with('-') && s.len() > 1 => return Err(format!("unrecognized arguments: {s}")),
            _ => positional.push(arg),
        }
    }
    match positional.len() {
        0 => {}
        1 => a.directory = positional.remove(0),
        _ => return Err(format!("unrecognized arguments: {}", positional[1..].join(" "))),
    }
    Ok(a)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("usage: fx [-h] [--config FILE] [--welcome] [--choosedir FILE] [--dump-config] [directory]\nfx: error: {e}");
            return ExitCode::from(2);
        }
    };
    if args.dump_config {
        println!("{}", config::default_config_text());
        return ExitCode::SUCCESS;
    }
    let is_tty = |fd| unsafe { libc::isatty(fd) } == 1;
    if !is_tty(0) || !is_tty(1) {
        eprintln!("fx: needs a terminal (its input and output can't be a pipe or a file)");
        return ExitCode::from(1);
    }
    // fx some/file opens its folder with the file selected
    let mut select = None;
    let mut directory = args.directory.clone();
    let p = Path::new(&args.directory);
    if !p.is_dir() {
        if p.exists() || p.is_symlink() {
            let abs = util::abspath(&args.directory);
            let abs = Path::new(&abs);
            directory = abs.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into());
            select = abs.file_name().map(|n| n.to_string_lossy().into_owned());
        } else {
            eprintln!("fx: no such file or directory: {}", args.directory);
            return ExitCode::from(1);
        }
    }

    let mut cfg = config::Config::load(args.config.as_deref());
    let caps = termcaps::detect(); // ask the terminal what it can draw, before raw mode
    let mut term = term::Term::new();
    term.enter();
    // put the terminal back even if something goes badly wrong
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Background threads' panics are caught (the preview says "cannot
        // preview") and fx carries on, so only the main thread may take the
        // screen down and print.
        if std::thread::current().name() == Some("main") {
            term::emergency_restore();
            default_hook(info);
        }
    }));
    // closing the terminal window or `kill`: stop the players, delete the
    // temporary files, put the terminal back, then exit
    term::on_quit_signals(|sig| {
        media::kill_helpers();
        media::cleanup();
        pdf::cleanup();
        archives::cleanup();
        player::remove_shm_frames();
        if sig != libc::SIGHUP {
            term::emergency_restore();
        }
        std::process::exit(128 + sig);
    });

    if cfg.first_run {
        cfg.first_run_defaults(); // start from your shell's setup (fish, caelestia)
    }
    let mut painter = themes::Painter::new(caps.colors);
    let theme = cfg.theme(&cfg.theme.clone());
    painter.apply(&cfg.theme.clone(), &theme);
    let mut ui = ui::Ui::new(term, painter, caps);
    ui.set_mouse(cfg.mouse);

    let mut last_dir = None;
    let start = args.welcome || cfg.first_run || cfg.welcome;
    let go = !start || welcome::run(&mut ui, &mut cfg);
    if go {
        let mut app = app::App::new(ui, cfg, &directory, select);
        app.run();
        last_dir = Some(app.pane().cwd.clone());
        app.ui.close_graphics();
        app.ui.set_mouse(false); // stop motion reports before handing the terminal back
        app.ui.term.leave();
    } else {
        ui.set_mouse(false);
        ui.term.leave();
    }
    media::cleanup();
    pdf::cleanup();
    if let (Some(file), Some(dir)) = (args.choosedir, last_dir) {
        let _ = std::fs::write(file, dir);
    }
    ExitCode::SUCCESS
}
