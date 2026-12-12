import os
import tarfile
import unittest

from tests.helpers import TempDirTest, has, make_tree, make_zip
from fx import archives, fs


class FsTests(TempDirTest):
    def test_list_hidden_filter_sort(self):
        make_tree(self.tmp)
        entries, error = fs.read_dir(self.tmp)
        self.assertIsNone(error)
        names = [e.name for e in fs.arrange(entries)]
        self.assertEqual(names, ["docs", "src", "README.md"])  # folders first
        names = [e.name for e in fs.arrange(entries, show_hidden=True)]
        self.assertIn(".hidden", names)
        names = [e.name for e in fs.arrange(entries, name_filter="read")]
        self.assertEqual(names, ["README.md"])

    def test_unique_dest(self):
        self.write("a.txt", "x")
        self.assertEqual(fs.unique_dest(self.tmp, "b.txt"), self.path("b.txt"))
        self.assertEqual(fs.unique_dest(self.tmp, "a.txt"), self.path("a (copy).txt"))
        self.write("a (copy).txt", "x")
        self.assertEqual(fs.unique_dest(self.tmp, "a.txt"), self.path("a (copy 2).txt"))

    def test_check_name(self):
        self.assertIsNone(fs.check_name("ok.txt"))
        for bad in ("", ".", "..", "a/b"):
            self.assertIsNotNone(fs.check_name(bad))


class ArchiveTests(TempDirTest):
    def setUp(self):
        super().setUp()
        make_tree(self.path("tree"))

    def check_bundle(self, path):
        a = archives.open_archive(path)
        top = sorted(m.name for m in a.children(""))
        self.assertIn("README.md", top)
        self.assertEqual(a.read("README.md"), b"line1\nline2\n")
        self.assertEqual(sorted(m.name for m in a.children("src")), ["src/main.py", "src/util"])
        self.assertTrue(a.index["src/util"].is_dir)
        return a

    def test_zip_and_tars(self):
        import shutil
        shutil.make_archive(self.path("b"), "zip", self.path("tree"))
        self.check_bundle(self.path("b.zip"))
        for ext, mode in ((".tar.gz", "w:gz"), (".tar.xz", "w:xz"), (".tar", "w")):
            p = self.path("b" + ext)
            with tarfile.open(p, mode) as t:
                for name in os.listdir(self.path("tree")):
                    t.add(self.path("tree", name), arcname=name)
            self.check_bundle(p)

    @unittest.skipUnless(has("7z"), "7z not installed")
    def test_7z(self):
        import subprocess
        subprocess.run(["7z", "a", "-bso0", "-bsp0", self.path("b.7z"), "."], cwd=self.path("tree"), check=True)
        self.check_bundle(self.path("b.7z"))

    def test_traversal_names_cleaned(self):
        p = make_zip(self.path("evil.zip"), {"../../escape.txt": "x", "/abs/p.txt": "y", "ok.txt": "z"})
        a = archives.open_archive(p)
        self.assertEqual(sorted(a.index), ["abs", "abs/p.txt", "escape.txt", "ok.txt"])
        os.mkdir(self.path("out"))
        a.extract("escape.txt", self.path("out", "escape.txt"))
        self.assertFalse(os.path.exists(self.path("escape.txt")))

    def test_extract_folder_and_cache(self):
        import shutil
        shutil.make_archive(self.path("b"), "zip", self.path("tree"))
        a = archives.open_archive(self.path("b.zip"))
        a.extract("src", self.path("x"))
        self.assertTrue(os.path.exists(self.path("x", "util", "helpers.py")))
        cache = archives.MemberCache()
        local = archives.MemberEntry(a, a.index["README.md"], cache).local_path()
        self.assertEqual(open(local).read(), "line1\nline2\n")

    def test_single_gzip(self):
        import gzip
        with gzip.open(self.path("notes.md.gz"), "wb") as f:
            f.write(b"hello")
        a = archives.open_archive(self.path("notes.md.gz"))
        self.assertEqual(a.read("notes.md"), b"hello")

    def test_is_archive(self):
        self.assertTrue(archives.is_archive("x.tar.gz"))
        self.assertTrue(archives.is_archive("x.docx"))
        self.assertFalse(archives.is_archive("x.txt"))


if __name__ == "__main__":
    unittest.main()
