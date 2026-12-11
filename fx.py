#!/usr/bin/env python3
"""fx - a small terminal file explorer (Python stdlib only, curses-based).

Usage: fx.py [START_DIR] [--choosedir FILE]
       fx.py --dump-config

  --choosedir FILE   On quit, write the last directory to FILE
                     (lets a shell wrapper cd into it).
  --dump-config      Print a full default config file (keys + themes)
                     to use as a starting point.

Config file: $XDG_CONFIG_HOME/fx/config.ini (default ~/.config/fx/config.ini)
"""

import configparser
import curses
import os
import re
import shutil
import stat
import subprocess
import sys
import time

PREVIEW_BYTES = 64 * 1024
SORT_MODES = ["name", "size", "modified"]

# ---------------------------------------------------------------------------
# Actions and default keybindings
# ---------------------------------------------------------------------------

# (action, default keys, description) - order is the order shown in help
ACTIONS = [
    ("down", ["j", "down"], "move down"),
    ("up", ["k", "up"], "move up"),
    ("top", ["g", "home"], "go to top"),
    ("bottom", ["G", "end"], "go to bottom"),
    ("page_down", ["pgdn", "ctrl-f", "ctrl-d"], "page down"),
    ("page_up", ["pgup", "ctrl-b", "ctrl-u"], "page up"),
    ("open", ["l", "enter", "right"], "open directory or file"),
    ("parent", ["h", "left", "backspace"], "go to parent directory"),
    ("home", ["~"], "go to home directory"),
    ("filter", ["/"], "filter entries"),
    ("clear", ["esc"], "clear filter and marks"),
    ("toggle_hidden", ["."], "show / hide hidden files"),
    ("sort", ["s"], "cycle sort: name / size / modified"),
    ("reverse", ["r"], "reverse sort order"),
    ("mark", ["space"], "mark / unmark entry"),
    ("new_file", ["a"], "new file"),
    ("new_dir", ["A"], "new directory"),
    ("rename", ["R"], "rename"),
    ("copy", ["y"], "copy (marked or current)"),
    ("cut", ["x"], "cut (marked or current)"),
    ("paste", ["p"], "paste into current directory"),
    ("delete", ["D"], "delete (asks to confirm)"),
    ("edit", ["e"], "open in $EDITOR"),
    ("open_system", ["o"], "open with system default app"),
    ("shell", ["!"], "run a shell in this directory"),
    ("next_theme", ["t"], "switch to next color theme"),
    ("pick_theme", ["T"], "choose a color theme"),
    ("help", ["?"], "show keybindings"),
    ("quit", ["q", "Q"], "quit"),
]
ACTION_NAMES = {a for a, _, _ in ACTIONS}

SPECIAL_KEYS = {
    curses.KEY_UP: "up", curses.KEY_DOWN: "down", curses.KEY_LEFT: "left",
    curses.KEY_RIGHT: "right", curses.KEY_HOME: "home", curses.KEY_END: "end",
    curses.KEY_NPAGE: "pgdn", curses.KEY_PPAGE: "pgup", curses.KEY_DC: "del",
    curses.KEY_IC: "ins", curses.KEY_BACKSPACE: "backspace",
    curses.KEY_ENTER: "enter", curses.KEY_BTAB: "shift-tab",
}
SPECIAL_KEYS.update({curses.KEY_F0 + i: f"f{i}" for i in range(1, 13)})
CHAR_NAMES = {"\n": "enter", "\r": "enter", " ": "space", "\x1b": "esc",
              "\x7f": "backspace", "\b": "backspace", "\t": "tab", ",": "comma",
              ";": "semicolon"}
NAMED_KEYS = set(SPECIAL_KEYS.values()) | set(CHAR_NAMES.values())


def key_name(ch):
    """Turn a get_wch() result into a binding name like 'j', 'G', 'ctrl-f', 'pgdn'."""
    if isinstance(ch, int):
        return SPECIAL_KEYS.get(ch)
    if ch in CHAR_NAMES:
        return CHAR_NAMES[ch]
    if len(ch) == 1 and ord(ch) < 32:
        return "ctrl-" + chr(ord(ch) + 96)
    return ch


def normalize_key(spec):
    """Normalize a key as written in the config. Returns None if invalid."""
    spec = spec.strip()
    if not spec:
        return None
    if len(spec) == 1:
        return CHAR_NAMES.get(spec, spec)
    low = spec.lower()
    aliases = {"return": "enter", "escape": "esc", "pagedown": "pgdn",
               "pageup": "pgup", "delete": "del", "bs": "backspace"}
    low = aliases.get(low, low)
    if low in NAMED_KEYS:
        return low
    m = re.fullmatch(r"(?:ctrl|c)-([a-z])", low)
    if m:
        return "ctrl-" + m.group(1)
    return None


# ---------------------------------------------------------------------------
# Themes
# ---------------------------------------------------------------------------
#
# Each role is a style string: "[attrs...] [FG] [on BG]"
#   attrs:  bold dim underline reverse italic blink
#   colors: default black red green yellow blue magenta cyan white,
#           bright-<color>, or a number 0-255
# The "cursor" role: if it sets a color it replaces the entry's style,
# otherwise its attributes are added on top of the entry's own colors.

