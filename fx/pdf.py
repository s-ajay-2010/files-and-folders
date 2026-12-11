"""PDF information, text and page pictures. No curses.

Uses Poppler's command-line tools when they are installed (pdfinfo,
pdftotext, pdftoppm; pdftocairo or Ghostscript also work for pages).
Without them a small built-in parser still finds the page count, the
title and author, and the text of simple PDFs."""

import os
import re
import shutil
import subprocess
import tempfile
import zlib

from .errors import PreviewError

TIMEOUT = 20


class PDFError(PreviewError):
    pass


def is_pdf(name):
    return name.lower().endswith(".pdf")


def _run(cmd, timeout=TIMEOUT):
    try:
        r = subprocess.run(cmd, capture_output=True, timeout=timeout)
    except (OSError, subprocess.SubprocessError) as e:
        raise PDFError(f"{os.path.basename(cmd[0])} failed ({e.__class__.__name__})")
    if r.returncode != 0:
        msg = r.stderr.decode(errors="replace").strip().splitlines()
        raise PDFError(msg[-1] if msg else f"{os.path.basename(cmd[0])} failed")
    return r.stdout


def tools():
    """Which helpers are available, for messages and Settings."""
    return {name: shutil.which(name) for name in ("pdfinfo", "pdftotext", "pdftoppm", "pdftocairo", "gs")}


def can_render():
    t = tools()
    return bool(t["pdftoppm"] or t["pdftocairo"] or t["gs"])


# ---------------------------------------------------------------------------
# info
# ---------------------------------------------------------------------------

def info(path):
    """{'pages': int, 'title': str, 'author': str, 'encrypted': bool, 'via': str}"""
    if shutil.which("pdfinfo"):
        try:
            out = _run(["pdfinfo", "-enc", "UTF-8", path]).decode("utf-8", "replace")
            fields = {}
            for line in out.splitlines():
                if ":" in line:
                    k, v = line.split(":", 1)
                    fields[k.strip()] = v.strip()
            return {"pages": int(fields.get("Pages", "0") or 0), "title": fields.get("Title", ""),
                    "author": fields.get("Author", ""), "encrypted": fields.get("Encrypted", "no").startswith("yes"),
                    "via": "Poppler"}
        except (PDFError, ValueError):
            pass
    doc = BuiltinPDF(path)
    return {"pages": doc.page_count(), "title": doc.meta("Title"), "author": doc.meta("Author"),
            "encrypted": doc.encrypted, "via": "built-in"}


# ---------------------------------------------------------------------------
# text
# ---------------------------------------------------------------------------

def text(path, first=1, last=None):
    """Plain text of pages first..last (1-based). Returns (text, via)."""
    last = last or first
    if shutil.which("pdftotext"):
        try:
            out = _run(["pdftotext", "-layout", "-enc", "UTF-8", "-f", str(first), "-l", str(last), path, "-"])
            return out.decode("utf-8", "replace").replace("\f", "\n"), "Poppler"
        except PDFError:
            pass
    pages = BuiltinPDF(path).page_texts()
    if not pages:
        raise PDFError("no text found (install poppler for better results)")
    return "\n".join(pages[first - 1:last]), "built-in"


# ---------------------------------------------------------------------------
# page pictures
# ---------------------------------------------------------------------------

_tmpdir = None


def _tmp():
    global _tmpdir
    if _tmpdir is None:
        import atexit
        _tmpdir = tempfile.mkdtemp(prefix="fx-pdf-")
        atexit.register(shutil.rmtree, _tmpdir, True)
    return _tmpdir


def render_page(path, page, long_side):
    """Render one page to a PNG whose longer side is about long_side pixels.

    Returns the PNG's path (a temporary file)."""
    long_side = max(64, min(int(long_side), 4000))
    st = os.stat(path)
    base = os.path.join(_tmp(), f"{abs(hash((path, st.st_mtime, page, long_side)))}")
    png = base + ".png"
    if os.path.exists(png):
        return png
    t = tools()
    if t["pdftoppm"] or t["pdftocairo"]:
        tool = "pdftoppm" if t["pdftoppm"] else "pdftocairo"
        _run([tool, "-png", "-f", str(page), "-l", str(page), "-singlefile",
              "-scale-to", str(long_side), path, base])
    elif t["gs"]:
        # Ghostscript: render at a resolution that gives roughly long_side pixels
        _run(["gs", "-q", "-dSAFER", "-dBATCH", "-dNOPAUSE", "-sDEVICE=png16m",
              f"-dFirstPage={page}", f"-dLastPage={page}", "-r96", "-dPDFFitPage",
              f"-dDEVICEWIDTHPOINTS={long_side * 72 // 96}", f"-dDEVICEHEIGHTPOINTS={long_side * 72 // 96}",
              f"-sOutputFile={png}", path])
    else:
        raise PDFError("install poppler (pdftoppm) to see pages")
    if not os.path.exists(png):
        raise PDFError("could not render this page")
    return png


# ---------------------------------------------------------------------------
# built-in parser (fallback)
# ---------------------------------------------------------------------------

