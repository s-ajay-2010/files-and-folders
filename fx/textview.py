"""Full-screen reader for text files, like `less`, with rendered/raw views.

Keys: j/k ↑/↓ line · Space/f PgDn and b PgUp page · d/u half page · g/G top/
bottom · ←/→ (h/l) sideways when not wrapping · w wrap · r rendered/raw (for
Markdown, JSON, CSV) · / search, n/N next/previous · e edit · q/Esc back.
The mouse wheel scrolls."""

import curses
import os

from . import highlight
from .preview import hex_lines

MAX_BYTES = 8 * 1024 * 1024
MAX_LINES = 100_000
READING_WIDTH = 100  # rendered Markdown wraps at most this wide: long lines are hard to read
HIGHLIGHT_LIMIT = 1024 * 1024  # bigger files are shown plain, to stay quick
HINTS = " ↑↓ scroll  Space/b page  g/G ends  w wrap  {render}/ search  n/N next  e edit  q back"


def plain_text(line):
    return "".join(t for t, _ in (line if isinstance(line, list) else [line]))


def wrap_rich(line, width):
    """Cut a rich line into rows of at most width characters (no word logic:
    for code and logs, where every character matters)."""
    segs = line if isinstance(line, list) else [line]
    rows, row, used = [], [], 0
    for text, role in segs:
        while text:
            room = width - used
            if room <= 0:
                rows.append(row)
                row, used = [], 0
                room = width
            row.append((text[:room], role))
            used += len(text[:room])
            text = text[room:]
    rows.append(row)
    return rows


def slice_rich(line, start, width):
    """Columns start..start+width of a rich line."""
    segs = line if isinstance(line, list) else [line]
    out, pos = [], 0
    for text, role in segs:
        end = pos + len(text)
        if end > start and pos < start + width:
            a, b = max(0, start - pos), min(len(text), start + width - pos)
            out.append((text[a:b], role))
        pos = end
    return out