ROLES = {
    "header": "path bar at the top",
    "status": "status bar at the bottom",
    "text": "normal files and preview text",
    "dir": "directories",
    "exec": "executable files",
    "link": "symlinks",
    "broken": "broken symlinks",
    "marked": "marked entries",
    "cursor": "selected row",
    "dim": "sizes, empty notes, binary notes",
    "border": "divider between panes",
    "message": "message line",
    "error": "error messages",
}

BUILTIN_THEMES = {
    "default": {
        "header": "bold black on cyan", "status": "black on cyan",
        "text": "default", "dir": "bold blue", "exec": "green", "link": "cyan",
        "broken": "red", "marked": "bold yellow", "cursor": "reverse",
        "dim": "bright-black", "border": "bright-black", "message": "default",
        "error": "bold red",
    },
    "gruvbox": {
        "header": "bold 235 on 214", "status": "223 on 237", "text": "223",
        "dir": "bold 109", "exec": "142", "link": "175", "broken": "167",
        "marked": "bold 214", "cursor": "bold 235 on 108", "dim": "245",
        "border": "239", "message": "223", "error": "bold 167",
    },
    "nord": {
        "header": "bold 236 on 110", "status": "253 on 238", "text": "253",
        "dir": "bold 110", "exec": "150", "link": "139", "broken": "174",
        "marked": "bold 222", "cursor": "236 on 109", "dim": "244",
        "border": "240", "message": "253", "error": "bold 174",
    },
    "dracula": {
        "header": "bold 236 on 141", "status": "253 on 238", "text": "253",
        "dir": "bold 141", "exec": "84", "link": "117", "broken": "203",
        "marked": "bold 228", "cursor": "bold 236 on 212", "dim": "61",
        "border": "61", "message": "253", "error": "bold 203",
    },
    "solarized": {
        "header": "bold 230 on 33", "status": "230 on 24", "text": "246",
        "dir": "bold 33", "exec": "64", "link": "37", "broken": "160",
        "marked": "bold 136", "cursor": "230 on 240", "dim": "242",
        "border": "240", "message": "246", "error": "bold 160",
    },
    "mono": {
        "header": "bold reverse", "status": "reverse", "text": "default",
        "dir": "bold", "exec": "default", "link": "underline", "broken": "dim",
        "marked": "bold underline", "cursor": "reverse", "dim": "dim",
        "border": "dim", "message": "default", "error": "bold",
    },
}

COLOR_NAMES = {"black": 0, "red": 1, "green": 2, "yellow": 3, "blue": 4,
               "magenta": 5, "cyan": 6, "white": 7}
ATTR_NAMES = {"bold": curses.A_BOLD, "dim": curses.A_DIM,
              "underline": curses.A_UNDERLINE, "reverse": curses.A_REVERSE,
              "blink": curses.A_BLINK, "italic": getattr(curses, "A_ITALIC", 0),
              "normal": 0}


def parse_color(word):
    word = word.lower()
    if word == "default":
        return -1
    if word in COLOR_NAMES:
        return COLOR_NAMES[word]
    if word.startswith("bright-") and word[7:] in COLOR_NAMES:
        return COLOR_NAMES[word[7:]] + 8
    if word.isdigit() and 0 <= int(word) <= 255:
        return int(word)
    raise ValueError(f"unknown color '{word}'")


def parse_style(spec):
    """'bold yellow on blue' -> (fg, bg, attrs, has_color). Raises ValueError."""
    words = spec.split()
    fg = bg = None
    attrs = 0
    i = 0
    while i < len(words):
        w = words[i].lower()
        if w in ATTR_NAMES:
            attrs |= ATTR_NAMES[w]
        elif w == "on":
            if i + 1 >= len(words):
                raise ValueError("'on' needs a background color")
            bg = parse_color(words[i + 1])
            i += 1
        elif fg is None:
            fg = parse_color(w)
        else:
            raise ValueError(f"unexpected '{words[i]}'")
        i += 1
    has_color = fg is not None or bg is not None
    return (-1 if fg is None else fg), (-1 if bg is None else bg), attrs, has_color


# ---------------------------------------------------------------------------
# Config
# ---------------------------------------------------------------------------

def config_path():
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config")
    return os.path.join(base, "fx", "config.ini")


