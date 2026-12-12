import os
import time

from tests.helpers import TempDirTest
from fx.caelestia import SchemeWatcher, for_terminal


class WatcherTests(TempDirTest):
    def test_change_detection_and_describe(self):
        self.write("scheme.json", '{"name": "dynamic", "flavour": "default", "mode": "dark"}')
        self.write("sequences.txt", b"\x1b]4;1;rgb:11/22/33\x1b\\")
        w = SchemeWatcher(self.tmp)
        self.assertFalse(w.changed())                       # nothing new yet
        self.assertEqual(w.describe(), "dynamic default (dark)")
        time.sleep(0.01)
        self.write("scheme.json", '{"name": "catppuccin", "flavour": "latte", "mode": "light"}')
        self.assertTrue(w.changed())
        self.assertFalse(w.changed())                       # reported once
        self.assertEqual(w.describe(), "catppuccin latte (light)")
        os.remove(self.path("sequences.txt"))
        self.assertTrue(w.changed())
        self.assertEqual(w.sequences(), b"")

    def test_missing_folder(self):
        w = SchemeWatcher(self.path("nope"))
        self.assertFalse(w.changed())
        self.assertEqual(w.describe(), "new scheme")

    def test_tmux_passthrough(self):
        seq = b"\x1b]4;1;rgb:11/22/33\x1b\\"
        self.assertEqual(for_terminal(seq, False), seq)
        wrapped = for_terminal(seq, True)
        self.assertTrue(wrapped.startswith(b"\x1bPtmux;\x1b\x1b]4;"))
        self.assertTrue(wrapped.endswith(b"\x1b\\"))
