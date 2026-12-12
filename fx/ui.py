"""Shared curses helpers: safe drawing, boxes, prompts and key capture."""

import contextlib
import curses
import os
import select
import sys
import time

from .graphics import KITTY_DELETE_ALL, KITTY_FREE_ALL
from .hover import Hover
from .keys import display_key, key_name
from .termcaps import TermCaps


# Mouse reports are read by fx itself (SGR / mode 1006: ESC [ < b ; x ; y M|m),
# because ncurses only knows buttons 1-5 and misreports the back/forward buttons
# (8 and 9) as a left-button press.
MOUSE_ON = b"\x1b[?1000h\x1b[?1003h\x1b[?1006h"   # buttons, all motion, SGR format
MOUSE_OFF = b"\x1b[?1003l\x1b[?1000l\x1b[?1006l"
DOUBLE_CLICK = 0.3  # seconds between presses that make a double-click


def _private_use(c):
    """Nerd Font icons live in Unicode's private-use areas: visible glyphs, not
    control characters, so they may be drawn."""
    o = ord(c)
    return 0xE000 <= o <= 0xF8FF or o >= 0xF0000


class Mouse:
    __slots__ = ("x", "y", "kind")

    def __init__(self, x, y, kind):
        self.x, self.y, self.kind = x, y, kind