class Config:
    def __init__(self):
        self.path = config_path()
        self.warnings = []
        self.themes = {k: dict(v) for k, v in BUILTIN_THEMES.items()}
        self.theme = "default"
        self.show_hidden = False
        self.keymap = {}  # key name -> action
        user_keys = {}

        cp = configparser.ConfigParser(delimiters=("=",), interpolation=None,
                                       inline_comment_prefixes=(";",))
        cp.optionxform = str  # keep case
        if os.path.exists(self.path):
            try:
                cp.read(self.path, encoding="utf-8")
            except (configparser.Error, OSError) as e:
                self.warnings.append(f"config: {e}")

        if cp.has_section("options"):
            opts = cp["options"]
            self.theme = opts.get("theme", self.theme).strip()
            try:
                self.show_hidden = opts.getboolean("show_hidden", False)
            except ValueError:
                self.warnings.append("config: show_hidden must be yes/no")

        if cp.has_section("keys"):
            for action, value in cp["keys"].items():
                if action not in ACTION_NAMES:
                    self.warnings.append(f"config: unknown action '{action}'")
                    continue
                keys = []
                if value.strip().lower() != "none":
                    for part in value.split(","):
                        k = normalize_key(part)
                        if k is None:
                            self.warnings.append(f"config: bad key '{part.strip()}' for {action}")
                        else:
                            keys.append(k)
                user_keys[action] = keys

        # custom themes: [theme:NAME], optional "inherit = OTHER"
        for section in cp.sections():
            if not section.startswith("theme:"):
                continue
            name = section[6:].strip()
            sec = cp[section]
            parent = sec.get("inherit", "default").strip()
            base = dict(self.themes.get(parent, BUILTIN_THEMES["default"]))
            for role, spec in sec.items():
                if role == "inherit":
                    continue
                if role not in ROLES:
                    self.warnings.append(f"theme {name}: unknown role '{role}'")
                    continue
                try:
                    parse_style(spec)
                    base[role] = spec
                except ValueError as e:
                    self.warnings.append(f"theme {name}.{role}: {e}")
            self.themes[name] = base

        if self.theme not in self.themes:
            self.warnings.append(f"config: unknown theme '{self.theme}'")
            self.theme = "default"

        # build keymap: defaults, minus defaults of overridden actions, plus user keys
        for action, keys, _ in ACTIONS:
            if action not in user_keys:
                for k in keys:
                    self.keymap.setdefault(k, action)
        for action, keys in user_keys.items():
            for k in keys:
                self.keymap[k] = action  # user binding wins over any default

    def keys_for(self, action):
        return [k for k, a in self.keymap.items() if a == action]

    def save_theme(self, name):
        """Set 'theme = NAME' under [options], keeping the rest of the file as written."""
        try:
            lines = open(self.path, encoding="utf-8").read().splitlines() if os.path.exists(self.path) else []
        except OSError as e:
            return f"could not read config: {e.strerror}"
        out, in_opts, done, has_opts = [], False, False, False
        for line in lines:
            s = line.strip()
            if s.startswith("["):
                if in_opts and not done:
                    out.append(f"theme = {name}")
                    done = True
                in_opts = s.lower() == "[options]"
                has_opts = has_opts or in_opts
            elif in_opts and not done and re.match(r"theme\s*=", s):
                out.append(f"theme = {name}")
                done = True
                continue
            out.append(line)
        if in_opts and not done:
            out.append(f"theme = {name}")
            done = True
        if not has_opts:
            out = ["[options]", f"theme = {name}", ""] + out
        try:
            os.makedirs(os.path.dirname(self.path), exist_ok=True)
            with open(self.path, "w", encoding="utf-8") as f:
                f.write("\n".join(out) + "\n")
        except OSError as e:
            return f"could not save config: {e.strerror}"
        return None


def dump_config():
    out = ["# fx config - save as " + config_path(), "",
           "[options]", "theme = default", "show_hidden = no", "",
           "# Keybindings: action = key, key, ...",
           "# Keys: single characters (case-sensitive), ctrl-<letter>, comma, semicolon,",
           "#   " + ", ".join(sorted(NAMED_KEYS - {"comma", "semicolon"})),
           "# Setting an action replaces its default keys. Use 'none' to unbind.",
           "[keys]"]
    w = max(len(a) for a, _, _ in ACTIONS)
    for action, keys, desc in ACTIONS:
        out.append(f"{action.ljust(w)} = {', '.join(keys)}".ljust(40) + f"  ; {desc}")
    out += ["", "# Custom themes: [theme:NAME]. 'inherit' picks a theme to start from.",
            "# Style: [bold|dim|underline|reverse|italic] [FG] [on BG]",
            "# Colors: default, black, red, green, yellow, blue, magenta, cyan, white,",
            "#   bright-<color>, or 0-255. Built-in themes: " + ", ".join(BUILTIN_THEMES),
            "[theme:mine]", "inherit = default"]
    for role, spec in BUILTIN_THEMES["default"].items():
        out.append(f"{role.ljust(8)} = {spec}".ljust(40) + f"  ; {ROLES[role]}")
    # configparser only treats ';' as a comment at the start of a line, so move them
    fixed = []
    for line in out:
        if "  ; " in line:
            body, comment = line.split("  ; ", 1)
            fixed.append(f"; {comment}")
            fixed.append(body.rstrip())
        else:
            fixed.append(line)
    print("\n".join(fixed))


# ---------------------------------------------------------------------------
# Explorer
# ---------------------------------------------------------------------------

def human_size(n):
    for unit in ("B", "K", "M", "G", "T"):
        if n < 1024:
            return f"{n:.0f}{unit}" if unit == "B" else f"{n:.1f}{unit}"
        n /= 1024
    return f"{n:.1f}P"


