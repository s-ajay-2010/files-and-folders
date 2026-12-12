"""Bookmarked folders and recently visited folders, kept between runs.

Stored as JSON in $XDG_STATE_HOME/fx/state.json (default ~/.local/state).
A bookmark is one key (a letter or digit) pointing at a folder."""

import json
import os

RECENT_LIMIT = 50


def state_path():
    base = os.environ.get("XDG_STATE_HOME") or os.path.expanduser("~/.local/state")
    return os.path.join(base, "fx", "state.json")


class Bookmarks:
    def __init__(self, path=None):
        self.path = path or state_path()
        self.marks = {}   # key -> folder
        self.recent = []  # newest first
        try:
            with open(self.path) as f:
                data = json.load(f)
            self.marks = {str(k): str(v) for k, v in data.get("bookmarks", {}).items()}
            self.recent = [str(p) for p in data.get("recent", [])][:RECENT_LIMIT]
        except (OSError, ValueError, AttributeError):
            pass

    def save(self):
        try:
            os.makedirs(os.path.dirname(self.path), exist_ok=True)
            tmp = self.path + ".tmp"
            with open(tmp, "w") as f:
                json.dump({"bookmarks": self.marks, "recent": self.recent}, f, indent=1)
            os.replace(tmp, self.path)
        except OSError:
            pass  # bookmarks are a convenience; never fail the UI over them

    def set(self, key, folder):
        for k, v in list(self.marks.items()):
            if v == folder:
                del self.marks[k]  # one key per folder
        self.marks[key] = folder
        self.save()

    def remove_folder(self, folder):
        removed = [k for k, v in self.marks.items() if v == folder]
        for k in removed:
            del self.marks[k]
        self.save()
        return removed

    def key_for(self, folder):
        return next((k for k, v in self.marks.items() if v == folder), None)

    def visit(self, folder):
        if self.recent and self.recent[0] == folder:
            return
        self.recent = [folder] + [p for p in self.recent if p != folder][:RECENT_LIMIT - 1]
        self.save()
