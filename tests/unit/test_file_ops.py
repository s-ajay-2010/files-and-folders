import os
import time
import unittest

from tests.helpers import TempDirTest, make_tree
from fx import archives, jobs, trash
from fx.undo import UndoStack


def run(job, timeout=10):
    jobs.JobManager().start(job)
    end = time.time() + timeout
    while job.active and time.time() < end:
        time.sleep(0.02)
    return job


class TrashTests(TempDirTest):
    def setUp(self):
        super().setUp()
        os.environ["XDG_DATA_HOME"] = self.path("data")
        self.addCleanup(os.environ.pop, "XDG_DATA_HOME", None)

    def test_trash_and_restore(self):
        p = self.write("a.txt", "hi")
        item = trash.trash(p)
        self.assertFalse(os.path.exists(p))
        self.assertTrue(item.trashed.startswith(self.path("data", "Trash", "files")))
        self.assertIn("Path=", open(item.info).read())
        trash.restore(item)
        self.assertEqual(open(p).read(), "hi")
        self.assertFalse(os.path.exists(item.info))

    def test_same_name_twice(self):
        a = trash.trash(self.write("a.txt", "1"))
        b = trash.trash(self.write("a.txt", "2"))
        self.assertNotEqual(a.trashed, b.trashed)

    def test_restore_refuses_to_overwrite(self):
        item = trash.trash(self.write("a.txt", "1"))
        self.write("a.txt", "new")
        with self.assertRaises(trash.TrashError):
            trash.restore(item)


class UndoTests(unittest.TestCase):
    def test_order(self):
        log, u = [], UndoStack()
        u.push("one", lambda: log.append(1))
        u.push("two", lambda: log.append(2))
        self.assertEqual(u.undo(), "two")
        self.assertEqual(log, [2])
        self.assertTrue(u)


class JobTests(TempDirTest):
    def setUp(self):
        super().setUp()
        make_tree(self.path("src"))
        os.mkdir(self.path("out"))

    def test_copy_tree(self):
        job = run(jobs.copy_job([self.path("src")], self.path("out")))
        self.assertEqual(job.state, "done", job.errors)
        self.assertTrue(os.path.exists(self.path("out", "src", "src", "util", "helpers.py")))
        self.assertEqual(job.percent, 100)

    def test_move_and_into_itself(self):
        job = run(jobs.copy_job([self.path("src", "docs")], self.path("out"), move=True))
        self.assertEqual(job.moved, [(self.path("src", "docs"), self.path("out", "docs"))])
        job = run(jobs.copy_job([self.path("src")], self.path("src", "src")))
        self.assertTrue(job.errors)

    def test_cancel_removes_partial(self):
        self.write("big.bin", os.urandom(8 * 1024 * 1024))
        job = jobs.copy_job([self.path("big.bin")], self.path("out"))
        job.cancel()
        run(job)
        self.assertEqual(job.state, "cancelled")
        self.assertFalse(os.path.exists(self.path("out", "big.bin")))

    def test_compress_then_extract(self):
        for ext in (".zip", ".tar.gz"):
            dest = self.path("pack" + ext)
            job = run(jobs.compress_job([self.path("src")], dest))
            self.assertEqual(job.state, "done", job.errors)
            a = archives.open_archive(dest)
            self.assertIn("src/README.md", a.index)
            entry = archives.MemberEntry(a, a.index["src"], archives.MemberCache())
            out = self.path("out" + ext.replace(".", "_"))
            os.mkdir(out)
            job = run(jobs.extract_job([entry], out))
            self.assertEqual(job.state, "done", job.errors)
            self.assertEqual(open(os.path.join(out, "src", "README.md")).read(), "line1\nline2\n")



class BulkRenameTests(TempDirTest):
    def setUp(self):
        super().setUp()
        for n in ("a.txt", "b.txt", "c.txt"):
            self.write(n, n)

    def test_swap(self):
        from fx import bulkrename as B
        pairs = B.plan(self.tmp, ["a.txt", "b.txt"], ["b.txt", "a.txt"])
        B.apply(self.tmp, pairs)
        self.assertEqual(open(self.path("a.txt")).read(), "b.txt")
        self.assertEqual(open(self.path("b.txt")).read(), "a.txt")

    def test_rejects_bad_plans(self):
        from fx import bulkrename as B
        with self.assertRaises(B.BulkRenameError):
            B.plan(self.tmp, ["a.txt", "b.txt"], ["x.txt"])            # line count
        with self.assertRaises(B.BulkRenameError):
            B.plan(self.tmp, ["a.txt", "b.txt"], ["x.txt", "x.txt"])   # duplicate
        with self.assertRaises(B.BulkRenameError):
            B.plan(self.tmp, ["a.txt"], ["c.txt"])                     # collides with c.txt
        with self.assertRaises(B.BulkRenameError):
            B.plan(self.tmp, ["a.txt"], ["sub/x"])                     # bad name
        self.assertEqual(B.parse("a\nb\n\n"), ["a", "b"])

    def test_failure_rolls_back(self):
        from fx import bulkrename as B
        os.chmod(self.tmp, 0o500)  # read-only folder: first rename fails
        self.addCleanup(os.chmod, self.tmp, 0o700)
        if os.access(self.path("a.txt"), os.W_OK) and os.getuid() == 0:
            self.skipTest("root ignores permissions")
        with self.assertRaises(B.BulkRenameError):
            B.apply(self.tmp, [("a.txt", "z.txt")])
        os.chmod(self.tmp, 0o700)
        self.assertTrue(os.path.exists(self.path("a.txt")))


if __name__ == "__main__":
    unittest.main()
