"""The top bar with tabs (Files, Help, Settings) and the key loop that drives them.

Keys go to the active view first; whatever it doesn't use is checked
against the global actions: next/previous tab, help, settings and quit.
The shell also owns changes that affect several views: the theme and
the keymap."""

import os

from .explorer import Explorer
from .keyeditor import KeyEditor
from .keys import display_key
from .settings import Settings

TABS = [("files", "Files", None), ("help", "Help", "help"), ("settings", "Settings", "settings")]


class Shell:
    def __init__(self, ui, cfg, start):
        self.ui = ui
        self.cfg = cfg
        self.explorer = Explorer(ui, cfg, start)
        self.views = {"files": self.explorer, "help": KeyEditor(ui, cfg),
                      "settings": Settings(ui, cfg)}
        for v in self.views.values():
            v.shell = self
        self.active = "files"

    @property
    def view(self):
        return self.views[self.active]

    # ---------- drawing ----------
    def draw(self):
        ui = self.ui
        ui.begin_frame()
        ui.scr.erase()
        h, w = ui.size()
        if h < 8 or w < 30:
            ui.put(0, 0, "Terminal too small")
            ui.scr.refresh()
            return
        self.draw_topbar(w)
        self.view.draw()
        ui.present()

    def tab_label(self, key, label, action):
        keys = self.cfg.keymap.keys_for(action) if action else []
        hint = f" {display_key(keys[0])}" if keys else ""
        return f" {label}{'*' if self.views[key].dirty else ''}{hint} "

    def draw_topbar(self, w):
        ui = self.ui
        ui.bar(0, "", "header")
        x = 0
        self.tab_spans = []  # (start, end, key) for mouse clicks
        for key, label, action in TABS:
            text = self.tab_label(key, label, action)
            ui.put(0, x, text, ui.hover_attr(("tab", key), "tab_active" if key == self.active else "tab"))
            ui.hover_bar(("tab", key), 0, x)
            self.tab_spans.append((x, x + len(text), key))
            x += len(text) + 1
        path = self.display_path()
        if self.explorer.filter:
            path += f"  [filter: {self.explorer.filter}]"
        avail = w - x - 2
        if len(path) > avail > 1:
            path = "…" + path[-(avail - 1):]
        ui.put(0, x + 1, path, ui.style("header"))

    def display_path(self):
        home = os.path.expanduser("~")
        path = self.explorer.location_display()
        if path == home or path.startswith(home + os.sep):
            path = "~" + path[len(home):]
        return path

    # ---------- tabs ----------
    def switch_to(self, key):
        hover = self.ui.hover
        if not (hover.target and hover.target[0] == "tab"):
            hover.reset()  # the rows it was over are gone (the tab under the mouse stays lit)
        if key != self.active:
            self.active = key
            self.view.on_show()

    def cycle(self, step):
        keys = [k for k, _, _ in TABS]
        self.switch_to(keys[(keys.index(self.active) + step) % len(keys)])

    def toggle(self, key):
        self.switch_to("files" if self.active == key else key)

    # ---------- shared changes ----------
    def notify(self, text, error=False):
        (self.view.error if error else self.view.info)(text)

    def preview_theme(self, name):
        self.ui.painter.apply(name, self.cfg.themes[name])

    def restore_theme(self):
        """Repaint with the colours currently in effect (incl. unsaved edits)."""
        s = self.views["settings"]
        self.ui.painter.apply(s.theme_name, s.working)

    def set_theme(self, name):
        """Switch to a saved theme. Returns False if the user kept unsaved colours."""
        settings = self.views["settings"]
        if settings.dirty and name != settings.theme_name:
            self.draw()
            if not self.ui.confirm(f"Discard unsaved colour changes to {settings.theme_name}?"):
                self.restore_theme()
                return False
        self.preview_theme(name)
        settings.load_theme(name)
        try:
            self.cfg.save_options(theme=name)
            self.notify(f"Theme: {name}")
        except OSError as e:
            self.notify(f"Theme: {name} (not saved: {e.strerror})", error=True)
        return True

    def switch_keymap(self, name):
        editor = self.views["help"]
        if editor.dirty:
            self.draw()
            if not self.ui.confirm("Discard unsaved key changes?"):
                return False
        try:
            self.cfg.use_keymap(name)
        except OSError as e:
            self.notify(f"Could not save config: {e.strerror}", error=True)
            return False
        editor.reload()
        self.notify(f"Keymap: {name}")
        return True

    # ---------- loop ----------
    def run(self):
        while True:
            # Draw again soon if work is running before or after this frame, or
            # if any finished *during* it (a preview can start and finish inside
            # one draw, leaving its "reading…" placeholder on screen).
            busy, before = self.explorer.busy, self.explorer.progress()
            self.draw()
            busy = busy or self.explorer.busy or self.explorer.progress() != before
            # while idle, wake once a second to notice caelestia scheme changes
            timeout = 150 if busy else (1000 if self.watcher else None)
            if self.ui.hover.animating or (self.active == "files" and self.explorer.animating):
                timeout = 30  # next hover animation frame
            try:
                raw, name = self.ui.read_key(timeout, motion=True)
            except KeyboardInterrupt:
                return
            self.check_scheme()
            self.explorer.tick()
            if name in ("resize", None):
                continue
            view = self.view
            view.msg = ""
            if name == "mouse":
                self.handle_mouse(raw)
                continue
            result = view.handle_key(raw, name)
            if result == "leave":
                self.switch_to("files")
            elif result is False:
                if self.global_key(name) == "quit" and self.confirm_quit():
                    return

    def handle_mouse(self, m):
        if m.kind == "move":
            if m.y == 0:  # over the top bar: light up the tab under the mouse
                tab = next((key for start, end, key in getattr(self, "tab_spans", []) if start <= m.x < end), None)
                self.ui.hover.set(("tab", tab) if tab else None)
                return
            handler = getattr(self.view, "handle_mouse", None)
            if handler:
                handler(m)  # each view sets (or clears) the hover itself
            else:
                self.ui.hover.set(None)
            return
        if m.y == 0 and m.kind in ("click", "double"):
            for start, end, key in getattr(self, "tab_spans", []):
                if start <= m.x < end and m.kind in ("click", "double"):
                    self.switch_to(key)
            return
        handler = getattr(self.view, "handle_mouse", None)
        if handler and handler(m) == "leave":
            self.switch_to("files")

    # ---------- caelestia ----------
    @property
    def watcher(self):
        """A SchemeWatcher while following caelestia live, else None."""
        if not (self.cfg.caelestia_live and self.cfg.shell.has_caelestia):
            return None
        if self.__dict__.get("_watcher") is None:
            from .caelestia import SchemeWatcher
            self._watcher = SchemeWatcher()
        return self._watcher

    def check_scheme(self):
        """caelestia applied a new scheme: re-send its colours to this terminal
        (tmux doesn't pass them on) and redraw everything."""
        watcher = self.watcher
        if watcher is None or not watcher.changed():
            return
        from .caelestia import for_terminal
        self.ui.write_raw(for_terminal(watcher.sequences(), bool(os.environ.get("TMUX"))))
        self.ui.scr.clear()  # repaint every cell, for terminals that only recolour new text
        self.ui.invalidate_graphics()
        self.notify(f"caelestia: {watcher.describe()} applied")

    def global_key(self, name):
        action = self.cfg.keymap.action(name)
        if action == "next_tab":
            self.cycle(1)
        elif action == "prev_tab":
            self.cycle(-1)
        elif action in ("help", "settings"):
            self.toggle(action)
        return action

    def confirm_quit(self):
        dirty = [label for key, label, _ in TABS if self.views[key].dirty]
        if not dirty:
            return True
        self.draw()
        ans = self.ui.ask_choice("Unsaved changes", [
            f"{' and '.join(dirty)} {'has' if len(dirty) == 1 else 'have'} unsaved changes.",
            "Quit anyway?   y = quit, any other key = stay"], ("y", "Y"))
        return bool(ans)
