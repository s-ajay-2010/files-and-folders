"""The main two-pane file browser."""

import curses
import os
import shutil
import stat
import subprocess
import sys
import time

from . import fs
from .fs import SORT_MODES, human_size
from .keyeditor import KeyEditor
from .keys import display_key
from .preview import PreviewCache


class Explorer:
    def __init__(self, ui, cfg, start):
        self.ui = ui
        self.cfg = cfg
        self.cwd = os.path.abspath(start)
        self.entries = []
        self.cursor = 0
        self.top = 0
        self.show_hidden = cfg.show_hidden
        self.sort_mode = 0
        self.sort_reverse = False
        self.filter = ""
        self.marked = set()
        self.clipboard = []
        self.clip_op = None
        self.remember = {}  # directory -> last selected name
        self.preview = PreviewCache()
        self.message, self.message_is_error = "", False
        self.theme_names = list(cfg.themes)
        if cfg.warnings:
            more = f" (+{len(cfg.warnings) - 1} more)" if len(cfg.warnings) > 1 else ""
            self.error(cfg.warnings[0] + more)
        self.load()

    # ---------- messages ----------
    def info(self, msg):
        self.message, self.message_is_error = msg, False

    def error(self, msg):
        self.message, self.message_is_error = msg, True

    # ---------- directory state ----------
    def load(self, select=None):
        entries, err = fs.list_entries(self.cwd, self.show_hidden, self.filter,
                                       SORT_MODES[self.sort_mode], self.sort_reverse)
        if err:
            self.error(err)
        self.entries = entries
        self.marked &= {e.path for e in entries}
        target = select or self.remember.get(self.cwd)
        self.cursor = 0
        if target:
            for i, e in enumerate(entries):
                if e.name == target:
                    self.cursor = i
                    break
        self.clamp()

    def reload_keep(self):
        cur = self.current()
        self.load(select=cur.name if cur else None)

    def current(self):
        return self.entries[self.cursor] if 0 <= self.cursor < len(self.entries) else None

    def selection(self):
        if self.marked:
            return [e.path for e in self.entries if e.path in self.marked]
        cur = self.current()
        return [cur.path] if cur else []

    def list_height(self):
        h, _ = self.ui.size()
        return max(1, h - 3)

    def clamp(self):
        n = len(self.entries)
        self.cursor = max(0, min(self.cursor, n - 1)) if n else 0
        lh = self.list_height()
        if self.cursor < self.top:
            self.top = self.cursor
        elif self.cursor >= self.top + lh:
            self.top = self.cursor - lh + 1
        self.top = max(0, min(self.top, max(0, n - lh)))

    def chdir(self, path, select=None):
        path = os.path.abspath(path)
        if not os.path.isdir(path):
            self.error(f"Not a directory: {path}")
            return
        if not os.access(path, os.R_OK | os.X_OK):
            self.error(f"Permission denied: {path}")
            return
        cur = self.current()
        if cur:
            self.remember[self.cwd] = cur.name
        self.cwd = path
        self.filter = ""
        self.marked.clear()
        self.top = 0
        self.load(select)

    # ---------- external programs ----------
    def run_external(self, argv):
        curses.def_prog_mode()
        curses.endwin()
        try:
            subprocess.call(argv, cwd=self.cwd)
        except OSError as ex:
            self.error(f"Failed to run {argv[0]}: {ex.strerror}")
        finally:
            curses.reset_prog_mode()
            self.ui.scr.refresh()
            curses.curs_set(0)
        self.reload_keep()

    def edit(self, path):
        editor = os.environ.get("VISUAL") or os.environ.get("EDITOR") or "vi"
        self.run_external(editor.split() + [path])

    # ---------- drawing ----------
    def entry_role(self, e):
        if e.path in self.marked:
            return "marked"
        if e.broken:
            return "broken"
        if e.is_dir:
            return "dir"
        if e.is_link:
            return "link"
        return "exec" if e.is_exec else "text"

    def draw(self):
        ui = self.ui
        ui.scr.erase()
        h, w = ui.size()
        if h < 5 or w < 20:
            ui.put(0, 0, "Terminal too small")
            ui.scr.refresh()
            return
        home = os.path.expanduser("~")
        path = self.cwd
        if path == home or path.startswith(home + os.sep):
            path = "~" + path[len(home):]
        ui.bar(0, f" {path}" + (f"  [filter: {self.filter}]" if self.filter else ""), "header")

        list_w = w if w < 60 else max(30, w * 45 // 100)
        lh = self.list_height()
        self.clamp()
        self.draw_list(list_w, lh)
        if list_w < w:
            self.draw_preview(list_w, w, lh)
        self.draw_status(h, w)
        if self.message:
            ui.message(self.message, self.message_is_error)
        ui.scr.refresh()

    def draw_list(self, list_w, lh):
        ui = self.ui
        if not self.entries:
            ui.put(1, 1, "(no matches)" if self.filter else "(empty)", ui.style("dim"))
        for row in range(lh):
            i = self.top + row
            if i >= len(self.entries):
                break
            e = self.entries[i]
            mark = "*" if e.path in self.marked else " "
            name = e.name + ("/" if e.is_dir else "") + ("@" if e.is_link and not e.is_dir else "")
            size = "" if e.is_dir else human_size(e.size)
            avail = list_w - 3 - len(size) - 1
            if len(name) > avail:
                name = name[:max(1, avail - 1)] + "…"
            attr = ui.style(self.entry_role(e))
            if i == self.cursor:
                line = f"{mark} {name.ljust(avail)} {size}"
                ui.put(1 + row, 0, line.ljust(list_w - 1), ui.painter.cursor(attr), maxw=list_w - 1)
            else:
                ui.put(1 + row, 0, f"{mark} {name}", attr, maxw=list_w - 1)
                ui.put(1 + row, list_w - 1 - len(size), size, ui.style("dim"))

    def draw_preview(self, list_w, w, lh):
        ui = self.ui
        px = list_w + 1
        for y in range(1, 1 + lh):
            ui.put(y, list_w, "│", ui.style("border"))
        cur = self.current()
        if cur:
            for row, (text, role) in enumerate(self.preview.get(cur, lh, self.show_hidden)):
                ui.put(1 + row, px, text, ui.style(role), maxw=w - px - 1)

    def draw_status(self, h, w):
        cur = self.current()
        left = ""
        if cur:
            perms = stat.filemode(cur.mode) if cur.mode else "?"
            mtime = time.strftime("%Y-%m-%d %H:%M", time.localtime(cur.mtime)) if cur.mtime else ""
            left = f" {perms}  {mtime}  {'' if cur.is_dir else human_size(cur.size)}"
        right = (f"{self.cursor + 1 if self.entries else 0}/{len(self.entries)}"
                 f"  sort:{SORT_MODES[self.sort_mode]}{'↓' if self.sort_reverse else ''}")
        if self.show_hidden:
            right += "  +hidden"
        if self.clipboard:
            right += f"  clip:{len(self.clipboard)}({self.clip_op})"
        right += f"  {self.ui.painter.name}"
        help_keys = self.cfg.keymap.keys_for("help")
        if help_keys:
            right += f"  {display_key(help_keys[0])}:help"
        right += " "
        self.ui.bar(h - 2, (left.ljust(max(0, w - len(right))) + right)[:w], "status")

    # ---------- main loop ----------
    def run(self):
        while True:
            self.draw()
            try:
                _, name = self.ui.read_key()
            except KeyboardInterrupt:
                return
            if name in ("resize", None):
                continue
            self.message = ""
            action = self.cfg.keymap.action(name)
            if action == "quit":
                return
            if action:
                getattr(self, "do_" + action)()
            self.clamp()

    # ---------- actions: one do_<name> per action in keys.ACTIONS ----------
    def do_down(self):
        self.cursor = min(len(self.entries) - 1, self.cursor + 1)

    def do_up(self):
        self.cursor = max(0, self.cursor - 1)

    def do_top(self):
        self.cursor = 0

    def do_bottom(self):
        self.cursor = len(self.entries) - 1

    def do_page_down(self):
        self.cursor = min(len(self.entries) - 1, self.cursor + self.list_height())

    def do_page_up(self):
        self.cursor = max(0, self.cursor - self.list_height())

    def do_open(self):
        e = self.current()
        if e and e.is_dir:
            self.chdir(e.path)
        elif e:
            self.edit(e.path)

    def do_parent(self):
        parent = os.path.dirname(self.cwd)
        if parent != self.cwd:
            self.chdir(parent, select=os.path.basename(self.cwd))

    def do_home(self):
        self.chdir(os.path.expanduser("~"))

    def do_filter(self):
        f = self.ui.prompt("/", self.filter)
        self.filter = "" if f is None else f
        self.load()

    def do_clear(self):
        if self.filter:
            self.filter = ""
            self.load()
        self.marked.clear()

    def do_toggle_hidden(self):
        self.show_hidden = not self.show_hidden
        self.reload_keep()

    def do_sort(self):
        self.sort_mode = (self.sort_mode + 1) % len(SORT_MODES)
        self.reload_keep()

    def do_reverse(self):
        self.sort_reverse = not self.sort_reverse
        self.reload_keep()

    def do_next_theme(self):
        i = self.theme_names.index(self.ui.painter.name)
        self.set_theme(self.theme_names[(i + 1) % len(self.theme_names)])

    def do_pick_theme(self):
        original = self.ui.painter.name
        preview = lambda i: self.ui.painter.apply(self.theme_names[i], self.cfg.themes[self.theme_names[i]])
        i = self.ui.popup_list("themes", self.theme_names, self.theme_names.index(original),
                               on_move=preview, redraw=self.draw)
        if i is None:
            self.ui.painter.apply(original, self.cfg.themes[original])
        else:
            self.set_theme(self.theme_names[i])

    def set_theme(self, name):
        self.ui.painter.apply(name, self.cfg.themes[name])
        try:
            self.cfg.save_options(theme=name)
            self.info(f"Theme: {name}")
        except OSError as e:
            self.error(f"Theme: {name} (not saved: {e.strerror})")

    def do_mark(self):
        cur = self.current()
        if cur:
            self.marked ^= {cur.path}
            self.do_down()

    def do_new_file(self):
        self._create("New file: ", fs.make_file, "")

    def do_new_dir(self):
        self._create("New directory: ", fs.make_dir, "/")

    def _create(self, label, make, suffix):
        name = self.ui.prompt(label)
        if name is None:
            return
        err = fs.check_name(name)
        if err:
            self.error(err)
            return
        try:
            make(self.cwd, name)
            self.info(f"Created {name}{suffix}")
        except OSError as e:
            self.error(str(e) if isinstance(e, FileExistsError) and not e.strerror else f"Error: {e.strerror}")
        self.load(select=name)

    def do_rename(self):
        e = self.current()
        if not e:
            return
        name = self.ui.prompt("Rename to: ", e.name)
        if name is None or name == e.name:
            return
        err = fs.check_name(name)
        if err:
            self.error(err)
            return
        try:
            fs.rename(e.path, name)
            self.info(f"Renamed to {name}")
        except OSError as ex:
            self.error(str(ex) if not ex.strerror else f"Error: {ex.strerror}")
        self.load(select=name)

    def do_copy(self):
        self._yank("copy")

    def do_cut(self):
        self._yank("cut")

    def _yank(self, op):
        paths = self.selection()
        if not paths:
            return
        self.clipboard, self.clip_op = paths, op
        self.marked.clear()
        paste = self.cfg.keymap.keys_for("paste")
        hint = f" — press {display_key(paste[0])} to paste" if paste else ""
        self.info(f"{'Copied' if op == 'copy' else 'Cut'} {len(paths)} item(s){hint}")

    def do_paste(self):
        if not self.clipboard:
            self.error("Clipboard is empty")
            return
        done, errors, last = fs.paste_paths(self.clipboard, self.clip_op, self.cwd)
        if self.clip_op == "cut":
            self.clipboard, self.clip_op = [], None
        msg = f"Pasted {done} item(s)"
        self.error(f"{msg}; error: {errors[0]}") if errors else self.info(msg)
        self.load(select=last)

    def do_delete(self):
        paths = self.selection()
        if not paths:
            return
        what = os.path.basename(paths[0]) if len(paths) == 1 else f"{len(paths)} items"
        if not self.ui.confirm(f"Delete {what} permanently?"):
            self.info("Cancelled")
            return
        failed = fs.delete_paths(paths)
        self.marked.clear()
        msg = f"Deleted {len(paths) - failed} item(s)"
        self.error(f"{msg}, {failed} failed") if failed else self.info(msg)
        self.load()

    def do_edit(self):
        cur = self.current()
        if cur:
            self.edit(cur.path)

    def do_open_system(self):
        cur = self.current()
        if not cur:
            return
        opener = "xdg-open" if sys.platform.startswith("linux") else "open"
        if not shutil.which(opener):
            self.error(f"{opener} not found")
            return
        subprocess.Popen([opener, cur.path], stdout=subprocess.DEVNULL,
                         stderr=subprocess.DEVNULL, start_new_session=True)
        self.info(f"Opened {cur.name}")

    def do_shell(self):
        self.run_external([os.environ.get("SHELL", "/bin/sh")])

    def do_help(self):
        KeyEditor(self.ui, self.cfg).run()
