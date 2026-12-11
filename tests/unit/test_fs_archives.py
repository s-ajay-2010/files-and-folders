import os
import tarfile
import unittest

from tests.helpers import TempDirTest, has, make_tree, make_zip
from fx import archives, fs


class FsTests(TempDirTest):
    def test_list_hidden_filter_sort(self):
        make_tree(self.tmp)
        names = [e.name for e in fs.list_entries(self.tmp)[0]]
        self.assertEqual(names, ["docs", "src", "README.md"])  # folders first
        names = [e.name for e in fs.list_entries(self.tmp, show_hidden=True)[0]]
        self.assertIn(".hidden", names)
        names = [e.name for e in fs.list_entries(self.tmp, name_filter="read")[0]]
        self.assertEqual(names, ["README.md"])

    def test_unique_dest_and_paste(self):
        a = self.write("a.txt", "x")
        os.mkdir(self.path("out"))
        done, errors, last = fs.paste_paths([a, a], "copy", self.path("out"))
        self.assertEqual((done, errors), (2, []))
        self.assertEqual(sorted(os.listdir(self.path("out"))), ["a (copy).txt", "a.txt"])

    def test_cannot_paste_folder_into_itself(self):
        os.makedirs(self.path("d", "inner"))
        done, errors, _ = fs.paste_paths([self.path("d")], "copy", self.path("d", "inner"))
        self.assertEqual(done, 0)
        self.assertTrue(errors)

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
