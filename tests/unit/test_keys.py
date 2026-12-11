import curses
import unittest

from tests.helpers import ROOT  # noqa: F401  (puts fx on sys.path)
from fx.keys import (ACTION_NAMES, ESSENTIAL, PRESETS, Keymap, display_key, key_name,
                     normalize_key)

RESERVED = {"ctrl-c", "ctrl-s", "ctrl-q", "ctrl-z", "ctrl-m", "ctrl-j", "ctrl-i", "ctrl-h"}


class PresetTests(unittest.TestCase):
    def test_every_action_in_every_preset(self):
        for name, preset in PRESETS.items():
            self.assertEqual(set(preset), set(ACTION_NAMES), name)

    def test_no_key_bound_twice(self):
        for name, preset in PRESETS.items():
            keys = [k for ks in preset.values() for k in ks]
            self.assertEqual(len(keys), len(set(keys)), f"{name}: duplicate keys")

    def test_no_terminal_reserved_keys(self):
        for name, preset in PRESETS.items():
            used = {k for ks in preset.values() for k in ks}
            self.assertFalse(used & RESERVED, f"{name} uses {used & RESERVED}")

    def test_essentials_bound(self):
        for name in PRESETS:
            self.assertEqual(Keymap(name).missing_essentials(), [], name)

    def test_keys_are_valid_names(self):
        for preset in PRESETS.values():
            for keys in preset.values():
                for k in keys:
                    self.assertEqual(normalize_key(k) if len(k) > 1 else k, k)


class KeyNameTests(unittest.TestCase):
    def test_key_name(self):
        self.assertEqual(key_name("j"), "j")
        self.assertEqual(key_name("\x06"), "ctrl-f")
        self.assertEqual(key_name("\n"), "enter")
        self.assertEqual(key_name(" "), "space")
        self.assertEqual(key_name(","), "comma")
        self.assertEqual(key_name(curses.KEY_NPAGE), "pgdn")
        self.assertEqual(key_name(curses.KEY_F0 + 5), "f5")

    def test_normalize(self):
        self.assertEqual(normalize_key("Return"), "enter")
        self.assertEqual(normalize_key("C-x"), "ctrl-x")
        self.assertEqual(normalize_key(";"), "semicolon")
        self.assertIsNone(normalize_key("bogus-key"))

    def test_display(self):
        self.assertEqual(display_key("ctrl-f"), "Ctrl-F")
        self.assertEqual(display_key("f10"), "F10")
        self.assertEqual(display_key("pgdn"), "PgDn")


class KeymapTests(unittest.TestCase):
    def test_set_keys_steals_from_other_actions(self):
        km = Keymap("vim")
        km.set_keys("copy", ["x"])
        self.assertEqual(km.action("x"), "copy")
        self.assertEqual(km.keys_for("cut"), [])
        self.assertEqual(km.diff(), {"copy": ["x"], "cut": []})

    def test_reset_and_copy(self):
        km = Keymap("vim")
        km.set_keys("copy", ["x"])
        other = km.copy()
        other.reset("cut")
        self.assertEqual(other.action("x"), "cut")
        self.assertEqual(km.action("x"), "copy")  # the copy is independent
        self.assertNotEqual(km, other)

    def test_missing_essentials(self):
        km = Keymap("vim")
        for k in km.keys_for("quit"):
            km.remove_key("quit", k)
        self.assertIn("quit", km.missing_essentials())
        self.assertTrue(set(km.missing_essentials()) <= set(ESSENTIAL))


if __name__ == "__main__":
    unittest.main()
