"""Read-only access to archives, so fx can browse inside them like folders.

  zip family   zip, jar, apk, whl, epub, cbz, docx/xlsx/pptx, odt/ods/odp …  (zipfile)
  tar family   tar, tar.gz/tgz, tar.bz2, tar.xz, tar.zst                     (tarfile)
  single file  .gz .bz2 .xz .zst: one member, the decompressed file
  7-Zip        7z, rar, iso, cab, deb, rpm, cpio … when the 7z program exists

Members are read on demand; MemberCache extracts one to a private temporary
folder when something needs a real file (picture decoders, PDF tools, your
editor). Nothing in an archive is ever changed."""

import atexit
import bz2
import gzip
import hashlib
import lzma
import os
import posixpath
import shutil
import stat
import subprocess
import tarfile
import tempfile
import threading
import time
import zipfile

from .errors import PreviewError

try:
    from compression import zstd  # Python 3.14+
except ImportError:
    zstd = None

ZIP_EXTS = {".zip", ".jar", ".war", ".ear", ".apk", ".aar", ".whl", ".egg", ".epub", ".cbz",
            ".xpi", ".crx", ".nupkg", ".vsix", ".ipa", ".docx", ".xlsx", ".pptx", ".odt",
            ".ods", ".odp", ".odg", ".kmz", ".3mf", ".sketch"}
TAR_EXTS = {".tar", ".tgz", ".tbz", ".tbz2", ".txz", ".tzst", ".tar.gz", ".tar.bz2", ".tar.xz",
            ".tar.zst", ".tar.zstd"}
SINGLE_EXTS = {".gz": gzip.open, ".bz2": bz2.open, ".xz": lzma.open, ".lzma": lzma.open}
if zstd:
    SINGLE_EXTS[".zst"] = zstd.open
SEVENZIP_EXTS = {".7z", ".rar", ".iso", ".cab", ".deb", ".rpm", ".cpio", ".arj", ".lzh",
                 ".wim", ".msi", ".dmg", ".vhd"}

PREVIEW_LIMIT = 64 * 1024


class ArchiveError(PreviewError):
    pass


def _ext(name):
    low = name.lower()
    for double in (".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tar.zstd"):
        if low.endswith(double):
            return double
    return os.path.splitext(low)[1]


def sevenzip():
    return shutil.which("7z") or shutil.which("7zz") or shutil.which("7za")


def is_archive(name):
    ext = _ext(name)
    return (ext in ZIP_EXTS or ext in TAR_EXTS or ext in SINGLE_EXTS
            or (ext in SEVENZIP_EXTS and sevenzip() is not None))


def open_archive(path):
    ext = _ext(os.path.basename(path))
    try:
        if ext in TAR_EXTS:
            return TarArchive(path)
        if ext in ZIP_EXTS:
            return ZipArchive(path)
        if ext in SINGLE_EXTS:
            return SingleArchive(path, SINGLE_EXTS[ext])
        if ext in SEVENZIP_EXTS and sevenzip():
            return SevenZipArchive(path)
    except ArchiveError:
        raise
    except (OSError, EOFError, zipfile.BadZipFile, tarfile.TarError, lzma.LZMAError) as e:
        raise ArchiveError(getattr(e, "strerror", None) or str(e) or e.__class__.__name__)
    raise ArchiveError("not an archive fx can open")


def clean_name(name):
    """Normalise a member path; drop '..', '.', empty parts and leading '/'."""
    parts = [p for p in name.replace("\\", "/").split("/") if p not in ("", ".", "..")]
    return "/".join(parts)


class Member:
    __slots__ = ("name", "is_dir", "size", "mtime", "mode", "link", "raw")

    def __init__(self, name, is_dir=False, size=0, mtime=0, mode=0, link=None, raw=None):
        self.name, self.is_dir, self.size, self.mtime = name, is_dir, size, mtime
        self.mode = mode or ((stat.S_IFDIR | 0o755) if is_dir else (stat.S_IFREG | 0o644))
        self.link = link  # symlink target, if the member is a link
        self.raw = raw    # the backend's own member object or name


