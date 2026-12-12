"""Actions, key names, built-in keymap presets and the Keymap class."""

import curses
import re

# (action, description, group) - the order is the order shown in help
ACTIONS = [
    ("down", "Move down", "Navigation"),
    ("up", "Move up", "Navigation"),
    ("top", "Go to top", "Navigation"),
    ("bottom", "Go to bottom", "Navigation"),
    ("page_down", "Page down", "Navigation"),
    ("page_up", "Page up", "Navigation"),
    ("open", "Open directory or file", "Navigation"),
    ("parent", "Go to parent directory", "Navigation"),
    ("home", "Go to home directory", "Navigation"),
    ("back", "Back to the previous folder", "Navigation"),
    ("forward", "Forward again", "Navigation"),
    ("find", "Find files by name (fuzzy)", "Navigation"),
    ("grep", "Search inside files", "Navigation"),
    ("add_bookmark", "Bookmark this folder", "Navigation"),
    ("bookmarks", "Bookmarks and recent folders", "Navigation"),
    ("jump", "Jump with zoxide (folders you use most)", "Navigation"),
    ("filter", "Filter entries", "View"),
    ("clear", "Clear filter and marks", "View"),
    ("toggle_hidden", "Show / hide hidden files", "View"),
    ("view", "Read the file full screen (scroll, search)", "View"),
    ("toggle_render", "Markdown / JSON / CSV: rendered or raw", "View"),
    ("preview_down", "Scroll the preview down", "View"),
    ("preview_up", "Scroll the preview up", "View"),
    ("preview_page_down", "Scroll the preview a page down", "View"),
    ("preview_page_up", "Scroll the preview a page up", "View"),
    ("sort_menu", "Sort by… (name, date, size, type)", "View"),
    ("sort", "Cycle sort: name / size / modified / type", "View"),
    ("reverse", "Reverse sort order", "View"),
    ("next_theme", "Next colour theme", "View"),
    ("pick_theme", "Choose a colour theme", "View"),
    ("info", "Details about the selected item", "View"),
    ("dir_sizes", "Calculate folder sizes", "View"),
    ("other_pane", "Switch pane (opens a second pane)", "View"),
    ("toggle_dual", "One pane / two panes", "View"),
    ("mark", "Mark / unmark entry", "Files"),
    ("new_file", "New file", "Files"),
    ("new_dir", "New directory", "Files"),
    ("rename", "Rename", "Files"),
    ("copy", "Copy (marked or current)", "Files"),
    ("cut", "Cut (marked or current)", "Files"),
    ("paste", "Paste into current directory", "Files"),
    ("delete", "Move to trash", "Files"),
    ("delete_forever", "Delete permanently (asks to confirm)", "Files"),
    ("undo", "Undo last change", "Files"),
    ("compress", "Compress into an archive", "Files"),
    ("jobs", "Background jobs (progress, cancel)", "Files"),
    ("edit", "Open in $EDITOR", "Programs"),
    ("open_system", "Open with system default app", "Programs"),
    ("shell", "Run a shell in this directory", "Programs"),
    ("next_tab", "Next tab", "fx"),
    ("prev_tab", "Previous tab", "fx"),
    ("help", "Help and keybindings tab", "fx"),
    ("settings", "Settings tab (options and colours)", "fx"),
    ("quit", "Quit", "fx"),
]
ACTION_NAMES = [a for a, _, _ in ACTIONS]
DESCRIPTIONS = {a: d for a, d, _ in ACTIONS}
ESSENTIAL = ("quit", "help")  # a keymap without these leaves the user stuck