class UI:
    def __init__(self, scr, painter, caps=None):
        self.scr = scr
        self.painter = painter
        self.caps = caps or TermCaps()
        curses.curs_set(0)
        # pictures drawn outside curses (see graphics.Overlay)
        self.overlays = []        # requested for the frame being drawn
        self.shown = []           # (key, rect, mode) currently on the terminal
        self.graphics_dirty = False
        self.kitty_ids = {}       # picture key -> kitty image id already sent
        self.hover = Hover()      # what the mouse is over, animated (see hover.py)
        self.deferred = 0         # inside offscreen(): build the screen, don't send it yet
        # background work writes here when it finishes, so a waiting read_key
        # returns at once instead of at its next timeout
        self.wake_r, self.wake_w = os.pipe()
        os.set_blocking(self.wake_r, False)
        os.set_blocking(self.wake_w, False)

    def wake(self):
        """Safe from any thread: end a timed read_key now (a result is ready)."""
        try:
            os.write(self.wake_w, b"!")
        except OSError:  # the pipe is full: a wake-up is already pending
            pass

    def _woken(self, left_ms):
        """Wait up to left_ms for a key or a wake(). True if woken (nothing typed)."""
        wake_r = getattr(self, "wake_r", None)
        if wake_r is None:
            return False
        try:
            fd = sys.stdin.fileno()
            ready = select.select([fd, wake_r], [], [], left_ms / 1000)[0]
        except (OSError, ValueError):
            return False
        if wake_r in ready:
            try:
                while os.read(wake_r, 512):
                    pass
            except OSError:
                pass
            return fd not in ready
        return False

    # ---------- frames and pictures ----------
    def begin_frame(self):
        self.overlays = []

    def add_overlay(self, overlay):
        self.overlays.append(overlay)

    def invalidate_graphics(self):
        """Pictures must be redrawn (after a popup, a resize or a subprocess)."""
        self.graphics_dirty = True

    @contextlib.contextmanager
    def offscreen(self):
        """Redraw the screen behind a popup without sending it: the popup's own
        refresh then sends background and popup together, so nothing flashes."""
        self.deferred += 1
        try:
            yield
        finally:
            self.deferred -= 1

    def flush(self):
        """scr.refresh(), unless offscreen() holds it back."""
        if self.deferred:
            self.scr.noutrefresh()
        else:
            self.scr.refresh()

    def present(self):
        """Refresh curses, then draw any pictures on top."""
        if self.deferred:
            self.scr.noutrefresh()  # pictures stay hidden while a popup is up
            return
        current = [(o.key, o.rect, o.mode) for o in self.overlays]
        changed = current != self.shown
        if changed:
            self._repaint_lines(self.shown)
        self.scr.refresh()
        if changed or self.graphics_dirty:
            out = b""
            if any(mode == "kitty" for _, _, mode in self.shown + current):
                out += KITTY_DELETE_ALL
            for o in self.overlays:
                out += o.escape(self.kitty_ids)
            self.write_raw(out)
        self.shown = current
        self.graphics_dirty = False

    def hide_graphics(self):
        """Before drawing a popup over a picture: take the picture away, since
        curses won't paint the popup's blank cells over pixels it doesn't know
        about. The picture comes back on the next present()."""
        if any(mode == "kitty" for _, _, mode in self.shown):
            self.write_raw(KITTY_DELETE_ALL)
        self._repaint_lines(self.shown)
        if self.shown:
            self.shown = []  # draw them again once the popup is gone
            self.graphics_dirty = True

    def _repaint_lines(self, shown):
        """Curses thinks picture cells are blank; make it really paint those
        lines on the next refresh so no stale pixels are left behind."""
        h, _ = self.size()
        for _, (y, _, _, rows), mode in shown:
            if mode in ("truecolor", "sixel", "iterm"):
                try:
                    self.scr.redrawln(y, max(0, min(rows, h - y)))
                except curses.error:
                    pass

    def close_graphics(self):
        if self.kitty_ids:
            self.write_raw(KITTY_FREE_ALL)

    @staticmethod
    def write_raw(data):
        """Write escape sequences, keeping curses' idea of the cursor intact."""
        if not data:
            return
        data = b"\x1b7" + data + b"\x1b8"  # save / restore cursor and colours
        view = memoryview(data)
        while view:
            try:
                n = os.write(1, view)
            except InterruptedError:
                continue
            view = view[n:]

    # ---------- basics ----------
    def size(self):
        return self.scr.getmaxyx()

    def style(self, role):
        return self.painter.style(role)

    def put(self, y, x, s, attr=0, maxw=None):
        """addstr that clips to the screen and never raises."""
        h, w = self.size()
        if y < 0 or y >= h or x < 0 or x >= w:
            return
        limit = (w - x) if maxw is None else min(maxw, w - x)
        if y == h - 1:
            limit = min(limit, w - x - 1)  # writing the last cell can error
        if limit <= 0:
            return
        s = "".join(c if c.isprintable() or _private_use(c) else "?" for c in s)[:limit]
        try:
            self.scr.addstr(y, x, s, attr)
        except curses.error:
            pass

    def put_row(self, y, x, row, maxw):
        """Draw one preview row: (text, role) or a list of (text, role) segments."""
        segments = [row] if isinstance(row, tuple) else row
        used = 0
        for text, role in segments:
            if used >= maxw:
                break
            self.put(y, x + used, text, self.role_attr(role), maxw=maxw - used)
            used += len(text)

    MODS = {"bold": curses.A_BOLD, "italic": getattr(curses, "A_ITALIC", 0),
            "underline": curses.A_UNDERLINE, "dim": curses.A_DIM, "reverse": curses.A_REVERSE}

    def role_attr(self, role):
        """'role' or 'role+bold+italic' -> curses attribute."""
        if "+" not in role:
            return self.style(role)
        base, *mods = role.split("+")
        attr = self.style(base)
        for m in mods:
            attr |= self.MODS.get(m, 0)
        return attr

    def bar(self, y, text, role):
        """A full-width row, e.g. a header or status bar."""
        _, w = self.size()
        self.put(y, 0, text.ljust(w), self.style(role))

    def box(self, y, x, h, w, title="", footer=""):
        self.hide_graphics()
        b = self.style("border")
        self.put(y, x, "┌" + (f" {title} " if title else "").center(w - 2, "─") + "┐", b)
        for r in range(1, h - 1):
            self.put(y + r, x, "│", b)
            self.put(y + r, x + 1, " " * (w - 2))
            self.put(y + r, x + w - 1, "│", b)
        self.put(y + h - 1, x, "└" + (f" {footer} " if footer else "").center(w - 2, "─") + "┘", b)

    def centered_box(self, h, w, title="", footer=""):
        sh, sw = self.size()
        w, h = min(w, sw - 2), min(h, sh - 2)
        y, x = max(0, (sh - h) // 2), max(0, (sw - w) // 2)
        self.box(y, x, h, w, title, footer)
        return y, x, h, w

    def draw_cells(self, y, x, cells):
        """Draw a picture: rows of (fg, bg) colours, one per cell, using '▀'
        (top pixel = fg, bottom pixel = bg). Runs of equal cells go in one call."""
        painter = self.painter
        painter.prepare_image(cells)
        for r, row in enumerate(cells):
            col = 0
            while col < len(row):
                fg, bg = row[col]
                end = col + 1
                while end < len(row) and row[end] == (fg, bg):
                    end += 1
                char = " " if fg == bg else "▀"
                self.put(y + r, x + col, char * (end - col), painter.image_attr(fg, bg))
                col = end

    # ---------- hover ----------
    def hover_attr(self, target, role, attr=None):
        """The hover colours for role when target is fully hovered, else attr
        (default: role's own style)."""
        if self.hover.on(target):
            return self.painter.hover_attr(role)
        return self.style(role) if attr is None else attr

    def hover_bar(self, target, y, x):
        """The animated bar at (y, x) while target is hovered or being left."""
        f = self.hover.frame(target)
        if f:
            self.put(y, x, f[0], self.style("hover_accent") | curses.A_BOLD)

    def message(self, text, error=False):
        h, _ = self.size()
        self.put(h - 1, 0, text, self.style("error" if error else "message"))

    # ---------- input ----------
    def read_key(self, timeout_ms=None, motion=False):
        """Returns (raw, name). name is 'resize' after a terminal resize.

        With timeout_ms, returns (None, None) if no key arrives in time
        (used to redraw while a picture loads)."""
        # A deadline, not a fresh timeout per event: input that gets skipped below
        # (mouse movement nobody asked for) must not postpone the caller, or a
        # moving mouse would freeze video playback and animations.
        deadline = None if timeout_ms is None else time.monotonic() + timeout_ms / 1000
        while True:
            if deadline is None:
                raw = self._getch(-1)
                if raw is None:
                    continue
            else:
                left = int((deadline - time.monotonic()) * 1000)
                if left <= 0:
                    return None, None
                # keys ncurses already holds come first; then wait for a key or a wake-up
                raw = self._getch(0)
                if raw is None:
                    if self._woken(left):
                        return None, None
                    raw = self._getch(max(1, int((deadline - time.monotonic()) * 1000)))
                    if raw is None:
                        continue  # the deadline check above ends the wait
            name = key_name(raw)
            if name == "resize":
                curses.update_lines_cols()
                self.caps.refresh_cell_size()
                self.invalidate_graphics()
            elif name == "mouse" or (raw == "\x1b" and self._peek_sgr()):
                event = self.read_mouse()  # always read the whole report, so none of it leaks as keys
                if event is None or (event.kind == "move" and not motion) or not getattr(self, "mouse_on", False):
                    continue  # unused button, unwanted movement, or the mouse is turned off
                return event, "mouse"
            return raw, name

    # ---------- mouse ----------
    def set_mouse(self, on):
        """Report clicks, the wheel, motion and the back/forward buttons (off: the
        terminal selects text as usual). fx parses the reports itself."""
        try:
            curses.mousemask(0)  # keep ncurses out of it: it would misread some buttons
        except curses.error:
            pass
        self.mouse_on = on
        self.write_raw(MOUSE_ON if on else MOUSE_OFF)

    def pause_mouse(self):
        """Before handing the terminal to another program (editor, shell)."""
        if getattr(self, "mouse_on", False):
            self.write_raw(MOUSE_OFF)

    def resume_mouse(self):
        if getattr(self, "mouse_on", False):
            self.write_raw(MOUSE_ON)

    def _getch(self, timeout_ms):
        self.scr.timeout(timeout_ms)
        try:
            return self.scr.get_wch()
        except curses.error:
            return None
        finally:
            self.scr.timeout(-1)

    def _peek_sgr(self):
        """After a plain ESC: is this the start of a mouse report (ESC [ <)?
        (When terminfo's mouse prefix differs, ncurses passes it through.)"""
        a = self._getch(10)
        if a == "[":
            b = self._getch(10)
            if b == "<":
                return True
            if b is not None:
                curses.unget_wch(b)
        if a is not None:
            curses.unget_wch(a)
        return False

    def read_mouse(self):
        """Read the rest of an SGR mouse report ("b;x;yM" or "...m") and turn it
        into Mouse(x, y, kind), or None for events fx doesn't use.

        kind: 'click', 'double', 'wheel_up', 'wheel_down', 'move', 'back',
        'forward', 'middle' or 'right'."""
        buf = ""
        while len(buf) < 24:
            c = self._getch(50)
            if c is None or not isinstance(c, str):
                return None
            if c in "Mm":
                break
            buf += c
        else:
            return None
        try:
            b, x, y = (int(v) for v in buf.split(";"))
        except ValueError:
            return None
        x, y = x - 1, y - 1
        pressed = c == "M"
        b &= ~(4 | 8 | 16)  # shift / alt / ctrl don't matter here
        if b & 32:
            return Mouse(x, y, "move") if pressed else None
        if b & 64:
            return Mouse(x, y, {64: "wheel_up", 65: "wheel_down"}.get(b, "")) if b in (64, 65) else None
        if not pressed:
            return None  # act on presses; releases carry nothing new
        if b & 128:
            kind = {128: "back", 129: "forward"}.get(b)
            return Mouse(x, y, kind) if kind else None
        if b == 0:
            now = time.monotonic()
            last = getattr(self, "_last_press", None)
            self._last_press = (now, x, y)
            if last and now - last[0] < DOUBLE_CLICK and (last[1], last[2]) == (x, y):
                self._last_press = None
                return Mouse(x, y, "double")
            return Mouse(x, y, "click")
        return Mouse(x, y, {1: "middle", 2: "right"}.get(b, "click"))

    def prompt(self, label, initial=""):
        """Single-line input on the bottom row. Returns None on Esc."""
        buf = list(initial)
        pos = len(buf)
        curses.curs_set(1)
        try:
            while True:
                h, w = self.size()
                text = "".join(buf)
                start = max(0, len(label) + pos - (w - 2))
                self.scr.move(h - 1, 0)
                self.scr.clrtoeol()
                self.put(h - 1, 0, (label + text)[start:], self.style("message"))
                self.scr.move(h - 1, min(w - 2, len(label) + pos - start))
                self.scr.refresh()
                ch, name = self.read_key()
                if name == "enter":
                    return text
                if name == "esc":
                    return None
                if name == "backspace":
                    if pos > 0:
                        del buf[pos - 1]
                        pos -= 1
                elif name == "del":
                    if pos < len(buf):
                        del buf[pos]
                elif name == "left":
                    pos = max(0, pos - 1)
                elif name == "right":
                    pos = min(len(buf), pos + 1)
                elif name in ("home", "ctrl-a"):
                    pos = 0
                elif name in ("end", "ctrl-e"):
                    pos = len(buf)
                elif name == "ctrl-u":
                    buf, pos = buf[pos:], 0
                elif isinstance(ch, str) and ch.isprintable():
                    buf.insert(pos, ch)
                    pos += 1
        finally:
            curses.curs_set(0)

    def confirm(self, question):
        ans = self.prompt(f"{question} [y/N] ")
        return ans is not None and ans.strip().lower() in ("y", "yes")

    def capture_key(self, title, lines):
        """Show a box and wait for one key. Returns its name, or None if cancelled.

        Esc cancels; pressing Esc a second time binds Esc itself."""
        width = max(44, max(len(l) for l in lines) + 6)
        while True:
            y, x, h, w = self.centered_box(len(lines) + 5, width, title, "Esc cancels")
            for i, line in enumerate(lines):
                self.put(y + 2 + i, x + 3, line, self.style("text"), maxw=w - 6)
            self.scr.refresh()
            _, name = self.read_key()
            if name == "resize":
                return "resize"
            if name is None:
                return "unsupported"
            if name != "esc":
                return name
            y, x, h, w = self.centered_box(5, width, title)
            self.put(y + 2, x + 3, "Press Esc again to use Esc, any other key to cancel",
                     self.style("text"), maxw=w - 6)
            self.scr.refresh()
            _, again = self.read_key()
            return "esc" if again == "esc" else None

    def ask_choice(self, title, lines, choices):
        """Box with a question; returns the key name pressed if in choices, else None."""
        width = max(44, max(len(l) for l in lines) + 6)
        y, x, h, w = self.centered_box(len(lines) + 4, width, title)
        for i, line in enumerate(lines):
            self.put(y + 2 + i, x + 3, line, self.style("text"), maxw=w - 6)
        self.scr.refresh()
        _, name = self.read_key()
        return name if name in choices else None

    def popup_list(self, title, items, index=0, on_move=None, redraw=None):
        """A list in a box. j/k or arrows move, Enter picks, Esc cancels.

        on_move(i) runs whenever the highlight changes; redraw() repaints
        whatever is behind the box. Returns the chosen index or None."""
        if not items:
            return None
        self.hover.reset()  # whatever was under the mouse is behind the box now
        self.hide_graphics()  # curses can't paint the box over pixels
        try:
            return self._popup_list(title, items, index, on_move, redraw)
        finally:
            self.hover.reset()

    def _popup_list(self, title, items, index, on_move, redraw):
        background = True  # the screen behind needs drawing (first time, resize, theme preview)
        while True:
            if redraw and background:
                with self.offscreen():
                    redraw()
            background = False
            sh, _ = self.size()
            rows = min(len(items), max(1, sh - 6))
            y, x, h, w = self.centered_box(rows + 2, max(len(t) for t in items) + 8,
                                           title, "Enter / Esc")
            first = max(0, min(index - rows + 1, len(items) - rows))
            first = min(first, index)
            for r in range(rows):
                i = first + r
                if i == index:
                    attr = self.painter.cursor(self.style("text"))
                else:
                    attr = self.hover_attr(("popup", i), "text")
                self.put(y + 1 + r, x + 1, f" {items[i]}".ljust(w - 2), attr, maxw=w - 2)
                if i != index:
                    self.hover_bar(("popup", i), y + 1 + r, x + 1)
            self.scr.refresh()
            raw, name = self.read_key(30 if self.hover.animating else None, motion=True)
            if name is None:
                continue  # an animation frame: only the box changes
            if name == "resize":
                background = True
                continue
            if name == "enter":
                return index
            if name in ("esc", "q"):
                return None
            moved = False
            if name == "mouse":
                inside = y + 1 <= raw.y < y + 1 + rows and x < raw.x < x + w - 1
                if raw.kind == "back":
                    return None  # the mouse's back button cancels
                if raw.kind == "move":
                    over = first + raw.y - y - 1
                    self.hover.set(("popup", over) if inside and over < len(items) else None)
                    continue
                if raw.kind not in ("click", "double", "wheel_up", "wheel_down"):
                    continue
                if not inside:
                    if raw.kind in ("click", "double"):
                        return None  # clicking outside closes the popup
                elif raw.kind in ("wheel_up", "wheel_down"):
                    step = -1 if raw.kind == "wheel_up" else 1
                    index, moved = max(0, min(len(items) - 1, index + step)), True
                else:
                    picked = first + raw.y - y - 1
                    if picked < len(items):
                        if raw.kind == "double" or picked == index:
                            return picked  # double-click, or click the highlighted item
                        index, moved = picked, True
            elif name in ("down", "j", "tab"):
                index, moved = (index + 1) % len(items), True
            elif name in ("up", "k", "shift-tab"):
                index, moved = (index - 1) % len(items), True
            if moved and on_move:
                on_move(index)
                background = True  # e.g. a theme preview recolours everything


def keys_label(keys, empty="(none)"):
    return "  ".join(display_key(k) for k in keys) if keys else empty
