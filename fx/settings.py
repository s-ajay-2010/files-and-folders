"""The Settings tab: general options and per-role colour customisation.

Colour edits are applied live to a working copy of the current theme.
Saving writes a [theme:NAME] section to config.ini holding only the roles
that differ from the theme it inherits from. Built-in themes are never
changed: saving edits to one asks for a new theme name."""

from . import pdf
from .colors import edit_style, pick_color
from .fs import SORT_CHOICES, SORT_MODES, sort_label
from .termcaps import RENDERER_LABELS, RENDERERS
from .themes import ROLES, StyleSpec
from .view import View

HINTS = [
    "↑↓ move   Enter change   f foreground   b background   x revert colour",
    "s save theme   S save as new theme   Esc back to files",
]

SETTINGS_KEYS = {
    "down": "down", "j": "down", "up": "up", "k": "up", "pgdn": "page_down",
    "pgup": "page_up", "home": "top", "g": "top", "end": "bottom", "G": "bottom",
    "enter": "activate", "space": "activate", "f": "foreground", "b": "background",
    "x": "revert", "s": "save", "S": "save_as", "esc": "close", "q": "close",
}

OPTIONS = [
    ("show_hidden", "Show hidden files"),
    ("sort", "Default sort"),
    ("welcome", "Show welcome screen at startup"),
    ("trash", "Delete moves to trash"),
    ("mouse", "Mouse (off: the terminal selects text)"),
    ("highlight", "Syntax highlighting in previews"),
    ("render_previews", "Render Markdown / JSON / CSV"),
    ("caelestia_live", "Follow caelestia scheme changes live"),
    ("hover_selects", "Mouse hover selects the file"),
    ("icons", "File icons (Nerd Font, like eza)"),
    ("ls_colors", "File colours from LS_COLORS"),
    ("zoxide", "Share visited folders with zoxide"),
    ("git_status", "Git status in the file list"),
    ("image_previews", "Picture previews"),
    ("image_renderer", "Picture renderer"),
    ("pdf_preview", "PDF preview"),
    ("keymap", "Keymap"),
    ("theme", "Colour theme"),
]


