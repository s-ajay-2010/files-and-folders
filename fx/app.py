"""Command line entry point: parse arguments, then welcome screen, then the tabbed UI."""

import argparse
import curses
import os
import sys

from .config import Config, default_config_text, default_path
from .shell import Shell
from .termcaps import detect
from .themes import Painter
from .ui import UI
from .welcome import Welcome


def parse_args(argv):
    p = argparse.ArgumentParser(prog="fx", description="A small terminal file explorer.")
    p.add_argument("directory", nargs="?", default=".", help="where to start (default: here)")
    p.add_argument("--config", metavar="FILE",
                   help=f"config file to use (default: {default_path()}); "
                        "keymaps are kept in a keymaps/ folder next to it")
    p.add_argument("--welcome", action="store_true", help="show the welcome / setup screen")
    p.add_argument("--choosedir", metavar="FILE",
                   help="on quit, write the last directory to FILE (for a shell cd wrapper)")
    p.add_argument("--dump-config", action="store_true",
                   help="print a commented config file to start from, then exit")
    return p.parse_args(argv)


def main(argv=None):
    args = parse_args(sys.argv[1:] if argv is None else argv)
    if args.dump_config:
        print(default_config_text())
        return 0
    if not os.path.isdir(args.directory):
        print(f"fx: not a directory: {args.directory}", file=sys.stderr)
        return 1

    cfg = Config(args.config)
    caps = detect()  # ask the terminal what it can draw, before curses starts
    os.environ.setdefault("ESCDELAY", "25")  # make Esc respond quickly

    def run(scr):
        if cfg.first_run:
            cfg.first_run_defaults()  # start from your shell's setup (fish, caelestia)
        painter = Painter()
        painter.apply(cfg.theme, cfg.themes[cfg.theme])
        ui = UI(scr, painter, caps)
        ui.set_mouse(cfg.mouse)
        if args.welcome or cfg.first_run or cfg.welcome:
            if not Welcome(ui, cfg).run():
                return None
        shell = Shell(ui, cfg, args.directory)
        try:
            shell.run()
        finally:
            ui.close_graphics()
            ui.set_mouse(False)  # stop motion reports before handing the terminal back
        return shell.explorer.cwd

    try:
        last_dir = curses.wrapper(run)
    except KeyboardInterrupt:
        return 130
    if args.choosedir and last_dir:
        with open(args.choosedir, "w") as f:
            f.write(last_dir)
    return 0
