"""Filesystem model and operations. No curses in here."""

import os
import shutil
import stat

SORT_MODES = ["name", "size", "modified"]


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

    in_archive = False

    @property
    def is_exec(self):
        return bool(self.mode & stat.S_IXUSR) and not self.is_dir

    def local_path(self):
        return self.path


def list_entries(directory, show_hidden=False, name_filter="", sort_mode="name", reverse=False):
    """Returns (entries, error message or None). Directories come first."""
    error = None
    try:
        names = os.listdir(directory)
    except OSError as e:
        names, error = [], f"Cannot read {directory}: {e.strerror}"
    if not show_hidden:
        names = [n for n in names if not n.startswith(".")]
    if name_filter:
        f = name_filter.lower()
        names = [n for n in names if f in n.lower()]
    return arrange([Entry(directory, n) for n in names], True, "", sort_mode, reverse), error


def arrange(entries, show_hidden=False, name_filter="", sort_mode="name", reverse=False):
    """Filter and sort entries (anything with name/size/mtime/is_dir); folders first."""
    if not show_hidden:
        entries = [e for e in entries if not e.name.startswith(".")]
    if name_filter:
        f = name_filter.lower()
        entries = [e for e in entries if f in e.name.lower()]
    if sort_mode == "size":
        key = lambda e: (e.size, e.name.lower())
    elif sort_mode == "modified":
        key = lambda e: (e.mtime, e.name.lower())
    else:
        key = lambda e: e.name.lower()
    entries = sorted(entries, key=key, reverse=reverse)
    entries.sort(key=lambda e: not e.is_dir)
    return entries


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


def paste_paths(paths, op, directory):
    """Copy or move paths into directory. Returns (done, errors, last name)."""
    done, errors, last = 0, [], None
    for src in paths:
        name = os.path.basename(src)
        real_src = os.path.realpath(src)
        if os.path.isdir(src) and (os.path.realpath(directory) + os.sep).startswith(real_src + os.sep):
            errors.append(f"{name}: cannot paste a directory into itself")
            continue
        dest = unique_dest(directory, name)
        try:
            if op == "cut":
                shutil.move(src, dest)
            elif os.path.isdir(src) and not os.path.islink(src):
                shutil.copytree(src, dest, symlinks=True)
            else:
                shutil.copy2(src, dest, follow_symlinks=False)
            done += 1
            last = os.path.basename(dest)
        except (OSError, shutil.Error) as e:
            errors.append(f"{name}: {getattr(e, 'strerror', None) or e}")
    return done, errors, last
