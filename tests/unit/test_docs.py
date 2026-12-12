import os
import subprocess
import sys
import unittest

from tests.helpers import ROOT
from fx.keys import ACTIONS


class ManPageTests(unittest.TestCase):
    def test_man_page_is_current(self):
        sys.path.insert(0, os.path.join(ROOT, "tools"))
        import gen_manpage
        with open(os.path.join(ROOT, "docs", "fx.1")) as f:
            self.assertEqual(f.read(), gen_manpage.render(),
                             "docs/fx.1 is out of date: run tools/gen_manpage.py")

    def test_every_action_documented(self):
        with open(os.path.join(ROOT, "docs", "fx.1")) as f:
            page = f.read()
        for _, desc, _ in ACTIONS:
            self.assertIn(desc.replace("-", "\\-"), page)

    def test_dump_config_runs(self):
        out = subprocess.run([sys.executable, os.path.join(ROOT, "bin", "fx"), "--dump-config"],
                             capture_output=True, text=True, check=True).stdout
        for option in ("trash", "mouse", "highlight", "git_status", "image_renderer", "pdf_preview"):
            self.assertIn(f"{option} =", out)


if __name__ == "__main__":
    unittest.main()
