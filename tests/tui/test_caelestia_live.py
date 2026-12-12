"""Following caelestia scheme changes while fx is open (fake caelestia state)."""

import os
import time

from tests.helpers import TempDirTest, make_tree
from tests.tui.harness import FX, VIM_CONFIG, needs_pyte

OLD = b"\x1b]4;16;rgb:ca/c1/eb\x1b\\"
NEW = b"\x1b]4;16;rgb:12/34/56\x1b\\"


@needs_pyte
class CaelestiaLiveTests(TempDirTest):
    def setUp(self):
        super().setUp()
        make_tree(self.path("work"))
        self.home = self.path("home")
        self.state = os.path.join(self.home, "state", "caelestia")
        os.makedirs(self.state)
        self.set_scheme('{"name": "dynamic", "flavour": "default", "mode": "dark"}', OLD)

    def set_scheme(self, scheme, seq):
        with open(os.path.join(self.state, "scheme.json"), "w") as f:
            f.write(scheme)
        with open(os.path.join(self.state, "sequences.txt"), "wb") as f:
            f.write(seq)

    def test_scheme_change_is_applied(self):
        with FX(self.path("work"), home=self.home, config=VIM_CONFIG + "theme = caelestia\n") as fx:
            self.assertIn("caelestia", fx.line(fx.rows - 2))
            fx.pump(0.5)
            fx.raw = b""
            time.sleep(0.05)
            self.set_scheme('{"name": "catppuccin", "flavour": "latte", "mode": "light"}', NEW)
            fx.expect("caelestia: catppuccin latte (light) applied", timeout=4)
            self.assertIn(NEW, fx.raw)            # the new colours were sent to the terminal
            self.assertTrue(fx.alive())

    def test_off(self):
        with FX(self.path("work"), home=self.home,
                config=VIM_CONFIG + "theme = caelestia\ncaelestia_live = no\n") as fx:
            fx.pump(0.5)
            fx.raw = b""
            self.set_scheme('{"name": "x", "mode": "light"}', NEW)
            fx.pump(2.5)
            self.assertNotIn(NEW, fx.raw)
            self.assertNotIn("applied", fx.text())