PRESETS = {
    "vim": {
        "down": ["j", "down"], "up": ["k", "up"], "top": ["g", "home"],
        "bottom": ["G", "end"], "page_down": ["pgdn", "ctrl-f", "ctrl-d"],
        "page_up": ["pgup", "ctrl-b", "ctrl-u"], "open": ["l", "enter", "right"],
        "parent": ["h", "left", "backspace"], "home": ["~"],
        "back": ["H"], "forward": ["L"], "find": ["ctrl-p"], "grep": ["ctrl-g"],
        "add_bookmark": ["m"], "bookmarks": ["'"], "jump": ["Z"], "other_pane": ["w"], "toggle_dual": ["W"],
        "info": ["i"], "dir_sizes": ["U"], "filter": ["/"],
        "clear": ["c"], "toggle_hidden": ["."], "view": ["v"], "toggle_render": ["M"],
        "preview_down": ["]", "ctrl-e"], "preview_up": ["[", "ctrl-y"], "preview_page_down": ["}"],
        "preview_page_up": ["{"], "sort_menu": ["S"], "sort": ["s"], "reverse": ["r"],
        "next_theme": ["t"], "pick_theme": ["T"], "mark": ["space"],
        "new_file": ["a"], "new_dir": ["A"], "rename": ["R"], "copy": ["y"],
        "cut": ["x"], "paste": ["p"], "delete": ["D"],
        "delete_forever": ["X"], "undo": ["u"], "compress": ["z"], "jobs": ["J"], "edit": ["e"],
        "open_system": ["o"], "shell": ["!"], "next_tab": ["tab"],
        "prev_tab": ["shift-tab"], "help": ["?"], "settings": ["comma"], "quit": ["esc", "q", "Q"],
    },
    "classic": {
        "down": ["down"], "up": ["up"], "top": ["home"], "bottom": ["end"],
        "page_down": ["pgdn"], "page_up": ["pgup"], "open": ["enter", "right"],
        "parent": ["backspace", "left"], "home": ["~"], "back": ["ctrl-u"], "forward": ["ctrl-y"],
        "find": ["ctrl-p"], "grep": ["ctrl-g"], "add_bookmark": ["ctrl-d"], "bookmarks": ["ctrl-b"], "jump": ["Z"],
        "other_pane": ["ctrl-w"], "toggle_dual": ["ctrl-x"], "info": ["i"], "dir_sizes": ["U"], "filter": ["/", "ctrl-f"],
        "clear": ["ctrl-l"], "toggle_hidden": ["."], "view": ["v"], "toggle_render": ["M"],
        "preview_down": ["]"], "preview_up": ["["], "preview_page_down": ["}"], "preview_page_up": ["{"], "sort_menu": ["S"], "sort": ["f9"],
        "reverse": ["ctrl-r"], "next_theme": ["ctrl-t"], "pick_theme": ["f12"],
        "mark": ["ins", "space"], "new_file": ["ctrl-n"], "new_dir": ["f7"],
        "rename": ["f2"], "copy": ["f5"], "cut": ["f6"], "paste": ["ctrl-v"],
        "delete": ["f8", "del"], "delete_forever": ["X"], "undo": ["u"], "compress": ["z"],
        "jobs": ["J"], "edit": ["f4"], "open_system": ["f3"],
        "shell": ["ctrl-o"], "next_tab": ["tab"], "prev_tab": ["shift-tab"],
        "help": ["f1", "?"], "settings": ["f11", "ctrl-k"], "quit": ["esc", "f10", "q"],
    },
}
PRESET_INFO = {
    "vim": "Letter keys: hjkl to move, single letters for commands",
    "classic": "Arrow keys and F-keys (F5 copy, F6 cut, F8 trash, F10 quit)",
}

# ---------------------------------------------------------------------------
# Key names
# ---------------------------------------------------------------------------

SPECIAL_KEYS = {
    curses.KEY_UP: "up", curses.KEY_DOWN: "down", curses.KEY_LEFT: "left",
    curses.KEY_RIGHT: "right", curses.KEY_HOME: "home", curses.KEY_END: "end",
    curses.KEY_NPAGE: "pgdn", curses.KEY_PPAGE: "pgup", curses.KEY_DC: "del",
    curses.KEY_IC: "ins", curses.KEY_BACKSPACE: "backspace",
    curses.KEY_ENTER: "enter", curses.KEY_BTAB: "shift-tab",
    curses.KEY_RESIZE: "resize",
    curses.KEY_MOUSE: "mouse",
}
SPECIAL_KEYS.update({curses.KEY_F0 + i: f"f{i}" for i in range(1, 13)})
CHAR_NAMES = {"\n": "enter", "\r": "enter", " ": "space", "\x1b": "esc",
              "\x7f": "backspace", "\b": "backspace", "\t": "tab",
              ",": "comma", ";": "semicolon"}
