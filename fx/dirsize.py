"""Folder sizes, added up on a background thread. No curses.

DirSizer.size(path) returns a known total (bytes) or None; request() queues
folders; results are cached by (path, folder mtime) until the folder's own
listing changes. Symlinks are not followed; other drives are not entered."""

import os
import threading
from collections import deque


def folder_size(path, stop=None):
    total = 0
    try:
        dev = os.lstat(path).st_dev
    except OSError:
        return 0
    stack = [path]
    while stack:
        if stop is not None and stop.is_set():
            return None
        d = stack.pop()
        try:
            with os.scandir(d) as it:
                for e in it:
                    try:
                        st = e.stat(follow_symlinks=False)
                    except OSError:
                        continue
                    if e.is_dir(follow_symlinks=False):
                        if st.st_dev == dev:
                            stack.append(e.path)
                    else:
                        total += st.st_size  # apparent size, like the sizes shown for files
        except OSError:
            continue
    return total


class DirSizer:
    def __init__(self):
        self.sizes = {}       # path -> (mtime, bytes)
        self.queue = deque()
        self.queued = set()
        self.lock = threading.Lock()
        self.wake = threading.Event()
        self.stop = threading.Event()
        self.finished = 0     # bumps when results arrive (to re-sort)
        self.thread = None
        self.current = None

    @property
    def busy(self):
        with self.lock:
            return bool(self.queue) or self.current is not None

    def size(self, path, mtime):
        hit = self.sizes.get(path)
        return hit[1] if hit and hit[0] == mtime else None

    def request(self, items):
        """Queue (path, mtime) pairs whose size isn't known yet."""
        with self.lock:
            for path, mtime in items:
                if self.size(path, mtime) is None and path not in self.queued:
                    self.queue.append((path, mtime))
                    self.queued.add(path)
        if self.thread is None:
            self.thread = threading.Thread(target=self._work, daemon=True)
            self.thread.start()
        self.wake.set()

    def _work(self):
        while not self.stop.is_set():
            with self.lock:
                job = self.queue.popleft() if self.queue else None
                self.current = job
            if job is None:
                self.wake.wait()
                self.wake.clear()
                continue
            path, mtime = job
            total = folder_size(path, self.stop)
            with self.lock:
                self.queued.discard(path)
                self.current = None
                if total is not None:
                    self.sizes[path] = (mtime, total)
                    self.finished += 1