class Settings(View):
    title = "Settings"

    def __init__(self, ui, cfg):
        super().__init__(ui, cfg)
        self.rows = ([("group", "General")] + [("option", k) for k, _ in OPTIONS]
                     + [("blank", ""), ("group", "Colours")] + [("role", r) for r in ROLES])
        self.cursor = 1
        self.top = 0
        self.load_theme(cfg.theme)

    def load_theme(self, name):
        self.theme_name = name
        self.saved = dict(self.cfg.themes[name])
        self.working = dict(self.saved)

    @property
    def dirty(self):
        return self.working != self.saved

    @property
    def row(self):
        return self.rows[self.cursor]

    # ---------- drawing ----------
    def body_height(self):
        h, _ = self.ui.size()
        return max(1, h - 5)

    def option_value(self, key):
        if key == "show_hidden":
            return "[x]" if self.cfg.show_hidden else "[ ]"
        if key == "icons":
            note = "" if self.cfg.icons != "auto" else (" → on" if self.cfg.icons_on else " → off")
            return f"{self.cfg.icons}{note} ▸"
        if key in ("welcome", "image_previews", "trash", "mouse", "highlight", "git_status", "ls_colors", "zoxide",
                   "render_previews", "caelestia_live", "hover_selects"):
            return "[x]" if getattr(self.cfg, key) else "[ ]"
        if key == "keymap":
            return f"{self.cfg.keymap_name} ▸"
        if key == "sort":
            return f"{sort_label(self.cfg.sort, self.cfg.sort_reverse)} ▸"
        if key == "pdf_preview":
            return {"auto": "auto (pages on kitty/sixel, else text) ▸", "page": "page picture ▸",
                    "text": "text ▸"}[self.cfg.pdf_preview]
        if key == "image_renderer":
            r = self.cfg.image_renderer
            shown = f"auto → {RENDERER_LABELS[self.ui.caps.best]}" if r == "auto" else RENDERER_LABELS[r]
            return f"{shown} ▸"
        return f"{self.theme_name} ▸"

    def draw(self):
        ui = self.ui
        h, w = ui.size()
        builtin = self.cfg.is_builtin_theme(self.theme_name)
        note = ("built-in: saving asks for a new name" if builtin
                else f"custom, based on {self.cfg.theme_parent(self.theme_name)}")
        ui.put(1, 2, f"Config: {self.cfg.path}", ui.style("dim"), maxw=w - 4)

        bh = self.body_height()
        if self.cursor < self.top:
            self.top = self.cursor
        elif self.cursor >= self.top + bh:
            self.top = self.cursor - bh + 1
        if self.cursor - 1 >= 0 and self.rows[self.cursor - 1][0] == "group" and self.cursor - 1 < self.top:
            self.top = self.cursor - 1
        label_w = max(32, max(len(label) for _, label in OPTIONS) + 2)
        for r in range(bh):
            i = self.top + r
            if i >= len(self.rows):
                break
            kind, key = self.rows[i]
            y = 2 + r
            selected = i == self.cursor
            target = ("settings", i)
            text_attr = ui.painter.cursor(ui.style("text")) if selected else ui.hover_attr(target, "text")
            if kind == "group":
                title = key if key != "Colours" else f"Colours: {self.theme_name} ({note})"
                if key == "Colours" and self.dirty:
                    title += "  [modified, press s to save]"
                ui.put(y, 2, title, ui.style("dir"), maxw=w - 4)
            elif kind == "option":
                label = dict(OPTIONS)[key]
                ui.put(y, 2, f"  {label.ljust(label_w)}{self.option_value(key)}".ljust(w - 4), text_attr,
                       maxw=w - 4)
            elif kind == "role":
                spec = self.working[key]
                changed = spec != self.saved.get(key)
                ui.put(y, 2, f"  {ROLES[key]}".ljust(label_w + 2), text_attr)
                ui.put(y, 4 + label_w, "  Sample  ", ui.style(key))
                ui.put(y, 16 + label_w, ("* " if changed else "  ") + spec,
                       ui.style("marked" if changed else "dim"), maxw=w - label_w - 18)
            if kind in ("option", "role") and not selected:
                ui.hover_bar(target, y, 2)
        for i, hint in enumerate(HINTS):
            ui.bar(h - 3 + i, " " + hint, "status")
        self.draw_message()

    # ---------- keys ----------
    def handle_key(self, raw, name):
        cmd = SETTINGS_KEYS.get(name)
        if cmd is None:
            own = self.cfg.keymap.action(name)
            cmd = {"down": "down", "up": "up"}.get(own)
        if cmd == "close":
            return "leave"
        if cmd:
            getattr(self, "cmd_" + cmd)()
            return True
        return False

    # ---------- mouse ----------
    def handle_mouse(self, m):
        """Click selects a row; double-click (or clicking the selected row) acts on it."""
        if m.kind == "back":
            return "leave"  # the mouse's back button returns to Files
        i = self.top + m.y - 2
        on_row = 2 <= m.y < 2 + self.body_height() and 0 <= i < len(self.rows) \
            and self.rows[i][0] in ("option", "role")
        if m.kind == "move":
            self.ui.hover.set(("settings", i) if on_row else None)
            return True
        if m.kind not in ("click", "double", "wheel_up", "wheel_down"):
            return True
        if m.kind in ("wheel_up", "wheel_down"):
            for _ in range(3):
                self.move(-1 if m.kind == "wheel_up" else 1)
            return True
        if not on_row:
            return True
        again = i == self.cursor
        self.cursor = i
        if m.kind == "double" or again:
            self.cmd_activate()
        return True

    def move(self, step):
        i = self.cursor
        while 0 <= i + step < len(self.rows):
            i += step
            if self.rows[i][0] in ("option", "role"):
                self.cursor = i
                return

    def cmd_down(self):
        self.move(1)

    def cmd_up(self):
        self.move(-1)

    def cmd_page_down(self):
        for _ in range(self.body_height()):
            self.move(1)

    def cmd_page_up(self):
        for _ in range(self.body_height()):
            self.move(-1)

    def cmd_top(self):
        self.cursor = 0
        self.move(1)

    def cmd_bottom(self):
        self.cursor = len(self.rows) - 1

    # ---------- options ----------
    def cmd_activate(self):
        kind, key = self.row
        if kind == "role":
            self.edit_role(key)
        elif key == "icons":
            order = ["auto", "yes", "no"]
            value = order[(order.index(self.cfg.icons) + 1) % 3]
            try:
                self.cfg.save_options(icons=value)
            except OSError as e:
                self.error(f"Not saved: {e.strerror}")
                return
            from . import markdown
            markdown.use_nerd_font(self.cfg.icons_on)
            self.info(f"Icons: {self.option_value('icons').rstrip(' ▸')}"
                      + (" (auto: on when your shell uses eza/lsd icons)" if value == "auto" else ""))
        elif key in ("show_hidden", "welcome", "image_previews", "trash", "mouse", "highlight", "git_status",
                     "ls_colors", "zoxide", "render_previews", "caelestia_live", "hover_selects"):
            value = not getattr(self.cfg, key)
            try:
                self.cfg.save_options(**{key: value})
            except OSError as e:
                self.error(f"Not saved: {e.strerror}")
                return
            if key == "mouse":
                self.ui.set_mouse(value)
            if key == "render_previews":
                self.shell.explorer.rendered = value
            if key == "show_hidden":
                self.shell.explorer.show_hidden = value
                self.shell.explorer.reload_keep()
            self.info(f"{dict(OPTIONS)[key]}: {'on' if value else 'off'}")
        elif key == "sort":
            choices = [(m, r) for m, r, _ in SORT_CHOICES]
            current = (self.cfg.sort, self.cfg.sort_reverse)
            i = self.ui.popup_list("default sort", [label for _, _, label in SORT_CHOICES],
                                   choices.index(current) if current in choices else 0, redraw=self.repaint)
            if i is None:
                return
            mode, reverse = choices[i]
            try:
                self.cfg.save_options(sort=mode, sort_reverse=reverse)
            except OSError as e:
                self.error(f"Not saved: {e.strerror}")
                return
            files = self.shell.explorer
            for pane in files.panes:  # the open folders follow the new default
                pane.sort_mode, pane.sort_reverse = SORT_MODES.index(mode), reverse
                pane.reload_keep()
            self.info(f"Default sort: {SORT_CHOICES[i][2]}")
        elif key == "pdf_preview":
            order = ["auto", "page", "text"]
            value = order[(order.index(self.cfg.pdf_preview) + 1) % 3]
            try:
                self.cfg.save_options(pdf_preview=value)
            except OSError as e:
                self.error(f"Not saved: {e.strerror}")
                return
            note = "" if value == "text" or pdf.can_render() else \
                " (install poppler to render pages; showing text until then)"
            self.info(f"PDF preview: {self.option_value('pdf_preview').rstrip(' ▸')}{note}")
        elif key == "image_renderer":
            labels = [RENDERER_LABELS[r] + ("  ✓ supported" if self.renderer_supported(r) else "")
                      for r in RENDERERS]
            labels[0] = f"Automatic (best here: {RENDERER_LABELS[self.ui.caps.best]})"
            current = RENDERERS.index(self.cfg.image_renderer)
            i = self.ui.popup_list("picture renderer", labels, current, redraw=self.repaint)
            if i is not None:
                try:
                    self.cfg.save_options(image_renderer=RENDERERS[i])
                except OSError as e:
                    self.error(f"Not saved: {e.strerror}")
                    return
                self.info(f"Picture renderer: {RENDERER_LABELS[RENDERERS[i]]}. Terminal: {self.ui.caps.summary()}")
        elif key == "keymap":
            names = self.cfg.keymap_names()
            labels = [n + ("  (built-in)" if self.cfg.is_builtin(n) else "") for n in names]
            current = names.index(self.cfg.keymap_name) if self.cfg.keymap_name in names else 0
            i = self.ui.popup_list("keymap", labels, current, redraw=self.repaint)
            if i is not None:
                self.shell.switch_keymap(names[i])
        elif key == "theme":
            names = list(self.cfg.themes)
            current = names.index(self.theme_name) if self.theme_name in names else 0
            i = self.ui.popup_list("theme", names, current,
                                   on_move=lambda j: self.shell.preview_theme(names[j]),
                                   redraw=self.repaint)
            if i is None:
                self.shell.restore_theme()
            else:
                self.shell.set_theme(names[i])

    def renderer_supported(self, r):
        caps = self.ui.caps
        return {"kitty": caps.kitty, "sixel": caps.sixel, "truecolor": caps.truecolor,
                "256": self.ui.painter.image_mode() is not None}.get(r, False)

    # ---------- colours ----------
    def apply_working(self):
        self.ui.painter.apply(self.theme_name, self.working)

    def set_role(self, role, spec):
        self.working[role] = spec
        self.apply_working()

    def edit_role(self, role):
        before = self.working[role]
        result = edit_style(self.ui, self.repaint, role, ROLES[role], before,
                            on_change=lambda spec: self.set_role(role, spec))
        if result is None:
            self.set_role(role, before)
            self.info("Cancelled")
        elif result != before:
            self.info(f"{ROLES[role]}: {result}  (press s to save)")

    def _pick(self, which):
        kind, role = self.row
        if kind != "role":
            self.error("Select a colour row first")
            return
        if not self.ui.painter.colors:
            self.error("This terminal has no colours")
            return
        spec = StyleSpec.parse(self.working[role])
        current = spec.fg if which == "fg" else spec.bg
        title = f"{ROLES[role]}: {'foreground' if which == 'fg' else 'background'}"
        picked = pick_color(self.ui, self.repaint, title, current)
        if picked is None:
            return
        if which == "fg":
            spec.fg = picked
        else:
            spec.bg = picked
        self.set_role(role, str(spec))
        self.info(f"{ROLES[role]}: {spec}  (press s to save)")

    def cmd_foreground(self):
        self._pick("fg")

    def cmd_background(self):
        self._pick("bg")

    def cmd_revert(self):
        kind, role = self.row
        if kind == "role":
            self.set_role(role, self.saved[role])
            self.info(f"{ROLES[role]}: back to {self.saved[role]}")

    def cmd_save(self):
        self.save(ask_name=False)

    def cmd_save_as(self):
        self.save(ask_name=True)

    def save(self, ask_name):
        name = self.theme_name
        builtin = self.cfg.is_builtin_theme(name)
        if not self.dirty and not ask_name:
            self.info("No colour changes to save")
            return
        if ask_name or builtin:
            default = f"my-{name}" if builtin else name
            self.repaint()
            entered = self.ui.prompt("Save colours as theme: ", default)
            if not entered or not entered.strip():
                self.info("Not saved")
                return
            entered = entered.strip()
            if (entered != name and entered in self.cfg.themes
                    and not self.ui.confirm(f"Theme {entered} exists. Overwrite?")):
                self.info("Not saved")
                return
            name = entered
        parent = self.cfg.theme_parent(self.theme_name)
        try:
            self.cfg.save_theme(name, parent, self.working)
        except (ValueError, OSError) as e:
            self.error(f"Not saved: {getattr(e, 'strerror', None) or e}")
            return
        self.load_theme(name)
        self.apply_working()
        self.info(f"Saved theme {name} to {self.cfg.path}")
