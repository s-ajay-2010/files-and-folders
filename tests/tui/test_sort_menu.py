"""The sort menu (S, or a click on the status bar's sort label) and the default sort."""

import os
import unittest

from tests.helpers import TempDirTest
from tests.tui.harness import FX, VIM_CONFIG, needs_pyte
from fx.fs import SORT_CHOICES


@needs_pyte
class SortMenuTests(TempDirTest):
    def setUp(self):
        super().setUp()
        # names, sizes and dates in three different orders
        for name, size, age in (("apple.txt", 300, 30), ("banana.md", 100, 10), ("cherry.py", 200, 20)):
            self.write(name, b"x" * size)
            t = 1_700_000_000 - age * 86400
            os.utime(self.path(name), (t, t))

    def fx(self, extra=""):
        return FX(self.tmp, config=VIM_CONFIG + extra, home=self.path(".home"))

    def order(self, fx):
        """The three files, in the order the list shows them."""
        found = []
        for line in fx.lines()[1:-2]:
            for n in ("apple.txt", "banana.md", "cherry.py"):
                if n in line[:60] and n not in found:
                    found.append(n)
        return found

    def pick(self, fx, label):
        """Open the menu and choose label (the menu opens on the current order, marked ●)."""
        labels = [l for _, _, l in SORT_CHOICES] + ["Make the current order the default"]
        fx.press("S")
        fx.expect("sort by")
        current = next(l[l.index("●") + 2:] for l in fx.lines() if "●" in l)
        here = next(i for i, l in enumerate(labels) if current.startswith(l))
        target = labels.index(label)
        for _ in range(abs(target - here)):
            fx.press("j" if target > here else "k", wait=0.1)
        fx.press("<enter>")

    def test_menu_sorts_by_date_and_size(self):
        with self.fx() as fx:
            fx.expect("apple.txt")
            self.assertEqual(self.order(fx), ["apple.txt", "banana.md", "cherry.py"])
            self.pick(fx, "Date modified (newest first)")
            fx.expect("Sorted by Date modified (newest first)")
            self.assertEqual(self.order(fx), ["banana.md", "cherry.py", "apple.txt"])
            self.pick(fx, "Size (largest first)")
            fx.expect("Sorted by Size (largest first)")
            self.assertEqual(self.order(fx), ["apple.txt", "cherry.py", "banana.md"])
            self.pick(fx, "Type (by extension)")
            fx.expect("Sorted by Type")
            self.assertEqual(self.order(fx), ["banana.md", "cherry.py", "apple.txt"])  # md, py, txt

    def test_escape_leaves_the_order_alone(self):
        with self.fx() as fx:
            fx.expect("apple.txt")
            fx.press("S")
            fx.expect("sort by")
            fx.press("j", "j", "<esc>")
            self.assertEqual(self.order(fx), ["apple.txt", "banana.md", "cherry.py"])
            self.assertTrue(fx.alive())

    def test_click_on_the_sort_label_opens_the_menu(self):
        with self.fx() as fx:
            fx.expect("sort:name")
            y = next(i for i, l in enumerate(fx.lines()) if "sort:name" in l)
            fx.click(fx.lines()[y].index("sort:name") + 2, y)
            fx.expect("Date modified (newest first)")

    def test_make_default_is_saved_and_used_next_time(self):
        with self.fx() as fx:
            fx.expect("apple.txt")
            self.pick(fx, "Size (largest first)")
            fx.expect("Sorted by")
            self.pick(fx, "Make the current order the default")
            fx.expect("Default sort: Size (largest first)")
            text = fx.config_text()
        self.assertIn("sort = size", text)
        self.assertIn("sort_reverse = yes", text)
        with FX(self.tmp, home=self.path(".home")) as fx:
            fx.expect("cherry.py")
            self.assertEqual(self.order(fx), ["apple.txt", "cherry.py", "banana.md"])


if __name__ == "__main__":
    unittest.main()
