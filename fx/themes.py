"""Colour themes: built-in definitions, style parsing and the curses Painter.

A style string is "[attrs...] [FG] [on BG]"
  attrs:  bold dim underline reverse italic blink
  colors: default black red green yellow blue magenta cyan white,
          bright-<color>, or a number 0-255
The "cursor" role: if it sets a colour it replaces the row's style,
otherwise its attributes are added on top of the row's own colours.
"""

import curses

ROLES = {
    "header": "Top bar (path)",
    "tab": "Tabs",
    "tab_active": "Current tab",
    "status": "Status bar",
    "text": "Text and files",
    "dir": "Directories",
    "exec": "Executables",
    "link": "Symlinks",
    "broken": "Broken links",
    "marked": "Marked entries",
    "cursor": "Selected row",
    "dim": "Sizes and hints",
    "border": "Borders",
    "message": "Messages",
    "error": "Errors",
    "syn_keyword": "Code: keywords and headings",
    "syn_string": "Code: strings and code blocks",
    "syn_comment": "Code: comments",
    "syn_number": "Code: numbers and constants",
    "syn_func": "Code: functions and links",
    "syn_type": "Code: types and builtins",
    "git_modified": "Git: modified",
    "git_new": "Git: new / untracked",
    "git_ignored": "Git: ignored",
    "hover": "Row under the mouse",
    "hover_accent": "Hover bar (animated)",
}

BUILTIN_THEMES = {
    "default": {
        "tab": "black on cyan", "tab_active": "bold white on blue",
        "header": "bold black on cyan", "status": "black on cyan",
        "text": "default", "dir": "bold blue", "exec": "green", "link": "cyan",
        "broken": "red", "marked": "bold yellow", "cursor": "reverse",
        "dim": "bright-black", "border": "bright-black", "message": "default",
        "error": "bold red",
        "syn_keyword": "bold magenta", "syn_string": "green", "syn_comment": "bright-black", "syn_number": "cyan", "syn_func": "blue", "syn_type": "yellow", "git_modified": "yellow", "git_new": "green", "git_ignored": "bright-black",
        "hover": "bold", "hover_accent": "cyan",
    },
    "gruvbox": {
        "tab": "235 on 214", "tab_active": "bold 223 on 237",
        "header": "bold 235 on 214", "status": "223 on 237", "text": "223",
        "dir": "bold 109", "exec": "142", "link": "175", "broken": "167",
        "marked": "bold 214", "cursor": "bold 235 on 108", "dim": "245",
        "border": "239", "message": "223", "error": "bold 167",
        "syn_keyword": "bold 167", "syn_string": "142", "syn_comment": "245", "syn_number": "175", "syn_func": "108", "syn_type": "214", "git_modified": "214", "git_new": "142", "git_ignored": "245",
        "hover": "on 237", "hover_accent": "214",
    },
    "nord": {
        "tab": "236 on 110", "tab_active": "bold 253 on 238",
        "header": "bold 236 on 110", "status": "253 on 238", "text": "253",
        "dir": "bold 110", "exec": "150", "link": "139", "broken": "174",
        "marked": "bold 222", "cursor": "236 on 109", "dim": "244",
        "border": "240", "message": "253", "error": "bold 174",
        "syn_keyword": "bold 110", "syn_string": "150", "syn_comment": "244", "syn_number": "139", "syn_func": "109", "syn_type": "222", "git_modified": "222", "git_new": "150", "git_ignored": "244",
        "hover": "on 238", "hover_accent": "110",
    },
    "dracula": {
        "tab": "236 on 141", "tab_active": "bold 253 on 236",
        "header": "bold 236 on 141", "status": "253 on 238", "text": "253",
        "dir": "bold 141", "exec": "84", "link": "117", "broken": "203",
        "marked": "bold 228", "cursor": "bold 236 on 212", "dim": "61",
        "border": "61", "message": "253", "error": "bold 203",
        "syn_keyword": "bold 212", "syn_string": "228", "syn_comment": "61", "syn_number": "141", "syn_func": "84", "syn_type": "117", "git_modified": "228", "git_new": "84", "git_ignored": "61",
        "hover": "on 238", "hover_accent": "212",
    },
    "solarized": {
        "tab": "230 on 33", "tab_active": "bold 230 on 24",
        "header": "bold 230 on 33", "status": "230 on 24", "text": "246",
        "dir": "bold 33", "exec": "64", "link": "37", "broken": "160",
        "marked": "bold 136", "cursor": "230 on 240", "dim": "242",
        "border": "240", "message": "246", "error": "bold 160",
        "syn_keyword": "bold 64", "syn_string": "37", "syn_comment": "242", "syn_number": "125", "syn_func": "33", "syn_type": "136", "git_modified": "136", "git_new": "64", "git_ignored": "242",
        "hover": "on 235", "hover_accent": "33",
    },
    "mono": {
        "tab": "reverse", "tab_active": "bold underline",
        "header": "bold reverse", "status": "reverse", "text": "default",
        "dir": "bold", "exec": "default", "link": "underline", "broken": "dim",
        "marked": "bold underline", "cursor": "reverse", "dim": "dim",
        "border": "dim", "message": "default", "error": "bold",
        "syn_keyword": "bold", "syn_string": "default", "syn_comment": "dim", "syn_number": "default", "syn_func": "bold", "syn_type": "underline", "git_modified": "bold", "git_new": "underline", "git_ignored": "dim",
        "hover": "bold", "hover_accent": "default",
    },
}

