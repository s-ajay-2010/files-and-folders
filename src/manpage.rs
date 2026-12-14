//! The man page (docs/fx.1). The key tables come from keys::ACTIONS and the
//! presets, so they always match the code: `fx --man > docs/fx.1` after
//! changing keys (a test checks the file is up to date).

use crate::keys::{display_key, preset_keys, ACTIONS};

/// Escape text for roff.
fn esc(text: &str) -> String {
    let mut t = text.replace('\\', "\\e").replace('-', "\\-");
    for (glyph, roff) in [("↑", "\\(ua"), ("↓", "\\(da"), ("←", "\\(<-"), ("→", "\\(->")] {
        t = t.replace(glyph, roff);
    }
    if t.starts_with('.') || t.starts_with('\'') {
        format!("\\&{t}")
    } else {
        t
    }
}

fn keys(preset: &str, action: &str) -> String {
    let ks: Vec<String> = preset_keys(preset, action).iter().map(|k| display_key(k)).collect();
    if ks.is_empty() {
        "(none)".into()
    } else {
        ks.join(", ")
    }
}

pub fn render() -> String {
    let mut out: Vec<String> = [
        &format!(".TH FX 1 \"\" \"fx {}\" \"User Commands\"", env!("CARGO_PKG_VERSION")) as &str,
        ".SH NAME",
        "fx \\- terminal file explorer with previews, archives, search and a player",
        ".SH SYNOPSIS",
        ".B fx",
        "[\\fB\\-\\-config\\fR \\fIFILE\\fR] [\\fB\\-\\-welcome\\fR] [\\fB\\-\\-choosedir\\fR \\fIFILE\\fR] [\\fB\\-\\-dump\\-config\\fR] [\\fIDIRECTORY\\fR | \\fIFILE\\fR]",
        ".SH DESCRIPTION",
        "fx is a file explorer for the terminal. The Files tab shows a folder (or two side by side) and a",
        "preview of the selected item: text with syntax highlighting, rendered Markdown, a hex dump of",
        "binary files, pictures, PDF pages, video thumbnails and the contents of archives. Enter opens",
        "folders, archives (read\\-only), a full\\-screen picture or PDF viewer, or plays video and audio.",
        ".PP",
        "Deleting moves files to the trash and most changes can be undone. Copies and moves run in the",
        "background. The Help tab lists every key and lets you rebind them by pressing the new key; the",
        "Settings tab holds options and a colour editor.",
        ".PP",
        "Started with a file instead of a folder, fx opens the file's folder with that file selected.",
        ".SH OPTIONS",
        ".TP",
        ".BI \\-\\-config \" FILE\"",
        "Use FILE instead of the default config; keymaps are read from a keymaps/ folder next to it.",
        ".TP",
        ".B \\-\\-welcome",
        "Show the first\\-run setup screen.",
        ".TP",
        ".BI \\-\\-choosedir \" FILE\"",
        "On quit, write the last folder to FILE (for a shell function that changes directory).",
        ".TP",
        ".B \\-\\-dump\\-config",
        "Print a commented config file and exit.",
        ".SH KEYS",
        "Defaults for the two built\\-in keymaps, \\fBvim\\fR and \\fBclassic\\fR. All can be changed in the Help tab.",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let mut group = "";
    for (action, desc, g) in ACTIONS {
        if *g != group {
            out.push(format!(".SS {}", esc(g)));
            group = g;
        }
        out.push(".TP".into());
        out.push(format!("\\fB{}\\fR  (classic: {})", esc(&keys("vim", action)), esc(&keys("classic", action))));
        out.push(esc(desc));
    }
    out.extend(
        [
            ".SH FILES",
            ".TP",
            ".I ~/.config/fx/config.ini",
            "Options, extra keys and custom [theme:NAME] sections.",
            ".TP",
            ".I ~/.config/fx/keymaps/NAME.ini",
            "Saved keymaps.",
            ".TP",
            ".I ~/.local/state/fx/state.json",
            "Bookmarks and recent folders.",
            ".TP",
            ".I ~/.local/share/Trash",
            "The trash (freedesktop.org Trash specification).",
            ".SH ENVIRONMENT",
            ".TP",
            ".B XDG_CONFIG_HOME, XDG_STATE_HOME, XDG_DATA_HOME",
            "Move the folders above.",
            ".TP",
            ".B VISUAL, EDITOR",
            "Editor for files and bulk rename.",
            ".TP",
            ".B COLORTERM",
            "truecolor or 24bit enables 24\\-bit colour pictures and video.",
            ".TP",
            ".B LS_COLORS",
            "File name colours by type and extension (option ls_colors).",
            ".SH OPTIONAL PROGRAMS",
            "ImageMagick (HEIC, AVIF, JPEG XL and other rare picture formats), Poppler (PDF text and pages),",
            "FFmpeg (video and audio), ripgrep (fast search inside files), 7z (7z, rar, iso), git (status marks),",
            "zoxide (jumps; fx shares visited folders), a Nerd Font (file icons).",
            ".PP",
            "fx also reads fish's universal variables: fish_color_* and fish_pager_color_* become the",
            "\\fBfish\\fR theme, and vi key bindings pick the vim keymap on first run. When caelestia is",
            "installed, the \\fBcaelestia\\fR theme follows its colour scheme through the terminal palette.",
            "fx works without them, with fewer formats.",
            ".SH SEE ALSO",
            "The README in the source tree.",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    out.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    #[test]
    fn man_page_is_current() {
        let on_disk = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/fx.1")).unwrap_or_default();
        assert!(on_disk == super::render(), "docs/fx.1 is out of date: run `cargo run -- --man > docs/fx.1`");
    }

    #[test]
    fn every_action_documented() {
        let page = super::render();
        for (_, desc, _) in crate::keys::ACTIONS {
            assert!(page.contains(&super::esc(desc)), "{desc}");
        }
    }
}
