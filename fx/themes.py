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
    "header": "path bar at the top",
    "status": "status bar at the bottom",
    "text": "normal files and preview text",
    "dir": "directories",
    "exec": "executable files",
    "link": "symlinks",
    "broken": "broken symlinks",
    "marked": "marked entries",
    "cursor": "selected row",
    "dim": "sizes, hints, notes",
    "border": "dividers and boxes",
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


class Painter:
    """Turns a theme into curses attributes, one colour pair per role."""

    def __init__(self):
        self.has_color = curses.has_colors()
        if self.has_color:
            curses.start_color()
            curses.use_default_colors()
        self.styles = {}
        self.name = None

    def apply(self, name, theme):
        self.name = name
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

    def style(self, role):
        return self.styles.get(role, (0, False))[0]

    def cursor(self, base):
        attrs, has_color = self.styles["cursor"]
        return attrs if has_color else base | attrs