class Archive:
    kind = "archive"

    def __init__(self, path):
        self.path = path
        self.mtime = os.stat(path).st_mtime
        self.index = {}
        for m in self._list():
            name = clean_name(m.name)
            if not name:
                continue
            m.name = name
            self.index[name] = m
            parent = posixpath.dirname(name)
            while parent and parent not in self.index:  # folders the archive only implies
                self.index[parent] = Member(parent, is_dir=True)
                parent = posixpath.dirname(parent)

    # ---------- backend hooks ----------
    def _list(self):
        raise NotImplementedError

    def _read(self, member, limit):
        raise NotImplementedError

    # ---------- queries ----------
    def children(self, prefix):
        """Direct children of folder prefix ('' is the top)."""
        kids = self.__dict__.get("_kids")
        if kids is None:  # built once: big archives would otherwise be scanned per folder
            kids = self._kids = {}
            for name, m in self.index.items():
                kids.setdefault(posixpath.dirname(name), []).append(m)
        return list(kids.get(prefix.strip("/"), ()))

    def files(self):
        return [m for m in self.index.values() if not m.is_dir]

    def summary(self):
        files = self.files()
        return len(files), sum(m.size for m in files)

    def read(self, name, limit=None):
        m = self.index.get(name)
        if m is None or m.is_dir:
            raise ArchiveError("not a file")
        if m.link is not None:
            raise ArchiveError(f"symlink to {m.link}")
        try:
            return self._read(m, limit)
        except ArchiveError:
            raise
        except RuntimeError as e:  # zipfile: encrypted member
            raise ArchiveError("encrypted" if "encrypt" in str(e).lower() or "password" in str(e).lower() else str(e))
        except (OSError, EOFError, zipfile.BadZipFile, tarfile.TarError, lzma.LZMAError) as e:
            raise ArchiveError(getattr(e, "strerror", None) or str(e) or e.__class__.__name__)

    def extract(self, name, dest):
        """Write member name (a file, or a folder with everything in it) to dest."""
        m = self.index[name]
        if not m.is_dir:
            if m.link is not None:
                return  # symlinks are not recreated
            with open(dest, "wb") as f:
                f.write(self.read(name))
            if m.mtime:
                os.utime(dest, (m.mtime, m.mtime))
            return
        os.makedirs(dest, exist_ok=True)
        for child in self.children(name):
            self.extract(child.name, os.path.join(dest, posixpath.basename(child.name)))


class ZipArchive(Archive):
    kind = "ZIP"

    def _list(self):
        with zipfile.ZipFile(self.path) as z:
            out = []
            for info in z.infolist():
                mode = info.external_attr >> 16
                link = None
                if stat.S_ISLNK(mode):
                    link = "?"
                out.append(Member(info.filename, info.is_dir(), info.file_size,
                                  time.mktime(info.date_time + (0, 0, -1)) if info.date_time[0] > 1980 else 0,
                                  mode if mode and not stat.S_ISLNK(mode) else 0, link, info.filename))
            return out

    def _read(self, member, limit):
        with zipfile.ZipFile(self.path) as z:
            info = z.getinfo(member.raw)
            if info.flag_bits & 1:
                raise ArchiveError("encrypted")
            with z.open(info) as f:
                return f.read(-1 if limit is None else limit)


