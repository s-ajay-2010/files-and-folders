"""Details about one entry, for the info popup (i). No curses.

Returns (label, value) rows: type, sizes, dates, permissions, owner, link
target, git state, and details for pictures, PDFs, video/audio and archives."""

import grp
import mimetypes
import os
import pwd
import shutil
import stat
import subprocess
import time

from .fs import human_size


def _when(t):
    return time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(t)) if t else "?"


def file_type(path):
    if shutil.which("file"):
        try:
            out = subprocess.run(["file", "-b", path], capture_output=True, timeout=5)
            text = out.stdout.decode(errors="replace").strip()
            if text:
                return text
        except (OSError, subprocess.SubprocessError):
            pass
    return mimetypes.guess_type(path)[0] or "unknown"


def describe(explorer, entry):
    rows = [("Name", entry.name)]
    if entry.in_archive:
        rows += [("Inside", f"{entry.archive.kind} archive {entry.archive.path}"),
                 ("Path in archive", entry.member.name),
                 ("Size", human_size(entry.size) + f" ({entry.size:,} bytes, unpacked)"),
                 ("Modified", _when(entry.mtime))]
        return rows
    path = entry.path
    try:
        st = os.lstat(path)
    except OSError as e:
        return rows + [("Error", e.strerror or str(e))]
    rows.append(("Location", os.path.dirname(path)))
    if entry.is_link:
        try:
            rows.append(("Link to", os.readlink(path) + ("  (missing)" if entry.broken else "")))
        except OSError:
            pass
    rows.append(("Type", "folder" if entry.is_dir else file_type(path)))
    if entry.is_dir:
        total = explorer.sizer.size(path, entry.mtime)
        try:
            count = len(os.listdir(path))
        except OSError:
            count = "?"
        rows.append(("Contains", f"{count} item(s)"))
        size_keys = explorer.cfg.keymap.keys_for("dir_sizes")
        rows.append(("Size", f"{human_size(total)} ({total:,} bytes)" if total is not None else
                     "not calculated yet" + (f" (press {size_keys[0]} in the list)" if size_keys else "")))
    else:
        rows.append(("Size", f"{human_size(st.st_size)} ({st.st_size:,} bytes)"))
    rows += [("Modified", _when(st.st_mtime)), ("Accessed", _when(st.st_atime)),
             ("Changed", _when(st.st_ctime)),
             ("Permissions", f"{stat.filemode(st.st_mode)}  ({oct(stat.S_IMODE(st.st_mode))[2:]})")]
    try:
        owner = pwd.getpwuid(st.st_uid).pw_name
    except KeyError:
        owner = str(st.st_uid)
    try:
        group = grp.getgrgid(st.st_gid).gr_name
    except KeyError:
        group = str(st.st_gid)
    rows.append(("Owner", f"{owner} : {group}"))
    git = explorer.git_state(entry)
    if git:
        rows.append(("Git", git))
    rows += _details(entry)
    return rows


def _details(entry):
    from . import archives, media, pdf
    from .images import is_image
    try:
        if media.is_media(entry.name):
            i = media.probe(entry.path)
            out = [("Media", i.summary())]
            out += [(k.capitalize(), v) for k, v in i.tags.items() if k in ("title", "artist", "album")]
            return out
        if pdf.is_pdf(entry.name):
            i = pdf.info(entry.path)
            return [("PDF", f"{i['pages']} page(s)" + (f" · {i['title']}" if i["title"] else ""))]
        if archives.is_archive(entry.name):
            a = archives.open_archive(entry.path)
            count, total = a.summary()
            return [("Archive", f"{a.kind}, {count} file(s), {human_size(total)} unpacked")]
        if is_image(entry.name):
            try:
                from PIL import Image
                with Image.open(entry.path) as img:
                    return [("Picture", f"{img.size[0]}×{img.size[1]} {img.format} {img.mode}")]
            except Exception:
                return []
    except Exception as e:  # details are a bonus; never fail the popup
        return [("Details", f"unavailable ({e})")]
    return []
