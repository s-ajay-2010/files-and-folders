"""Move files to the trash and back, following the freedesktop.org Trash spec.

Desktop file managers (GNOME Files, Dolphin, Thunar …) and trash-cli read
the same folders, so anything fx trashes shows up in your desktop's trash.

  same filesystem as your home:  $XDG_DATA_HOME/Trash/{files,info}
  another filesystem:            <mount point>/.Trash/<uid>  (if the admin made one)
                                 or <mount point>/.Trash-<uid>
Each trashed item gets a .trashinfo file recording where it came from and
when, so it can be restored."""

import datetime
import os
import stat
import urllib.parse

from .errors import PreviewError


class TrashError(PreviewError):
    pass


class TrashedItem:
    def __init__(self, original, trashed, info):
        self.original, self.trashed, self.info = original, trashed, info


def home_trash():
    base = os.environ.get("XDG_DATA_HOME") or os.path.expanduser("~/.local/share")
    return os.path.join(base, "Trash")


def mount_point(path):
    path = os.path.realpath(path)
    dev = os.lstat(path).st_dev
    while True:
        parent = os.path.dirname(path)
        if parent == path or os.lstat(parent).st_dev != dev:
            return path
        path = parent


def _ensure(trash):
    for sub in ("files", "info"):
        os.makedirs(os.path.join(trash, sub), mode=0o700, exist_ok=True)
    return trash


def _trash_for(path):
    """(trash folder, top dir or None for the home trash)."""
    home = home_trash()
    parent_dev = os.lstat(os.path.dirname(os.path.abspath(path)) or ".").st_dev
    try:
        os.makedirs(home, mode=0o700, exist_ok=True)
        if os.lstat(home).st_dev == parent_dev:
            return _ensure(home), None
    except OSError:
        pass
    top = mount_point(os.path.dirname(os.path.abspath(path)))
    uid = str(os.getuid())
    shared = os.path.join(top, ".Trash")
    try:  # spec: use $top/.Trash/$uid only if .Trash is a real, sticky folder
        st = os.lstat(shared)
        if stat.S_ISDIR(st.st_mode) and not stat.S_ISLNK(st.st_mode) and st.st_mode & stat.S_ISVTX:
            return _ensure(os.path.join(shared, uid)), top
    except OSError:
        pass
    try:
        return _ensure(os.path.join(top, f".Trash-{uid}")), top
    except OSError as e:
        raise TrashError(f"no trash on this drive ({e.strerror}); use delete permanently instead")


def trash(path):
    """Move path to the trash. Returns a TrashedItem for restore()."""
    path = os.path.abspath(path)
    if not os.path.lexists(path):
        raise TrashError("it no longer exists")
    folder, top = _trash_for(path)
    recorded = os.path.relpath(path, top) if top else path
    name = os.path.basename(path)
    base, ext = os.path.splitext(name)
    n = 1
    while True:
        candidate = name if n == 1 else f"{base}.{n}{ext}"
        info = os.path.join(folder, "info", candidate + ".trashinfo")
        try:  # creating the info file first reserves the name (spec)
            fd = os.open(info, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            break
        except FileExistsError:
            n += 1
    when = datetime.datetime.now().strftime("%Y-%m-%dT%H:%M:%S")
    with os.fdopen(fd, "w") as f:
        f.write(f"[Trash Info]\nPath={urllib.parse.quote(recorded)}\nDeletionDate={when}\n")
    target = os.path.join(folder, "files", candidate)
    try:
        os.rename(path, target)
    except OSError as e:
        os.remove(info)
        raise TrashError(e.strerror or str(e))
    return TrashedItem(path, target, info)


def restore(item):
    if os.path.lexists(item.original):
        raise TrashError(f"{os.path.basename(item.original)} already exists again")
    os.makedirs(os.path.dirname(item.original), exist_ok=True)
    try:
        os.rename(item.trashed, item.original)
    except OSError as e:
        raise TrashError(e.strerror or str(e))
    try:
        os.remove(item.info)
    except OSError:
        pass
