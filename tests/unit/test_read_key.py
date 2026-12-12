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


class IdleScreen:
    """No key ever arrives."""

    def timeout(self, ms):
        self.ms = ms

    def get_wch(self):
        if self.ms > 0:
            time.sleep(self.ms / 1000)
        raise curses.error("no input")


class WakeTests(unittest.TestCase):
    def test_wake_ends_a_timed_wait_early(self):
        import os
        ui = UI.__new__(UI)
        ui.scr = IdleScreen()
        ui.wake_r, ui.wake_w = os.pipe()
        os.set_blocking(ui.wake_r, False)
        self.addCleanup(os.close, ui.wake_r)
        self.addCleanup(os.close, ui.wake_w)
        # a quiet stdin of our own (the real one may be /dev/null, always "ready")
        quiet_r, quiet_w = os.pipe()
        self.addCleanup(os.close, quiet_r)
        self.addCleanup(os.close, quiet_w)
        from unittest import mock
        stdin = mock.Mock()
        stdin.fileno.return_value = quiet_r
        self.enterContext(mock.patch("sys.stdin", stdin))
        threading.Timer(0.05, ui.wake).start()
        start = time.monotonic()
        self.assertEqual(ui.read_key(2000), (None, None))
        self.assertLess(time.monotonic() - start, 1.0)


if __name__ == "__main__":
    unittest.main()
