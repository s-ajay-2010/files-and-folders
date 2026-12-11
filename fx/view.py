"""Base class for the screens shown under the top bar (Files, Help, Settings)."""


class View:
    """A view draws rows 1..bottom of the screen and handles keys.

    handle_key returns:
      True     the key was used
      False    not used; the shell may treat it as a global key
      "leave"  go back to the Files tab
    """

    title = ""

    def __init__(self, ui, cfg):
        self.ui = ui
        self.cfg = cfg
        self.shell = None
        self.msg, self.msg_err = "", False

    # ---------- messages ----------
    def info(self, text):
        self.msg, self.msg_err = text, False

    def error(self, text):
        self.msg, self.msg_err = text, True

    def draw_message(self):
        if self.msg:
            self.ui.message(self.msg, self.msg_err)

    # ---------- overridable ----------
    @property
    def dirty(self):
        """True when the view holds unsaved changes."""
        return False

    def draw(self):
        raise NotImplementedError

    def handle_key(self, raw, name):
        return False

    def on_show(self):
        """Called when the view becomes the active tab."""

    def repaint(self):
        """Redraw the whole screen, e.g. behind a popup."""
        if self.shell:
            self.shell.draw()
        else:
            self.ui.scr.erase()
            self.draw()
            self.ui.scr.refresh()
