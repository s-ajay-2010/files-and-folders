#!/usr/bin/env python3
"""fx - a small terminal file explorer (Python stdlib only, curses-based).

Usage: fx.py [START_DIR] [--choosedir FILE]

  --choosedir FILE   On quit, write the last directory to FILE
                     (lets a shell wrapper cd into it).
"""

import curses
import os
import shutil
import stat
import subprocess
import sys
import time

HELP = [
    ("j / k / arrows", "move down / up"),
    ("g / G", "go to top / bottom"),
    ("PgUp / PgDn", "page up / down"),
    ("l / Enter / right", "open directory or file"),
    ("h / Backspace / left", "go to parent directory"),
    ("~", "go to home directory"),
    ("/", "filter entries (Esc clears)"),
    (".", "toggle hidden files"),
    ("s", "cycle sort: name / size / modified"),
    ("r", "reverse sort order"),
    ("space", "mark / unmark entry"),
    ("a", "new file"),
    ("A", "new directory"),
    ("R", "rename"),
    ("y", "copy (marked or current)"),
    ("x", "cut (marked or current)"),
    ("p", "paste into current directory"),
    ("D", "delete (asks to confirm)"),
    ("e", "open in $EDITOR"),
    ("o", "open with system default app"),
    ("!", "run a shell in this directory"),
    ("?", "this help"),
    ("q", "quit"),
]

SORT_MODES = ["name", "size", "modified"]
PREVIEW_BYTES = 64 * 1024


def human_size(n):
    for unit in ("B", "K", "M", "G", "T"):
        if n < 1024:
            return f"{n:.0f}{unit}" if unit == "B" else f"{n:.1f}{unit}"
        n /= 1024
    return f"{n:.1f}P"


class Entry:
    __slots__ = ("name", "path", "is_dir", "is_link", "size", "mtime", "mode", "broken")

    def __init__(self, directory, name):
        self.name = name
        self.path = os.path.join(directory, name)
        self.is_link = os.path.islink(self.path)
        self.broken = False
        try:
            st = os.stat(self.path)
        except OSError:
            try:
                st = os.lstat(self.path)
            except OSError:
                st = None
            self.broken = True
        if st is None:
            self.is_dir, self.size, self.mtime, self.mode = False, 0, 0, 0
        else:
            self.is_dir = stat.S_ISDIR(st.st_mode) and not self.broken
            self.size = st.st_size
            self.mtime = st.st_mtime
            self.mode = st.st_mode


