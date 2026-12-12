"""Loading and saving fx settings, themes and keymap files.

Layout (default ~/.config/fx, or the folder holding --config):
  config.ini           [options], optional [keys] overrides, [theme:NAME] sections
  keymaps/NAME.ini     a saved keymap: [keymap] base = vim|classic, [keys] overrides
"""

import os
import re

from . import ini
from .fs import SORT_MODES
from .keys import ACTIONS, ACTION_NAMES, NAMED_KEYS, PRESETS, Keymap, normalize_key
from .fishenv import ShellEnv, fish_theme
from .termcaps import RENDERERS
from .themes import BUILTIN_THEMES, CAELESTIA_THEME, ROLES, parse_style

KEYMAP_NAME_RE = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,40}")


def default_path():
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config")
    return os.path.join(base, "fx", "config.ini")


def _yes_no(v):
    return "yes" if v else "no"


class Config:
    def __init__(self, path=None):
        self.path = os.path.abspath(os.path.expanduser(path or default_path()))
        self.keymap_dir = os.path.join(os.path.dirname(self.path), "keymaps")
        self.first_run = not os.path.exists(self.path)
        self.warnings = []
        self.load()

    # ---------- loading ----------
    def load(self):
        cp = ini.read(self.path, self.warnings)
        opts = cp["options"] if cp.has_section("options") else {}
        self.theme = opts.get("theme", "default").strip()
        self.keymap_name = opts.get("keymap", "vim").strip()
        self.show_hidden = self._bool(opts, "show_hidden", False)
        self.welcome = self._bool(opts, "welcome", False)
        self.image_previews = self._bool(opts, "image_previews", True)
        self.trash = self._bool(opts, "trash", True)
        self.mouse = self._bool(opts, "mouse", True)
        self.highlight = self._bool(opts, "highlight", True)
        self.icons = opts.get("icons", "auto").strip()
        if self.icons not in ("auto", "yes", "no"):
            self.warnings.append("config: icons must be auto, yes or no")
            self.icons = "auto"
        self.ls_colors = self._bool(opts, "ls_colors", True)
        self.render_previews = self._bool(opts, "render_previews", True)
        self.caelestia_live = self._bool(opts, "caelestia_live", True)
        self.hover_selects = self._bool(opts, "hover_selects", False)
        self.zoxide = self._bool(opts, "zoxide", True)
        self.git_status = self._bool(opts, "git_status", True)
        self.sort = opts.get("sort", "name").strip()
        if self.sort not in SORT_MODES:
            self.warnings.append("config: sort must be " + ", ".join(SORT_MODES))
            self.sort = "name"
        self.sort_reverse = self._bool(opts, "sort_reverse", False)
        self.pdf_preview = opts.get("pdf_preview", "auto").strip()
        if self.pdf_preview not in ("auto", "page", "text"):
            self.warnings.append("config: pdf_preview must be auto, page or text")
            self.pdf_preview = "auto"
        self.image_renderer = opts.get("image_renderer", "auto").strip()
        if self.image_renderer not in RENDERERS:
            self.warnings.append(f"config: unknown image_renderer '{self.image_renderer}'")
            self.image_renderer = "auto"

        self.themes = {k: dict(v) for k, v in BUILTIN_THEMES.items()}
        self.add_shell_themes()
        self.theme_parents = {}  # custom theme -> the theme it inherits from
        for section in cp.sections():
            if section.startswith("theme:"):
                self._load_theme(section[6:].strip(), cp[section])
        if self.theme not in self.themes:
            self.warnings.append(f"config: unknown theme '{self.theme}'")
            self.theme = "default"

        self.keymap = self.load_keymap(self.keymap_name)
        # [keys] in config.ini is applied on top of the chosen keymap
        self.inline_keys = cp.has_section("keys") and bool(cp["keys"])
        if self.inline_keys:
            for action, keys in self._parse_keys(cp["keys"], "config").items():
                self.keymap.set_keys(action, keys)

    def _bool(self, opts, key, default):
        val = str(opts.get(key, _yes_no(default))).strip().lower()
        if val in ("yes", "true", "on", "1"):
            return True
        if val in ("no", "false", "off", "0"):
            return False
        self.warnings.append(f"config: {key} must be yes or no")
        return default

    def _load_theme(self, name, sec):
        parent = sec.get("inherit", "default").strip()
        if parent == name or parent not in self.themes:
            if parent != name:
                self.warnings.append(f"theme {name}: unknown inherit '{parent}', using default")
            parent = "default"
        self.theme_parents[name] = parent
        theme = dict(self.themes.get(parent, BUILTIN_THEMES["default"]))
        for role, spec in sec.items():
            if role == "inherit":
                continue
            if role not in ROLES:
                self.warnings.append(f"theme {name}: unknown role '{role}'")
                continue
            try:
                parse_style(spec)
                theme[role] = spec
            except ValueError as e:
                self.warnings.append(f"theme {name}.{role}: {e}")
        self.themes[name] = theme

    def _parse_keys(self, section, where):
        result = {}
        for action, value in section.items():
            if action not in ACTION_NAMES:
                self.warnings.append(f"{where}: unknown action '{action}'")
                continue
            keys = []
            if value.strip().lower() != "none":
                for part in value.split(","):
                    k = normalize_key(part)
                    if k is None:
                        self.warnings.append(f"{where}: bad key '{part.strip()}' for {action}")
                    else:
                        keys.append(k)
            result[action] = keys
        return result

    # ---------- themes ----------
    @property
    def shell(self):
        """What fx learned from the shell setup (fish, caelestia, zoxide, LS_COLORS)."""
        if "_shell" not in self.__dict__:
            self._shell = ShellEnv()
        return self._shell

    def add_shell_themes(self):
        """Themes that come from your setup rather than from fx."""
        if self.shell.has_caelestia:
            self.themes["caelestia"] = dict(CAELESTIA_THEME)
        colours = self.shell.colours()
        if colours:
            base = CAELESTIA_THEME if self.shell.has_caelestia else BUILTIN_THEMES["default"]
            self.themes["fish"] = fish_theme(colours, base)

    @property
    def icons_on(self):
        return self.icons == "yes" or (self.icons == "auto" and self.shell.uses_icons())

    def first_run_defaults(self):
        """Choices the welcome screen starts from: your shell's, when it has them."""
        if self.shell.vi_mode():
            self.keymap_name = "vim"
            self.keymap = self.load_keymap("vim")
        if "fish" in self.themes:
            self.theme = "fish"
        elif "caelestia" in self.themes:
            self.theme = "caelestia"

    @staticmethod
    def is_builtin_theme(name):
        return name in BUILTIN_THEMES or name in ("caelestia", "fish")

    def theme_parent(self, name):
        """The theme a theme's colours are compared against when saving."""
        return name if self.is_builtin_theme(name) else self.theme_parents.get(name, "default")

    def save_theme(self, name, parent, theme):
        """Write [theme:NAME] (only roles that differ from parent) and make it active."""
        if not KEYMAP_NAME_RE.fullmatch(name):
            raise ValueError("use letters, digits, '-', '_' or '.'")
        if self.is_builtin_theme(name):
            raise ValueError(f"'{name}' is a built-in theme, pick another name")
        if parent == name or parent not in self.themes:
            parent = "default"
        base = self.themes[parent]
        values = {"inherit": parent}
        values.update({r: theme[r] for r in ROLES if theme.get(r) != base.get(r)})
        ini.update(self.path, f"theme:{name}", values, replace=True)
        self.themes[name] = dict(theme)
        self.theme_parents[name] = parent
        self.save_options(theme=name)

    # ---------- keymaps ----------
    def keymap_file(self, name):
        return os.path.join(self.keymap_dir, name + ".ini")

    def keymap_names(self):
        names = list(PRESETS)
        try:
            files = sorted(f[:-4] for f in os.listdir(self.keymap_dir) if f.endswith(".ini"))
        except OSError:
            files = []
        return names + [f for f in files if f not in PRESETS]

    @staticmethod
    def is_builtin(name):
        return name in PRESETS

    def load_keymap(self, name):
        if self.is_builtin(name):
            return Keymap(name)
        path = self.keymap_file(name)
        if not os.path.exists(path):
            self.warnings.append(f"keymap '{name}' not found, using vim")
            self.keymap_name = "vim"
            return Keymap("vim")
        cp = ini.read(path, self.warnings)
        base = cp.get("keymap", "base", fallback="vim").strip()
        if base not in PRESETS:
            self.warnings.append(f"keymap {name}: unknown base '{base}', using vim")
            base = "vim"
        overrides = self._parse_keys(cp["keys"], f"keymap {name}") if cp.has_section("keys") else {}
        return Keymap(base, overrides)

    def save_keymap(self, name, keymap):
        """Write keymap to keymaps/NAME.ini and make it the active keymap."""
        if not KEYMAP_NAME_RE.fullmatch(name):
            raise ValueError("use letters, digits, '-', '_' or '.'")
        if self.is_builtin(name):
            raise ValueError(f"'{name}' is a built-in keymap, pick another name")
        lines = [f"# fx keymap '{name}'. Keys not listed come from the '{keymap.base}' preset.",
                 "[keymap]", f"base = {keymap.base}", "", "[keys]"]
        for action, keys in keymap.diff().items():
            lines.append(f"{action} = {', '.join(keys) if keys else 'none'}")
        os.makedirs(self.keymap_dir, exist_ok=True)
        with open(self.keymap_file(name), "w", encoding="utf-8") as f:
            f.write("\n".join(lines) + "\n")
        self.use_keymap(name, keymap)

    def use_keymap(self, name, keymap=None):
        """Make a keymap active and record it in config.ini."""
        self.keymap_name = name
        self.keymap = keymap.copy() if keymap else self.load_keymap(name)
        self.save_options(keymap=name)
        if self.inline_keys:
            # the chosen keymap now holds everything; stale overrides would fight it
            ini.update(self.path, "keys", drop=True)
            self.inline_keys = False

    # ---------- saving ----------
    def save_options(self, **values):
        """Set keys under [options] in config.ini (OSError propagates)."""
        out = {k: (_yes_no(v) if isinstance(v, bool) else v) for k, v in values.items()}
        ini.update(self.path, "options", out)
        self.first_run = False
        for k, v in values.items():
            setattr(self, "keymap_name" if k == "keymap" else k, v)


