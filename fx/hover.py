"""The animated hover highlight, shared by every part of the UI. No curses.

Whatever is under the mouse is a *target*: any hashable key that names a
thing on screen, such as ("list", pane, row), ("tab", "help") or
("popup", item). Hovering it grows a bar in over a few frames (▏▎▍▌) and then
gives it the theme's hover colours; the target the mouse left shrinks its
bar back out. Drawing code asks frame(target) what to show."""

import time

BAR = "▏▎▍▌"   # the bar grows through these, one per frame
FRAME = 0.03    # seconds per animation frame


class Hover:
    def __init__(self):
        self.target = None
        self.since = 0.0    # when the mouse arrived on target
        self.leaving = []   # (target, when it was left), still animating out

    def set(self, target):
        """target: what the mouse is over now, or None."""
        if target == self.target:
            return
        now = time.monotonic()
        if self.target is not None:
            self.leaving.append((self.target, now))
        self.leaving = [l for l in self.leaving if l[0] != target]  # coming back: no exit animation
        self.target, self.since = target, now

    def reset(self):
        """Forget everything at once (the screen is changing completely)."""
        self.target, self.leaving = None, []

    def frame(self, target):
        """(bar glyph, fully hovered) for target, or None if it isn't hovered."""
        now = time.monotonic()
        if target == self.target and target is not None:
            step = min(len(BAR) - 1, int((now - self.since) / FRAME))
            return BAR[step], step >= 1
        for t, since in self.leaving:
            if t == target:
                step = len(BAR) - 2 - int((now - since) / FRAME)
                return (BAR[step], False) if step >= 0 else None
        return None

    def on(self, target):
        """Fully hovered: draw it in the hover colours."""
        f = self.frame(target)
        return bool(f and f[1])

    @property
    def animating(self):
        """True while a bar is still growing or shrinking (draw again soon)."""
        now = time.monotonic()
        self.leaving = [l for l in self.leaving if now - l[1] < FRAME * len(BAR)]
        if self.leaving:
            return True
        return self.target is not None and now - self.since < FRAME * len(BAR)
