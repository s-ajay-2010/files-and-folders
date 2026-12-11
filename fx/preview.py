"""Preview pane contents: a list of (text, theme role) lines."""

import os
import stat

from .fs import human_size

PREVIEW_BYTES = 64 * 1024


def build_preview(entry, height, show_hidden=False):
    if entry.broken:
        try:
            return [("broken link -> " + os.readlink(entry.path), "broken")]
        except OSError:
            return [("unreadable", "error")]
    if entry.is_dir:
        return _dir_preview(entry.path, height, show_hidden)
    if not stat.S_ISREG(entry.mode):
        return [("(special file)", "dim")]
    return _file_preview(entry, height)


def _dir_preview(path, height, show_hidden):
    try:
        names = sorted(os.listdir(path), key=str.lower)
    except OSError as ex:
        return [(ex.strerror or "unreadable", "error")]
    if not show_hidden:
        names = [n for n in names if not n.startswith(".")]
    if not names:
        return [("(empty)", "dim")]
    out = []
    for n in names[:height]:
        isdir = os.path.isdir(os.path.join(path, n))
        out.append((n + ("/" if isdir else ""), "dir" if isdir else "text"))
    return out


def _file_preview(entry, height):
    try:
        with open(entry.path, "rb") as f:
            data = f.read(PREVIEW_BYTES)
    except OSError as ex:
        return [(ex.strerror or "unreadable", "error")]
    return bytes_preview(data, entry.size, height)


def bytes_preview(data, size, height):
    """Text preview of the first bytes of a file."""
    if b"\x00" in data:
        return [(f"binary file, {human_size(size)}", "dim")]
    text = data.decode("utf-8", errors="replace").expandtabs(4)
    out = []
    for line in text.splitlines():
        out.append((line, "text"))
        if len(out) >= height:
            break
    return out or [("(empty file)", "dim")]


def text_lines(text, height, role="text"):
    out = [(line.expandtabs(4), role) for line in text.splitlines()[:height]]
    return out or [("(no text)", "dim")]


def archive_lines(archive, height):
    """A summary of an archive, then its top-level contents."""
    count, total = archive.summary()
    out = [(f"{archive.kind} archive · {count} file{'s' if count != 1 else ''} · "
            f"{human_size(total)} unpacked", "dim"), ("", "text")]
    top = sorted(archive.children(""), key=lambda m: (not m.is_dir, m.name.lower()))
    for m in top[:max(0, height - 3)]:
        out.append((m.name + "/" if m.is_dir else m.name, "dir" if m.is_dir else "text"))
    if len(top) > height - 3 > 0:
        out.append((f"… {len(top) - (height - 3)} more", "dim"))
    out.append(("Enter to look inside", "dim"))
    return out


class PreviewCache:
    def __init__(self):
        self.key, self.lines = None, []

    def get(self, entry, height, show_hidden):
        key = (entry.path, entry.mtime, height, show_hidden)
        if key != self.key:
            self.key, self.lines = key, build_preview(entry, height, show_hidden)
        return self.lines

    def clear(self):
        self.key = None