def default_config_text():
    out = [f"# fx config - save as {default_path()}", "",
           "[options]",
           "; colour theme: built-in or a [theme:NAME] below",
           "theme = default",
           "; keymap: vim, classic, or a file saved in keymaps/NAME.ini",
           "keymap = vim",
           "show_hidden = no",
           "; how folders are sorted when fx starts: name, size, modified or type (extension);",
           ";   sort_reverse = yes flips it (Z → A, largest first, newest first)",
           "sort = name",
           "sort_reverse = no",
           "; show pictures in the preview pane (uses Pillow or ImageMagick if installed)",
           "image_previews = yes",
           "; delete moves files to the trash (undo with u); no = delete permanently",
           "trash = yes",
           "; clicks and the mouse wheel; no = leave the mouse to the terminal (text selection)",
           "mouse = yes",
           "; colour code, pretty-print JSON and render Markdown in previews",
           "highlight = yes",
           "; show git status marks in the file list and the branch in the status bar",
           "git_status = yes",
           "; Nerd Font file icons: auto (on when fish uses eza/lsd --icons), yes or no",
           "icons = auto",
           "; colour file names using LS_COLORS when it is set",
           "ls_colors = yes",
           "; show Markdown rendered, JSON pretty-printed and CSV as a table (M toggles raw)",
           "render_previews = yes",
           "; follow caelestia scheme changes while fx is open (re-send colours, redraw)",
           "caelestia_live = yes",
           "; resting the mouse on a row selects it (the hover highlight is always on with the mouse)",
           "hover_selects = no",
           "; tell zoxide about folders you visit in fx (Z jumps with zoxide)",
           "zoxide = yes",
           "; how pictures are drawn: auto, kitty, iterm (inline images), sixel, truecolor or 256",
           "image_renderer = auto",
           "; PDF preview: auto (page pictures on kitty/sixel terminals, text elsewhere),",
           ";   page (always a picture of page 1, needs poppler) or text",
           "pdf_preview = auto",
           "; show the welcome screen every time fx starts",
           "welcome = no", "",
           "; Extra keybindings on top of the keymap: action = key, key, ...",
           "; Keys: single characters (case-sensitive), ctrl-<letter>, comma, semicolon,",
           ";   " + ", ".join(sorted(NAMED_KEYS - {"comma", "semicolon"})),
           "; Setting an action replaces its keys. Use 'none' to unbind.",
           "; Easier: press the help key in fx and rebind keys there.",
           "[keys]"]
    for action, desc, _ in ACTIONS:
        out.append(f"; {action} = {', '.join(PRESETS['vim'][action])}    ({desc})")
    out += ["", "; Custom themes: [theme:NAME]. 'inherit' picks a theme to start from.",
            "; Style: [bold|dim|underline|reverse|italic] [FG] [on BG]",
            "; Colours: default, black, red, green, yellow, blue, magenta, cyan, white,",
            ";   bright-<color>, or 0-255. Built-in themes: " + ", ".join(BUILTIN_THEMES),
            "[theme:mine]", "inherit = default"]
    for role, spec in BUILTIN_THEMES["default"].items():
        out.append(f"{role} = {spec}    ; {ROLES[role]}")
    return "\n".join(out)
