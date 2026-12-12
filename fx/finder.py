"""The find popup: type to fuzzy-search file names below the current folder,
or press Tab to search inside files. Enter jumps there; Esc cancels.

Names are indexed on a background thread and ranked as you type; searching
inside files runs on a thread too, a moment after you stop typing."""

import curses
import os
import threading
import time

from . import search

DEBOUNCE = 0.25
BIG_INDEX = 50_000      # above this, ranking takes tens of ms: wait for a pause in typing
TYPING_PAUSE = 0.08
INDEXING_RERANK = 0.3   # while still indexing, re-rank at most this often


class Finder:
    def __init__(self, explorer, mode="name"):
        self.explorer = explorer
        self.ui = explorer.ui
        self.root = explorer.cwd
        self.mode = mode
        self.query = ""
        self.pos = 0
        self.cursor = 0
        self.index = search.Index(self.root, explorer.show_hidden)
        self.results = []          # name mode: [(score, path)]
        self.matched = None        # name mode: paths that matched self.ranked_for
        self.ranked_for = None
        self.ranked_count = -1
        self.ranked_at = 0.0
        self.hits = []             # grep mode: [GrepHit]
        self.grep_how = ""
        self.grep_for = None
        self.grep_thread = None
        self.typed_at = 0.0

    # ---------- searching ----------
    def refresh(self):
        if self.mode == "name":
            count = len(self.index.paths)
            now = time.monotonic()
            if self.query != self.ranked_for:
                if count > BIG_INDEX and now - self.typed_at < TYPING_PAUSE:
                    return  # keep typing smooth; rank once the user pauses
            elif count == self.ranked_count or (not self.index.done and now - self.ranked_at < INDEXING_RERANK):
                return  # nothing new, or new paths still arriving: not yet
            narrow = (self.matched if self.ranked_for and self.query.startswith(self.ranked_for)
                      and count == self.ranked_count else None)
            self.results, self.matched = search.rank(self.query, self.index.paths, narrow)
            self.ranked_for, self.ranked_count, self.ranked_at = self.query, count, now
        elif (self.query != self.grep_for and time.monotonic() - self.typed_at > DEBOUNCE
              and not (self.grep_thread and self.grep_thread.is_alive())):
            query = self.query
            self.grep_for = query

            def run():
                hits, how = search.grep(self.root, query, self.explorer.show_hidden)
                if self.grep_for == query:
                    self.hits, self.grep_how = hits, how
            self.grep_thread = threading.Thread(target=run, daemon=True)
            self.grep_thread.start()

    @property
    def busy(self):
        if self.mode == "name":
            return (not self.index.done or self.query != self.ranked_for
                    or len(self.index.paths) != self.ranked_count)
        return (self.grep_thread is not None and self.grep_thread.is_alive()) or self.query != self.grep_for

    def items(self):
        if self.mode == "name":
            return [p for _, p in self.results]
        return [f"{h.path}:{h.line}: {h.text.strip()}" for h in self.hits]

    # ---------- drawing ----------
    def draw(self):
        ui = self.ui
        self.explorer.repaint()
        h, w = ui.size()
        bw, bh = min(w - 4, 110), max(8, h - 4)
        title = "find files" if self.mode == "name" else "search inside files"
        y, x, bh, bw = ui.centered_box(bh, bw, title, "Tab: names/contents  ↑↓ move  Enter go  Esc cancel")
        prompt = "name: " if self.mode == "name" else "text: "
        ui.put(y + 1, x + 2, prompt + self.query, ui.style("text"), maxw=bw - 4)
        items = self.items()
        if self.mode == "name":
            status = f"{len(self.matched) if self.matched is not None else len(self.index.paths)} match(es)"
            status += "" if self.index.done else f" · indexing {len(self.index.paths)}…"
            status += " · first 200k only" if self.index.truncated else ""
        else:
            status = ("searching…" if self.busy else f"{len(self.hits)} line(s)") + \
                     (f" · {self.grep_how}" if self.grep_how else "")
        ui.put(y + 2, x + 2, status + f" · in {self.root}", ui.style("dim"), maxw=bw - 4)
        rows = bh - 5
        self.cursor = max(0, min(self.cursor, len(items) - 1))
        first = max(0, self.cursor - rows + 1)
        for r in range(rows):
            i = first + r
            if i >= len(items):
                break
            attr = ui.style("dir" if items[i].endswith("/") else "text")
            if i == self.cursor:
                attr = ui.painter.cursor(attr)
            ui.put(y + 3 + r, x + 2, items[i].ljust(bw - 4), attr, maxw=bw - 4)
        curses.curs_set(1)
        ui.scr.move(y + 1, min(x + 2 + len(prompt) + self.pos, x + bw - 2))
        ui.scr.refresh()

    # ---------- loop ----------
    def run(self):
        """Returns (absolute path, grep hit or None) or None if cancelled."""
        try:
            while True:
                self.refresh()
                busy = self.busy  # before and after drawing (see Shell.run)
                self.draw()
                busy = busy or self.busy
                raw, name = self.ui.read_key(100 if busy else None)
                if name is None or name == "resize":
                    continue
                if name == "esc" or (name == "mouse" and raw.kind == "back"):
                    return None
                if name == "enter":
                    return self.choice()
                if name == "tab":
                    self.mode = "grep" if self.mode == "name" else "name"
                    self.cursor = 0
                    self.typed_at = 0
                elif name in ("down", "ctrl-n"):
                    self.cursor += 1
                elif name in ("up", "ctrl-p"):
                    self.cursor = max(0, self.cursor - 1)
                elif name in ("pgdn",):
                    self.cursor += 10
                elif name in ("pgup",):
                    self.cursor = max(0, self.cursor - 10)
                elif self.edit(raw, name):
                    self.cursor = 0
                    self.typed_at = time.monotonic()
        finally:
            curses.curs_set(0)
            self.index.stop()

    def edit(self, raw, name):
        q, pos = self.query, self.pos
        if name == "backspace" and pos:
            q, pos = q[:pos - 1] + q[pos:], pos - 1
        elif name == "del":
            q = q[:pos] + q[pos + 1:]
        elif name == "left":
            pos = max(0, pos - 1)
        elif name == "right":
            pos = min(len(q), pos + 1)
        elif name in ("home", "ctrl-a"):
            pos = 0
        elif name in ("end", "ctrl-e"):
            pos = len(q)
        elif name == "ctrl-u":
            q, pos = q[pos:], 0
        elif isinstance(raw, str) and len(raw) == 1 and raw.isprintable():
            q, pos = q[:pos] + raw + q[pos:], pos + 1
        else:
            return False
        changed = q != self.query
        self.query, self.pos = q, pos
        return changed

    def choice(self):
        if self.mode == "name":
            if not self.results:
                return None
            rel = self.results[min(self.cursor, len(self.results) - 1)][1].rstrip("/")
            return os.path.join(self.root, rel), None
        if not self.hits:
            return None
        hit = self.hits[min(self.cursor, len(self.hits) - 1)]
        return os.path.join(self.root, hit.path), hit


def find(explorer, mode="name"):
    if explorer.loc:
        explorer.error("Search works in real folders, not inside archives")
        return
    picked = Finder(explorer, mode).run()
    explorer.ui.invalidate_graphics()
    if not picked:
        return
    path, hit = picked
    if explorer.chdir(os.path.dirname(path), select=os.path.basename(path)) is not False:
        if hit:
            explorer.info(f"{os.path.basename(path)}, line {hit.line}: {hit.text.strip()[:120]}")
        else:
            explorer.info(f"Found {os.path.relpath(path, os.path.dirname(os.path.dirname(path)) or '/')}")