class Explorer:
    def __init__(self, scr, start):
        self.scr = scr
        self.cwd = os.path.abspath(start)
        self.entries = []
        self.cursor = 0
        self.top = 0
        self.show_hidden = False
        self.sort_mode = 0
        self.sort_reverse = False
        self.filter = ""
        self.marked = set()
        self.clipboard = []  # list of paths
        self.clip_op = None  # "copy" | "cut"
        self.message = ""
        self.remember = {}  # dir -> selected name
        self.preview_cache = (None, None, [])
        self.init_colors()
        self.load()

    # ---------- setup ----------
    def init_colors(self):
        curses.curs_set(0)
        self.has_color = curses.has_colors()
        if self.has_color:
            curses.start_color()
            curses.use_default_colors()
            curses.init_pair(1, curses.COLOR_BLUE, -1)     # dirs
            curses.init_pair(2, curses.COLOR_GREEN, -1)    # executables
            curses.init_pair(3, curses.COLOR_CYAN, -1)     # links
            curses.init_pair(4, curses.COLOR_RED, -1)      # broken / errors
            curses.init_pair(5, curses.COLOR_YELLOW, -1)   # marked
            curses.init_pair(6, curses.COLOR_BLACK, curses.COLOR_CYAN)  # bars
            curses.init_pair(7, 8 if curses.COLORS > 8 else curses.COLOR_WHITE, -1)  # dim

    def color(self, n):
        return curses.color_pair(n) if self.has_color else 0

    # ---------- directory loading ----------
    def load(self, select=None):
        try:
            names = os.listdir(self.cwd)
        except OSError as e:
            self.message = f"Cannot read {self.cwd}: {e.strerror}"
            names = []
        if not self.show_hidden:
            names = [n for n in names if not n.startswith(".")]
        if self.filter:
            f = self.filter.lower()
            names = [n for n in names if f in n.lower()]
        entries = [Entry(self.cwd, n) for n in names]

        mode = SORT_MODES[self.sort_mode]
        if mode == "name":
            key = lambda e: e.name.lower()
        elif mode == "size":
            key = lambda e: (e.size, e.name.lower())
        else:
            key = lambda e: (e.mtime, e.name.lower())
        entries.sort(key=key, reverse=self.sort_reverse)
        # directories always first
        entries.sort(key=lambda e: not e.is_dir)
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

    def current(self):
        if 0 <= self.cursor < len(self.entries):
            return self.entries[self.cursor]
        return None

    def selection(self):
        if self.marked:
            return [e.path for e in self.entries if e.path in self.marked]
        cur = self.current()
        return [cur.path] if cur else []

    def clamp(self):
        n = len(self.entries)
        self.cursor = max(0, min(self.cursor, n - 1)) if n else 0
        h = self.list_height()
        if self.cursor < self.top:
            self.top = self.cursor
        elif self.cursor >= self.top + h:
            self.top = self.cursor - h + 1
        self.top = max(0, min(self.top, max(0, n - h)))

    def list_height(self):
        h, _ = self.scr.getmaxyx()
        return max(1, h - 3)

    # ---------- navigation ----------
    def chdir(self, path, select=None):
        path = os.path.abspath(path)
        if not os.path.isdir(path):
            self.message = f"Not a directory: {path}"
            return
        if not os.access(path, os.R_OK | os.X_OK):
            self.message = f"Permission denied: {path}"
            return
        cur = self.current()
        if cur:
            self.remember[self.cwd] = cur.name
        self.cwd = path
        self.filter = ""
        self.marked.clear()
        self.top = 0
        self.load(select)

    def go_parent(self):
        parent = os.path.dirname(self.cwd)
        if parent != self.cwd:
            self.chdir(parent, select=os.path.basename(self.cwd))

    def open_current(self):
        e = self.current()
        if not e:
            return
        if e.is_dir:
            self.chdir(e.path)
        else:
            self.edit(e.path)

    # ---------- external programs ----------
    def run_external(self, argv, cwd=None):
        curses.def_prog_mode()
        curses.endwin()
        try:
            subprocess.call(argv, cwd=cwd or self.cwd)
        except OSError as ex:
            self.message = f"Failed to run {argv[0]}: {ex.strerror}"
        finally:
            curses.reset_prog_mode()
            self.scr.refresh()
            curses.curs_set(0)
        self.load(select=self.current().name if self.current() else None)

    def edit(self, path):
        editor = os.environ.get("VISUAL") or os.environ.get("EDITOR") or "vi"
        self.run_external(editor.split() + [path])

    def open_system(self, path):
        opener = "xdg-open" if sys.platform.startswith("linux") else "open"
        if not shutil.which(opener):
            self.message = f"{opener} not found"
            return
        subprocess.Popen([opener, path], stdout=subprocess.DEVNULL,
                         stderr=subprocess.DEVNULL, start_new_session=True)
        self.message = f"Opened {os.path.basename(path)}"

    def shell(self):
        self.run_external([os.environ.get("SHELL", "/bin/sh")])

    # ---------- prompts ----------
    def prompt(self, label, initial=""):
        """Single-line input at the bottom. Returns None on Esc."""
        h, w = self.scr.getmaxyx()
        buf = list(initial)
        pos = len(buf)
        curses.curs_set(1)
        try:
            while True:
                text = "".join(buf)
                line = label + text
                start = max(0, len(label) + pos - (w - 2))
                self.scr.move(h - 1, 0)
                self.scr.clrtoeol()
                self.scr.addstr(h - 1, 0, line[start:start + w - 1])
                self.scr.move(h - 1, min(w - 1, len(label) + pos - start))
                self.scr.refresh()
                ch = self.scr.get_wch()
                if ch in ("\n", "\r", curses.KEY_ENTER):
                    return text
                if ch == "\x1b":
                    return None
                if ch in (curses.KEY_BACKSPACE, "\x7f", "\b"):
                    if pos > 0:
                        del buf[pos - 1]
                        pos -= 1
                elif ch == curses.KEY_DC:
                    if pos < len(buf):
                        del buf[pos]
                elif ch == curses.KEY_LEFT:
                    pos = max(0, pos - 1)
                elif ch == curses.KEY_RIGHT:
                    pos = min(len(buf), pos + 1)
                elif ch in (curses.KEY_HOME, "\x01"):
                    pos = 0
                elif ch in (curses.KEY_END, "\x05"):
                    pos = len(buf)
                elif ch == "\x15":  # Ctrl-U
                    buf, pos = buf[pos:], 0
                elif isinstance(ch, str) and ch.isprintable():
                    buf.insert(pos, ch)
                    pos += 1
        finally:
            curses.curs_set(0)

    def confirm(self, question):
        ans = self.prompt(f"{question} [y/N] ")
        return ans is not None and ans.strip().lower() in ("y", "yes")

    # ---------- file operations ----------
    def valid_name(self, name):
        if not name or name in (".", "..") or "/" in name:
            self.message = "Invalid name"
            return False
        return True

    def new_file(self):
        name = self.prompt("New file: ")
        if name is None or not self.valid_name(name):
            return
        path = os.path.join(self.cwd, name)
        if os.path.lexists(path):
            self.message = f"Already exists: {name}"
            return
        try:
            open(path, "x").close()
            self.message = f"Created {name}"
        except OSError as e:
            self.message = f"Error: {e.strerror}"
        self.load(select=name)

    def new_dir(self):
        name = self.prompt("New directory: ")
        if name is None or not self.valid_name(name):
            return
        try:
            os.mkdir(os.path.join(self.cwd, name))
            self.message = f"Created {name}/"
        except OSError as e:
            self.message = f"Error: {e.strerror}"
        self.load(select=name)

    def rename(self):
        e = self.current()
        if not e:
            return
        name = self.prompt("Rename to: ", e.name)
        if name is None or name == e.name or not self.valid_name(name):
            return
        dest = os.path.join(self.cwd, name)
        if os.path.lexists(dest):
            self.message = f"Already exists: {name}"
            return
        try:
            os.rename(e.path, dest)
            self.message = f"Renamed to {name}"
        except OSError as ex:
            self.message = f"Error: {ex.strerror}"
        self.load(select=name)

    def delete(self):
        paths = self.selection()
        if not paths:
            return
        what = os.path.basename(paths[0]) if len(paths) == 1 else f"{len(paths)} items"
        if not self.confirm(f"Delete {what} permanently?"):
            self.message = "Cancelled"
            return
        errors = 0
        for p in paths:
            try:
                if os.path.isdir(p) and not os.path.islink(p):
                    shutil.rmtree(p)
                else:
                    os.remove(p)
            except OSError:
                errors += 1
        self.marked.clear()
        self.message = f"Deleted {len(paths) - errors} item(s)" + (f", {errors} failed" if errors else "")
        self.load()

    def yank(self, op):
        paths = self.selection()
        if not paths:
            return
        self.clipboard = paths
        self.clip_op = op
        self.marked.clear()
        verb = "Copied" if op == "copy" else "Cut"
        self.message = f"{verb} {len(paths)} item(s) — press p to paste"

    def paste(self):
        if not self.clipboard:
            self.message = "Clipboard is empty"
            return
        done, errors, last = 0, [], None
        for src in self.clipboard:
            name = os.path.basename(src)
            dest = self.unique_dest(name)
            real_src = os.path.realpath(src)
            if os.path.isdir(src) and (os.path.realpath(self.cwd) + os.sep).startswith(real_src + os.sep):
                errors.append(f"{name}: cannot paste a directory into itself")
                continue
            try:
                if self.clip_op == "cut":
                    shutil.move(src, dest)
                elif os.path.isdir(src) and not os.path.islink(src):
                    shutil.copytree(src, dest, symlinks=True)
                else:
                    shutil.copy2(src, dest, follow_symlinks=False)
                done += 1
                last = os.path.basename(dest)
            except (OSError, shutil.Error) as e:
                errors.append(f"{name}: {getattr(e, 'strerror', None) or e}")
        if self.clip_op == "cut":
            self.clipboard, self.clip_op = [], None
        self.message = f"Pasted {done} item(s)" + (f"; error: {errors[0]}" if errors else "")
        self.load(select=last)

    def unique_dest(self, name):
        dest = os.path.join(self.cwd, name)
        if not os.path.lexists(dest):
            return dest
        base, ext = os.path.splitext(name)
        i = 1
        while True:
            cand = os.path.join(self.cwd, f"{base} (copy{'' if i == 1 else ' ' + str(i)}){ext}")
            if not os.path.lexists(cand):
                return cand
            i += 1

    # ---------- preview ----------
    def preview_lines(self, e, width, height):
        key = (e.path, e.mtime, width, height, self.show_hidden)
        if self.preview_cache[0] == key:
            return self.preview_cache[2]
        lines = self._build_preview(e, width, height)
        self.preview_cache = (key, None, lines)
        return lines

    def _build_preview(self, e, width, height):
        if e.broken:
            try:
                return [("broken link -> " + os.readlink(e.path), 4)]
            except OSError:
                return [("unreadable", 4)]
        if e.is_dir:
            try:
                names = sorted(os.listdir(e.path), key=str.lower)
            except OSError as ex:
                return [(ex.strerror or "unreadable", 4)]
            if not self.show_hidden:
                names = [n for n in names if not n.startswith(".")]
            if not names:
                return [("(empty)", 7)]
            out = []
            for n in names[:height]:
                isdir = os.path.isdir(os.path.join(e.path, n))
                out.append((n + ("/" if isdir else ""), 1 if isdir else 0))
            return out
        if not stat.S_ISREG(e.mode):
            return [("(special file)", 7)]
        try:
            with open(e.path, "rb") as f:
                data = f.read(PREVIEW_BYTES)
        except OSError as ex:
            return [(ex.strerror or "unreadable", 4)]
        if b"\x00" in data:
            return [(f"binary file, {human_size(e.size)}", 7)]
        text = data.decode("utf-8", errors="replace").expandtabs(4)
        out = []
        for raw in text.splitlines():
            out.append((raw, 0))
            if len(out) >= height:
                break
        return out or [("(empty file)", 7)]

    # ---------- drawing ----------
    def safe_addstr(self, y, x, s, attr=0, maxw=None):
        h, w = self.scr.getmaxyx()
        if y < 0 or y >= h or x >= w:
            return
        limit = (w - x) if maxw is None else min(maxw, w - x)
        if y == h - 1:
            limit = min(limit, w - x - 1)  # avoid writing last cell
        if limit <= 0:
            return
        s = "".join(c if c.isprintable() else "?" for c in s)[:limit]
        try:
            self.scr.addstr(y, x, s, attr)
        except curses.error:
            pass

    def entry_attr(self, e):
        if e.path in self.marked:
            return self.color(5) | curses.A_BOLD
        if e.broken:
            return self.color(4)
        if e.is_dir:
            return self.color(1) | curses.A_BOLD
        if e.is_link:
            return self.color(3)
        if e.mode & stat.S_IXUSR:
            return self.color(2)
        return 0

    def draw(self):
        self.scr.erase()
        h, w = self.scr.getmaxyx()
        if h < 5 or w < 20:
            self.safe_addstr(0, 0, "Terminal too small")
            self.scr.refresh()
            return

        # header
        home = os.path.expanduser("~")
        path = self.cwd
        if path == home or path.startswith(home + os.sep):
            path = "~" + path[len(home):]
        header = f" {path}"
        if self.filter:
            header += f"  [filter: {self.filter}]"
        self.safe_addstr(0, 0, header.ljust(w), self.color(6) | curses.A_BOLD)

        # layout
        list_w = w if w < 60 else max(30, w * 45 // 100)
        lh = self.list_height()
        self.clamp()

        # list pane
        if not self.entries:
            self.safe_addstr(1, 1, "(empty)" if not self.filter else "(no matches)", self.color(7))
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
            line = f"{mark} {name.ljust(avail)} {size}"
            attr = self.entry_attr(e)
            if i == self.cursor:
                attr |= curses.A_REVERSE
            self.safe_addstr(1 + row, 0, line.ljust(list_w - 1), attr, maxw=list_w - 1)

        # preview pane
        if list_w < w:
            px = list_w + 1
            pw = w - px - 1
            for y in range(1, 1 + lh):
                self.safe_addstr(y, list_w, "│", self.color(7))
            cur = self.current()
            if cur:
                for row, (text, cp) in enumerate(self.preview_lines(cur, pw, lh)):
                    attr = self.color(cp) if cp else 0
                    if cp == 1:
                        attr |= curses.A_BOLD
                    self.safe_addstr(1 + row, px, text, attr, maxw=pw)

        # status bar
        cur = self.current()
        info = ""
        if cur:
            perms = stat.filemode(cur.mode) if cur.mode else "?"
            mtime = time.strftime("%Y-%m-%d %H:%M", time.localtime(cur.mtime)) if cur.mtime else ""
            info = f" {perms}  {mtime}  {'' if cur.is_dir else human_size(cur.size)}"
        right = f"{self.cursor + 1 if self.entries else 0}/{len(self.entries)}  sort:{SORT_MODES[self.sort_mode]}{'↓' if self.sort_reverse else ''}"
        if self.show_hidden:
            right += "  +hidden"
        if self.clipboard:
            right += f"  clip:{len(self.clipboard)}({self.clip_op})"
        right += "  ?:help "
        bar = info.ljust(max(0, w - len(right))) + right
        self.safe_addstr(h - 2, 0, bar[:w].ljust(w), self.color(6))

        # message line
        if self.message:
            self.safe_addstr(h - 1, 0, self.message)
        self.scr.refresh()

    def show_help(self):
        self.scr.erase()
        h, w = self.scr.getmaxyx()
        self.safe_addstr(0, 0, " fx — keys ".ljust(w), self.color(6) | curses.A_BOLD)
        for i, (k, d) in enumerate(HELP):
            if 2 + i >= h - 1:
                break
            self.safe_addstr(2 + i, 2, k.ljust(24), curses.A_BOLD)
            self.safe_addstr(2 + i, 26, d)
        self.safe_addstr(h - 1, 0, "Press any key to return")
        self.scr.refresh()
        self.scr.get_wch()

    # ---------- main loop ----------
    def run(self):
        while True:
            self.draw()
            try:
                ch = self.scr.get_wch()
            except curses.error:
                continue
            except KeyboardInterrupt:
                return
            self.message = ""
            n = len(self.entries)
            lh = self.list_height()

            if ch in ("q", "Q"):
                return
            elif ch in ("j", curses.KEY_DOWN):
                self.cursor = min(n - 1, self.cursor + 1)
            elif ch in ("k", curses.KEY_UP):
                self.cursor = max(0, self.cursor - 1)
            elif ch in ("g", curses.KEY_HOME):
                self.cursor = 0
            elif ch in ("G", curses.KEY_END):
                self.cursor = n - 1
            elif ch in (curses.KEY_NPAGE, "\x06", "\x04"):
                self.cursor = min(n - 1, self.cursor + lh)
            elif ch in (curses.KEY_PPAGE, "\x02", "\x15"):
                self.cursor = max(0, self.cursor - lh)
            elif ch in ("l", "\n", "\r", curses.KEY_ENTER, curses.KEY_RIGHT):
                self.open_current()
            elif ch in ("h", curses.KEY_LEFT, curses.KEY_BACKSPACE, "\x7f", "\b"):
                self.go_parent()
            elif ch == "~":
                self.chdir(os.path.expanduser("~"))
            elif ch == ".":
                self.show_hidden = not self.show_hidden
                self.load(select=self.current().name if self.current() else None)
            elif ch == "s":
                self.sort_mode = (self.sort_mode + 1) % len(SORT_MODES)
                self.load(select=self.current().name if self.current() else None)
            elif ch == "r":
                self.sort_reverse = not self.sort_reverse
                self.load(select=self.current().name if self.current() else None)
            elif ch == "/":
                f = self.prompt("/", self.filter)
                self.filter = "" if f is None else f
                self.load()
            elif ch == "\x1b":
                if self.filter:
                    self.filter = ""
                    self.load()
                self.marked.clear()
            elif ch == " ":
                cur = self.current()
                if cur:
                    self.marked ^= {cur.path}
                    self.cursor = min(n - 1, self.cursor + 1)
            elif ch == "a":
                self.new_file()
            elif ch == "A":
                self.new_dir()
            elif ch == "R":
                self.rename()
            elif ch == "D":
                self.delete()
            elif ch == "y":
                self.yank("copy")
            elif ch == "x":
                self.yank("cut")
            elif ch == "p":
                self.paste()
            elif ch == "e":
                cur = self.current()
                if cur:
                    self.edit(cur.path)
            elif ch == "o":
                cur = self.current()
                if cur:
                    self.open_system(cur.path)
            elif ch == "!":
                self.shell()
            elif ch == "?":
                self.show_help()
            elif ch == curses.KEY_RESIZE:
                curses.update_lines_cols()
            self.clamp()


def main():
    args = sys.argv[1:]
    choosedir = None
    if "--choosedir" in args:
        i = args.index("--choosedir")
        if i + 1 >= len(args):
            sys.exit("--choosedir needs a file argument")
        choosedir = args[i + 1]
        del args[i:i + 2]
    if args and args[0] in ("-h", "--help"):
        print(__doc__)
        return
    start = args[0] if args else "."
    if not os.path.isdir(start):
        sys.exit(f"fx: not a directory: {start}")

    os.environ.setdefault("ESCDELAY", "25")
    result = {}

    def wrapped(scr):
        ex = Explorer(scr, start)
        ex.run()
        result["cwd"] = ex.cwd

    curses.wrapper(wrapped)
    if choosedir and "cwd" in result:
        with open(choosedir, "w") as f:
            f.write(result["cwd"])


if __name__ == "__main__":
    main()