class BuiltinPDF:
    """Just enough PDF to count pages, read the title and pull simple text.

    Handles uncompressed and Flate-compressed content and object streams.
    Text in fonts with custom encodings (common in modern PDFs) may come
    out wrong; Poppler handles those properly."""

    MAX_BYTES = 64 * 1024 * 1024

    def __init__(self, path):
        with open(path, "rb") as f:
            self.data = f.read(self.MAX_BYTES)
        if not self.data.startswith(b"%PDF"):
            raise PDFError("not a PDF")
        self.encrypted = b"/Encrypt" in self.data
        self.streams = self._streams()

    def _streams(self):
        out = []
        for m in re.finditer(rb"<<(.{0,800}?)>>\s*stream\r?\n", self.data, re.S):
            start = m.end()
            end = self.data.find(b"endstream", start)
            if end < 0:
                continue
            raw = self.data[start:end].rstrip(b"\r\n")
            head = m.group(1)
            if b"/FlateDecode" in head:
                try:
                    raw = zlib.decompressobj().decompress(raw)
                except zlib.error:
                    continue
            elif b"/Filter" in head:
                continue  # images and other filters: not text
            out.append((head, raw))
        return out

    def _all(self):
        return self.data + b"".join(raw for _, raw in self.streams)

    def page_count(self):
        counts = [int(n) for n in re.findall(rb"/Type\s*/Pages\b[^>]*?/Count\s+(\d+)", self._all())]
        if counts:
            return max(counts)
        return len(re.findall(rb"/Type\s*/Page\b(?!s)", self._all()))

    def meta(self, key):
        m = re.search(rb"/" + key.encode() + rb"\s*(\((?:\\.|[^\\)])*\)|<[0-9A-Fa-f\s]*>)", self._all())
        return _decode_string(m.group(1)) if m else ""

    def page_texts(self):
        """Text of each content stream that draws text, in file order."""
        pages = []
        for head, raw in self.streams:
            if b"BT" not in raw or b"/Type" in head and b"/XObject" in head:
                continue
            t = _content_text(raw)
            if t.strip():
                pages.append(t)
        return pages


def _decode_string(tok):
    if tok.startswith(b"<"):
        hexs = re.sub(rb"\s", b"", tok[1:-1])
        if len(hexs) % 2:
            hexs += b"0"
        raw = bytes.fromhex(hexs.decode())
    else:
        raw = _unescape(tok[1:-1])
    if raw.startswith(b"\xfe\xff"):
        return raw[2:].decode("utf-16-be", "replace")
    if len(raw) >= 4 and raw[0] == 0 and all(raw[i] == 0 for i in range(0, min(len(raw), 16), 2)):
        return raw.decode("utf-16-be", "replace")  # 2-byte codes, likely Unicode
    return raw.decode("latin-1")


_ESC = {b"n": b"\n", b"r": b"\r", b"t": b"\t", b"b": b"\b", b"f": b"\f",
        b"(": b"(", b")": b")", b"\\": b"\\"}


def _unescape(s):
    out = bytearray()
    i = 0
    while i < len(s):
        c = s[i:i + 1]
        if c == b"\\" and i + 1 < len(s):
            n = s[i + 1:i + 2]
            if n in _ESC:
                out += _ESC[n]
                i += 2
                continue
            m = re.match(rb"[0-7]{1,3}", s[i + 1:i + 4])
            if m:
                out.append(int(m.group(0), 8) & 255)
                i += 1 + len(m.group(0))
                continue
            i += 2  # line continuation or unknown escape
            continue
        out += c
        i += 1
    return bytes(out)


_TOKEN = re.compile(rb"\((?:\\.|[^\\)])*\)|<[0-9A-Fa-f\s]*>|\[|\]|-?\d*\.?\d+|/[^\s/\[\]()<>]+|[A-Za-z'\"*]+",
                    re.S)


def _content_text(raw):
    """Pull strings out of a content stream's text operators."""
    out, line, stack = [], [], []
    in_array, array = False, []
    for m in _TOKEN.finditer(raw):
        tok = m.group(0)
        if tok == b"[":
            in_array, array = True, []
        elif tok == b"]":
            in_array = False
            stack.append(("array", array))
        elif tok[:1] in (b"(", b"<") and tok[:2] != b"<<":
            (array if in_array else stack).append(("str", _decode_string(tok)))
        elif in_array:
            try:
                if float(tok) < -200:  # a big kerning gap is a space
                    array.append(("str", " "))
            except ValueError:
                pass
        elif tok in (b"Tj", b"'", b'"'):
            if tok != b"Tj" and line:
                out.append("".join(line))
                line = []
            for kind, v in stack[-1:]:
                if kind == "str":
                    line.append(v)
            stack = []
        elif tok == b"TJ":
            for kind, v in stack[-1:]:
                if kind == "array":
                    line.append("".join(s for _, s in v))
            stack = []
        elif tok in (b"Td", b"TD", b"T*", b"Tm", b"ET"):
            if line:
                out.append("".join(line))
                line = []
            stack = []
        elif not tok[:1].isdigit() and tok[:1] not in (b"-", b".", b"/"):
            stack = []
        else:
            stack.append(("num", tok))
    if line:
        out.append("".join(line))
    return "\n".join(l.rstrip() for l in out)
