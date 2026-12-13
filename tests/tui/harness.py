"""Drive fx in a pseudo-terminal and read the screen with pyte.

pyte is not part of the standard library; these tests are skipped without
it (pip install pyte). Each run gets its own config, data and state folders
so it never touches the user's settings, trash or bookmarks."""

import fcntl
import json
import os
import pty
import re
import select
import shutil
import signal
import struct
import tempfile
import termios
import time
import unittest

from tests.helpers import ROOT

try:
    import pyte
except ImportError:
    pyte = None

FX_BIN = os.environ.get("FX_BIN") or os.path.join(ROOT, "bin", "fx")

KEYS = {
    "<up>": "\x1bOA", "<down>": "\x1bOB", "<right>": "\x1bOC", "<left>": "\x1bOD",
    "<enter>": "\r", "<esc>": "\x1b", "<tab>": "\t", "<stab>": "\x1b[Z", "<bs>": "\x7f",
    "<space>": " ", "<home>": "\x1bOH", "<end>": "\x1bOF", "<pgup>": "\x1b[5~", "<pgdn>": "\x1b[6~",
    "<del>": "\x1b[3~", "<f1>": "\x1bOP", "<f2>": "\x1bOQ", "<f5>": "\x1b[15~", "<f10>": "\x1b[21~",
    "<f11>": "\x1b[23~",
}
for _c in "abcdefghijklmnopqrstuvwxyz":
    KEYS[f"<ctrl-{_c}>"] = chr(ord(_c) - 96)


def needs_pyte(cls):
    return unittest.skipIf(pyte is None, "pyte not installed (pip install pyte)")(cls)