class TarArchive(Archive):
    kind = "TAR"

    def _list(self):
        with tarfile.open(self.path, "r:*") as t:
            out = []
            for ti in t.getmembers():
                if not (ti.isfile() or ti.isdir() or ti.issym() or ti.islnk()):
                    continue  # devices, fifos: skip
                link = ti.linkname if ti.issym() else None
                out.append(Member(ti.name, ti.isdir(), ti.size, ti.mtime,
                                  (stat.S_IFDIR if ti.isdir() else stat.S_IFREG) | (ti.mode & 0o7777),
                                  link, ti.name))
            return out

    def _read(self, member, limit):
        with tarfile.open(self.path, "r:*") as t:
            f = t.extractfile(member.raw)
            if f is None:
                raise ArchiveError("cannot read this member")
            return f.read(-1 if limit is None else limit)


class SingleArchive(Archive):
    """A single compressed file: one member, the decompressed content."""

    def __init__(self, path, opener):
        self.opener = opener
        self.kind = os.path.splitext(path)[1][1:].upper()
        super().__init__(path)

    def _list(self):
        st = os.stat(self.path)
        name = os.path.splitext(os.path.basename(self.path))[0] or "content"
        size = 0
        if self.opener is gzip.open:  # gzip stores the size (mod 4 GiB) at the end
            with open(self.path, "rb") as f:
                f.seek(-4, os.SEEK_END)
                size = int.from_bytes(f.read(4), "little")
        return [Member(name, False, size, st.st_mtime, 0, None, name)]

    def _read(self, member, limit):
        with self.opener(self.path, "rb") as f:
            return f.read(-1 if limit is None else limit)


class SevenZipArchive(Archive):
    kind = "7-Zip"

    def _list(self):
        try:
            out = subprocess.run([sevenzip(), "l", "-slt", "-ba", "-sccUTF-8", "-p", self.path],
                                 capture_output=True, timeout=30).stdout.decode("utf-8", "replace")
        except (OSError, subprocess.SubprocessError) as e:
            raise ArchiveError(f"7z failed ({e.__class__.__name__})")
        members, block = [], {}
        for line in out.splitlines() + [""]:
            if not line.strip():
                if "Path" in block:
                    attrs = block.get("Attributes", "")
                    is_dir = block.get("Folder") == "+" or attrs.startswith("D")
                    try:
                        mtime = time.mktime(time.strptime(block.get("Modified", "")[:19], "%Y-%m-%d %H:%M:%S"))
                    except ValueError:
                        mtime = 0
                    size = int(block.get("Size") or 0) if block.get("Size", "").isdigit() else 0
                    members.append(Member(block["Path"], is_dir, size, mtime, 0, None, block["Path"]))
                block = {}
            elif " = " in line:
                k, v = line.split(" = ", 1)
                block[k.strip()] = v
        if not members and out.strip() == "":
            raise ArchiveError("7z could not list it")
        return members

    def _read(self, member, limit):
        cmd = [sevenzip(), "x", "-so", "-sccUTF-8", "-spd", "-p", self.path, "--", member.raw]
        try:
            with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as p:
                data = p.stdout.read(-1 if limit is None else limit)
                if limit is not None:
                    p.kill()
                return data
        except OSError as e:
            raise ArchiveError(f"7z failed ({e.strerror})")


# ---------------------------------------------------------------------------
# Entries shown in the file list for archive members
# ---------------------------------------------------------------------------

class MemberEntry:
    """Looks like fs.Entry to the explorer, but lives inside an archive."""

    in_archive = True
    is_link = False
    broken = False

    def __init__(self, archive, member, cache):
        self.archive, self.member, self.cache = archive, member, cache
        self.name = posixpath.basename(member.name)
        self.lower = self.name.lower()  # sort/filter key, like fs.Entry
        self.path = f"{archive.path}::{member.name}"  # unique id, not a real path
        self.is_dir = member.is_dir
        self.size, self.mtime, self.mode = member.size, member.mtime or archive.mtime, member.mode

    @property
    def is_exec(self):
        return bool(self.mode & stat.S_IXUSR) and not self.is_dir

    def local_path(self):
        """A real file with this member's content (extracted on first use)."""
        return self.cache.materialize(self.archive, self.member.name)

    def head(self, limit=PREVIEW_LIMIT):
        return self.archive.read(self.member.name, limit)


