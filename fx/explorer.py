"""The Files tab: the two-pane file browser."""

import curses
import os
import shutil
import stat
import subprocess
import sys
import time

from . import fs
from .fs import SORT_MODES, human_size
from . import graphics
from .images import ImageLoader, is_image
from .keys import display_key
from .preview import PreviewCache
from .view import View


class Explorer(View):
    title = "Files"

    def __init__(self, ui, cfg, start):
        super().__init__(ui, cfg)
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
        self.images = ImageLoader()
        if cfg.warnings:
            more = f" (+{len(cfg.warnings) - 1} more)" if len(cfg.warnings) > 1 else ""
            self.error(cfg.warnings[0] + more)
        self.load()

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
        self.ui.invalidate_graphics()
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
        """Rows 1..h-1; the shell draws the top bar with the path on row 0."""
        h, w = self.ui.size()
        list_w = w if w < 60 else max(30, w * 45 // 100)
        lh = self.list_height()
        self.clamp()
        self.draw_list(list_w, lh)
        if list_w < w:
            self.draw_preview(list_w, w, lh)
        self.draw_status(h, w)
        self.draw_message()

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
        if cur and self.can_show_picture(cur):
            self.draw_picture(cur, 1, px, w - px - 1, lh)
        elif cur:
            for row, (text, role) in enumerate(self.preview.get(cur, lh, self.show_hidden)):
                ui.put(1 + row, px, text, ui.style(role), maxw=w - px - 1)

    # ---------- pictures ----------
    def picture_mode(self):
        """The renderer to use: the setting, or the best the terminal supports."""
        mode = self.cfg.image_renderer
        if mode == "auto":
            mode = self.ui.caps.best
        if mode == "256" and self.ui.painter.image_mode() is None:
            return None  # no colours, or too few colour pairs
        return mode

    def can_show_picture(self, entry):
        return (self.cfg.image_previews and not entry.is_dir and not entry.broken
                and is_image(entry.name) and self.picture_mode() is not None)

    def draw_picture(self, entry, y, x, cols, rows, center=False):
        """An info line, then the picture below it (decoded in the background)."""
        ui = self.ui
        if cols < 2 or rows < 2:
            return
        mode = self.picture_mode()
        cell_px = ui.caps.cell_px
        colors, budget = ui.painter.colors, ui.painter.image_budget()
        box = (cols, rows - 1)
        key = (entry.path, entry.mtime, mode, box, cell_px, colors, budget)
        result = self.images.request(key, lambda: graphics.build(entry.path, mode, *box, cell_px,
                                                                 colors, budget))
        if result is None:
            ui.put(y, x, "loading picture…", ui.style("dim"), maxw=cols)
        elif result.error:
            ui.put(y, x, f"no preview: {result.error}", ui.style("dim"), maxw=cols)
            ui.put(y + 1, x, human_size(entry.size), ui.style("dim"), maxw=cols)
        else:
            info = f"{result.info}  ·  {human_size(entry.size)}"
            ui.put(y, x + (max(0, (cols - len(info)) // 2) if center else 0), info, ui.style("dim"), maxw=cols)
            width = result.size[0]
            left = x + (max(0, (cols - width) // 2) if center else 0)
            if result.cells is not None:
                ui.draw_cells(y + 1, left, result.cells)
            else:
                ui.add_overlay(graphics.Overlay(mode, y + 1, left, result.size, result.payload, key))

    def view_picture(self, entry):
        """Full-screen picture view. ←/→ (or j/k, Space) step through the
        pictures in this directory; any other key goes back."""
        pics = [e for e in self.entries if not e.is_dir and is_image(e.name)]
        index = next((i for i, e in enumerate(pics) if e.path == entry.path), 0)
        ui = self.ui
        while True:
            pic = pics[index]
            ui.begin_frame()
            ui.scr.erase()
            h, w = ui.size()
            ui.bar(0, f" {pic.name}   ({index + 1}/{len(pics)})", "header")
            self.draw_picture(pic, 2, 0, w, h - 3, center=True)
            ui.bar(h - 1, " ←/→ previous / next picture    any other key: back", "status")
            ui.present()
            _, name = ui.read_key(150 if self.images.busy else None)
            if name in (None, "resize"):
                continue
            own = self.cfg.keymap.action(name)
            if name in ("right", "l", "space", "pgdn") or own == "down":
                index = (index + 1) % len(pics)
            elif name in ("left", "h", "backspace", "pgup") or own == "up":
                index = (index - 1) % len(pics)
            else:
                break
        self.load(select=pics[index].name)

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
        right += f"  {self.ui.painter.name} "
        self.ui.bar(h - 2, (left.ljust(max(0, w - len(right))) + right)[:w], "status")

    # ---------- keys ----------
    def handle_key(self, raw, name):
        """Run the do_<action> method for the key; tab, help, settings and
        quit have none here and are left to the shell."""
        action = self.cfg.keymap.action(name)
        if action == "quit" and name == "esc" and (self.filter or self.marked):
            # a stray Esc after filtering or marking shouldn't close fx
            self.do_clear()
            self.info("Cleared filter and marks; press Esc again to quit")
            return True
        method = getattr(self, "do_" + action, None) if action else None
        if not method:
            return False
        method()
        self.clamp()
        return True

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
        elif e and self.can_show_picture(e):
            self.view_picture(e)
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
        names = list(self.cfg.themes)
        current = self.ui.painter.name
        i = names.index(current) if current in names else -1
        self.shell.set_theme(names[(i + 1) % len(names)])

    def do_pick_theme(self):
        names = list(self.cfg.themes)
        current = self.ui.painter.name
        i = self.ui.popup_list("themes", names, names.index(current) if current in names else 0,
                               on_move=lambda j: self.shell.preview_theme(names[j]),
                               redraw=self.repaint)
        if i is None:
            self.shell.restore_theme()
        else:
            self.shell.set_theme(names[i])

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
