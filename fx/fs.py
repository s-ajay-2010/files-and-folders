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
    """A file or folder in a listing.

    Size, dates and mode are read (one lstat) the first time something asks:
    a folder of 20,000 files lists in ~7 ms instead of ~35 ms, because only
    the rows on screen (or a sort by size or date) need them."""
    __slots__ = ("name", "path", "lower", "is_link", "_is_dir", "_st", "_size", "_broken")

    def __init__(self, directory, name):
        path = os.path.join(directory, name)
        try:
            lst = os.lstat(path)
        except OSError:
            lst = None
        self._fill(name, path, lst)

    @classmethod
    def from_dirent(cls, de):
        """From an os.scandir() entry: name, folder-or-not and link-or-not come
        free with the listing; the rest is read when first needed."""
        e = cls.__new__(cls)
        try:
            if de.is_symlink():
                raise OSError  # links: look now, at the link and its target
            e.name, e.path, e.lower = de.name, de.path, de.name.lower()
            e.is_link, e._is_dir, e._st, e._size, e._broken = False, de.is_dir(follow_symlinks=False), None, None, False
        except OSError:
            try:
                lst = de.stat(follow_symlinks=False)
            except OSError:
                lst = None
            e._fill(de.name, de.path, lst)
        return e

    def _fill(self, name, path, lst):
        self.name, self.path, self.lower = name, path, name.lower()
        self.is_link = lst is not None and stat.S_ISLNK(lst.st_mode)
        self._broken = lst is None
        self._size = None
        st = lst
        if self.is_link:  # only links need a second look, at what they point to
            try:
                st = os.stat(path)
            except OSError:
                self._broken = True
        self._st = st if st is not None else False
        self._is_dir = bool(st) and stat.S_ISDIR(st.st_mode) and not self._broken

    def _stat(self):
        st = self._st
        if st is None:  # not read yet
            try:
                st = os.lstat(self.path)
            except OSError:  # gone since the listing
                st = False
                self._broken = True
            self._st = st
        return st

    @property
    def is_dir(self):
        return self._is_dir

    @property
    def broken(self):
        self._stat()
        return self._broken

    @property
    def size(self):
        if self._size is not None:
            return self._size  # e.g. a folder's measured contents
        st = self._stat()
        return st.st_size if st else 0

    @size.setter
    def size(self, value):
        self._size = value

    @property
    def mtime(self):
        st = self._stat()
        return st.st_mtime if st else 0

    @property
    def mode(self):
        st = self._stat()
        return st.st_mode if st else 0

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
