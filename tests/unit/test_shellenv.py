import os
import unittest

from tests.helpers import TempDirTest
from fx import fishenv as F
from fx import icons, media
from fx.themes import BUILTIN_THEMES, CAELESTIA_THEME, ROLES, StyleSpec

FISH_VARS = (
    "# This file contains fish universal variable definitions.\n"
    "SETUVAR fish_color_command:brblue\\x1e\\x2d\\x2dbold\n"
    "SETUVAR fish_color_quote:ffaa00\n"
    "SETUVAR fish_color_comment:555\\x1e\\x2d\\x2ditalics\n"
    "SETUVAR fish_pager_color_selected_background:\\x2d\\x2dbackground\\x3dbrblack\n"
    "SETUVAR fish_key_bindings:fish_vi_key_bindings\n"
    "SETUVAR --export EDITOR:nvim\n")


class FishTests(TempDirTest):
    def test_universal_vars(self):
        p = self.write("fish_variables", FISH_VARS)
        v = F.universal_vars(p)
        self.assertEqual(v["fish_color_command"], ["brblue", "--bold"])
        self.assertEqual(v["fish_pager_color_selected_background"], ["--background=brblack"])
        self.assertEqual(v["EDITOR"], ["nvim"])
        env = F.ShellEnv(fish_vars=v, config_text="", environ={})
        self.assertTrue(env.vi_mode())
        self.assertEqual(set(env.colours()), {"fish_color_command", "fish_color_quote", "fish_color_comment",
                                              "fish_pager_color_selected_background"})

    def test_config_detection(self):
        env = F.ShellEnv(fish_vars={}, environ={},
                         config_text="if status is-interactive\n  alias ls='eza --icons -1'\n  # fish_vi_key_bindings\nend\n")
        self.assertTrue(env.uses_icons())
        self.assertFalse(env.vi_mode())  # commented out
        self.assertFalse(F.ShellEnv(fish_vars={}, config_text="alias ls='eza -1'", environ={}).uses_icons())
        self.assertTrue(F.ShellEnv(fish_vars={}, config_text="fish_hybrid_key_bindings", environ={}).vi_mode())

    def test_fish_styles_and_theme(self):
        self.assertEqual(F.fish_style(["brblue", "--bold"]), "bold bright-blue")
        self.assertEqual(F.fish_style(["ffaa00", "--background=222"]), "214 on 235")
        self.assertEqual(F.fish_style(["-r"]), "reverse")
        self.assertEqual(F.fish_style(["purple", "-u"]), "underline magenta")
        self.assertIsNone(F.fish_style(["--weird"]))
        colours = {"fish_color_command": ["green"], "fish_color_comment": ["red"],
                   "fish_pager_color_selected_background": ["brblack"]}
        theme = F.fish_theme(colours, BUILTIN_THEMES["default"])
        self.assertEqual(theme["exec"], "green")
        self.assertEqual(theme["syn_comment"], "red")
        self.assertEqual(theme["cursor"], "reverse")  # a colour with no background stays visible
        for spec in theme.values():
            StyleSpec.parse(spec)

    def test_ls_colors(self):
        c = F.parse_ls_colors("di=01;34:ln=01;36:or=40;31;01:ex=01;32:*.gz=01;31:*.tar.gz=01;35:"
                              "*.mp3=38;5;208:*.jpg=38;2;255;128;0:fi=0")
        self.assertEqual(c["di"], "bold blue")
        self.assertEqual(c["*.mp3"], "208")
        self.assertNotIn("fi", c)  # resets don't count

        class E:
            def __init__(self, name, is_dir=False, is_link=False, broken=False, is_exec=False):
                self.name, self.is_dir, self.is_link, self.broken, self.is_exec = name, is_dir, is_link, broken, is_exec
        self.assertEqual(F.ls_colour_for(c, E("a.tar.gz")), "bold magenta")  # longest suffix wins
        self.assertEqual(F.ls_colour_for(c, E("x.GZ")), "bold red")
        self.assertEqual(F.ls_colour_for(c, E("d", is_dir=True)), "bold blue")
        self.assertEqual(F.ls_colour_for(c, E("l", is_link=True, broken=True)), "bold red on black")
        self.assertEqual(F.ls_colour_for(c, E("run", is_exec=True)), "bold green")
        self.assertIsNone(F.ls_colour_for(c, E("plain.txt")))

    def test_caelestia_detection(self):
        os.makedirs(self.path("state", "caelestia"))
        env = F.ShellEnv(fish_vars={}, config_text="", environ={"XDG_STATE_HOME": self.path("state")})
        self.assertFalse(env.has_caelestia)
        self.write("state/caelestia/scheme.json", "{}")
        self.assertTrue(env.has_caelestia)


class ThemeAndIconTests(unittest.TestCase):
    def test_caelestia_theme_complete(self):
        self.assertEqual(set(CAELESTIA_THEME), set(ROLES))
        for spec in CAELESTIA_THEME.values():
            StyleSpec.parse(spec)

    def test_icons(self):
        class E:
            def __init__(self, name, is_dir=False):
                self.name, self.is_dir, self.is_link, self.is_exec = name, is_dir, False, False
        self.assertEqual(icons.icon_for(E("src", True)), icons.FOLDERS["src"])
        self.assertEqual(icons.icon_for(E("other", True)), icons.FOLDER)
        self.assertEqual(icons.icon_for(E("app.ts")), icons.EXTENSIONS["ts"])
        self.assertNotEqual(icons.EXTENSIONS["ts"], icons.EXTENSIONS["mp4"])  # TypeScript, not video
        self.assertEqual(icons.icon_for(E("x.tar.gz")), icons.EXTENSIONS["zip"])
        self.assertEqual(icons.icon_for(E("noext")), icons.FILE)
        self.assertFalse(media.is_video("app.ts"))
        glyphs = [icons.FOLDER, icons.FILE, icons.LINK, icons.EXEC]
        glyphs += [*icons.FOLDERS.values(), *icons.NAMES.values(), *icons.EXTENSIONS.values()]
        for glyph in glyphs:
            self.assertEqual(len(glyph), 1)


if __name__ == "__main__":
    unittest.main()
