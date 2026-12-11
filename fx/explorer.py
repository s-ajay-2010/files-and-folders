"""The Files tab: folder list(s) on the left, preview on the right.

Per-folder state (where, entries, cursor, marks, filter, archives) lives in
pane.Pane. The Files view owns the panes, the preview, the clipboard and the
actions; reading or setting a pane attribute here (self.cwd, self.cursor, …)
goes to the active pane."""

import curses
import os
import shutil
import stat
import subprocess
import sys
import time

import posixpath

from . import fs, graphics, media, pdf, pdfview, player
from .archives import ArchiveError, MemberCache, is_archive, open_archive
from .fs import SORT_MODES, human_size
from .images import ImageLoader, ImageResult, is_image
from .keys import display_key
from .pane import Pane
from .preview import PreviewCache, archive_lines, bytes_preview
from .view import View


# pane attributes and methods reachable directly on the Files view
_PANE_SETTABLE = {"cursor", "top", "filter", "show_hidden", "sort_mode", "sort_reverse", "marked"}
_PANE_FORWARD = _PANE_SETTABLE | {
    "cwd", "entries", "marked", "remember", "stack", "loc", "load", "reload_keep", "current",
    "selection", "list_height", "clamp", "chdir", "remember_here", "enter_archive", "set_prefix",
    "leave_archive", "location_key", "location_display"}