class Entry:
    __slots__ = ("name", "path", "is_dir", "is_link", "size", "mtime", "mode", "broken")

    def __init__(self, directory, name):
        self.name = name
        self.path = os.path.join(directory, name)
        self.is_link = os.path.islink(self.path)
        self.broken = False
        try:
            st = os.stat(self.path)
        except OSError:
            try:
                st = os.lstat(self.path)
            except OSError:
                st = None
            self.broken = True
        if st is None:
            self.is_dir, self.size, self.mtime, self.mode = False, 0, 0, 0
        else:
            self.is_dir = stat.S_ISDIR(st.st_mode) and not self.broken
            self.size = st.st_size
            self.mtime = st.st_mtime
            self.mode = st.st_mode


class Explorer:
    def __init__(self, scr, start, cfg):
        self.scr = scr
        self.cfg = cfg
        self.cwd = os.path.abspath(start)
        self.entries = []
        self.cursor = 0
        self.top = 0
        self.show_hidden = cfg.show_hidden
        self.sort_mode = 0
        self.sort_reverse = False
        self.filter = ""
        self.marked = set()
        self.clipboard = []
        self.clip_op = None
        self.message = ""
        self.message_is_error = False
        self.remember = {}
        self.preview_cache = (None, [])
        self.styles = {}
        curses.curs_set(0)
        self.has_color = curses.has_colors()
        if self.has_color:
            curses.start_color()
            curses.use_default_colors()
        self.theme_names = list(cfg.themes)
        self.apply_theme(cfg.theme)
        if cfg.warnings:
            self.error(cfg.warnings[0] + (f" (+{len(cfg.warnings) - 1} more)" if len(cfg.warnings) > 1 else ""))
        self.load()

    # ---------- messages ----------
    def info(self, msg):
        self.message, self.message_is_error = msg, False

    def error(self, msg):
        self.message, self.message_is_error = msg, True

    # ---------- themes ----------
    def apply_theme(self, name):
        theme = self.cfg.themes[name]
        self.theme = name
        ncolors = curses.COLORS if self.has_color else 0
        self.styles = {}
        for i, role in enumerate(ROLES, start=1):
            try:
                fg, bg, attrs, has_color = parse_style(theme.get(role, "default"))
            except ValueError:
                fg, bg, attrs, has_color = -1, -1, 0, False
            if self.has_color and has_color:
                # degrade colors the terminal can't show
                if fg >= ncolors:
                    fg = fg % 8
                if bg >= ncolors:
                    bg = bg % 8
                try:
                    curses.init_pair(i, fg, bg)
                    attrs |= curses.color_pair(i)
                except curses.error:
                    pass
            self.styles[role] = (attrs, has_color)
        self.preview_cache = (None, [])

    def style(self, role):
        return self.styles[role][0]

    def cycle_theme(self, step=1):
        i = self.theme_names.index(self.theme)
        name = self.theme_names[(i + step) % len(self.theme_names)]
        self.set_theme(name)

    def set_theme(self, name):
        self.apply_theme(name)
        err = self.cfg.save_theme(name)
        if err:
            self.error(f"Theme: {name} ({err})")
        else:
            self.info(f"Theme: {name}")

    def pick_theme(self):
        original = self.theme
        idx = self.theme_names.index(original)
        while True:
            self.apply_theme(self.theme_names[idx])
            self.draw()
            h, w = self.scr.getmaxyx()
            names = self.theme_names
            bw = min(w - 4, max(len(n) for n in names) + 8)
            bh = min(h - 4, len(names) + 2)
            y0, x0 = max(1, (h - bh) // 2), max(1, (w - bw) // 2)
            first = max(0, min(idx - (bh - 3), len(names) - (bh - 2)))
            self.safe_addstr(y0, x0, "┌" + " themes ".center(bw - 2, "─") + "┐", self.style("border"))
            for r in range(bh - 2):
                j = first + r
                label = f" {names[j]}" if j < len(names) else ""
                attr = self.style("text")
                if j == idx:
                    attr = self.cursor_attr(attr)
                self.safe_addstr(y0 + 1 + r, x0, "│", self.style("border"))
                self.safe_addstr(y0 + 1 + r, x0 + 1, label.ljust(bw - 2), attr)
                self.safe_addstr(y0 + 1 + r, x0 + bw - 1, "│", self.style("border"))
            self.safe_addstr(y0 + bh - 1, x0, "└" + " enter/esc ".center(bw - 2, "─") + "┘", self.style("border"))
            self.scr.refresh()
            k = key_name(self.scr.get_wch())
            action = self.cfg.keymap.get(k)
            if k == "enter":
                self.set_theme(names[idx])
                return
            if k == "esc" or action == "quit":
                self.apply_theme(original)
                return
            if action == "down":
                idx = (idx + 1) % len(names)
            elif action == "up":
                idx = (idx - 1) % len(names)

    def cursor_attr(self, base):
        attrs, has_color = self.styles["cursor"]
        return attrs if has_color else base | attrs

    # ---------- directory loading ----------
    def load(self, select=None):
        try:
            names = os.listdir(self.cwd)
        except OSError as e:
            self.error(f"Cannot read {self.cwd}: {e.strerror}")
            names = []
        if not self.show_hidden:
            names = [n for n in names if not n.startswith(".")]
        if self.filter:
            f = self.filter.lower()
            names = [n for n in names if f in n.lower()]
        entries = [Entry(self.cwd, n) for n in names]

        mode = SORT_MODES[self.sort_mode]
        if mode == "name":
            key = lambda e: e.name.lower()
        elif mode == "size":
            key = lambda e: (e.size, e.name.lower())
        else:
            key = lambda e: (e.mtime, e.name.lower())
        entries.sort(key=key, reverse=self.sort_reverse)
        entries.sort(key=lambda e: not e.is_dir)  # directories first
        self.entries = entries
        self.marked &= {e.path for e in entries}

        target = select or self.remember.get(self.cwd)
        self.cursor = 0
        if target:
            for i, e in enumerate(entries):
                if e.name == target:
                    self.cursor = i
                    break
        self.clamp()

    def reload_keep(self):
        cur = self.current()
        self.load(select=cur.name if cur else None)

    def current(self):
        if 0 <= self.cursor < len(self.entries):
            return self.entries[self.cursor]
        return None

    def selection(self):
        if self.marked:
            return [e.path for e in self.entries if e.path in self.marked]
        cur = self.current()
        return [cur.path] if cur else []

    def clamp(self):
        n = len(self.entries)
        self.cursor = max(0, min(self.cursor, n - 1)) if n else 0
        h = self.list_height()
        if self.cursor < self.top:
            self.top = self.cursor
        elif self.cursor >= self.top + h:
            self.top = self.cursor - h + 1
        self.top = max(0, min(self.top, max(0, n - h)))

    def list_height(self):
        h, _ = self.scr.getmaxyx()
        return max(1, h - 3)

    # ---------- navigation ----------
    def chdir(self, path, select=None):
        path = os.path.abspath(path)
        if not os.path.isdir(path):
            self.error(f"Not a directory: {path}")
            return
        if not os.access(path, os.R_OK | os.X_OK):
            self.error(f"Permission denied: {path}")
            return
        cur = self.current()
        if cur:
            self.remember[self.cwd] = cur.name
        self.cwd = path
        self.filter = ""
        self.marked.clear()
        self.top = 0
        self.load(select)

    def go_parent(self):
        parent = os.path.dirname(self.cwd)
        if parent != self.cwd:
            self.chdir(parent, select=os.path.basename(self.cwd))

    def open_current(self):
        e = self.current()
        if not e:
            return
        if e.is_dir:
            self.chdir(e.path)
        else:
            self.edit(e.path)

    # ---------- external programs ----------
    def run_external(self, argv):
        curses.def_prog_mode()
        curses.endwin()
        try:
            subprocess.call(argv, cwd=self.cwd)
        except OSError as ex:
            self.error(f"Failed to run {argv[0]}: {ex.strerror}")
        finally:
            curses.reset_prog_mode()
            self.scr.refresh()
            curses.curs_set(0)
        self.reload_keep()

    def edit(self, path):
        editor = os.environ.get("VISUAL") or os.environ.get("EDITOR") or "vi"
        self.run_external(editor.split() + [path])

    def open_system(self, path):
        opener = "xdg-open" if sys.platform.startswith("linux") else "open"
        if not shutil.which(opener):
            self.error(f"{opener} not found")
            return
        subprocess.Popen([opener, path], stdout=subprocess.DEVNULL,
                         stderr=subprocess.DEVNULL, start_new_session=True)
        self.info(f"Opened {os.path.basename(path)}")

    # ---------- prompts ----------
    def prompt(self, label, initial=""):
        """Single-line input at the bottom. Returns None on Esc."""
        h, w = self.scr.getmaxyx()
        buf = list(initial)
        pos = len(buf)
        curses.curs_set(1)
        try:
            while True:
                text = "".join(buf)
                line = label + text
                start = max(0, len(label) + pos - (w - 2))
                self.scr.move(h - 1, 0)
                self.scr.clrtoeol()
                self.scr.addstr(h - 1, 0, line[start:start + w - 1], self.style("message"))
                self.scr.move(h - 1, min(w - 1, len(label) + pos - start))
                self.scr.refresh()
                ch = self.scr.get_wch()
                if ch in ("\n", "\r", curses.KEY_ENTER):
                    return text
                if ch == "\x1b":
                    return None
                if ch in (curses.KEY_BACKSPACE, "\x7f", "\b"):
                    if pos > 0:
                        del buf[pos - 1]
                        pos -= 1
                elif ch == curses.KEY_DC:
                    if pos < len(buf):
                        del buf[pos]
                elif ch == curses.KEY_LEFT:
                    pos = max(0, pos - 1)
                elif ch == curses.KEY_RIGHT:
                    pos = min(len(buf), pos + 1)
                elif ch in (curses.KEY_HOME, "\x01"):
                    pos = 0
                elif ch in (curses.KEY_END, "\x05"):
                    pos = len(buf)
                elif ch == "\x15":  # Ctrl-U
                    buf, pos = buf[pos:], 0
                elif isinstance(ch, str) and ch.isprintable():
                    buf.insert(pos, ch)
                    pos += 1
        finally:
            curses.curs_set(0)

    def confirm(self, question):
        ans = self.prompt(f"{question} [y/N] ")
        return ans is not None and ans.strip().lower() in ("y", "yes")

    # ---------- file operations ----------
    def valid_name(self, name):
        if not name or name in (".", "..") or "/" in name:
            self.error("Invalid name")
            return False
        return True

    def new_file(self):
        name = self.prompt("New file: ")
        if name is None or not self.valid_name(name):
            return
        path = os.path.join(self.cwd, name)
        if os.path.lexists(path):
            self.error(f"Already exists: {name}")
            return
        try:
            open(path, "x").close()
            self.info(f"Created {name}")
        except OSError as e:
            self.error(f"Error: {e.strerror}")
        self.load(select=name)

    def new_dir(self):
        name = self.prompt("New directory: ")
        if name is None or not self.valid_name(name):
            return
        try:
            os.mkdir(os.path.join(self.cwd, name))
            self.info(f"Created {name}/")
        except OSError as e:
            self.error(f"Error: {e.strerror}")
        self.load(select=name)

    def rename(self):
        e = self.current()
        if not e:
            return
        name = self.prompt("Rename to: ", e.name)
        if name is None or name == e.name or not self.valid_name(name):
            return
        dest = os.path.join(self.cwd, name)
        if os.path.lexists(dest):
            self.error(f"Already exists: {name}")
            return
        try:
            os.rename(e.path, dest)
            self.info(f"Renamed to {name}")
        except OSError as ex:
            self.error(f"Error: {ex.strerror}")
        self.load(select=name)

    def delete(self):
        paths = self.selection()
        if not paths:
            return
        what = os.path.basename(paths[0]) if len(paths) == 1 else f"{len(paths)} items"
        if not self.confirm(f"Delete {what} permanently?"):
            self.info("Cancelled")
            return
        errors = 0
        for p in paths:
            try:
                if os.path.isdir(p) and not os.path.islink(p):
                    shutil.rmtree(p)
                else:
                    os.remove(p)
            except OSError:
                errors += 1
        self.marked.clear()
        msg = f"Deleted {len(paths) - errors} item(s)"
        self.error(msg + f", {errors} failed") if errors else self.info(msg)
        self.load()

    def yank(self, op):
        paths = self.selection()
        if not paths:
            return
        self.clipboard = paths
        self.clip_op = op
        self.marked.clear()
        verb = "Copied" if op == "copy" else "Cut"
        self.info(f"{verb} {len(paths)} item(s) — paste to place them")

    def paste(self):
        if not self.clipboard:
            self.error("Clipboard is empty")
            return
        done, errors, last = 0, [], None
        for src in self.clipboard:
            name = os.path.basename(src)
            dest = self.unique_dest(name)
            real_src = os.path.realpath(src)
            if os.path.isdir(src) and (os.path.realpath(self.cwd) + os.sep).startswith(real_src + os.sep):
                errors.append(f"{name}: cannot paste a directory into itself")
                continue
            try:
                if self.clip_op == "cut":
                    shutil.move(src, dest)
                elif os.path.isdir(src) and not os.path.islink(src):
                    shutil.copytree(src, dest, symlinks=True)
                else:
                    shutil.copy2(src, dest, follow_symlinks=False)
                done += 1
                last = os.path.basename(dest)
            except (OSError, shutil.Error) as e:
                errors.append(f"{name}: {getattr(e, 'strerror', None) or e}")
        if self.clip_op == "cut":
            self.clipboard, self.clip_op = [], None
        msg = f"Pasted {done} item(s)"
        self.error(f"{msg}; error: {errors[0]}") if errors else self.info(msg)
        self.load(select=last)

    def unique_dest(self, name):
        dest = os.path.join(self.cwd, name)
        if not os.path.lexists(dest):
            return dest
        base, ext = os.path.splitext(name)
        i = 1
        while True:
            cand = os.path.join(self.cwd, f"{base} (copy{'' if i == 1 else ' ' + str(i)}){ext}")
            if not os.path.lexists(cand):
                return cand
            i += 1

    # ---------- preview ----------
    def preview_lines(self, e, height):
        key = (e.path, e.mtime, height, self.show_hidden)
        if self.preview_cache[0] == key:
            return self.preview_cache[1]
        lines = self._build_preview(e, height)
        self.preview_cache = (key, lines)
        return lines

    def _build_preview(self, e, height):
        """Returns a list of (text, role)."""
        if e.broken:
            try:
                return [("broken link -> " + os.readlink(e.path), "broken")]
            except OSError:
                return [("unreadable", "error")]
        if e.is_dir:
            try:
                names = sorted(os.listdir(e.path), key=str.lower)
            except OSError as ex:
                return [(ex.strerror or "unreadable", "error")]
            if not self.show_hidden:
                names = [n for n in names if not n.startswith(".")]
            if not names:
                return [("(empty)", "dim")]
            out = []
            for n in names[:height]:
                isdir = os.path.isdir(os.path.join(e.path, n))
                out.append((n + ("/" if isdir else ""), "dir" if isdir else "text"))
            return out
        if not stat.S_ISREG(e.mode):
            return [("(special file)", "dim")]
        try:
            with open(e.path, "rb") as f:
                data = f.read(PREVIEW_BYTES)
        except OSError as ex:
            return [(ex.strerror or "unreadable", "error")]
        if b"\x00" in data:
            return [(f"binary file, {human_size(e.size)}", "dim")]
        text = data.decode("utf-8", errors="replace").expandtabs(4)
        out = []
        for raw in text.splitlines():
            out.append((raw, "text"))
            if len(out) >= height:
                break
        return out or [("(empty file)", "dim")]

    # ---------- drawing ----------
    def safe_addstr(self, y, x, s, attr=0, maxw=None):
        h, w = self.scr.getmaxyx()
        if y < 0 or y >= h or x >= w:
            return
        limit = (w - x) if maxw is None else min(maxw, w - x)
        if y == h - 1:
            limit = min(limit, w - x - 1)  # avoid writing the last cell
        if limit <= 0:
            return
        s = "".join(c if c.isprintable() else "?" for c in s)[:limit]
        try:
            self.scr.addstr(y, x, s, attr)
        except curses.error:
            pass

    def entry_attr(self, e):
        if e.path in self.marked:
            return self.style("marked")
        if e.broken:
            return self.style("broken")
        if e.is_dir:
            return self.style("dir")
        if e.is_link:
            return self.style("link")
        if e.mode & stat.S_IXUSR:
            return self.style("exec")
        return self.style("text")

    def draw(self):
        self.scr.erase()
        h, w = self.scr.getmaxyx()
        if h < 5 or w < 20:
            self.safe_addstr(0, 0, "Terminal too small")
            self.scr.refresh()
            return

        # header
        home = os.path.expanduser("~")
        path = self.cwd
        if path == home or path.startswith(home + os.sep):
            path = "~" + path[len(home):]
        header = f" {path}"
        if self.filter:
            header += f"  [filter: {self.filter}]"
        self.safe_addstr(0, 0, header.ljust(w), self.style("header"))

        list_w = w if w < 60 else max(30, w * 45 // 100)
        lh = self.list_height()
        self.clamp()

        # list pane
        if not self.entries:
            self.safe_addstr(1, 1, "(empty)" if not self.filter else "(no matches)", self.style("dim"))
        for row in range(lh):
            i = self.top + row
            if i >= len(self.entries):
                break
            e = self.entries[i]
            mark = "*" if e.path in self.marked else " "
            name = e.name + ("/" if e.is_dir else "") + ("@" if e.is_link and not e.is_dir else "")
            size = "" if e.is_dir else human_size(e.size)
            avail = list_w - 3 - len(size) - 1
            if len(name) > avail:
                name = name[:max(1, avail - 1)] + "…"
            attr = self.entry_attr(e)
            if i == self.cursor:
                line = f"{mark} {name.ljust(avail)} {size}"
                self.safe_addstr(1 + row, 0, line.ljust(list_w - 1), self.cursor_attr(attr), maxw=list_w - 1)
            else:
                self.safe_addstr(1 + row, 0, f"{mark} {name}", attr, maxw=list_w - 1)
                self.safe_addstr(1 + row, list_w - 1 - len(size), size, self.style("dim"))

        # preview pane
        if list_w < w:
            px = list_w + 1
            pw = w - px - 1
            for y in range(1, 1 + lh):
                self.safe_addstr(y, list_w, "│", self.style("border"))
            cur = self.current()
            if cur:
                for row, (text, role) in enumerate(self.preview_lines(cur, lh)):
                    self.safe_addstr(1 + row, px, text, self.style(role), maxw=pw)

        # status bar
        cur = self.current()
        info = ""
        if cur:
            perms = stat.filemode(cur.mode) if cur.mode else "?"
            mtime = time.strftime("%Y-%m-%d %H:%M", time.localtime(cur.mtime)) if cur.mtime else ""
            info = f" {perms}  {mtime}  {'' if cur.is_dir else human_size(cur.size)}"
        right = f"{self.cursor + 1 if self.entries else 0}/{len(self.entries)}  sort:{SORT_MODES[self.sort_mode]}{'↓' if self.sort_reverse else ''}"
        if self.show_hidden:
            right += "  +hidden"
        if self.clipboard:
            right += f"  clip:{len(self.clipboard)}({self.clip_op})"
        right += f"  {self.theme}"
        help_keys = self.cfg.keys_for("help")
        if help_keys:
            right += f"  {help_keys[0]}:help"
        right += " "
        bar = info.ljust(max(0, w - len(right))) + right
        self.safe_addstr(h - 2, 0, bar[:w].ljust(w), self.style("status"))

        if self.message:
            self.safe_addstr(h - 1, 0, self.message, self.style("error" if self.message_is_error else "message"))
        self.scr.refresh()

    def show_help(self):
        rows = []
        for action, _, desc in ACTIONS:
            keys = self.cfg.keys_for(action)
            rows.append((", ".join(keys) if keys else "(unbound)", desc))
        rows.append(("", ""))
        rows.append(("config", self.cfg.path))
        offset = 0
        while True:
            self.scr.erase()
            h, w = self.scr.getmaxyx()
            self.safe_addstr(0, 0, " fx — keys ".ljust(w), self.style("header"))
            body = h - 3
            kw = min(28, max(len(k) for k, _ in rows) + 2)
            for r in range(body):
                i = offset + r
                if i >= len(rows):
                    break
                k, d = rows[i]
                self.safe_addstr(2 + r, 2, k, self.style("dir"), maxw=kw - 1)
                self.safe_addstr(2 + r, 2 + kw, d, self.style("text"))
            more = offset + body < len(rows)
            self.safe_addstr(h - 1, 0, ("j/k to scroll, " if more or offset else "") + "any other key to return",
                             self.style("dim"))
            self.scr.refresh()
            action = self.cfg.keymap.get(key_name(self.scr.get_wch()))
            if action == "down" and more:
                offset += 1
            elif action == "up" and offset:
                offset -= 1
            elif action not in ("down", "up"):
                return

    # ---------- main loop ----------
    def run(self):
        while True:
            self.draw()
            try:
                ch = self.scr.get_wch()
            except curses.error:
                continue
            except KeyboardInterrupt:
                return
            if ch == curses.KEY_RESIZE:
                curses.update_lines_cols()
                self.clamp()
                continue
            self.message = ""
            action = self.cfg.keymap.get(key_name(ch))
            if action == "quit":
                return
            if action:
                getattr(self, "do_" + action)()
            self.clamp()

    # ---------- actions (one per entry in ACTIONS) ----------
    def do_down(self):
        self.cursor = min(len(self.entries) - 1, self.cursor + 1)

    def do_up(self):
        self.cursor = max(0, self.cursor - 1)

    def do_top(self):
        self.cursor = 0

    def do_bottom(self):
        self.cursor = len(self.entries) - 1

    def do_page_down(self):
        self.cursor = min(len(self.entries) - 1, self.cursor + self.list_height())

    def do_page_up(self):
        self.cursor = max(0, self.cursor - self.list_height())

    def do_open(self):
        self.open_current()

    def do_parent(self):
        self.go_parent()

    def do_home(self):
        self.chdir(os.path.expanduser("~"))

    def do_filter(self):
        f = self.prompt("/", self.filter)
        self.filter = "" if f is None else f
        self.load()

    def do_clear(self):
        if self.filter:
            self.filter = ""
            self.load()
        self.marked.clear()

    def do_toggle_hidden(self):
        self.show_hidden = not self.show_hidden
        self.reload_keep()

    def do_sort(self):
        self.sort_mode = (self.sort_mode + 1) % len(SORT_MODES)
        self.reload_keep()

    def do_reverse(self):
        self.sort_reverse = not self.sort_reverse
        self.reload_keep()

    def do_mark(self):
        cur = self.current()
        if cur:
            self.marked ^= {cur.path}
            self.do_down()

    def do_new_file(self):
        self.new_file()

    def do_new_dir(self):
        self.new_dir()

    def do_rename(self):
        self.rename()

    def do_copy(self):
        self.yank("copy")

    def do_cut(self):
        self.yank("cut")

    def do_paste(self):
        self.paste()

    def do_delete(self):
        self.delete()

    def do_edit(self):
        cur = self.current()
        if cur:
            self.edit(cur.path)

    def do_open_system(self):
        cur = self.current()
        if cur:
            self.open_system(cur.path)

    def do_shell(self):
        self.run_external([os.environ.get("SHELL", "/bin/sh")])

    def do_next_theme(self):
        self.cycle_theme()

    def do_pick_theme(self):
        self.pick_theme()

    def do_help(self):
        self.show_help()


def main():
    args = sys.argv[1:]
    choosedir = None
    if "--dump-config" in args:
        dump_config()
        return
    if "--choosedir" in args:
        i = args.index("--choosedir")
        if i + 1 >= len(args):
            sys.exit("--choosedir needs a file argument")
        choosedir = args[i + 1]
        del args[i:i + 2]
    if args and args[0] in ("-h", "--help"):
        print(__doc__)
        return
    start = args[0] if args else "."
    if not os.path.isdir(start):
        sys.exit(f"fx: not a directory: {start}")

    cfg = Config()
    os.environ.setdefault("ESCDELAY", "25")
    result = {}

    def wrapped(scr):
        ex = Explorer(scr, start, cfg)
        ex.run()
        result["cwd"] = ex.cwd

    curses.wrapper(wrapped)
    if choosedir and "cwd" in result:
        with open(choosedir, "w") as f:
            f.write(result["cwd"])


if __name__ == "__main__":
    main()
