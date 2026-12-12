"""Scrolling previews, rendered/raw toggle and the full-screen reader."""

import unittest

from tests.helpers import TempDirTest
from tests.tui.harness import FX, VIM_CONFIG, needs_pyte

DOC = "# Guide\n\n" + "\n\n".join(f"Paragraph {i} with **bold** text." for i in range(1, 80)) + \
      "\n\n| a | b |\n|---|---|\n| x | y |\n\nThe very end.\n"


@needs_pyte
class ReadingTests(TempDirTest):
    def setUp(self):
        super().setUp()
        self.write("guide.md", DOC)
        self.write("log.txt", "\n".join(f"log line {i:03}" for i in range(1, 400)))

    def fx(self, extra=""):
        return FX(self.tmp, config=VIM_CONFIG + extra, home=self.path(".home"))

    def select(self, fx, name):
        fx.press("/").type(name).press("<enter>")

    def test_markdown_preview_rendered_and_raw(self):
        with self.fx() as fx:
            self.select(fx, "guide")
            fx.expect("GUIDE")                      # rendered heading
            fx.expect("Markdown · rendered (M: raw)")
            self.assertNotIn("**bold**", fx.text())
            fx.press("M")
            fx.expect("# Guide")                    # raw source
            fx.expect("Markdown · raw (M: rendered)")
            self.assertIn("**bold**", fx.text())

    def test_preview_scrolls_with_keys_and_wheel(self):
        with self.fx() as fx:
            self.select(fx, "log")
            fx.expect("log line 001")
            fx.expect("1–")                          # position indicator
            fx.press("]", "]", "]")
            fx.expect("4–")
            self.assertNotIn("log line 001", fx.text())
            fx.press("}")
            self.assertIn("log line 03", fx.text())
            fx.wheel(80, 10, down=False)
            fx.wheel(80, 10, down=False)
            fx.wheel(80, 10, down=False)
            fx.wheel(80, 10, down=False)
            fx.press("[", "[", "[", "[", "[", "{", "{")
            fx.expect("log line 001")
            fx.press("c", "g")                       # another file: scroll starts at the top
            self.select(fx, "log")
            fx.expect("log line 001")

    def test_reader(self):
        with self.fx() as fx:
            self.select(fx, "log")
            fx.press("v")
            fx.expect("log.txt")
            fx.expect("1–")
            fx.press("G")
            fx.expect("log line 399")
            fx.press("g", "/").type("line 250").press("<enter>")
            fx.expect("log line 250")
            fx.press("q")
            fx.expect("Files")

    def test_enter_reads_markdown_and_toggles(self):
        with self.fx() as fx:
            self.select(fx, "guide")
            fx.press("<enter>")
            fx.expect("Markdown rendered")
            fx.expect("GUIDE")
            fx.press("G")
            fx.expect("The very end.")
            fx.expect("│ x │ y │")
            fx.press("r")
            fx.expect("Markdown raw")
            fx.press("g")
            fx.expect("# Guide")
            fx.press("q")
            fx.expect("Files")

    def test_unwrapped_code_scrolls_sideways(self):
        self.write("wide.py", "x = '" + "abcdefghij" * 30 + "END'\n")
        with self.fx() as fx:
            self.select(fx, "wide")
            fx.press("v")
            fx.expect("col 1")
            self.assertNotIn("END", fx.text())
            for _ in range(40):
                fx.press("l", wait=0.02)
            fx.pump(0.3)
            fx.expect("END")
            fx.press("w")                            # wrap: everything visible
            fx.expect("wrap")
            fx.press("q")


if __name__ == "__main__":
    unittest.main()
