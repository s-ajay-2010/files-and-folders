import os
import unittest

from tests.helpers import TempDirTest
from fx import ini
from fx.config import Config, default_config_text
from fx.themes import BUILTIN_THEMES, ROLES, StyleSpec


class StyleTests(unittest.TestCase):
    def test_builtin_themes_complete_and_round_trip(self):
        for name, theme in BUILTIN_THEMES.items():
            self.assertEqual(set(theme), set(ROLES), name)
            for role, spec in theme.items():
                s = StyleSpec.parse(spec)
                self.assertEqual(StyleSpec.parse(str(s)).__dict__, s.__dict__, f"{name}.{role}")

    def test_format(self):
        self.assertEqual(str(StyleSpec.parse("default on blue")), "default on blue")
        self.assertEqual(str(StyleSpec.parse("bold 39 on 17")), "bold 39 on 17")
        with self.assertRaises(ValueError):
            StyleSpec.parse("bold notacolor")


class IniTests(TempDirTest):
    def test_update_keeps_comments_and_places_settings(self):
        p = self.write("c.ini", "[options]\nkeymap = vim\n\n; about keys\n[keys]\nquit = Z  ; legacy\n")
        ini.update(p, "options", {"theme": "nord", "keymap": "classic"})
        text = open(p).read()
        self.assertIn("keymap = classic\ntheme = nord\n", text)
        self.assertIn("; about keys\n[keys]", text)
        ini.update(p, "keys", drop=True)
        self.assertNotIn("[keys]", open(p).read())
        ini.update(p, "new", {"a": "1"})
        self.assertIn("[new]\na = 1", open(p).read())


class ConfigTests(TempDirTest):
    def test_defaults_without_file(self):
        cfg = Config(self.path("none", "config.ini"))
        self.assertTrue(cfg.first_run)
        self.assertEqual(cfg.theme, "default")
        self.assertEqual(cfg.keymap_name, "vim")

    def test_dump_config_parses_cleanly(self):
        p = self.write("config.ini", default_config_text())
        cfg = Config(p)
        self.assertEqual(cfg.warnings, [])

    def test_keymap_and_theme_files(self):
        p = self.path("config.ini")
        cfg = Config(p)
        km = cfg.keymap.copy()
        km.set_keys("quit", ["Z"])
        cfg.save_keymap("mine", km)
        self.assertTrue(os.path.exists(self.path("keymaps", "mine.ini")))
        theme = dict(cfg.themes["nord"])
        theme["dir"] = "bold 39 on 17"
        cfg.save_theme("my-nord", "nord", theme)
        again = Config(p)
        self.assertEqual(again.keymap_name, "mine")
        self.assertEqual(again.keymap.action("Z"), "quit")
        self.assertEqual(again.theme, "my-nord")
        self.assertEqual(again.themes["my-nord"]["dir"], "bold 39 on 17")
        self.assertIn("inherit = nord", open(p).read())

    def test_bad_values_warn_not_crash(self):
        p = self.write("config.ini", "[options]\ntheme = nope\nshow_hidden = maybe\n[keys]\nfly = x\n")
        cfg = Config(p)
        self.assertEqual(cfg.theme, "default")
        self.assertGreaterEqual(len(cfg.warnings), 3)


if __name__ == "__main__":
    unittest.main()
