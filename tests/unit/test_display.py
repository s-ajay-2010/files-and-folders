import os
import subprocess
import time
import unittest
from unittest import mock

from tests.helpers import TempDirTest, has
from fx import dirsize, gitstatus, highlight
from fx.preview import hex_lines, rich_preview


def roles(lines):
    return {role for line in lines for _, role in line}


def text_of(line):
    return "".join(t for t, _ in line)


class HighlightTests(unittest.TestCase):
    CODE = 'def add(a, b):\n    # sum\n    return a + 42  # "x"\n'

    def test_pygments_or_builtin_python(self):
        lines = highlight.render(self.CODE, "x.py", 10)
        self.assertEqual([text_of(l) for l in lines], self.CODE.rstrip("\n").split("\n"))
        self.assertTrue({"syn_keyword", "syn_comment", "syn_number"} <= roles(lines))

    def test_builtin_fallback(self):
        with mock.patch.object(highlight, "_pygments", return_value=None):
            lines = highlight.render(self.CODE, "x.py", 10)
        self.assertEqual([text_of(l) for l in lines], self.CODE.rstrip("\n").split("\n"))
        self.assertTrue({"syn_keyword", "syn_comment", "syn_number", "syn_func"} <= roles(lines))
        with mock.patch.object(highlight, "_pygments", return_value=None):
            c = highlight.render('int x = 1; # define\n', "x.c", 5)
        self.assertNotIn("syn_comment", roles(c))  # '#' isn't a comment in C

    def test_json_pretty(self):
        lines = highlight.render('{"a":[1,2],"b":"x"}', "d.json", 20)
        self.assertEqual(text_of(lines[0]), "{")
        self.assertIn('"a": [', text_of(lines[1]))

    def test_markdown(self):
        md = "# Title\n\nSome **bold** and `code`.\n- item\n- [x] done\n```py\nx = 1\n```\n> quote\n"
        lines = highlight.markdown(md, 30)
        texts = [text_of(l) for l in lines]
        self.assertEqual(texts[0], "TITLE")
        self.assertIn("Some bold and code.", texts)
        self.assertIn("• item", texts)
        self.assertIn("☑ done", texts)
        self.assertIn("  x = 1", texts)
        self.assertIn("│ quote", texts)

    def test_hex_and_rich_preview(self):
        rows = hex_lines(bytes(range(20)), 5)
        self.assertEqual(len(rows), 2)
        self.assertTrue(text_of(rows[0]).startswith("00000000  00 01 02"))
        out = rich_preview(b"\x00\x01binary", 8, "x.bin", 10)
        self.assertIn("binary file", out[0][0])


@unittest.skipUnless(has("git"), "git not installed")
class GitTests(TempDirTest):
    def git(self, *args):
        subprocess.run(["git", "-C", self.tmp, *args], check=True, capture_output=True,
                       env=dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t",
                                GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@t"))

    def test_states(self):
        self.git("init", "-q", "-b", "main")
        self.write("tracked.txt", "1")
        self.write("src/a.py", "1")
        self.write(".gitignore", "build/\n*.log\n")
        self.git("add", ".")
        self.git("commit", "-q", "-m", "init")
        self.write("tracked.txt", "2")           # modified
        self.write("src/new.py", "x")            # untracked inside a folder
        self.write("build/out.o", "x")           # ignored folder
        self.write("debug.log", "x")             # ignored file
        repo = gitstatus.read_status(self.tmp)
        self.assertEqual(repo.branch, "main")
        s = lambda rel, d=False: repo.state_of(self.path(rel), d)
        self.assertEqual(s("tracked.txt"), "modified")
        self.assertEqual(s("src/new.py"), "new")
        self.assertEqual(s("src", True), "new")
        self.assertEqual(s("build", True), "ignored")
        self.assertEqual(s("build/out.o"), "ignored")
        self.assertEqual(s("debug.log"), "ignored")
        self.assertIsNone(s("src/a.py"))

    def test_tracker_background(self):
        self.git("init", "-q")
        self.write("n.txt", "x")
        t = gitstatus.GitTracker()
        self.assertIsNone(t.lookup(self.tmp))  # first call starts the read
        deadline = time.time() + 5
        while t.busy and time.time() < deadline:
            time.sleep(0.02)
        self.assertEqual(t.lookup(self.tmp).state_of(self.path("n.txt"), False), "new")
        self.assertIsNone(gitstatus.GitTracker().lookup("/"))  # not a repository


class SizeTests(TempDirTest):
    def test_counts_files_not_link_targets(self):
        self.write("a/x.bin", os.urandom(5000))
        self.write("a/b/y.bin", os.urandom(12345))
        os.symlink("/usr", self.path("a", "link"))  # not followed
        total = dirsize.folder_size(self.path("a"))
        # files plus the link itself (its target path), like du; the link isn't followed
        self.assertEqual(total, 5000 + 12345 + len("/usr"))

    def test_sizer_thread(self):
        self.write("d/f", b"x" * 100)
        s = dirsize.DirSizer()
        mtime = os.stat(self.path("d")).st_mtime
        s.request([(self.path("d"), mtime)])
        deadline = time.time() + 5
        while s.busy and time.time() < deadline:
            time.sleep(0.01)
        self.assertEqual(s.size(self.path("d"), mtime), 100)
        self.assertIsNone(s.size(self.path("d"), mtime + 1))  # folder changed: unknown again


if __name__ == "__main__":
    unittest.main()
