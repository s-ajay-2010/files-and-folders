"""read_key must honour its timeout even while ignored input keeps arriving
(a moving mouse used to freeze video playback and animations)."""

import curses
import threading
import time
import unittest

from fx.ui import UI, Mouse


class FakeScreen:
    """Delivers a mouse report every 5 ms, forever."""

    def timeout(self, ms):
        pass

    def get_wch(self):
        time.sleep(0.005)
        return curses.KEY_MOUSE


class ReadKeyDeadlineTests(unittest.TestCase):
    def make_ui(self):
        ui = UI.__new__(UI)  # no curses screen needed
        ui.scr = FakeScreen()
        ui.mouse_on = True
        ui.read_mouse = lambda: Mouse(3, 3, "move")
        return ui

    def run_with_watchdog(self, fn, limit=2.0):
        result = {}
        worker = threading.Thread(target=lambda: result.setdefault("value", fn()), daemon=True)
        start = time.monotonic()
        worker.start()
        worker.join(limit)
        return result.get("value"), time.monotonic() - start, worker.is_alive()

    def test_ignored_motion_does_not_extend_the_timeout(self):
        ui = self.make_ui()
        value, took, stuck = self.run_with_watchdog(lambda: ui.read_key(50))
        self.assertFalse(stuck, "read_key never returned while the mouse kept moving")
        self.assertEqual(value, (None, None))
        self.assertLess(took, 0.5)

    def test_motion_is_delivered_when_asked_for(self):
        ui = self.make_ui()
        value, _, stuck = self.run_with_watchdog(lambda: ui.read_key(50, motion=True))
        self.assertFalse(stuck)
        self.assertEqual(value[1], "mouse")
        self.assertEqual(value[0].kind, "move")


if __name__ == "__main__":
    unittest.main()
