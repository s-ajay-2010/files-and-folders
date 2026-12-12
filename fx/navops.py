"""Navigation actions of the Files tab: find, search inside files, bookmarks,
recent folders and back / forward. Explorer inherits this mixin."""

import os
import shutil
import subprocess

from . import finder
from .bookmarks import Bookmarks
from .keys import display_key


def _short(path):
    home = os.path.expanduser("~")
    return "~" + path[len(home):] if path == home or path.startswith(home + os.sep) else path


class NavOps:
    def init_navops(self):
        self.bookmarks = Bookmarks()

    def visited(self, path):
        self.bookmarks.visit(path)
        if self.cfg.zoxide and shutil.which("zoxide"):
            # tell zoxide, so `cd` in fish ranks folders you browse in fx too
            try:
                subprocess.Popen(["zoxide", "add", "--", path], stdin=subprocess.DEVNULL,
                                 stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
            except OSError:
                pass

    # ---------- zoxide ----------
    def do_jump(self):
        """Jump like zoxide's `cd words`: the best-ranked folder matching the words.
        Pressing the key again right away lists the other matches."""
        if not shutil.which("zoxide"):
            self.error("zoxide isn't installed")
            return
        query = self.ui.prompt("zoxide: ")
        if not query or not query.strip():
            return
        try:
            out = subprocess.run(["zoxide", "query", "--list", "--exclude", self.cwd, "--", *query.split()],
                                 capture_output=True, text=True, timeout=5).stdout.splitlines()
        except (OSError, subprocess.SubprocessError) as e:
            self.error(f"zoxide failed: {e}")
            return
        folders = [p for p in out if os.path.isdir(p)]
        if not folders:
            self.info(f"zoxide knows no folder matching {query!r}")
            return
        if len(folders) == 1 or not query.endswith(" "):
            self.jump(folders[0])
            if len(folders) > 1:
                self.info(f"Jumped to {_short(folders[0])} · end the words with a space to choose "
                          f"from {len(folders)} matches")
            return
        i = self.ui.popup_list("zoxide matches", [_short(p) for p in folders[:30]], 0, redraw=self.repaint)
        if i is not None:
            self.jump(folders[i])

    def jump(self, path):
        if not os.path.isdir(path):
            self.error(f"{_short(path)} no longer exists")
            return
        if self.pane.chdir(path):
            self.info(f"Jumped to {_short(path)}")

    # ---------- find ----------
    def do_find(self):
        finder.find(self, "name")

    def do_grep(self):
        finder.find(self, "grep")

    # ---------- history ----------
    def do_back(self):
        if not self.pane.go_back():
            self.info("No earlier folder")

    def do_forward(self):
        if not self.pane.go_forward():
            self.info("No later folder")

    # ---------- bookmarks ----------
    def do_add_bookmark(self):
        if self.loc:
            self.error("Bookmarks are for real folders, not places inside archives")
            return
        folder = self.cwd
        current = self.bookmarks.key_for(folder)
        lines = [f"Bookmark {_short(folder)}",
                 "Press a letter to use as its key.",
                 f"Currently: {current}" if current else "Not bookmarked yet.",
                 "Backspace removes its bookmark."]
        self.repaint()
        key = self.ui.capture_key("Bookmark", lines)
        if key in ("backspace", "del"):
            removed = self.bookmarks.remove_folder(folder)
            self.info("Bookmark removed" if removed else "This folder had no bookmark")
        elif key and len(key) == 1 and key.isalpha():
            old = self.bookmarks.marks.get(key)
            self.bookmarks.set(key, folder)
            go = self.cfg.keymap.keys_for("bookmarks")
            hint = f" · {display_key(go[0])}{key} to come back" if go else ""
            replaced = f" (replaced {_short(old)})" if old and old != folder else ""
            self.info(f"Bookmarked as {key}{replaced}{hint}")
        elif key not in (None, "resize"):
            self.error("Use a letter for bookmarks")

    def do_bookmarks(self):
        """A box of bookmarks (by letter) and recent folders (1-9). Press one to
        jump, Enter for the full list, Esc to cancel."""
        marks = sorted(self.bookmarks.marks.items())
        recent = [p for p in self.bookmarks.recent if p != self.cwd][:9]
        lines = [f"{k}  {_short(p)}" for k, p in marks] or ["(no bookmarks yet: press m in a folder)"]
        lines += ["", "Recent:"] + [f"{i}  {_short(p)}" for i, p in enumerate(recent, 1)]
        lines += ["", "Press a letter or number · Enter: full list · Esc: cancel"]
        self.repaint()
        y, x, h, w = self.ui.centered_box(len(lines) + 4, max(50, max(len(l) for l in lines) + 8), "Go to")
        for i, line in enumerate(lines):
            role = "dim" if not line or line.startswith(("Recent", "Press", "(no")) else "text"
            self.ui.put(y + 2 + i, x + 3, line, self.ui.style(role), maxw=w - 6)
        self.ui.scr.refresh()
        _, key = self.ui.read_key()
        self.ui.invalidate_graphics()
        if key in self.bookmarks.marks:
            self.jump(self.bookmarks.marks[key])
        elif key and key.isdigit() and 1 <= int(key) <= len(recent):
            self.jump(recent[int(key) - 1])
        elif key == "enter":
            places = [p for _, p in marks] + [p for p in self.bookmarks.recent if p not in dict(marks).values()]
            if not places:
                self.info("No bookmarks or recent folders yet")
                return
            labels = [(f"{k}  " if k else "   ") + _short(p)
                      for p in places for k in [self.bookmarks.key_for(p)]]
            i = self.ui.popup_list("bookmarks and recent folders", labels, 0, redraw=self.repaint)
            if i is not None:
                self.jump(places[i])
