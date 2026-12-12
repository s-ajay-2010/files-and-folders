"""Git status marks for the file list, read in the background. No curses.

GitTracker.lookup(folder) returns the latest known status of the repository
holding folder (or None), and starts a refresh when it's older than a few
seconds; the old result stays visible meanwhile, so marks don't flicker."""

import os
import shutil
import subprocess
import threading
import time

REFRESH = 3.0
# mark shown in the list, and its theme role, in order of importance
MARKS = {"conflict": ("U", "error"), "modified": ("M", "git_modified"), "added": ("A", "git_new"),
         "renamed": ("R", "git_modified"), "deleted": ("D", "error"), "new": ("?", "git_new"),
         "ignored": ("!", "git_ignored")}
RANK = ["conflict", "modified", "renamed", "deleted", "added", "new", "ignored"]


def classify(xy):
    if xy == "??":
        return "new"
    if xy == "!!":
        return "ignored"
    if "U" in xy or xy in ("AA", "DD"):
        return "conflict"
    if "R" in xy or "C" in xy:
        return "renamed"
    if "D" in xy:
        return "deleted"
    if "A" in xy:
        return "added"
    return "modified"


class RepoStatus:
    def __init__(self, root, branch, files):
        self.root, self.branch = root, branch
        self.files = files  # path relative to root (folders end in '/') -> state
        self.dirs = {}      # folder relative to root -> most important state inside
        for path, state in files.items():
            if state == "ignored":
                continue  # an ignored file doesn't make the folders above it look ignored
            parts = path.rstrip("/").split("/")
            for i in range(1, len(parts)):  # every folder above the path
                d = "/".join(parts[:i])
                old = self.dirs.get(d)
                if old is None or RANK.index(state) < RANK.index(old):
                    self.dirs[d] = state

    def state_of(self, abs_path, is_dir):
        rel = os.path.relpath(abs_path, self.root)
        if rel.startswith(".."):
            return None
        if is_dir:
            return self.files.get(rel + "/") or self.dirs.get(rel)
        state = self.files.get(rel)
        if state is None:  # inside an untracked or ignored folder
            parts = rel.split("/")
            for i in range(len(parts) - 1, 0, -1):
                s = self.files.get("/".join(parts[:i]) + "/")
                if s in ("new", "ignored"):
                    return s
        return state


def read_status(root):
    out = subprocess.run(["git", "-C", root, "status", "--porcelain=v1", "-z", "--ignored",
                          "--untracked-files=normal"], capture_output=True, timeout=20)
    if out.returncode != 0:
        return None
    files = {}
    parts = out.stdout.decode("utf-8", "replace").split("\0")
    i = 0
    while i < len(parts):
        entry = parts[i]
        i += 1
        if len(entry) < 4:
            continue
        xy, path = entry[:2], entry[3:]
        if xy[0] in "RC":
            i += 1  # the old name follows
        files[path] = classify(xy)
    branch = subprocess.run(["git", "-C", root, "rev-parse", "--abbrev-ref", "HEAD"],
                            capture_output=True, timeout=5).stdout.decode().strip()
    if branch == "HEAD":
        sha = subprocess.run(["git", "-C", root, "rev-parse", "--short", "HEAD"],
                             capture_output=True, timeout=5).stdout.decode().strip()
        branch = f"detached {sha}" if sha else "no commits yet"
    return RepoStatus(root, branch or "no commits yet", files)


def find_root(folder):
    """The repository holding folder, found by looking for .git upwards."""
    d = os.path.abspath(folder)
    while True:
        if os.path.exists(os.path.join(d, ".git")):
            return d
        parent = os.path.dirname(d)
        if parent == d:
            return None
        d = parent


class GitTracker:
    def __init__(self):
        self.available = shutil.which("git") is not None
        self.roots = {}     # folder -> repository root or None
        self.status = {}    # root -> (RepoStatus, time read)
        self.running = set()
        self.lock = threading.Lock()
        self.version = 0  # goes up whenever a status read finishes

    @property
    def busy(self):
        with self.lock:
            return bool(self.running)

    def lookup(self, folder):
        if not self.available:
            return None
        if folder not in self.roots:
            self.roots[folder] = find_root(folder)
        root = self.roots[folder]
        if root is None:
            return None
        with self.lock:
            known = self.status.get(root)
            stale = known is None or time.monotonic() - known[1] > REFRESH
            if stale and root not in self.running:
                self.running.add(root)
                threading.Thread(target=self._refresh, args=(root,), daemon=True).start()
        return known[0] if known else None

    def invalidate(self):
        """After fx changed files: refresh on the next lookup."""
        with self.lock:
            self.status = {r: (s, 0) for r, (s, _) in self.status.items()}

    def _refresh(self, root):
        try:
            result = read_status(root)
        except (OSError, subprocess.SubprocessError):
            result = None
        with self.lock:
            self.running.discard(root)
            self.version += 1
            if result is not None:
                self.status[root] = (result, time.monotonic())