class TextView:
    def __init__(self, explorer, entry):
        self.explorer = explorer
        self.ui = explorer.ui
        self.entry = entry
        self.kind = highlight.rendered_kind(entry.name)
        self.rendered = explorer.rendered and self.kind is not None
        self.top = 0
        self.hoff = 0
        self.query = ""
        self.message = ""
        self.cache = {}  # (width, rendered, wrap) -> display rows
        path = explorer.local_copy(entry)
        self.error = None
        self.binary = False
        try:
            with open(path, "rb") as f:
                data = f.read(MAX_BYTES + 1)
        except (OSError, TypeError) as e:
            data, self.error = b"", getattr(e, "strerror", None) or "cannot read"
        self.truncated = len(data) > MAX_BYTES
        data = data[:MAX_BYTES]
        if b"\x00" in data[:8192]:
            self.binary = True
            self.data = data[:1024 * 1024]
            self.text = ""
        else:
            self.text = data.decode("utf-8", errors="replace")
        # prose reads best wrapped; code and data read best unwrapped
        code = highlight._LANG.get(os.path.splitext(entry.name)[1].lower())
        self.wrap = self.kind is None and not code and not self.binary

    # ---------- content ----------
    def rows(self, width):
        key = (width, self.rendered, self.wrap)
        if key not in self.cache:
            self.cache[key] = self._build(width)
        return self.cache[key]

    def _build(self, width):
        if self.error:
            return [[(self.error, "error")]]
        if self.binary:
            return hex_lines(self.data, MAX_LINES, 16 if width >= 78 else 8)
        if len(self.text) > HIGHLIGHT_LIMIT or not self.explorer.cfg.highlight:
            lines = [[(l.expandtabs(4), "text")] for l in self.text.split("\n")[:MAX_LINES]]
        else:
            fit = min(width - 1, READING_WIDTH) if self.rendered and self.kind == "Markdown" else width - 1
            lines = highlight.render(self.text, self.entry.name, MAX_LINES, fit, self.rendered)
        if self.wrap and not (self.rendered and self.kind in ("Markdown", "CSV", "TSV")):
            out = []
            for line in lines:
                out.extend(wrap_rich(line, max(10, width - 1)))
            return out
        return lines

    def longest(self, width):
        key = ("longest", width, self.rendered)
        if key not in self.cache:
            self.cache[key] = max((len(plain_text(r)) for r in self.rows(width)), default=0)
        return self.cache[key]

    # ---------- drawing ----------
    def draw(self):
        ui = self.ui
        ui.scr.erase()
        h, w = ui.size()
        body = max(1, h - 2)
        rows = self.rows(w)
        self.top = max(0, min(self.top, max(0, len(rows) - body)))
        if not self.wrap:  # no further right than the longest line needs
            self.hoff = max(0, min(self.hoff, self.longest(w) - w + 1))
        mode = []
        if self.kind:
            mode.append(f"{self.kind} {'rendered' if self.rendered else 'raw'}")
        if not (self.rendered and self.kind in ("Markdown", "CSV", "TSV")):  # those fit the width already
            mode.append("wrap" if self.wrap else f"col {self.hoff + 1}")
        end = min(len(rows), self.top + body)
        pct = 100 if len(rows) <= body else int(end * 100 / len(rows))
        title = f" {self.entry.name}   {' · '.join(mode)}   {self.top + 1}–{end} of {len(rows)} ({pct}%)"
        if self.truncated:
            title += "  · first 8 MB"
        ui.bar(0, title, "header")
        smart = self.query != self.query.lower()  # capitals: match case
        needle = self.query if smart else self.query.lower()
        for r in range(body):
            i = self.top + r
            if i >= len(rows):
                break
            line = rows[i] if self.wrap else slice_rich(rows[i], self.hoff, w)
            ui.put_row(1 + r, 0, line, w)
            if needle:
                text = plain_text(line)
                hay = text if smart else text.lower()
                pos = hay.find(needle)
                while pos != -1:
                    ui.put(1 + r, pos, text[pos:pos + len(needle)], ui.style("marked") | curses.A_REVERSE)
                    pos = hay.find(needle, pos + len(needle))
        render_hint = "r rendered/raw  " if self.kind else ""
        ui.bar(h - 1, self.message or HINTS.format(render=render_hint), "status")
        ui.scr.refresh()

    # ---------- searching ----------
    def find(self, step):
        if not self.query:
            return
        rows = self.rows(self.ui.size()[1])
        smart = self.query != self.query.lower()
        needle = self.query if smart else self.query.lower()
        n = len(rows)
        start = self.top + (1 if step > 0 else -1)
        for k in range(n):
            i = (start + k * step) % n
            text = plain_text(rows[i])
            if needle in (text if smart else text.lower()):
                if (i < self.top) == (step > 0) and k:
                    self.message = " search wrapped around"
                self.top = max(0, i - 2)
                if not self.wrap:
                    col = (text if smart else text.lower()).find(needle)
                    w = self.ui.size()[1]
                    if not self.hoff <= col < self.hoff + w - len(needle):
                        self.hoff = max(0, col - w // 3)
                return
        self.message = f" not found: {self.query}"

    # ---------- loop ----------
    def run(self):
        self.ui.hide_graphics()
        while True:
            self.draw()
            raw, name = self.ui.read_key()
            h, w = self.ui.size()
            body = max(1, h - 2)
            self.message = ""
            if name == "mouse":
                if raw.kind in ("wheel_up", "wheel_down"):
                    self.top += -3 if raw.kind == "wheel_up" else 3
                if raw.kind == "back":  # the mouse's back button closes the reader
                    break
                continue
            if name in ("q", "esc", "Q") or self.explorer.cfg.keymap.action(name) == "quit":
                break
            if name in ("j", "down", "enter", "ctrl-e"):
                self.top += 1
            elif name in ("k", "up", "ctrl-y"):
                self.top = max(0, self.top - 1)
            elif name in ("space", "f", "pgdn", "ctrl-f"):
                self.top += body - 1
            elif name in ("b", "pgup", "ctrl-b"):
                self.top = max(0, self.top - body + 1)
            elif name in ("d", "ctrl-d"):
                self.top += body // 2
            elif name in ("u", "ctrl-u"):
                self.top = max(0, self.top - body // 2)
            elif name in ("g", "home"):
                self.top = 0
            elif name in ("G", "end"):
                self.top = len(self.rows(w))
            elif name in ("right", "l") and not self.wrap:
                self.hoff += 8
            elif name in ("left", "h") and not self.wrap:
                self.hoff = max(0, self.hoff - 8)
            elif name == "w":
                first = plain_text(self.rows(w)[min(self.top, len(self.rows(w)) - 1)]) if self.rows(w) else ""
                self.wrap, self.hoff = not self.wrap, 0
                self._keep_place(first, w)
            elif name == "r" and self.kind:
                self.rendered = not self.rendered
                self.top = 0
                self.message = f" {self.kind}: {'rendered' if self.rendered else 'raw source'}"
            elif name == "/":
                q = self.ui.prompt("/", self.query)
                if q is not None:
                    self.query = q
                    self.find(1)
            elif name == "n":
                self.find(1)
            elif name == "N":
                self.find(-1)
            elif name == "e":
                path = self.explorer.local_copy(self.entry)
                if path:
                    self.explorer.edit(path)
                    self.__init__(self.explorer, self.entry)  # re-read what the editor saved
        self.ui.scr.clear()
        self.ui.invalidate_graphics()

    def _keep_place(self, text, width):
        """After rewrapping, show the row that starts with the old top text."""
        rows = self.rows(width)
        for i, row in enumerate(rows):
            if text and plain_text(row).startswith(text[:20]):
                self.top = i
                return


def view(explorer, entry):
    TextView(explorer, entry).run()