class MemberCache:
    """Private temporary folder for extracted members, removed when fx exits."""

    MAX_MEMBER = 512 * 1024 * 1024

    def __init__(self):
        self.root = None
        self.lock = threading.Lock()

    def materialize(self, archive, name):
        member = archive.index[name]
        if member.size > self.MAX_MEMBER:
            raise ArchiveError("too large to extract for preview")
        with self.lock:
            if self.root is None:
                self.root = tempfile.mkdtemp(prefix="fx-archive-")
                atexit.register(shutil.rmtree, self.root, True)
            digest = hashlib.sha1(f"{archive.path}\0{archive.mtime}\0{name}".encode()).hexdigest()[:16]
            folder = os.path.join(self.root, digest)
            dest = os.path.join(folder, posixpath.basename(name) or "member")
            if os.path.exists(dest):
                return dest
            os.makedirs(folder, exist_ok=True)
        tmp = dest + ".part"
        archive.extract(name, tmp)
        os.chmod(tmp, 0o400)  # a read-only copy: edits would be lost anyway
        os.replace(tmp, dest)
        return dest


# ---------------------------------------------------------------------------
# Creating archives
# ---------------------------------------------------------------------------

CREATE_FORMATS = {".zip": None, ".tar": "w", ".tar.gz": "w:gz", ".tgz": "w:gz",
                  ".tar.bz2": "w:bz2", ".tar.xz": "w:xz", ".txz": "w:xz"}
if zstd:
    CREATE_FORMATS[".tar.zst"] = "w:zst"


def create_format(name):
    """The extension of name that fx can create, or None."""
    ext = _ext(name)
    return ext if ext in CREATE_FORMATS else None


class _Counting:
    """A file wrapper that reports progress to a job and stops when cancelled."""

    def __init__(self, f, job):
        self.f, self.job = f, job

    def read(self, n=-1):
        self.job.check()
        data = self.f.read(n if n and n > 0 else 1024 * 1024)
        self.job.done_bytes += len(data)
        return data


def create(paths, dest, job):
    """Pack paths (files or folders) into dest; the format comes from its extension."""
    fmt = create_format(os.path.basename(dest))
    if fmt is None:
        raise ArchiveError("unknown archive type")
    items = []  # (path on disk, name in archive)
    for p in paths:
        base = os.path.dirname(os.path.abspath(p))
        items.append((p, os.path.relpath(p, base)))
        if os.path.isdir(p) and not os.path.islink(p):
            for root, dirs, files in os.walk(p):
                dirs.sort()
                for d in dirs:
                    full = os.path.join(root, d)
                    items.append((full, os.path.relpath(full, base)))
                for f in sorted(files):
                    full = os.path.join(root, f)
                    items.append((full, os.path.relpath(full, base)))
    if fmt == ".zip":
        with zipfile.ZipFile(dest, "x", zipfile.ZIP_DEFLATED) as z:
            for path, arc in items:
                job.check()
                if os.path.islink(path):
                    continue
                info = zipfile.ZipInfo.from_file(path, arc)
                if info.is_dir():
                    z.writestr(info, b"")
                    continue
                info.compress_type = zipfile.ZIP_DEFLATED
                with open(path, "rb") as src, z.open(info, "w") as out:
                    reader = _Counting(src, job)
                    while chunk := reader.read():
                        out.write(chunk)
                job.done_files += 1
    else:
        with tarfile.open(dest, "x" + CREATE_FORMATS[fmt][1:] if CREATE_FORMATS[fmt] != "w" else "x") as t:
            for path, arc in items:
                job.check()
                ti = t.gettarinfo(path, arc)
                if ti.isreg():
                    with open(path, "rb") as src:
                        t.addfile(ti, _Counting(src, job))
                    job.done_files += 1
                else:
                    t.addfile(ti)