class FX:
    """A running fx. Use as a context manager."""

    def __init__(self, start, args=(), cols=100, rows=30, env=None, config=None, home=None):
        self.cols, self.rows = cols, rows
        self.home = home or tempfile.mkdtemp(prefix="fx-tui-")
        self._own_home = home is None
        for d in ("config", "data", "state"):
            os.makedirs(os.path.join(self.home, d, "fx"), exist_ok=True)
        if config is not None:
            with open(os.path.join(self.home, "config", "fx", "config.ini"), "w") as f:
                f.write(config)
        self.screen = pyte.Screen(cols, rows)
        self.stream = pyte.ByteStream(self.screen)
        environ = dict(os.environ, TERM="xterm-256color", COLORTERM="truecolor",
                       XDG_CONFIG_HOME=os.path.join(self.home, "config"),
                       XDG_DATA_HOME=os.path.join(self.home, "data"),
                       XDG_STATE_HOME=os.path.join(self.home, "state"),
                       EDITOR="true", VISUAL="")
        environ.update(env or {})
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            os.execvpe(FX_BIN, ["fx", start, *args], environ)
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
        self.pump(0.8)

    # ---------- io ----------
    def feed(self, data):
        self.raw = (getattr(self, "raw", b"") + data)[-(1 << 20):]  # last 1 MB fx wrote, for byte checks
        # pyte lacks CSI n S (scroll up), which ncurses uses; emulate it
        parts = re.split(rb"\x1b\[(\d*)S", data)
        for i, part in enumerate(parts):
            if i % 2 == 0:
                self.stream.feed(part)
                continue
            n = int(part or 1)
            m = self.screen.margins
            bottom = m.bottom if m else self.screen.lines - 1
            x, y = self.screen.cursor.x, self.screen.cursor.y
            self.screen.cursor_position(bottom + 1, 1)
            for _ in range(n):
                self.screen.index()
            self.screen.cursor_position(y + 1, x + 1)

    def pump(self, seconds=0.35):
        end = time.time() + seconds
        while time.time() < end:
            if select.select([self.fd], [], [], 0.03)[0]:
                try:
                    data = os.read(self.fd, 1 << 20)
                except OSError:
                    return
                if not data:
                    return
                self.feed(data)

    def press(self, *keys, wait=0.35):
        for k in keys:
            os.write(self.fd, KEYS.get(k, k).encode())
            self.pump(wait)
        return self

    # SGR (1006) mouse reports, as xterm-256color's terminfo expects; x, y from 0
    def click(self, x, y, double=False, wait=0.6):
        seq = f"\x1b[<0;{x + 1};{y + 1}M\x1b[<0;{x + 1};{y + 1}m"
        os.write(self.fd, (seq * (2 if double else 1)).encode())
        self.pump(wait)  # clicks arrive after curses' double-click interval
        return self

    def side_button(self, code, x, y, wait=0.4):
        os.write(self.fd, f"\x1b[<{code};{x + 1};{y + 1}M\x1b[<{code};{x + 1};{y + 1}m".encode())
        self.pump(wait)
        return self

    def back(self, x=5, y=5, **kw):
        """The mouse's back button (button 8, SGR code 128)."""
        return self.side_button(128, x, y, **kw)

    def forward(self, x=5, y=5, **kw):
        """The mouse's forward button (button 9, SGR code 129)."""
        return self.side_button(129, x, y, **kw)

    def move(self, x, y, wait=0.2):
        """The mouse moves to (x, y) with no button held (SGR code 35)."""
        os.write(self.fd, f"\x1b[<35;{x + 1};{y + 1}M".encode())
        self.pump(wait)
        return self

    def wheel(self, x, y, down=True, wait=0.35):
        os.write(self.fd, f"\x1b[<{65 if down else 64};{x + 1};{y + 1}M".encode())
        self.pump(wait)
        return self

    def type(self, text, wait=0.25):
        os.write(self.fd, text.encode())
        self.pump(wait)
        return self

    def wait_for(self, text, timeout=5.0):
        """Pump until text is on screen. Returns True if it appeared."""
        end = time.time() + timeout
        while time.time() < end:
            if text in self.text():
                return True
            self.pump(0.1)
        return text in self.text()

    def expect(self, text, timeout=5.0):
        """Like wait_for, but fails with a dump of the screen."""
        if not self.wait_for(text, timeout):
            raise AssertionError(f"{text!r} never appeared. Screen:\n{self.text()}")

    def wait_line(self, y, text, timeout=5.0):
        """Pump until line y contains text."""
        import time as _t
        end = _t.time() + timeout
        while _t.time() < end:
            if text in self.line(y):
                return True
            self.pump(0.1)
        return text in self.line(y)

    # ---------- reading ----------
    def lines(self):
        return [line.rstrip() for line in self.screen.display]

    def text(self):
        return "\n".join(self.lines())

    def line(self, y):
        return self.screen.display[y].rstrip()

    def cell(self, y, x):
        return self.screen.buffer[y][x]

    def alive(self):
        pid, _ = os.waitpid(self.pid, os.WNOHANG)
        return pid == 0

    # ---------- lifetime ----------
    def close(self):
        try:
            if self.alive():
                os.kill(self.pid, signal.SIGKILL)
                os.waitpid(self.pid, 0)
        except ChildProcessError:
            pass
        os.close(self.fd)
        if self._own_home:
            shutil.rmtree(self.home, True)

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def state_file(self, *parts):
        return os.path.join(self.home, *parts)

    def config_text(self):
        p = os.path.join(self.home, "config", "fx", "config.ini")
        if not os.path.exists(p):
            return ""
        with open(p) as f:
            return f.read()


VIM_CONFIG = "[options]\nkeymap = vim\nimage_previews = no\n"


def json_file(path):
    with open(path) as f:
        return json.load(f)


def exited(fx, timeout=2.0):
    end = time.time() + timeout
    while time.time() < end:
        if not fx.alive():
            return True
        fx.pump(0.1)
    return not fx.alive()


def no_sound_path():
    """A PATH with python, env and FFmpeg's decoders but not ffplay (silent tests)."""
    d = tempfile.mkdtemp(prefix="fx-path-")
    for prog in ("python3", "env", "ffmpeg", "ffprobe", "git", "rg", "file", "7z", "pdftotext",
                 "pdfinfo", "pdftoppm"):
        found = shutil.which(prog)
        if found:
            os.symlink(found, os.path.join(d, prog))
    return d
