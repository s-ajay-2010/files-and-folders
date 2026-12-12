"""Finding files: a background index of names, fuzzy matching, and searching
inside files (ripgrep when installed, plain Python otherwise). No curses."""

import json
import os
import re
import shutil
import subprocess
import threading

SKIP_DIRS = {".git", ".hg", ".svn", "node_modules", "__pycache__", ".venv", "venv", ".cache",
             ".mypy_cache", ".pytest_cache", ".tox", "target", "build", "dist"}
MAX_ENTRIES = 200_000
GREP_FILE_LIMIT = 5 * 1024 * 1024


class Index:
    """Relative paths under root, collected on a thread. Folders end in '/'."""

    def __init__(self, root, show_hidden=False):
        self.root = root
        self.show_hidden = show_hidden
        self.paths = []
        self.done = False
        self.truncated = False
        self.stop_event = threading.Event()
        self.thread = threading.Thread(target=self._walk, daemon=True)
        self.thread.start()

    def _walk(self):
        try:
            for dirpath, dirs, files in os.walk(self.root):
                if self.stop_event.is_set():
                    return
                dirs[:] = sorted(d for d in dirs if d not in SKIP_DIRS
                                 and (self.show_hidden or not d.startswith(".")))
                rel = os.path.relpath(dirpath, self.root)
                prefix = "" if rel == "." else rel + "/"
                batch = [prefix + d + "/" for d in dirs]
                batch += [prefix + f for f in sorted(files) if self.show_hidden or not f.startswith(".")]
                self.paths.extend(batch)  # list.extend is atomic enough for a reader thread
                if len(self.paths) >= MAX_ENTRIES:
                    self.truncated = True
                    return
        finally:
            self.done = True

    def stop(self):
        self.stop_event.set()


# ---------------------------------------------------------------------------
# fuzzy matching
# ---------------------------------------------------------------------------

def pattern(query):
    """A regex that matches when query's characters appear in order (case-insensitive)."""
    return re.compile(".*?".join(re.escape(c) for c in query), re.IGNORECASE)


def score(query, path):
    """Higher is better; None if query's letters don't all appear in order.

    Rewards matches in the file name, at the start of words, and in runs."""
    q = query.lower()
    p = path.lower()
    name_start = p.rstrip("/").rfind("/") + 1
    best = None
    for start in _starts(p, q[0]):
        s = _score_from(q, p, start, name_start)
        if s is not None and (best is None or s > best):
            best = s
    if best is None:
        return None
    return best - len(path) * 0.01  # prefer shorter paths when tied


def _starts(p, c, limit=8):
    out, i = [], p.find(c)
    while i >= 0 and len(out) < limit:
        out.append(i)
        i = p.find(c, i + 1)
    return out


def _score_from(q, p, start, name_start):
    total, pos, prev = 0.0, start, None
    for ch in q:
        pos = p.find(ch, pos)
        if pos < 0:
            return None
        bonus = 1.0
        if pos == 0 or p[pos - 1] in "/_-. ":
            bonus += 3          # start of a word
        if pos >= name_start:
            bonus += 2          # in the file name, not a folder
        if prev is not None and pos == prev + 1:
            bonus += 4          # consecutive letters
        total += bonus
        prev = pos
        pos += 1
    return total


def rank(query, paths, previous=None, limit=200):
    """(best matches as [(score, path)], every path that matched).

    previous: the matches for a shorter query, to narrow instead of
    rescanning everything (fast while the user keeps typing)."""
    if not query:
        return [(0, p) for p in paths[:limit]], None
    q = query.lower()
    # "f[^x]*x[^e]*e…" on lowercased paths: the same matches as pattern(), but
    # it can't backtrack (a query like "usr/bin" was 15x slower with .*?)
    rx = re.compile(re.escape(q[0]) + "".join(f"[^{re.escape(c)}]*{re.escape(c)}" for c in q[1:]))
    search = rx.search
    source = previous if previous is not None else paths
    pairs = [(p, low) for p in source for low in (p.lower(),) if search(low)]
    matched = [p for p, _ in pairs]
    scored = _score_all(q, pairs)
    scored.sort(key=lambda sp: -sp[0])
    return scored[:limit], matched