# Offered only when caelestia is installed: it writes its Material colours into
# the terminal palette, primary/secondary/tertiary in slots 16/17/18, so this
# theme follows scheme changes live. File kinds use eza's ANSI conventions.
CAELESTIA_THEME = {
    "header": "bold 16 on black", "tab": "17 on black", "tab_active": "bold black on 16",
    "status": "17 on black", "text": "default", "dir": "bold blue", "exec": "bold green",
    "link": "cyan", "broken": "red", "marked": "bold 18", "cursor": "bold black on 17",
    "dim": "bright-black", "border": "black", "message": "default", "error": "bold red",
    "syn_keyword": "bold 16", "syn_string": "18", "syn_comment": "bright-black",
    "syn_number": "cyan", "syn_func": "blue", "syn_type": "17", "git_modified": "18",
    "git_new": "green", "git_ignored": "bright-black", "hover": "on black", "hover_accent": "16",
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


ATTR_ORDER = ["bold", "dim", "underline", "reverse", "italic", "blink"]
BASIC = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"]


def color_label(c):
    """-1 -> 'default', 4 -> 'blue', 12 -> 'bright-blue', 200 -> '200'."""
    if c < 0:
        return "default"
    if c < 8:
        return BASIC[c]
    if c < 16:
        return "bright-" + BASIC[c - 8]
    return str(c)


def approx_rgb(c):
    """Rough RGB of an xterm-256 colour, used to pick readable text on swatches."""
    base16 = [(0, 0, 0), (205, 0, 0), (0, 205, 0), (205, 205, 0), (0, 0, 238), (205, 0, 205),
              (0, 205, 205), (229, 229, 229), (127, 127, 127), (255, 0, 0), (0, 255, 0),
              (255, 255, 0), (92, 92, 255), (255, 0, 255), (0, 255, 255), (255, 255, 255)]
    if c < 16:
        return base16[c]
    if c < 232:
        steps = [0, 95, 135, 175, 215, 255]
        c -= 16
        return steps[c // 36], steps[(c // 6) % 6], steps[c % 6]
    level = 8 + 10 * (c - 232)
    return level, level, level


def is_light(c):
    r, g, b = approx_rgb(c)
    return 0.299 * r + 0.587 * g + 0.114 * b > 140


class StyleSpec:
    """A parsed style: foreground, background (-1 = terminal default) and attributes."""

    def __init__(self, fg=-1, bg=-1, attrs=()):
        self.fg, self.bg, self.attrs = fg, bg, set(attrs)

    @classmethod
    def parse(cls, spec):
        """'bold yellow on blue' -> StyleSpec. Raises ValueError."""
        words = spec.split()
        fg = bg = None
        attrs = set()
        i = 0
        while i < len(words):
            w = words[i].lower()
            if w in ATTR_NAMES:
                if w != "normal":
                    attrs.add(w)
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
        return cls(-1 if fg is None else fg, -1 if bg is None else bg, attrs)

    @property
    def has_color(self):
        return self.fg >= 0 or self.bg >= 0

    @property
    def attr_mask(self):
        mask = 0
        for a in self.attrs:
            mask |= ATTR_NAMES[a]
        return mask

    def __str__(self):
        parts = [a for a in ATTR_ORDER if a in self.attrs]
        if self.fg >= 0 or not parts and self.bg < 0:
            parts.append(color_label(self.fg))
        if self.bg >= 0:
            if self.fg < 0 and not parts:
                parts.append("default")
            parts += ["on", color_label(self.bg)]
        return " ".join(parts)


def parse_style(spec):
    """'bold yellow on blue' -> (fg, bg, attrs, has_color). Raises ValueError."""
    s = StyleSpec.parse(spec)
    return s.fg, s.bg, s.attr_mask, s.has_color


class Painter:
    """Turns a theme into curses attributes.

    Colour pairs 1..len(ROLES) hold the theme roles. Pairs above that form a
    shared pool for palette swatches and picture cells, recycled as needed.
    Python's curses can only address pairs 0-255 through attributes, so the
    pool never goes past 255."""

    POOL_START = len(ROLES) + 1
    STYLE_SLOTS = 24  # pairs after the roles kept for styles by spec (LS_COLORS)
    MAX_PAIR = 255

    def __init__(self):
        self.has_color = curses.has_colors()
        if self.has_color:
            curses.start_color()
            curses.use_default_colors()
        self.styles = {}
        self.name = None
        self.pool = {}  # (fg, bg) -> curses attribute

    @property
    def colors(self):
        """How many colours the terminal can show (0 without colour)."""
        return min(256, curses.COLORS) if self.has_color else 0

    def apply(self, name, theme):
        self.name = name
        self.theme = dict(theme)
        self.spec_cache = {}   # styles by spec get fresh pairs for the new theme
        self.hover_cache = {}
        ncolors = curses.COLORS if self.has_color else 0
        self.styles = {}
        for i, role in enumerate(ROLES, start=1):
            try:
                fg, bg, attrs, has_color = parse_style(theme.get(role, "default"))
            except ValueError:
                fg, bg, attrs, has_color = -1, -1, 0, False
            if self.has_color and has_color:
                # degrade colours the terminal can't show
                fg = fg % 8 if fg >= ncolors else fg
                bg = bg % 8 if bg >= ncolors else bg
                try:
                    curses.init_pair(i, fg, bg)
                    attrs |= curses.color_pair(i)
                except curses.error:
                    pass
            self.styles[role] = (attrs, has_color)

    # ---------- shared colour-pair pool ----------
    @property
    def pool_capacity(self):
        if not self.has_color:
            return 0
        return max(0, min(curses.COLOR_PAIRS - 1, self.MAX_PAIR) - self.POOL_START - self.STYLE_SLOTS + 1)

    def _alloc(self, fg, bg):
        if len(self.pool) >= self.pool_capacity:
            return None
        pair = self.POOL_START + self.STYLE_SLOTS + len(self.pool)
        try:
            curses.init_pair(pair, fg, bg)
        except curses.error:
            return None
        attr = self.pool[(fg, bg)] = curses.color_pair(pair)
        return attr

    def prepare(self, combos):
        """Give every (fg, bg) in combos a pair before drawing them. Recycles the
        whole pool if needed, so call it before drawing anything else from it."""
        combos = set(combos)
        missing = combos - self.pool.keys()
        if len(self.pool) + len(missing) > self.pool_capacity:
            self.pool = {}
            missing = combos
        for fg, bg in missing:
            if self._alloc(fg, bg) is None:
                break

    def pair_attr(self, fg, bg):
        attr = self.pool.get((fg, bg))
        if attr is None:
            attr = self._alloc(fg, bg)
            if attr is None:  # pool full: start over
                self.pool = {}
                attr = self._alloc(fg, bg)
        return attr or 0

    def swatch(self, c):
        """Attribute that paints a cell in colour c, or None if not possible."""
        if not 0 <= c < self.colors or not self.pool_capacity:
            return None
        return self.pair_attr(self.swatch_fg(c), c)

    def swatch_fg(self, c):
        """A readable text colour on top of colour c."""
        light = is_light(c)
        return 0 if light else (15 if self.colors >= 16 else 7)

    # ---------- pictures ----------
    def image_mode(self):
        """'half' when pictures can be drawn, otherwise None."""
        return "half" if self.colors and self.pool_capacity >= 16 else None

    def image_budget(self):
        """How many different (fg, bg) combinations one picture may use."""
        return max(8, self.pool_capacity - 8)

    def prepare_image(self, cells):
        self.prepare(c for row in cells for c in row)

    def image_attr(self, fg, bg):
        return self.pool.get((fg, bg), 0)

    def spec_attr(self, spec, fallback=0):
        """Attribute for a style string (e.g. from LS_COLORS), with its own small
        set of colour pairs so pictures recycling the shared pool can't disturb it."""
        cache = self.__dict__.setdefault("spec_cache", {})
        if spec in cache:
            return cache[spec]
        try:
            s = StyleSpec.parse(spec)
        except ValueError:
            return fallback
        attr = s.attr_mask
        if s.has_color and self.has_color:
            used = sum(1 for v in cache.values() if v & curses.A_COLOR)
            if used >= self.STYLE_SLOTS or self.POOL_START + used >= curses.COLOR_PAIRS:
                return fallback
            pair = self.POOL_START + used
            fg = s.fg % 8 if s.fg >= self.colors else s.fg
            bg = s.bg % 8 if s.bg >= self.colors else s.bg
            try:
                curses.init_pair(pair, fg, bg)
                attr |= curses.color_pair(pair)
            except curses.error:
                return fallback
        cache[spec] = attr
        return attr

    def hover_attr(self, role):
        """An entry's own style (e.g. a folder's colour) under the hover style:
        the hover background with the entry's foreground, or hover attributes
        added on top when the hover style has no colour."""
        cache = self.__dict__.setdefault("hover_cache", {})
        if role in cache:
            return cache[role]
        theme = getattr(self, "theme", {})
        try:
            base = StyleSpec.parse(theme.get(role, "default"))
            hover = StyleSpec.parse(theme.get("hover", "bold"))
        except ValueError:
            return self.style(role)
        if hover.bg >= 0 or hover.fg >= 0:
            combined = StyleSpec(hover.fg if hover.fg >= 0 else base.fg, hover.bg, base.attrs | hover.attrs)
            attr = self.spec_attr(str(combined), self.style(role) | hover.attr_mask)
        else:
            attr = self.style(role) | hover.attr_mask
        cache[role] = attr
        return attr

    def style(self, role):
        return self.styles.get(role, (0, False))[0]

    def cursor(self, base):
        attrs, has_color = self.styles["cursor"]
        return attrs if has_color else base | attrs
