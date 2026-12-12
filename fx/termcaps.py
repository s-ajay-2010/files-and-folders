"""Find out what the terminal can draw, before curses starts.

fx asks the terminal three questions at once and waits briefly for answers:
  - kitty graphics query    (kitty, Ghostty, WezTerm, Konsole answer OK)
  - cell size in pixels     (CSI 16 t)
  - primary device attributes (DA1; a '4' in the reply means sixel support).
    Almost every terminal answers DA1, so its reply also ends the wait.
Environment variables fill in the rest (COLORTERM for 24-bit colour)."""

import fcntl
import os
import re
import select
import struct
import termios
import time

RENDERERS = ["auto", "kitty", "iterm", "sixel", "truecolor", "256"]
RENDERER_LABELS = {
    "auto": "Automatic",
    "kitty": "kitty graphics (full resolution)",
    "iterm": "inline images (full resolution: VS Code, iTerm2, WezTerm)",
    "sixel": "sixel (full resolution)",
    "truecolor": "true-colour blocks",
    "256": "256-colour blocks",
}


class TermCaps:
    def __init__(self):
        self.kitty = False
        self.iterm = False   # iTerm2 inline images (OSC 1337 File=…): PNG/JPEG sent as-is
        self.sixel = False
        self.truecolor = False
        self.cell_px = None  # (width, height) of one character cell in pixels
        self.multiplexer = False

    @property
    def best(self):
        if self.kitty:
            return "kitty"
        if self.iterm:
            return "iterm"
        if self.sixel:
            return "sixel"
        if self.truecolor:
            return "truecolor"
        return "256"

    def summary(self):
        found = [n for n, ok in (("kitty", self.kitty), ("inline images", self.iterm), ("sixel", self.sixel),
                                 ("24-bit colour", self.truecolor)) if ok]
        cell = f", cell {self.cell_px[0]}×{self.cell_px[1]}px" if self.cell_px else ""
        return (", ".join(found) or "basic colours only") + cell

    def refresh_cell_size(self):
        """Re-read the cell size (after a resize or font change)."""
        px = _ioctl_cell_px()
        if px:
            self.cell_px = px


def _ioctl_cell_px():
    try:
        rows, cols, xpx, ypx = struct.unpack("HHHH", fcntl.ioctl(1, termios.TIOCGWINSZ, b"\0" * 8))
    except OSError:
        return None
    if rows and cols and xpx and ypx:
        return xpx // cols, ypx // rows
    return None


def detect(timeout=0.5):
    caps = TermCaps()
    env = os.environ
    term = env.get("TERM", "")
    caps.truecolor = (env.get("COLORTERM", "").lower() in ("truecolor", "24bit")
                      or term.endswith("-direct") or "kitty" in term or "ghostty" in term)
    caps.multiplexer = bool(env.get("TMUX")) or term.startswith(("screen", "tmux"))
    caps.cell_px = _ioctl_cell_px()
    if caps.multiplexer or not (os.isatty(0) and os.isatty(1)):
        return caps  # graphics don't pass through tmux/screen reliably

    reply = _query(b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\"  # kitty graphics
                   b"\x1b[16t"                                     # cell size
                   b"\x1b[c", timeout)                             # DA1 (ends the wait)
    if b"_Gi=31;OK" in reply:
        caps.kitty = True
    m = re.search(rb"\x1b\[\?([\d;]*)c", reply)
    if m and "4" in m.group(1).decode().split(";"):
        caps.sixel = True
    # Inline images (iTerm2's protocol). VS Code's terminal supports them exactly
    # when its image support is on, which is also when it reports sixel above.
    program = env.get("TERM_PROGRAM", "")
    caps.iterm = (program in ("iTerm.app", "WezTerm") or env.get("LC_TERMINAL") == "iTerm2"
                  or (program == "vscode" and caps.sixel))
    m = re.search(rb"\x1b\[6;(\d+);(\d+)t", reply)
    if m and int(m.group(1)) and int(m.group(2)):
        caps.cell_px = (int(m.group(2)), int(m.group(1)))
    return caps


def _query(seq, timeout):
    """Write seq to the terminal and collect the reply until DA1 or timeout."""
    try:
        fd = os.open("/dev/tty", os.O_RDWR | os.O_NOCTTY)
    except OSError:
        return b""
    try:
        old = termios.tcgetattr(fd)
        new = termios.tcgetattr(fd)
        new[3] &= ~(termios.ICANON | termios.ECHO)  # no line buffering, no echo
        termios.tcsetattr(fd, termios.TCSANOW, new)
        try:
            os.write(fd, seq)
            reply = b""
            end = time.monotonic() + timeout
            while time.monotonic() < end:
                ready, _, _ = select.select([fd], [], [], max(0, end - time.monotonic()))
                if not ready:
                    break
                reply += os.read(fd, 4096)
                if re.search(rb"\x1b\[\?[\d;]*c", reply):
                    break
            return reply
        finally:
            termios.tcsetattr(fd, termios.TCSAFLUSH, old)
    except (OSError, termios.error):
        return b""
    finally:
        os.close(fd)
