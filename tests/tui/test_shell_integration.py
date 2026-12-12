"""Fish, caelestia, zoxide, icons and LS_COLORS, using fake setups in private folders."""

import os
import shutil
import unittest

from tests.helpers import TempDirTest, make_tree
from tests.tui.harness import FX, VIM_CONFIG, needs_pyte
from fx.icons import FOLDERS


@needs_pyte
class ShellIntegrationTests(TempDirTest):
    def setUp(self):
        super().setUp()
        make_tree(self.path("work"))
        self.home = self.path("home")
        os.makedirs(os.path.join(self.home, "config", "fish"))

    def fx(self, config=VIM_CONFIG, **kw):
        return FX(self.path("work"), config=config, home=self.home, **kw)

    def test_icons_on(self):
        with self.fx(VIM_CONFIG + "icons = yes\n") as fx:
            self.assertIn(FOLDERS["src"] + " src/", fx.text())

    def test_icons_auto_follows_eza(self):
        with open(os.path.join(self.home, "config", "fish", "config.fish"), "w") as f:
            f.write("alias ls='eza --icons --group-directories-first -1'\n")
        with self.fx() as fx:
            self.assertIn(FOLDERS["src"] + " src/", fx.text())
        os.remove(os.path.join(self.home, "config", "fish", "config.fish"))
        with self.fx() as fx:
            self.assertIn("  src/", fx.text())  # no icon without eza --icons

    def test_ls_colors(self):
        self.write("work/song.mp3", "x")
        with self.fx(env={"LS_COLORS": "di=01;34:*.mp3=38;5;208"}) as fx:
            y = next(i for i, l in enumerate(fx.lines()) if "song.mp3" in l)
            x = fx.line(y).index("song.mp3")
            self.assertEqual(fx.cell(y, x).fg, "ff8700")  # colour 208
        with self.fx(VIM_CONFIG + "ls_colors = no\n", env={"LS_COLORS": "*.mp3=38;5;208"}) as fx:
            y = next(i for i, l in enumerate(fx.lines()) if "song.mp3" in l)
            self.assertNotEqual(fx.cell(y, fx.line(y).index("song.mp3")).fg, "ff8700")

    def test_first_run_uses_fish_and_caelestia(self):
        with open(os.path.join(self.home, "config", "fish", "fish_variables"), "w") as f:
            f.write("SETUVAR fish_key_bindings:fish_vi_key_bindings\n")
        os.makedirs(os.path.join(self.home, "state", "caelestia"))
        open(os.path.join(self.home, "state", "caelestia", "scheme.json"), "w").close()
        with FX(self.path("work"), home=self.home) as fx:       # no config: welcome screen
            fx.expect("Welcome to fx")
            fx.press("<enter>")                                # keys: vim (preselected)
            fx.expect("caelestia")
            fx.press("<enter>", "<enter>")                     # theme: preselected, then start
            fx.expect("Files")
            text = fx.config_text()
        self.assertIn("theme = caelestia", text)
        self.assertIn("keymap = vim", text)

    def test_fish_colours_make_a_theme(self):
        with open(os.path.join(self.home, "config", "fish", "fish_variables"), "w") as f:
            f.write("SETUVAR fish_color_command:green\\x1e\\x2d\\x2dbold\n")
        with self.fx(VIM_CONFIG + "theme = fish\n") as fx:
            self.assertIn("fish", fx.line(fx.rows - 2))  # theme name in the status bar

    @unittest.skipUnless(shutil.which("zoxide"), "zoxide not installed")
    def test_zoxide_jump(self):
        env = {"_ZO_DATA_DIR": os.path.join(self.home, "zoxide")}  # a private zoxide database
        with self.fx(env=env) as fx:
            fx.press("g", "j", "l")                            # visit src/ (zoxide add)
            fx.wait_line(0, "/src")
            fx.press("l")                                      # src/util (first entry) too
            fx.wait_line(0, "/util")
            fx.press("~")
            fx.pump(0.5)
            fx.press("Z").type("util").press("<enter>")
            self.assertTrue(fx.wait_line(0, "/work/src/util"))


if __name__ == "__main__":
    unittest.main()
