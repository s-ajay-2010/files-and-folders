"""Follow caelestia's colour scheme while fx is running. No curses.

When caelestia applies a scheme it saves the terminal colour sequences to
~/.local/state/caelestia/sequences.txt and writes them to every open
terminal. Terminals that repaint palette colours then update fx by
themselves; SchemeWatcher notices the change so fx can also re-send the
sequences to its own terminal (needed inside tmux, which doesn't pass them
on) and redraw everything (for terminals that only recolour new text, and
to repair output caelestia's write may have landed in the middle of)."""

import json
import os


def state_dir():
    base = os.environ.get("XDG_STATE_HOME") or os.path.expanduser("~/.local/state")
    return os.path.join(base, "caelestia")


class SchemeWatcher:
    FILES = ("scheme.json", "sequences.txt")

    def __init__(self, folder=None):
        self.folder = folder or state_dir()
        self.seen = self._stamp()

    def _stamp(self):
        out = []
        for name in self.FILES:
            try:
                st = os.stat(os.path.join(self.folder, name))
                out.append((st.st_mtime_ns, st.st_size))
            except OSError:
                out.append(None)
        return tuple(out)

    def changed(self):
        """True once after either file changes."""
        now = self._stamp()
        if now != self.seen:
            self.seen = now
            return True
        return False

    def sequences(self):
        try:
            with open(os.path.join(self.folder, "sequences.txt"), "rb") as f:
                return f.read()
        except OSError:
            return b""

    def describe(self):
        """'name flavour (mode)' of the current scheme, e.g. 'dynamic default (dark)'."""
        try:
            with open(os.path.join(self.folder, "scheme.json")) as f:
                data = json.load(f)
        except (OSError, ValueError):
            return "new scheme"
        parts = [str(data.get(k, "")) for k in ("name", "flavour") if data.get(k)]
        mode = data.get("mode")
        return " ".join(parts) + (f" ({mode})" if mode else "")


def for_terminal(seq, in_tmux=False):
    """The sequences as fx should write them: wrapped for tmux's passthrough
    (each ESC doubled inside ESC P tmux; … ESC \\) when running inside tmux."""
    if not in_tmux or not seq:
        return seq
    return b"\x1bPtmux;" + seq.replace(b"\x1b", b"\x1b\x1b") + b"\x1b\\"
