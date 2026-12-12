"""One folder list: where it is, what's in it, what's selected, and how it's drawn.

The Files tab has one Pane, or two side by side in dual-pane mode. A pane
can be inside an archive (read-only): self.stack holds one Location per
archive entered, so archives inside archives work. self.cwd always stays a
real folder (the one holding the outermost archive)."""

import curses
import os

from . import fs
from .archives import ArchiveError, MemberEntry, open_archive
from .fs import SORT_MODES, human_size


class Location:
    """Where we are inside one archive."""

    def __init__(self, archive, display, select):
        self.archive = archive
        self.display = display  # path shown in the top bar, e.g. ~/x/a.zip
        self.prefix = ""        # folder inside the archive
        self.select = select    # what to select when we leave it


class Pane:
    def __init__(self, view, start):
        self.view = view  # the Files view: ui, cfg, messages, shared caches
        self.cwd = os.path.abspath(start)
        self.entries = []
        self.cursor = 0
        self.top = 0
        self.show_hidden = view.cfg.show_hidden
        self.sort_mode = SORT_MODES.index(view.cfg.sort)
        self.sort_reverse = view.cfg.sort_reverse
        self.filter = ""
        self.marked = set()
        self.remember = {}  # location -> last selected name
        self.stack = []     # Locations inside archives, innermost last
        self.back = []      # history of locations, for back / forward
        self.forward = []

    # ---------- where ----------
    @property
    def loc(self):
        return self.stack[-1] if self.stack else None

    def location_key(self):
        loc = self.loc
        return (loc.archive.path, loc.prefix) if loc else self.cwd

    def location_display(self):
        loc = self.loc
        if not loc:
            return self.cwd
        return loc.display + ("/" + loc.prefix if loc.prefix else "")

    # ---------- contents ----------
    def load(self, select=None, fresh=False):
        """Fill the list. fresh: re-read the folder even if a cached listing is valid."""
        loc = self.loc
        if loc:
            members = [MemberEntry(loc.archive, m, self.view.member_cache)
                       for m in loc.archive.children(loc.prefix)]
            entries = fs.arrange(members, self.show_hidden, self.filter,
                                 SORT_MODES[self.sort_mode], self.sort_reverse)
        else:
            everything, err = self.view.dircache.get(self.cwd, fresh)
            if err:
                self.view.error(err)
            entries = fs.arrange(everything, self.show_hidden, self.filter,
                                 SORT_MODES[self.sort_mode], self.sort_reverse)
            if SORT_MODES[self.sort_mode] == "size":
                # folders sort by their contents' size once it's known
                folders = [e for e in entries if e.is_dir]
                self.view.sizer.request((e.path, e.mtime) for e in folders)
                for e in folders:
                    e.size = self.view.sizer.size(e.path, e.mtime) or 0
                entries = fs.arrange(entries, True, "", "size", self.sort_reverse)
            if fresh:  # files changed: git marks too (filtering and sorting don't)
                self.view.git.invalidate()
        self.entries = entries
        self.marked &= {e.path for e in entries}
        target = select or self.remember.get(self.location_key())
        self.cursor = 0
        if target:
            for i, e in enumerate(entries):
                if e.name == target:
                    self.cursor = i
                    break
        self.clamp()

    def reload_keep(self, fresh=False):
        cur = self.current()
        self.load(select=cur.name if cur else None, fresh=fresh)

    def current(self):
        return self.entries[self.cursor] if 0 <= self.cursor < len(self.entries) else None

    def selection(self):
        """The marked entries, or the one under the cursor."""
        if self.marked:
            return [e for e in self.entries if e.path in self.marked]
        cur = self.current()
        return [cur] if cur else []

    def list_height(self):
        h, _ = self.view.ui.size()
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

    def remember_here(self):
        cur = self.current()
        if cur:
            self.remember[self.location_key()] = cur.name

    def _reset_view(self):
        self.filter = ""
        self.marked.clear()
        self.top = 0

    # ---------- moving ----------
    def chdir(self, path, select=None, record=True):
        path = os.path.abspath(path)
        if not os.path.isdir(path):
            self.view.error(f"Not a directory: {path}")
            return False
        if not os.access(path, os.R_OK | os.X_OK):
            self.view.error(f"Permission denied: {path}")
            return False
        self.remember_here()
        if record and not self.stack and path != self.cwd:
            self.back.append(self.cwd)
            self.forward.clear()
        self.stack = []  # going to a real folder leaves any archive
        self.cwd = path
        self._reset_view()
        self.load(select)
        self.view.visited(path)
        return True

    def enter_archive(self, entry):
        ui = self.view.ui
        ui.message("opening archive…")
        ui.scr.refresh()
        try:
            archive = open_archive(entry.local_path())
        except (ArchiveError, OSError) as e:
            self.view.error(f"Cannot open {entry.name}: {getattr(e, 'strerror', None) or e}")
            return
        self.remember_here()
        if entry.in_archive:
            display = self.location_display() + "/" + entry.name
        else:
            display = os.path.join(self.cwd, entry.name)
        self.stack.append(Location(archive, display, entry.name))
        self._reset_view()
        self.load()
        count, total = archive.summary()
        self.view.info(f"Inside {archive.kind} archive: {count} file{'s' if count != 1 else ''}, "
                       f"{human_size(total)} (read-only; copy files out with y and p)")

    def set_prefix(self, prefix, select=None):
        self.remember_here()
        self.loc.prefix = prefix
        self._reset_view()
        self.load(select)

    def leave_archive(self):
        self.remember_here()
        loc = self.stack.pop()
        self._reset_view()
        self.load(select=loc.select)

    def go_back(self):
        if not self.back:
            return False
        target = self.back.pop()
        self.forward.append(self.cwd)
        return self.chdir(target, record=False)

    def go_forward(self):
        if not self.forward:
            return False
        target = self.forward.pop()
        self.back.append(self.cwd)
        return self.chdir(target, record=False)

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

    def draw(self, x0, width, lh, active=True, index=0):
        """The list in columns x0..x0+width-1, rows 1..lh. index: which pane
        this is (for the hover effect)."""
        ui = self.view.ui
        self.clamp()
        if not self.entries:
            ui.put(1, x0 + 1, "(no matches)" if self.filter else "(empty)", ui.style("dim"))
        for row in range(lh):
            i = self.top + row
            if i >= len(self.entries):
                break
            e = self.entries[i]
            mark = "*" if e.path in self.marked else " "
            name = self.view.icon(e) + e.name + ("/" if e.is_dir else "") + ("@" if e.is_link and not e.is_dir else "")
            size = self.view.size_label(e)
            avail = width - 3 - len(size) - 1
            if len(name) > avail:
                name = name[:max(1, avail - 1)] + "…"
            attr = self.view.entry_attr(e, self.entry_role(e))
            badge = self.view.badge(e)
            hover = self.view.hover_frame(index, 1 + row)  # (bar glyph, fully hovered) or None
            if i == self.cursor:
                line = f"{mark} {name.ljust(avail)} {size}"
                # the inactive pane in dual mode only underlines its cursor row
                cursor = ui.painter.cursor(attr) if active else attr | curses.A_UNDERLINE
                ui.put(1 + row, x0, line.ljust(width - 1), cursor, maxw=width - 1)
            elif hover and hover[1]:
                over = ui.painter.hover_attr(self.entry_role(e) if e.path not in self.marked else "marked")
                ui.put(1 + row, x0, f"{mark} {name.ljust(avail)} {size}".ljust(width - 1), over, maxw=width - 1)
            else:
                ui.put(1 + row, x0, f"{mark} {name}", attr, maxw=width - 1)
                ui.put(1 + row, x0 + width - 1 - len(size), size, ui.style("dim"))
            if badge:  # one character after the mark column, e.g. git status
                text, role = badge
                ui.put(1 + row, x0 + 1, text[:1], ui.style(role))
            if hover and mark == " ":  # the animated bar, in the mark column
                ui.put(1 + row, x0, hover[0], ui.style("hover_accent") | curses.A_BOLD)
