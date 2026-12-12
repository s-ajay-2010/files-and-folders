"""Filesystem model and operations. No curses in here."""

import os
import shutil
import stat
from operator import attrgetter

SORT_MODES = ["name", "size", "modified", "type"]
# the sort menu: (mode, reverse, label); dates and sizes offer the useful end first
SORT_CHOICES = [
    ("name", False, "Name (A → Z)"),
    ("name", True, "Name (Z → A)"),
    ("modified", True, "Date modified (newest first)"),
    ("modified", False, "Date modified (oldest first)"),
    ("size", True, "Size (largest first)"),
    ("size", False, "Size (smallest first)"),
    ("type", False, "Type (by extension)"),
    ("type", True, "Type (by extension, reversed)"),
]


def sort_label(mode, reverse):
    """'Date modified (newest first)' and so on, for messages and the menu."""
    for m, r, label in SORT_CHOICES:
        if (m, r) == (mode, reverse):
            return label
    return f"{mode}{' (reversed)' if reverse else ''}"


def human_size(n):
    for unit in ("B", "K", "M", "G", "T"):
        if n < 1024:
            return f"{n:.0f}{unit}" if unit == "B" else f"{n:.1f}{unit}"
        n /= 1024
    return f"{n:.1f}P"


class Entry:
    __slots__ = ("name", "path", "is_dir", "is_link", "size", "mtime", "mode", "broken", "lower")

    def __init__(self, directory, name):
        path = os.path.join(directory, name)
        try:
            lst = os.lstat(path)
        except OSError:
            lst = None
        self._fill(name, path, lst)

    @classmethod
    def from_dirent(cls, de):
        """From an os.scandir() entry: its lstat is usually free (cached)."""
        e = cls.__new__(cls)
        try:
            lst = de.stat(follow_symlinks=False)
        except OSError:
            lst = None
        e._fill(de.name, de.path, lst)
        return e

    def _fill(self, name, path, lst):
        self.name, self.path, self.lower = name, path, name.lower()
        self.is_link = lst is not None and stat.S_ISLNK(lst.st_mode)
        self.broken = lst is None
        st = lst
        if self.is_link:  # only links need a second look, at what they point to
            try:
                st = os.stat(path)
            except OSError:
                self.broken = True
        if st is None:
            self.is_dir, self.size, self.mtime, self.mode = False, 0, 0, 0
        else:
            self.is_dir = stat.S_ISDIR(st.st_mode) and not self.broken
            self.size, self.mtime, self.mode = st.st_size, st.st_mtime, st.st_mode

    in_archive = False

    @property
    def is_exec(self):
        return bool(self.mode & stat.S_IXUSR) and not self.is_dir

    def local_path(self):
        return self.path


def read_dir(directory):
    """Every entry in directory (hidden ones too). Returns (entries, error or None)."""
    try:
        with os.scandir(directory) as it:
            return [Entry.from_dirent(de) for de in it], None
    except OSError as e:
        return [], f"Cannot read {directory}: {e.strerror}"


class DirCache:
    """Recently read folders, so filtering, sorting and coming back are instant.

    A cached listing is used while the folder's own mtime (nanoseconds) is
    unchanged, so files added, removed or renamed always show up. A file's
    size can change without its folder changing, so listings also expire
    after max_age seconds."""

    def __init__(self, capacity=16, max_age=10.0):
        self.capacity, self.max_age = capacity, max_age
        self.entries = {}  # path -> (mtime_ns, time read, entries)

    def get(self, directory, fresh=False):
        import time
        try:
            mtime = os.stat(directory).st_mtime_ns
        except OSError as e:
            return [], f"Cannot read {directory}: {e.strerror}"
        hit = self.entries.get(directory)
        now = time.monotonic()
        if not fresh and hit and hit[0] == mtime and now - hit[1] < self.max_age:
            return hit[2], None
        entries, error = read_dir(directory)
        if error is None:
            self.entries.pop(directory, None)
            self.entries[directory] = (mtime, now, entries)
            while len(self.entries) > self.capacity:
                self.entries.pop(next(iter(self.entries)))
        return entries, error


def _by_type(e):
    """Extension first (files without one come first), then the name."""
    lower = e.lower
    dot = lower.rfind(".")
    return (lower[dot + 1:] if dot > 0 else "", lower)


_BY = {"name": attrgetter("lower"), "size": attrgetter("size", "lower"),
       "modified": attrgetter("mtime", "lower"), "type": _by_type}


def arrange(entries, show_hidden=False, name_filter="", sort_mode="name", reverse=False):
    """Filter and sort entries (anything with name, lower, size, mtime, is_dir);
    folders first. Written for speed: 20,000 entries take a few milliseconds."""
    if not show_hidden:
        entries = [e for e in entries if e.name[:1] != "."]
    if name_filter:
        f = name_filter.lower()
        entries = [e for e in entries if f in e.lower]
    entries = sorted(entries, key=_BY.get(sort_mode, _BY["name"]), reverse=reverse)
    return [e for e in entries if e.is_dir] + [e for e in entries if not e.is_dir]


def check_name(name):
    """Returns an error message, or None if name is usable as a file name."""
    if not name or name in (".", "..") or "/" in name:
        return "Invalid name"
    return None


def make_file(directory, name):
    path = os.path.join(directory, name)
    if os.path.lexists(path):
        raise FileExistsError(f"Already exists: {name}")
    open(path, "x").close()


def make_dir(directory, name):
    os.mkdir(os.path.join(directory, name))


def rename(path, new_name):
    dest = os.path.join(os.path.dirname(path), new_name)
    if os.path.lexists(dest):
        raise FileExistsError(f"Already exists: {new_name}")
    os.rename(path, dest)


def delete_paths(paths):
    """Returns the number of paths that failed."""
    failed = 0
    for p in paths:
        try:
            if os.path.isdir(p) and not os.path.islink(p):
                shutil.rmtree(p)
            else:
                os.remove(p)
        except OSError:
            failed += 1
    return failed


def unique_dest(directory, name):
    dest = os.path.join(directory, name)
    if not os.path.lexists(dest):
        return dest
    base, ext = os.path.splitext(name)
    i = 1
    while True:
        cand = os.path.join(directory, f"{base} (copy{'' if i == 1 else ' ' + str(i)}){ext}")
        if not os.path.lexists(cand):
            return cand
        i += 1
