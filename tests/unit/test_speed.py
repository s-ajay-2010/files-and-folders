"""The caches and fast paths added for speed must not change results."""

import os
import time
import unittest
from unittest import mock

from tests.helpers import TempDirTest, make_tree
from fx import fs, graphics, highlight, search


class DirCacheTests(TempDirTest):
    def setUp(self):
        super().setUp()
        make_tree(self.tmp)

    def names(self, entries):
        return sorted(e.name for e in entries)

    def test_reuses_until_folder_changes(self):
        cache = fs.DirCache()
        first, _ = cache.get(self.tmp)
        again, _ = cache.get(self.tmp)
        self.assertIs(first, again)                      # same listing object: no re-read
        time.sleep(0.01)
        self.write("added.txt", "x")                     # adding a file changes the folder
        third, _ = cache.get(self.tmp)
        self.assertIn("added.txt", self.names(third))
        os.remove(self.path("added.txt"))
        self.assertNotIn("added.txt", self.names(cache.get(self.tmp)[0]))

    def test_fresh_and_expiry(self):
        cache = fs.DirCache(max_age=10)
        first, _ = cache.get(self.tmp)
        self.assertIsNot(first, cache.get(self.tmp, fresh=True)[0])
        cache = fs.DirCache(max_age=0)                   # expired straight away
        first, _ = cache.get(self.tmp)
        self.assertIsNot(first, cache.get(self.tmp)[0])

    def test_size_change_seen_after_fresh(self):
        cache = fs.DirCache()
        p = self.write("grow.txt", "a")
        cache.get(self.tmp)
        with open(p, "a") as f:
            f.write("more")                              # folder mtime doesn't change
        size = {e.name: e.size for e in cache.get(self.tmp, fresh=True)[0]}["grow.txt"]
        self.assertEqual(size, 5)

    def test_missing_folder(self):
        entries, error = fs.DirCache().get(self.path("nope"))
        self.assertEqual(entries, [])
        self.assertIn("Cannot read", error)

    def test_capacity(self):
        cache = fs.DirCache(capacity=2)
        for d in ("src", "docs", "src/util"):
            cache.get(self.path(d))
        self.assertEqual(len(cache.entries), 2)


class ArrangeTests(TempDirTest):
    def test_same_order_as_simple_sort(self):
        for i, name in enumerate(["b.txt", "A.txt", "c.txt", ".hid", "Zed"]):
            p = self.write(name, "x" * (5 - i))
            os.utime(p, (1000 + i, 1000 + i))
        os.mkdir(self.path("dir"))
        entries, _ = fs.read_dir(self.tmp)
        names = lambda es: [e.name for e in es]
        self.assertEqual(names(fs.arrange(entries)), ["dir", "A.txt", "b.txt", "c.txt", "Zed"])
        self.assertEqual(names(fs.arrange(entries, sort_mode="size"))[1:], ["Zed", "c.txt", "A.txt", "b.txt"])
        self.assertEqual(names(fs.arrange(entries, sort_mode="modified", reverse=True))[1:],
                         ["Zed", "c.txt", "A.txt", "b.txt"])
        self.assertEqual(names(fs.arrange(entries, name_filter="TXT")), ["A.txt", "b.txt", "c.txt"])
        self.assertIn(".hid", names(fs.arrange(entries, show_hidden=True)))

    def test_symlinks(self):
        self.write("target.txt", "x")
        os.symlink("target.txt", self.path("good"))
        os.symlink("missing", self.path("bad"))
        by = {e.name: e for e in fs.read_dir(self.tmp)[0]}
        self.assertTrue(by["good"].is_link and not by["good"].broken)
        self.assertTrue(by["bad"].is_link and by["bad"].broken)
        self.assertEqual(fs.Entry(self.tmp, "good").size, 1)


class LexerCacheTests(unittest.TestCase):
    def test_lookup_once_per_type(self):
        try:
            import pygments.lexers
        except ImportError:
            self.skipTest("Pygments not installed")
        highlight._LEXERS.clear()
        with mock.patch.object(pygments.lexers, "get_lexer_for_filename",
                               wraps=pygments.lexers.get_lexer_for_filename) as lookup:
            a = highlight.render("x = 1\n", "a.py", 5)
            b = highlight.render("y = 2\n", "b.py", 5)
            highlight.render("all:\n\techo\n", "Makefile", 5)
        self.assertEqual(lookup.call_count, 2)  # .py once, Makefile once
        self.assertEqual([[r for _, r in line] for line in a], [[r for _, r in line] for line in b])


class LazyEntryTests(TempDirTest):
    def test_lazy_fields_match_lstat(self):
        self.write("a.txt", "hello")
        os.mkdir(self.path("sub"))
        os.symlink("a.txt", self.path("link"))
        os.symlink("missing", self.path("dangling"))
        os.symlink("sub", self.path("dirlink"))
        entries = {e.name: e for e in fs.read_dir(self.tmp)[0]}
        for name in ("a.txt", "sub"):
            st = os.lstat(self.path(name))
            e = entries[name]
            self.assertEqual((e.size, e.mtime, e.mode, e.broken), (st.st_size, st.st_mtime, st.st_mode, False))
        self.assertTrue(entries["sub"].is_dir)
        self.assertFalse(entries["a.txt"].is_dir)
        self.assertTrue(entries["link"].is_link)
        self.assertEqual(entries["link"].size, 5)            # a link reports what it points to
        self.assertTrue(entries["dangling"].broken)
        self.assertTrue(entries["dirlink"].is_dir and entries["dirlink"].is_link)

    def test_file_removed_after_listing(self):
        self.write("gone.txt", "x")
        e = next(e for e in fs.read_dir(self.tmp)[0] if e.name == "gone.txt")
        os.remove(self.path("gone.txt"))
        self.assertEqual((e.size, e.mtime, e.broken), (0, 0, True))

    def test_size_can_be_set(self):  # folder sizes, once measured
        os.mkdir(self.path("d"))
        e = fs.read_dir(self.tmp)[0][0]
        e.size = 1234
        self.assertEqual(e.size, 1234)


class FastPathsMatchTests(unittest.TestCase):
    def test_quadrants_numpy_matches_python(self):
        try:
            import numpy  # noqa: F401
        except ImportError:
            self.skipTest("numpy not installed")
        import random
        rnd = random.Random(5)
        for w, h in ((8, 6), (33, 17), (64, 40)):
            rgb = bytes(rnd.randrange(0, 256, 16) for _ in range(w * h * 3))  # coarse: many ties
            self.assertEqual(graphics._quadrant_lines_np(rgb, w, h), graphics._quadrant_lines_py(rgb, w, h))

    def test_rank_matches_score(self):
        import random
        rnd = random.Random(7)
        parts = ["src", "lib", "Docs", "my-file", "a_b", "x.y", "ZZ", "readme.md", "e", "usr", "bin"]
        paths = ["/".join(rnd.choice(parts) for _ in range(rnd.randrange(1, 5))) for _ in range(3000)]
        for q in ("e", "src", "Rd", "a-b", "usr/bin", "zz.", "q]^"):
            expect = [(search.score(q, p), p) for p in paths if search.pattern(q).search(p)]
            expect = [(sc, p) for sc, p in expect if sc is not None]
            expect.sort(key=lambda sp: -sp[0])
            self.assertEqual(search.rank(q, paths, limit=10 ** 9)[0], expect, q)


if __name__ == "__main__":
    unittest.main()
