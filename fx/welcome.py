"""First-run welcome screen: choose a keymap and a theme before fx starts.

Shown when there is no config file yet, when [options] welcome = yes,
or when fx is started with --welcome. Nothing is written to disk until
the user picks "Start fx" (or saves a custom keymap in the key editor)."""

from .keyeditor import KeyEditor
from .keys import DESCRIPTIONS, PRESET_INFO
from .ui import keys_label

PREVIEW_ACTIONS = ["down", "up", "open", "parent", "filter", "mark", "copy",
                   "cut", "paste", "delete", "rename", "edit", "help", "quit"]

PAGES = [
    ("Keys", ["Pick the keyboard layout you're most comfortable with.",
              "You can change any key later from the help screen."]),
    ("Theme", ["Pick a colour theme. The screen changes as you move.",
               "Inside fx you can switch themes at any time."]),
    ("Ready", ["Last few choices. Enter toggles an option or runs an item."]),
]


class Welcome:
    def __init__(self, ui, cfg):
        self.ui = ui
        self.cfg = cfg
        self.page = 0
        self.initial_keymap = cfg.keymap_name
        self.keymaps = cfg.keymap_names()
        self.km_index = self.keymaps.index(cfg.keymap_name) if cfg.keymap_name in self.keymaps else 0
        self.themes = list(cfg.themes)
        self.theme_index = self.themes.index(cfg.theme)
        self.show_hidden = cfg.show_hidden
        self.always = cfg.welcome
        self.finish_index = 3  # "Start fx"
        self.keymap_cache = {}
        self.msg, self.msg_err = "", False

    # ---------- helpers ----------
    def keymap_for(self, name):
        if name == self.cfg.keymap_name:
            return self.cfg.keymap
        if name not in self.keymap_cache:
            self.keymap_cache[name] = self.cfg.load_keymap(name)
        return self.keymap_cache[name]

    def finish_items(self):
        check = lambda on: "[x]" if on else "[ ]"
        return [f"{check(self.show_hidden)} Show hidden files",
                f"{check(self.always)} Show this screen every time fx starts",
                "Customize keys now…",
                "Start fx  →"]

    def select_keymap(self, name):
        """Make name the in-memory keymap (saved later, on Start)."""
        if name != self.cfg.keymap_name:
            self.cfg.keymap = self.keymap_for(name).copy()
            self.cfg.keymap_name = name

    # ---------- drawing ----------
    def draw(self):
        ui = self.ui
        ui.scr.erase()
        h, w = ui.size()
        title, intro = PAGES[self.page]
        steps = "  ".join(("●" if i == self.page else "○") + " " + t for i, (t, _) in enumerate(PAGES))
        ui.bar(0, f" Welcome to fx   {steps}", "header")
        for i, line in enumerate(intro):
            ui.put(2 + i, 2, line, ui.style("text"))
        top = 3 + len(intro)

        if self.page == 0:
            items = [n + ("" if self.cfg.is_builtin(n) else "  (saved)") for n in self.keymaps]
            self.draw_list(top, items, self.km_index)
            self.draw_keymap_preview(top, 32, self.keymaps[self.km_index])
        elif self.page == 1:
            self.draw_list(top, self.themes, self.theme_index)
            self.draw_theme_sample(top, 32)
        else:
            self.draw_list(top, self.finish_items(), self.finish_index, width=44)
            summary = [f"Keymap: {self.cfg.keymap_name}", f"Theme:  {self.themes[self.theme_index]}", "",
                       f"Later: press {keys_label(self.cfg.keymap.keys_for('help')[:1], '?')} for help and keybindings,",
                       "or start fx with --welcome to see this screen again."]
            for i, line in enumerate(summary):
                ui.put(top + 6 + i, 4, line, ui.style("dim" if i > 2 else "text"))

        hint = " ↑↓ choose   Enter " + ("start" if self.page == 2 and self.finish_index == 3 else "select") \
               + ("   Esc back" if self.page else "   Esc quit")
        ui.bar(h - 2, hint, "status")
        if self.msg:
            ui.message(self.msg, self.msg_err)
        ui.scr.refresh()

    def draw_list(self, top, items, index, width=26):
        ui = self.ui
        self.list_box = (top, 2, width, len(items))  # for the mouse
        for i, item in enumerate(items):
            target = ("welcome", self.page, i)
            attr = ui.painter.cursor(ui.style("text")) if i == index else ui.hover_attr(target, "text")
            ui.put(top + i, 2, f" {item}".ljust(width), attr, maxw=width)
            if i != index:
                ui.hover_bar(target, top + i, 2)

    def current_index(self):
        return (self.km_index, self.theme_index, self.finish_index)[self.page]

    def mouse(self, m):
        """Hover lights an item, a click selects it, a double-click (or a click
        on the selected item) chooses it. Returns True to start fx."""
        top, left, width, count = getattr(self, "list_box", (0, 0, 0, 0))
        i = m.y - top
        over = 0 <= i < count and left <= m.x < left + width
        if m.kind == "move":
            self.ui.hover.set(("welcome", self.page, i) if over else None)
        elif m.kind in ("click", "double") and over:
            again = i == self.current_index()
            if not again:
                self.step(i - self.current_index())
            if m.kind == "double" or again:
                page = self.page
                started = self.activate("enter")
                if self.page != page:
                    self.ui.hover.reset()  # a new page: different items under the mouse
                return started
        elif m.kind == "back" and self.page:
            self.page -= 1
            self.ui.hover.reset()
        return False

    def draw_keymap_preview(self, top, x, name):
        ui = self.ui
        km = self.keymap_for(name)
        info = PRESET_INFO.get(name) or f"Saved keymap, based on {km.base}"
        ui.put(top, x, info, ui.style("dim"))
        for i, a in enumerate(PREVIEW_ACTIONS):
            ui.put(top + 2 + i, x, DESCRIPTIONS[a].ljust(30), ui.style("text"))
            ui.put(top + 2 + i, x + 31, keys_label(km.keys_for(a), "(unbound)"), ui.style("dir"))

    def draw_theme_sample(self, top, x):
        ui = self.ui
        _, w = ui.size()
        width = max(20, min(46, w - x - 2))
        ui.put(top, x, " ~/projects".ljust(width), ui.style("header"))
        sample = [("  docs/", "", "dir"), ("  src/", "", "dir"), ("  build.sh", "1.2K", "exec"),
                  ("  latest@", "12B", "link"), ("* notes.txt", "3.4K", "marked"),
                  ("  readme.md", "860B", "text"), ("  old-link@", "9B", "broken")]
        for i, (name, size, role) in enumerate(sample):
            y = top + 1 + i
            if i == 1:
                ui.put(y, x, f"{name.ljust(width - 6)}{size.rjust(5)} ", ui.painter.cursor(ui.style(role)))
            else:
                ui.put(y, x, name, ui.style(role))
                ui.put(y, x + width - 6, size.rjust(5), ui.style("dim"))
        y = top + 1 + len(sample)
        ui.put(y, x, " drwxr-xr-x  2026-12-11".ljust(width), ui.style("status"))
        ui.put(y + 1, x, "Deleted 1 item(s)", ui.style("message"))
        ui.put(y + 2, x, "Permission denied", ui.style("error"))
        ui.put(y + 3, x, "─" * width, ui.style("border"))

    # ---------- loop ----------
    def run(self):
        """Returns True to start fx, False to quit."""
        while True:
            self.draw()
            raw, name = self.ui.read_key(30 if self.ui.hover.animating else None, motion=True)
            if name in (None, "resize"):
                continue
            self.msg = ""
            if name == "mouse":
                if self.mouse(raw):
                    return self.finish()
                continue
            if name in ("down", "j", "tab"):
                self.step(1)
            elif name in ("up", "k", "shift-tab"):
                self.step(-1)
            elif name in ("esc", "backspace", "left"):
                if self.page:
                    self.page -= 1
                elif name == "esc":
                    return False  # Esc on the first page leaves fx
            elif name in ("enter", "right", "space"):
                if self.activate(name):
                    return self.finish()

    def step(self, d):
        if self.page == 0:
            self.km_index = (self.km_index + d) % len(self.keymaps)
        elif self.page == 1:
            self.theme_index = (self.theme_index + d) % len(self.themes)
            name = self.themes[self.theme_index]
            self.ui.painter.apply(name, self.cfg.themes[name])
        else:
            self.finish_index = (self.finish_index + d) % len(self.finish_items())

    def activate(self, key):
        """Returns True when the user chose to start fx."""
        if self.page == 0:
            if key == "space":
                return False
            self.select_keymap(self.keymaps[self.km_index])
            self.page = 1
        elif self.page == 1:
            if key == "space":
                return False
            self.page = 2
        else:
            i = self.finish_index
            if i == 0:
                self.show_hidden = not self.show_hidden
            elif i == 1:
                self.always = not self.always
            elif i == 2 and key != "right":
                KeyEditor(self.ui, self.cfg, title="Customize keys").run()
                # the editor may have saved a new keymap file
                self.keymaps = self.cfg.keymap_names()
                if self.cfg.keymap_name in self.keymaps:
                    self.km_index = self.keymaps.index(self.cfg.keymap_name)
                self.keymap_cache.clear()
            elif i == 3 and key != "space":
                return True
        return False

    def finish(self):
        theme = self.themes[self.theme_index]
        self.cfg.theme = theme
        self.cfg.show_hidden = self.show_hidden
        try:
            if self.cfg.keymap_name != self.initial_keymap:
                self.cfg.use_keymap(self.cfg.keymap_name, self.cfg.keymap)
            self.cfg.save_options(theme=theme, keymap=self.cfg.keymap_name,
                                  show_hidden=self.show_hidden, welcome=self.always)
        except OSError as e:
            self.cfg.warnings.append(f"could not save settings: {e.strerror}")
        return True
