"""What fx can learn from your shell setup. No curses.

  fish:       universal variables (fish_color_*, fish_pager_color_*,
              fish_key_bindings) and config.fish (vi bindings, eza/lsd icons)
  caelestia:  its colour scheme lives in the terminal palette (slots 0-18)
  zoxide:     installed or not
  LS_COLORS:  file colours by type and extension

Everything is read-only and optional: missing files simply mean "not set"."""

import glob
import os
import re
import shutil

from .images import rgb_to_256

FISH_NAMES = {"black": "black", "red": "red", "green": "green", "yellow": "yellow", "blue": "blue",
              "magenta": "magenta", "purple": "magenta", "cyan": "cyan", "white": "white",
              "grey": "bright-black", "gray": "bright-black"}


def fish_dir():
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config")
    return os.path.join(base, "fish")


def _decode_fish(value):
    """fish_variables escapes: \\xNN, \\uNNNN, '\\x1e' separates list items."""
    out = re.sub(r"\\x([0-9a-fA-F]{2})", lambda m: chr(int(m.group(1), 16)), value)
    out = re.sub(r"\\u([0-9a-fA-F]{4})", lambda m: chr(int(m.group(1), 16)), out)
    out = out.replace("\\\\", "\\")
    return [item for item in out.split("\x1e")]


def universal_vars(path=None):
    """{name: [values]} from fish's fish_variables file."""
    path = path or os.path.join(fish_dir(), "fish_variables")
    out = {}
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            for line in f:
                m = re.match(r"SETUVAR(?:\s+--export)?\s+([A-Za-z0-9_]+):(.*)$", line.rstrip("\n"))
                if m:
                    out[m.group(1)] = _decode_fish(m.group(2))
    except OSError:
        pass
    return out


def _config_texts():
    texts = []
    for p in [os.path.join(fish_dir(), "config.fish")] + sorted(glob.glob(os.path.join(fish_dir(), "conf.d", "*.fish"))) \
            + sorted(glob.glob(os.path.join(fish_dir(), "functions", "*.fish"))):
        try:
            with open(p, encoding="utf-8", errors="replace") as f:
                texts.append(f.read())
        except OSError:
            pass
    return "\n".join(texts)


class ShellEnv:
    """A snapshot of the shell setup, read once at startup."""

    def __init__(self, fish_vars=None, config_text=None, environ=None):
        self.vars = universal_vars() if fish_vars is None else fish_vars
        self.config = _config_texts() if config_text is None else config_text
        self.environ = os.environ if environ is None else environ

    # ---------- fish ----------
    @property
    def has_fish(self):
        return bool(self.vars or self.config)

    def vi_mode(self):
        """True when fish is set up for vi key bindings."""
        bindings = " ".join(self.vars.get("fish_key_bindings", []))
        if "vi" in bindings:
            return True
        code = "\n".join(l for l in self.config.splitlines() if not l.strip().startswith("#"))
        return bool(re.search(r"\bfish_(hybrid|vi)_key_bindings\b", code))

    def colours(self):
        """fish_color_* and fish_pager_color_* that are set: {name: [tokens]}."""
        return {k: v for k, v in self.vars.items()
                if k.startswith(("fish_color_", "fish_pager_color_")) and any(x.strip() for x in v)}

    def uses_icons(self):
        """True when ls/eza/lsd is set up with icons (so a Nerd Font is in use)."""
        code = "\n".join(l for l in self.config.splitlines() if not l.strip().startswith("#"))
        return bool(re.search(r"\b(eza|exa|lsd)\b[^\n]*--icons|\blsd\b", code))

    # ---------- others ----------
    @property
    def has_caelestia(self):
        base = self.environ.get("XDG_STATE_HOME") or os.path.expanduser("~/.local/state")
        return os.path.exists(os.path.join(base, "caelestia", "scheme.json"))

    @property
    def has_zoxide(self):
        return shutil.which("zoxide") is not None

    def ls_colors(self):
        return parse_ls_colors(self.environ.get("LS_COLORS", ""))


# ---------------------------------------------------------------------------
# fish colour values -> fx style strings
# ---------------------------------------------------------------------------

def _fish_colour(word):
    w = word.lower()
    if w in ("normal", "default", "reset", ""):
        return "default"
    if w.startswith("br") and w[2:] in FISH_NAMES:
        base = FISH_NAMES[w[2:]]
        return base if base.startswith("bright-") else "bright-" + base
    if w in FISH_NAMES:
        return FISH_NAMES[w]
    hexa = w.lstrip("#")
    if re.fullmatch(r"[0-9a-f]{3}|[0-9a-f]{6}", hexa):
        if len(hexa) == 3:
            hexa = "".join(c * 2 for c in hexa)
        return str(rgb_to_256(int(hexa[0:2], 16), int(hexa[2:4], 16), int(hexa[4:6], 16)))
    return None