class Explorer(View):
    title = "Files"

    def __init__(self, ui, cfg, start):
        super().__init__(ui, cfg)
        self.clipboard = []
        self.clip_op = None
        self.preview = PreviewCache()
        self.images = ImageLoader()
        self.member_cache = MemberCache()
        self.panes = [Pane(self, start)]
        self.active = 0
        if cfg.warnings:
            more = f" (+{len(cfg.warnings) - 1} more)" if len(cfg.warnings) > 1 else ""
            self.error(cfg.warnings[0] + more)
        self.pane.load()

    # ---------- panes ----------
    @property
    def pane(self):
        return self.panes[self.active]

    def __getattr__(self, name):
        panes = self.__dict__.get("panes")
        if panes and name in _PANE_FORWARD:
            return getattr(panes[self.__dict__["active"]], name)
        raise AttributeError(name)

    def __setattr__(self, name, value):
        if name in _PANE_SETTABLE and "panes" in self.__dict__:
            setattr(self.pane, name, value)
        else:
            object.__setattr__(self, name, value)

    # hooks the panes call; later features (recent folders, folder sizes,
    # git status) fill these in
    def visited(self, path):
        pass

    def size_label(self, entry):
        return "" if entry.is_dir else human_size(entry.size)

    def badge(self, entry):
        return None

    def read_only(self, what):
        """True (with a message) when inside an archive, where nothing can change."""
        if self.loc:
            self.error(f"Can't {what} inside an archive: it's read-only. Copy files out with y, then p.")
            return True
        return False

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

    def local_copy(self, entry):
        """A real path for entry, extracting it from its archive if needed."""
        if not entry.in_archive:
            return entry.path
        try:
            path = entry.local_path()
        except (ArchiveError, OSError) as e:
            self.error(f"Cannot extract {entry.name}: {getattr(e, 'strerror', None) or e}")
            return None
        self.info(f"Opened a read-only temporary copy of {entry.name}")
        return path

    # ---------- drawing ----------
    def draw(self):
        """Rows 1..h-1; the shell draws the top bar with the path on row 0."""
        h, w = self.ui.size()
        list_w = w if w < 60 else max(30, w * 45 // 100)
        lh = self.list_height()
        self.pane.draw(0, list_w, lh)
        if list_w < w:
            self.draw_preview(list_w, w, lh)
        self.draw_status(h, w)
        self.draw_message()

    def draw_preview(self, list_w, w, lh):
        ui = self.ui
        px = list_w + 1
        for y in range(1, 1 + lh):
            ui.put(y, list_w, "│", ui.style("border"))
        cur = self.current()
        cols = w - px - 1
        if not cur:
            return
        if self.can_show_picture(cur):
            self.draw_picture(cur, 1, px, cols, lh)
        elif not cur.is_dir and pdf.is_pdf(cur.name):
            pdfview.draw_preview(self, cur, 1, px, cols, lh)
        elif not cur.is_dir and media.is_media(cur.name):
            self.draw_media_preview(cur, 1, px, cols, lh)
        elif not cur.is_dir and is_archive(cur.name):
            key = ("archive", cur.path, cur.mtime, lh)
            self.draw_lines(key, lambda: ImageResult(lines=archive_lines(open_archive(cur.local_path()), lh)),
                            1, px, cols, lh)
        elif cur.in_archive and cur.is_dir:
            names = sorted(cur.archive.children(cur.member.name), key=lambda m: (not m.is_dir, m.name.lower()))
            lines = [(posixpath.basename(m.name) + ("/" if m.is_dir else ""), "dir" if m.is_dir else "text")
                     for m in names[:lh]] or [("(empty)", "dim")]
            for row, (text, role) in enumerate(lines):
                ui.put(1 + row, px, text, ui.style(role), maxw=cols)
        elif cur.in_archive:
            key = ("member", cur.path, cur.mtime, lh)
            self.draw_lines(key, lambda: ImageResult(lines=bytes_preview(cur.head(), cur.size, lh)),
                            1, px, cols, lh)
        else:
            for row, (text, role) in enumerate(self.preview.get(cur, lh, self.show_hidden)):
                ui.put(1 + row, px, text, ui.style(role), maxw=cols)

    def draw_media_preview(self, entry, y, x, cols, rows):
        """A video's thumbnail (or an audio file's cover art), else its details."""
        key = ("media-info", entry.path, entry.mtime)
        info = self.images.request(key, lambda: ImageResult(payload=media.probe(entry.local_path())))
        if info is None:
            self.ui.put(y, x, "reading…", self.ui.style("dim"), maxw=cols)
            return
        mi = info.payload
        if mi and mi.has_video and self.cfg.image_previews and self.picture_mode():
            self.draw_picture(entry, y, x, cols, rows, source=("media",))
            return
        lines = [(f"no preview: {info.error}", "dim")] if info.error else self.media_lines(mi)
        for row, (text, role) in enumerate(lines[:rows]):
            self.ui.put(y + row, x, text, self.ui.style(role), maxw=cols)

    @staticmethod
    def media_lines(mi):
        out = [(("▶ video" if mi.has_video and not mi.has_cover else "♪ audio") + "  ·  " + mi.summary(), "dim"),
               ("", "text")]
        for k in ("title", "artist", "album", "date", "genre", "comment"):
            if mi.tags.get(k):
                out.append((f"{k.capitalize():<8} {mi.tags[k]}", "text"))
        out += [("", "text"), ("Enter to play  ·  o to open in your desktop player", "dim")]
        return out

    def draw_lines(self, key, build, y, x, cols, rows):
        """Text built in the background (archive listings, members inside archives)."""
        ui = self.ui
        result = self.images.request(key, build)
        if result is None:
            ui.put(y, x, "reading…", ui.style("dim"), maxw=cols)
            return
        lines = result.lines if not result.error else [(f"no preview: {result.error}", "dim")]
        for row, (text, role) in enumerate(lines[:rows]):
            ui.put(y + row, x, text, ui.style(role), maxw=cols)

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

    def draw_picture(self, entry, y, x, cols, rows, center=False, page=None, source=None):
        """An info line, then the picture below it (decoded in the background).

        source: None for a picture file, ("pdf", page) for a PDF page,
        ("media",) for a video's thumbnail or an audio file's cover art.
        page=N is short for source=("pdf", N)."""
        if page is not None:
            source = ("pdf", page)
        ui = self.ui
        if cols < 2 or rows < 2:
            return
        mode = self.picture_mode()
        cell_px = ui.caps.cell_px
        colors, budget = ui.painter.colors, ui.painter.image_budget()
        box = (cols, rows - 1)
        key = (entry.path, entry.mtime, mode, box, cell_px, colors, budget, source)

        def job():
            src = entry.local_path()  # extracts archive members on this worker thread
            if source is None:
                return graphics.build(src, mode, *box, cell_px, colors, budget)
            cw, ch = cell_px or (8, 16)
            long_side = max(box[0] * cw, box[1] * ch)
            if source[0] == "pdf":
                png = pdf.render_page(src, source[1], long_side)
                info = pdfview._info_line(pdf.info(src), source[1])
            else:
                mi = media.probe(src)
                png = media.thumbnail(src, mi, long_side)
                kind = "♪ audio" if mi.has_cover else "▶ video"
                info = f"{kind}  ·  {mi.summary()}  ·  Enter to play"
            result = graphics.build(png, mode, *box, cell_px, colors, budget)
            result.info = info
            return result

        result = self.images.request(key, job)
        if result is None:
            ui.put(y, x, "loading picture…", ui.style("dim"), maxw=cols)
        elif result.error:
            ui.put(y, x, f"no preview: {result.error}", ui.style("dim"), maxw=cols)
            ui.put(y + 1, x, human_size(entry.size), ui.style("dim"), maxw=cols)
        else:
            info = result.info if source else f"{result.info}  ·  {human_size(entry.size)}"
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
        if self.loc:
            right += f"  [{self.loc.archive.kind}, read-only]"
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
        if not e:
            return
        if e.is_dir:
            if e.in_archive:
                self.set_prefix(e.member.name)
            else:
                self.chdir(e.path)
        elif is_archive(e.name):
            self.enter_archive(e)
        elif self.can_show_picture(e):
            self.view_picture(e)
        elif pdf.is_pdf(e.name):
            pdfview.view(self, e)
        elif media.is_media(e.name):
            player.play(self, e)
        else:
            path = self.local_copy(e)
            if path:
                self.edit(path)

    def do_parent(self):
        loc = self.loc
        if loc and loc.prefix:
            self.set_prefix(posixpath.dirname(loc.prefix), select=posixpath.basename(loc.prefix))
        elif loc:
            self.leave_archive()
        else:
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
        if not self.read_only("create files"):
            self._create("New file: ", fs.make_file, "")

    def do_new_dir(self):
        if not self.read_only("create folders"):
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
        if not e or self.read_only("rename"):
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
        if not self.read_only("cut (move) files"):
            self._yank("cut")

    def _yank(self, op):
        entries = self.selection()
        if not entries:
            return
        self.clipboard, self.clip_op = entries, op
        self.marked.clear()
        paste = self.cfg.keymap.keys_for("paste")
        hint = f" — press {display_key(paste[0])} to paste" if paste else ""
        self.info(f"{'Copied' if op == 'copy' else 'Cut'} {len(entries)} item(s){hint}")

    def do_paste(self):
        if not self.clipboard:
            self.error("Clipboard is empty")
            return
        if self.read_only("paste"):
            return
        real = [e.path for e in self.clipboard if not e.in_archive]
        members = [e for e in self.clipboard if e.in_archive]
        done, errors, last = fs.paste_paths(real, self.clip_op, self.cwd) if real else (0, [], None)
        for e in members:  # extract out of the archive
            dest = fs.unique_dest(self.cwd, e.name)
            try:
                e.archive.extract(e.member.name, dest)
                done += 1
                last = os.path.basename(dest)
            except (ArchiveError, OSError) as ex:
                errors.append(f"{e.name}: {getattr(ex, 'strerror', None) or ex}")
        if self.clip_op == "cut":
            self.clipboard, self.clip_op = [], None
        msg = f"Pasted {done} item(s)"
        self.error(f"{msg}; error: {errors[0]}") if errors else self.info(msg)
        self.load(select=last)

    def do_delete(self):
        if self.read_only("delete"):
            return
        paths = [e.path for e in self.selection()]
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
        if cur and not cur.is_dir:
            path = self.local_copy(cur)
            if path:
                self.edit(path)
        elif cur:
            self.edit(cur.path)

    def do_open_system(self):
        cur = self.current()
        if not cur:
            return
        opener = "xdg-open" if sys.platform.startswith("linux") else "open"
        if not shutil.which(opener):
            self.error(f"{opener} not found")
            return
        path = self.local_copy(cur) if not cur.is_dir or not cur.in_archive else None
        if not path:
            if cur.in_archive and cur.is_dir:
                self.error("Can't open a folder inside an archive with another program")
            return
        subprocess.Popen([opener, path], stdout=subprocess.DEVNULL,
                         stderr=subprocess.DEVNULL, start_new_session=True)
        self.info(f"Opened {cur.name}")

    def do_shell(self):
        self.run_external([os.environ.get("SHELL", "/bin/sh")])
