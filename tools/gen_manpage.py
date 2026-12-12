#!/usr/bin/env python3
"""Write docs/fx.1 (the man page). The key tables come from fx.keys, so
they always match the code: run this again after changing ACTIONS or
PRESETS (tests/unit/test_docs.py checks the page is up to date)."""

import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)

from fx.keys import ACTIONS, PRESETS, display_key  # noqa: E402


def esc(text):
    """Escape text for roff."""
    text = text.replace("\\", "\\e").replace("-", "\\-")
    for glyph, roff in (("↑", "\\(ua"), ("↓", "\\(da"), ("←", "\\(<-"), ("→", "\\(->")):
        text = text.replace(glyph, roff)
    return "\\&" + text if text[:1] in ".'" else text


def keys(preset, action):
    return ", ".join(display_key(k) for k in PRESETS[preset][action]) or "(none)"


def render():
    out = [
        '.TH FX 1 "" "fx 0.1.0" "User Commands"',
        ".SH NAME",
        "fx \\- terminal file explorer with previews, archives, search and a player",
        ".SH SYNOPSIS",
        ".B fx",
        "[\\fB\\-\\-config\\fR \\fIFILE\\fR] [\\fB\\-\\-welcome\\fR] [\\fB\\-\\-choosedir\\fR \\fIFILE\\fR] "
        "[\\fB\\-\\-dump\\-config\\fR] [\\fIDIRECTORY\\fR]",
        ".SH DESCRIPTION",
        "fx is a file explorer for the terminal. The Files tab shows a folder (or two side by side) and a",
        "preview of the selected item: text with syntax highlighting, rendered Markdown, a hex dump of",
        "binary files, pictures, PDF pages, video thumbnails and the contents of archives. Enter opens",
        "folders, archives (read\\-only), a full\\-screen picture or PDF viewer, or plays video and audio.",
        ".PP",
        "Deleting moves files to the trash and most changes can be undone. Copies and moves run in the",
        "background. The Help tab lists every key and lets you rebind them by pressing the new key; the",
        "Settings tab holds options and a colour editor.",
        ".SH OPTIONS",
        ".TP", ".BI \\-\\-config \" FILE\"",
        "Use FILE instead of the default config; keymaps are read from a keymaps/ folder next to it.",
        ".TP", ".B \\-\\-welcome", "Show the first\\-run setup screen.",
        ".TP", ".BI \\-\\-choosedir \" FILE\"",
        "On quit, write the last folder to FILE (for a shell function that changes directory).",
        ".TP", ".B \\-\\-dump\\-config", "Print a commented config file and exit.",
        ".SH KEYS",
        "Defaults for the two built\\-in keymaps, \\fBvim\\fR and \\fBclassic\\fR. All can be changed in the Help tab.",
    ]
    group = None
    for action, desc, g in ACTIONS:
        if g != group:
            out += [".SS " + esc(g)]
            group = g
        out += [".TP", f"\\fB{esc(keys('vim', action))}\\fR  (classic: {esc(keys('classic', action))})",
                esc(desc)]
    out += [
        ".SH FILES",
        ".TP", ".I ~/.config/fx/config.ini",
        "Options, extra keys and custom [theme:NAME] sections.",
        ".TP", ".I ~/.config/fx/keymaps/NAME.ini", "Saved keymaps.",
        ".TP", ".I ~/.local/state/fx/state.json", "Bookmarks and recent folders.",
        ".TP", ".I ~/.local/share/Trash", "The trash (freedesktop.org Trash specification).",
        ".SH ENVIRONMENT",
        ".TP", ".B XDG_CONFIG_HOME, XDG_STATE_HOME, XDG_DATA_HOME",
        "Move the folders above.",
        ".TP", ".B VISUAL, EDITOR", "Editor for files and bulk rename.",
        ".TP", ".B COLORTERM", "truecolor or 24bit enables 24\\-bit colour pictures and video.",
        ".TP", ".B LS_COLORS", "File name colours by type and extension (option ls_colors).",
        ".SH OPTIONAL PROGRAMS",
        "Pillow or ImageMagick (more picture formats), Pygments (highlighting), Poppler (PDF text and pages),",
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
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    path = os.path.join(ROOT, "docs", "fx.1")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(render())
    print(f"wrote {path}")