def fish_style(tokens):
    """['brblue', '--bold', '--background=222'] -> 'bold bright-blue on 235'
    (None when nothing usable). Unknown words are skipped."""
    fg = bg = None
    attrs = []
    flags = {"--bold": "bold", "-o": "bold", "--underline": "underline", "-u": "underline",
             "--italics": "italic", "-i": "italic", "--dim": "dim", "-d": "dim",
             "--reverse": "reverse", "-r": "reverse"}
    words = " ".join(tokens).split()
    i = 0
    while i < len(words):
        w = words[i]
        if w in flags:
            attrs.append(flags[w])
        elif w.startswith("--background="):
            bg = _fish_colour(w.split("=", 1)[1])
        elif w in ("-b", "--background") and i + 1 < len(words):
            bg = _fish_colour(words[i + 1])
            i += 1
        elif w.startswith("-b") and len(w) > 2:
            bg = _fish_colour(w[2:])
        elif w.startswith("--underline="):  # fish 4: --underline=curly etc.
            attrs.append("underline")
        elif not w.startswith("-") and fg is None:
            fg = _fish_colour(w)
        i += 1
    if fg is None and bg is None and not attrs:
        return None
    parts = list(dict.fromkeys(attrs))
    if fg and fg != "default" or not parts and not bg:
        parts.append(fg or "default")
    if bg and bg != "default":
        if not parts:
            parts.append("default")
        parts += ["on", bg]
    return " ".join(parts)


# fx role <- fish variables, first one set wins
ROLE_SOURCES = {
    "text": ["fish_color_normal"],
    "dir": ["fish_color_cwd", "fish_color_valid_path"],
    "exec": ["fish_color_command"],
    "link": ["fish_color_valid_path"],
    "broken": ["fish_color_error"],
    "error": ["fish_color_error"],
    "dim": ["fish_color_autosuggestion", "fish_pager_color_description"],
    "marked": ["fish_color_search_match", "fish_color_selection"],
    "cursor": ["fish_pager_color_selected_background", "fish_color_selection"],
    "message": ["fish_color_normal"],
    "syn_keyword": ["fish_color_keyword", "fish_color_command"],
    "syn_string": ["fish_color_quote"],
    "syn_comment": ["fish_color_comment"],
    "syn_number": ["fish_color_param"],
    "syn_func": ["fish_color_command"],
    "syn_type": ["fish_color_operator", "fish_color_escape"],
    "git_modified": ["fish_color_param"],
    "git_new": ["fish_color_command"],
    "git_ignored": ["fish_color_autosuggestion", "fish_color_comment"],
    "hover": ["fish_color_selection", "fish_pager_color_selected_background"],
    "hover_accent": ["fish_color_command"],
}


def fish_theme(colours, base):
    """A theme dict: base with every role fish has a colour for replaced."""
    theme = dict(base)
    for role, sources in ROLE_SOURCES.items():
        for var in sources:
            if var in colours:
                style = fish_style(colours[var])
                if style:
                    if role == "cursor" and " on " not in style and "reverse" not in style:
                        style = "reverse"  # a pager colour without a background: keep it visible
                    theme[role] = style
                    break
    return theme


# ---------------------------------------------------------------------------
# LS_COLORS
# ---------------------------------------------------------------------------

_SGR_ATTRS = {"1": "bold", "2": "dim", "3": "italic", "4": "underline", "7": "reverse"}
_BASIC = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"]


def sgr_style(codes):
    """'01;38;5;208' -> 'bold 208'; None if it sets nothing."""
    parts = [p for p in codes.split(";") if p != ""]
    attrs, fg, bg = [], None, None
    i = 0
    while i < len(parts):
        p = parts[i].lstrip("0") or "0"
        if p in _SGR_ATTRS:
            attrs.append(_SGR_ATTRS[p])
        elif p in ("38", "48") and i + 2 < len(parts) and parts[i + 1] == "5":
            val = str(int(parts[i + 2]))
            fg, bg = (val, bg) if p == "38" else (fg, val)
            i += 2
        elif p in ("38", "48") and i + 4 < len(parts) and parts[i + 1] == "2":
            val = str(rgb_to_256(*(int(x) for x in parts[i + 2:i + 5])))
            fg, bg = (val, bg) if p == "38" else (fg, val)
            i += 4
        elif p.isdigit() and 30 <= int(p) <= 37:
            fg = _BASIC[int(p) - 30]
        elif p.isdigit() and 90 <= int(p) <= 97:
            fg = "bright-" + _BASIC[int(p) - 90]
        elif p.isdigit() and 40 <= int(p) <= 47:
            bg = _BASIC[int(p) - 40]
        elif p.isdigit() and 100 <= int(p) <= 107:
            bg = "bright-" + _BASIC[int(p) - 100]
        i += 1
    if not (attrs or fg or bg):
        return None
    out = list(dict.fromkeys(attrs)) + ([fg] if fg else [])
    if bg:
        out += (["default"] if not fg and not attrs else []) + ["on", bg]
    return " ".join(out)


def parse_ls_colors(value):
    """{'di': style, '*.tar': style, …} for the entries fx can use."""
    out = {}
    for item in value.split(":"):
        if "=" not in item:
            continue
        key, codes = item.split("=", 1)
        style = sgr_style(codes)
        if style:
            out[key] = style
    return out


def ls_colour_for(colours, entry):
    """The LS_COLORS style for an entry, or None."""
    if not colours:
        return None
    if entry.is_link:
        return colours.get("or" if entry.broken else "ln")
    if entry.is_dir:
        return colours.get("di")
    name = entry.name
    lower = name.lower()
    best = None
    for key, style in colours.items():
        if key.startswith("*") and (name.endswith(key[1:]) or lower.endswith(key[1:].lower())):
            if best is None or len(key) > len(best[0]):
                best = (key, style)  # the longest suffix wins (*.tar.gz over *.gz)
    if best:
        return best[1]
    if getattr(entry, "is_exec", False):
        return colours.get("ex")
    return colours.get("fi")