NAMED_KEYS = (set(SPECIAL_KEYS.values()) | set(CHAR_NAMES.values())) - {"resize", "mouse"}
PRETTY = {"pgdn": "PgDn", "pgup": "PgUp", "del": "Del", "ins": "Ins",
          "esc": "Esc", "enter": "Enter", "space": "Space", "tab": "Tab",
          "shift-tab": "Shift-Tab", "backspace": "Backspace", "home": "Home",
          "end": "End", "up": "↑", "down": "↓", "left": "←", "right": "→",
          "comma": ",", "semicolon": ";"}


def key_name(ch):
    """Turn a get_wch() result into a key name like 'j', 'G', 'ctrl-f', 'pgdn'.

    Returns None for keys fx has no name for."""
    if isinstance(ch, int):
        return SPECIAL_KEYS.get(ch)
    if ch in CHAR_NAMES:
        return CHAR_NAMES[ch]
    if len(ch) == 1 and ord(ch) < 32:
        return "ctrl-" + chr(ord(ch) + 96)
    return ch


def normalize_key(spec):
    """Normalize a key as written in a config file. Returns None if invalid."""
    spec = spec.strip()
    if not spec:
        return None
    if len(spec) == 1:
        return CHAR_NAMES.get(spec, spec)
    low = spec.lower()
    aliases = {"return": "enter", "escape": "esc", "pagedown": "pgdn",
               "pageup": "pgup", "delete": "del", "insert": "ins", "bs": "backspace"}
    low = aliases.get(low, low)
    if low in NAMED_KEYS:
        return low
    m = re.fullmatch(r"(?:ctrl|c)-([a-z])", low)
    if m:
        return "ctrl-" + m.group(1)
    return None


def display_key(k):
    """How a key name is shown to the user."""
    if k in PRETTY:
        return PRETTY[k]
    if k.startswith("ctrl-"):
        return "Ctrl-" + k[5:].upper()
    if re.fullmatch(r"f\d+", k):
        return k.upper()
    return k


# ---------------------------------------------------------------------------
# Keymap
# ---------------------------------------------------------------------------

class Keymap:
    """Bindings for every action: a preset plus overrides."""

    def __init__(self, base="vim", overrides=None):
        self.base = base if base in PRESETS else "vim"
        self.bindings = {a: list(PRESETS[self.base].get(a, [])) for a in ACTION_NAMES}
        self._index()
        for action, keys in (overrides or {}).items():
            self.set_keys(action, keys)

    def _index(self):
        self.lookup = {}
        for a in ACTION_NAMES:
            for k in self.bindings[a]:
                self.lookup.setdefault(k, a)

    def copy(self):
        km = Keymap(self.base)
        km.bindings = {a: list(ks) for a, ks in self.bindings.items()}
        km._index()
        return km

    def action(self, key):
        return self.lookup.get(key)

    def keys_for(self, action):
        return list(self.bindings.get(action, []))

    def set_keys(self, action, keys):
        """Bind exactly these keys to action, taking them from any other action."""
        unique = list(dict.fromkeys(keys))
        for other, ks in self.bindings.items():
            if other != action:
                self.bindings[other] = [k for k in ks if k not in unique]
        self.bindings[action] = unique
        self._index()

    def add_key(self, action, key):
        self.set_keys(action, self.bindings[action] + [key])

    def remove_key(self, action, key):
        self.bindings[action] = [k for k in self.bindings[action] if k != key]
        self._index()

    def reset(self, action):
        self.set_keys(action, PRESETS[self.base].get(action, []))

    def diff(self):
        """Actions whose keys differ from the base preset."""
        preset = PRESETS[self.base]
        return {a: ks for a, ks in self.bindings.items() if ks != preset.get(a, [])}

    def missing_essentials(self):
        return [a for a in ESSENTIAL if not self.bindings[a]]

    def __eq__(self, other):
        return isinstance(other, Keymap) and self.bindings == other.bindings
