"""The Help tab: lists every shortcut and lets the user rebind them.

Also runs on its own (KeyEditor(...).run()) from the welcome screen.

Rebinding captures the real keystroke, so there is no key syntax to learn.
Changes are made on a copy of the keymap and only take effect once saved
to a keymap file (keymaps/NAME.ini)."""

import os

from .keys import ACTIONS, DESCRIPTIONS, Keymap, display_key
from .ui import keys_label
from .view import View

HINTS = [
    "↑↓ move   Enter rebind   a add key   d remove key   u reset key",
    "s save   S save as   l load keymap   R reset all   Esc back to files",
]

# keys the editor itself uses; the user's own up/down/help/quit keys work too
EDITOR_KEYS = {
    "down": "down", "j": "down", "up": "up", "k": "up",
    "pgdn": "page_down", "pgup": "page_up", "home": "top", "g": "top",
    "end": "bottom", "G": "bottom", "enter": "rebind", "a": "add",
    "d": "remove", "del": "remove", "u": "reset", "R": "reset_all",
    "s": "save", "S": "save_as", "l": "load", "esc": "close", "q": "close",
}


class KeyEditor(View):
    title = "Help"

    def __init__(self, ui, cfg, title="Help & keybindings"):
        super().__init__(ui, cfg)
        self.heading = title
        self.km = cfg.keymap.copy()
        self.saved = cfg.keymap.copy()
        self.rows = self._build_rows()
        self.cursor = next(i for i, r in enumerate(self.rows) if r[0] == "action")
        self.top = 0

    def reload(self):
        """Pick up a keymap that was switched elsewhere."""
        self.km = self.cfg.keymap.copy()
        self.saved = self.cfg.keymap.copy()

    def _build_rows(self):
        rows, group = [], None
        for action, _, g in ACTIONS:
            if g != group:
                if rows:
                    rows.append(("blank", ""))
                rows.append(("group", g))
                group = g
            rows.append(("action", action))
        return rows

    @property
    def action(self):
        return self.rows[self.cursor][1]

    @property
    def dirty(self):
        return self.km != self.saved

    # ---------- drawing ----------
    def body_height(self):
        h, _ = self.ui.size()
        return max(1, h - 5)

    def draw(self):
        ui = self.ui
        h, w = ui.size()
        if not self.shell:  # standalone: no top bar, so draw a title
            ui.bar(0, f" {self.heading}", "header")
        name = self.cfg.keymap_name
        kind = "built-in" if self.cfg.is_builtin(name) else f"keymaps/{name}.ini"
        ui.put(1, 2, f"Keymap: {name} ({kind})" + ("   [modified, press s to save]" if self.dirty else ""),
               ui.style("dim"))

        bh = self.body_height()
        if self.cursor < self.top:
            self.top = self.cursor
        elif self.cursor >= self.top + bh:
            self.top = self.cursor - bh + 1
        if self.cursor - 1 >= 0 and self.rows[self.cursor - 1][0] == "group" and self.cursor - 1 < self.top:
            self.top = self.cursor - 1  # keep the group title in view
        desc_w = min(36, max(20, w // 2 - 4))
        for r in range(bh):
            i = self.top + r
            if i >= len(self.rows):
                break
            kind_, value = self.rows[i]
            y = 2 + r
            if kind_ == "group":
                ui.put(y, 2, value, ui.style("dir"))
            elif kind_ == "action":
                keys = self.km.keys_for(value)
                changed = keys != self.saved.keys_for(value)
                label = keys_label(keys, "(unbound)")
                line = f"  {DESCRIPTIONS[value].ljust(desc_w)} {label}"
                target = ("help", i)
                if i == self.cursor:
                    ui.put(y, 2, line.ljust(w - 4), ui.painter.cursor(ui.style("text")), maxw=w - 4)
                else:
                    role = "error" if not keys else ("marked" if changed else "text")
                    if ui.hover.on(target):  # the whole row in the hover colours
                        ui.put(y, 2, line.ljust(w - 4), ui.hover_attr(target, "text"), maxw=w - 4)
                        ui.put(y, 5 + desc_w, label, ui.hover_attr(target, role), maxw=w - desc_w - 6)
                    else:
                        ui.put(y, 2, f"  {DESCRIPTIONS[value]}", ui.style("text"), maxw=desc_w + 2)
                        ui.put(y, 5 + desc_w, label, ui.style(role), maxw=w - desc_w - 6)
                    ui.hover_bar(target, y, 2)
        hints = HINTS if self.shell else [HINTS[0], HINTS[1].replace("back to files", "close")]
        for i, hint in enumerate(hints):
            ui.bar(h - 3 + i, " " + hint, "status")
        self.draw_message()

    # ---------- keys ----------
    def handle_key(self, raw, name):
        cmd = EDITOR_KEYS.get(name)
        if cmd is None:
            own = self.cfg.keymap.action(name)  # the user's own up/down keys work too
            cmd = {"down": "down", "up": "up"}.get(own)
        if cmd == "close":
            return "leave"
        if cmd:
            getattr(self, "cmd_" + cmd)()
            return True
        return False

    def run(self):
        """Standalone loop, used by the welcome screen."""
        while True:
            self.repaint()
            raw, name = self.ui.read_key(30 if self.ui.hover.animating else None, motion=True)
            if name == "resize" or name is None:
                continue
            self.msg = ""
            if name == "mouse":
                if self.handle_mouse(raw) == "leave" and self.close():
                    self.ui.hover.reset()
                    return
                continue
            result = self.handle_key(None, name)
            if result is False and self.cfg.keymap.action(name) in ("help", "quit"):
                result = "leave"
            if result == "leave" and self.close():
                self.ui.hover.reset()
                return

    # ---------- mouse ----------
    def handle_mouse(self, m):
        """Click selects a row; double-click (or clicking the selected row) acts on it."""
        if m.kind == "back":
            return "leave"  # the mouse's back button returns to Files
        i = self.top + m.y - 2
        on_row = 2 <= m.y < 2 + self.body_height() and 0 <= i < len(self.rows) and self.rows[i][0] == "action"
        if m.kind == "move":
            self.ui.hover.set(("help", i) if on_row else None)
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
            self.cmd_rebind()
        return True

    def move(self, step):
        i = self.cursor
        while True:
            i += step
            if i < 0 or i >= len(self.rows):
                return
            if self.rows[i][0] == "action":
                self.cursor = i
                return

    def jump(self, step):
        for _ in range(self.body_height()):
            self.move(step)

    # ---------- commands ----------
    def cmd_down(self):
        self.move(1)

    def cmd_up(self):
        self.move(-1)

    def cmd_page_down(self):
        self.jump(1)

    def cmd_page_up(self):
        self.jump(-1)

    def cmd_top(self):
        self.cursor = 0
        if self.rows[0][0] != "action":
            self.move(1)

    def cmd_bottom(self):
        self.cursor = len(self.rows) - 1

    def cmd_rebind(self):
        self._capture_and_bind(replace=True)

    def cmd_add(self):
        self._capture_and_bind(replace=False)

    def _capture_and_bind(self, replace):
        a = self.action
        desc = DESCRIPTIONS[a]
        lines = [f"Press the key for: {desc}",
                 f"Current: {keys_label(self.km.keys_for(a))}",
                 "It will replace the current keys." if replace else "It will be added to the current keys."]
        while True:
            self.repaint()
            k = self.ui.capture_key("Rebind" if replace else "Add key", lines)
            if k != "resize":
                break
        if k is None:
            self.info("Cancelled")
            return
        if k == "unsupported":
            self.error("fx can't use that key; try another")
            return
        owner = self.km.action(k)
        if owner and owner != a:
            self.repaint()
            ans = self.ui.ask_choice("Key in use", [
                f"{display_key(k)} is used by: {DESCRIPTIONS[owner]}",
                f"Move it to: {desc}?   y = yes, any other key = no"], ("y", "Y"))
            if not ans:
                self.info("Cancelled")
                return
        if replace:
            self.km.set_keys(a, [k])
        else:
            self.km.add_key(a, k)
        extra = f" (removed from {DESCRIPTIONS[owner]})" if owner and owner != a else ""
        self.info(f"{desc}: {keys_label(self.km.keys_for(a))}{extra}")

    def cmd_remove(self):
        a = self.action
        keys = self.km.keys_for(a)
        if not keys:
            self.error("No keys to remove")
            return
        if len(keys) == 1:
            k = keys[0]
        else:
            self.repaint()
            k = self.ui.capture_key("Remove key", [f"Which key should {DESCRIPTIONS[a]} lose?",
                                                   f"Press one of: {keys_label(keys)}"])
            if k not in keys:
                self.info("Cancelled" if k in (None, "resize") else f"{display_key(k)} isn't bound here")
                return
        self.km.remove_key(a, k)
        self.info(f"Removed {display_key(k)} from {DESCRIPTIONS[a]}")

    def cmd_reset(self):
        self.km.reset(self.action)
        self.info(f"{DESCRIPTIONS[self.action]}: back to the {self.km.base} default")

    def cmd_reset_all(self):
        self.repaint()
        if self.ui.confirm(f"Reset every key to the {self.km.base} preset?"):
            self.km = Keymap(self.km.base)
            self.info(f"All keys reset to {self.km.base}; press s to save")

    def cmd_save(self):
        self.save(ask_name=False)

    def cmd_save_as(self):
        self.save(ask_name=True)

    def save(self, ask_name):
        missing = self.km.missing_essentials()
        if missing:
            self.error("Bind a key to " + " and ".join(DESCRIPTIONS[a] for a in missing) + " first")
            return False
        name = self.cfg.keymap_name
        if ask_name or self.cfg.is_builtin(name):
            default = "my-keys" if self.cfg.is_builtin(name) else name
            self.repaint()
            name = self.ui.prompt("Save keymap as (keymaps/NAME.ini): ", default)
            if not name:
                self.info("Not saved")
                return False
            name = name.strip()
            if (name != self.cfg.keymap_name and os.path.exists(self.cfg.keymap_file(name))
                    and not self.ui.confirm(f"keymaps/{name}.ini exists. Overwrite?")):
                self.info("Not saved")
                return False
        try:
            self.cfg.save_keymap(name, self.km)
        except (ValueError, OSError) as e:
            self.error(f"Not saved: {getattr(e, 'strerror', None) or e}")
            return False
        self.saved = self.km.copy()
        self.info(f"Saved to {self.cfg.keymap_file(name)}")
        return True

    def cmd_load(self):
        names = self.cfg.keymap_names()
        current = names.index(self.cfg.keymap_name) if self.cfg.keymap_name in names else 0
        labels = [n + ("  (built-in)" if self.cfg.is_builtin(n) else "") for n in names]
        i = self.ui.popup_list("Load keymap", labels, current, redraw=self.repaint)
        if i is None:
            return
        if self.shell:
            self.shell.switch_keymap(names[i])
            return
        if self.dirty and not self.ask_discard():
            return
        try:
            self.cfg.use_keymap(names[i])
        except OSError as e:
            self.error(f"Could not save config: {e.strerror}")
            return
        self.reload()
        self.info(f"Using keymap {names[i]}")

    def ask_discard(self):
        self.repaint()
        return self.ui.confirm("Discard unsaved key changes?")

    def close(self):
        """Returns True when the editor may close."""
        if not self.dirty:
            return True
        self.repaint()
        ans = self.ui.ask_choice("Unsaved changes", [
            "Save your key changes?",
            "y = save   n = discard   Esc = keep editing"], ("y", "Y", "n", "N"))
        if ans in ("y", "Y"):
            return self.save(ask_name=False)
        return ans in ("n", "N")