def _score_all(q, pairs):
    """score() for many (path, lowercased path) pairs, as one tight loop
    (much faster than calling it per path; the numbers are identical)."""
    out = []
    append = out.append
    first, rest = q[0], q[1:]
    for path, p in pairs:
        name_start = p.rstrip("/").rfind("/") + 1
        best = None
        i = p.find(first)
        tries = 0
        while i >= 0 and tries < 8:
            tries += 1
            total = 1.0
            if i == 0 or p[i - 1] in "/_-. ":
                total += 3
            if i >= name_start:
                total += 2
            prev, pos = i, i + 1
            for ch in rest:
                pos = p.find(ch, pos)
                if pos < 0:
                    break
                bonus = 1.0
                if p[pos - 1] in "/_-. ":
                    bonus += 3
                if pos >= name_start:
                    bonus += 2
                if pos == prev + 1:
                    bonus += 4
                total += bonus
                prev, pos = pos, pos + 1
            else:
                if best is None or total > best:
                    best = total
                i = p.find(first, i + 1)
                continue
            break  # no full match from here, so none from any later start either
        if best is not None:
            append((best - len(path) * 0.01, path))
    return out


# ---------------------------------------------------------------------------
# searching inside files
# ---------------------------------------------------------------------------

class GrepHit:
    __slots__ = ("path", "line", "text")

    def __init__(self, path, line, text):
        self.path, self.line, self.text = path, line, text


def grep(root, query, show_hidden=False, limit=500, stop=None):
    """Lines containing query (case-insensitive unless it has capitals).

    Returns (hits, how) where how is 'ripgrep' or 'built-in'."""
    if not query:
        return [], ""
    if shutil.which("rg"):
        return _rg(root, query, show_hidden, limit), "ripgrep"
    return _py_grep(root, query, show_hidden, limit, stop), "built-in"


def _rg(root, query, show_hidden, limit):
    cmd = ["rg", "--json", "--fixed-strings", "--smart-case", "--max-count", "20",
           "--max-filesize", "5M", "--max-columns", "300"]
    if show_hidden:
        cmd.append("--hidden")
    for d in sorted(SKIP_DIRS):  # same folders the index and built-in search skip
        cmd += ["--glob", f"!{d}"]
    cmd += ["--", query, "."]
    hits = []
    try:
        with subprocess.Popen(cmd, cwd=root, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as proc:
            for raw in proc.stdout:
                try:
                    msg = json.loads(raw)
                except ValueError:
                    continue
                if msg.get("type") != "match":
                    continue
                d = msg["data"]
                path = d["path"].get("text", "")
                text = d["lines"].get("text", "").rstrip("\n")
                hits.append(GrepHit(path[2:] if path.startswith("./") else path, d["line_number"], text))
                if len(hits) >= limit:
                    proc.kill()
                    break
    except OSError:
        return []
    return hits


def _py_grep(root, query, show_hidden, limit, stop):
    smart = query != query.lower()
    needle = query if smart else query.lower()
    hits = []
    for dirpath, dirs, files in os.walk(root):
        if stop is not None and stop.is_set():
            break
        dirs[:] = sorted(d for d in dirs if d not in SKIP_DIRS and (show_hidden or not d.startswith(".")))
        for f in sorted(files):
            if not show_hidden and f.startswith("."):
                continue
            full = os.path.join(dirpath, f)
            try:
                if os.path.getsize(full) > GREP_FILE_LIMIT:
                    continue
                with open(full, "rb") as fh:
                    data = fh.read()
            except OSError:
                continue
            if b"\0" in data[:4096]:
                continue  # binary
            text = data.decode("utf-8", "replace")
            for n, line in enumerate(text.splitlines(), 1):
                if needle in (line if smart else line.lower()):
                    hits.append(GrepHit(os.path.relpath(full, root), n, line[:300]))
                    if len(hits) >= limit:
                        return hits
    return hits
