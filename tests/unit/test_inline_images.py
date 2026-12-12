import base64
import os
import re
import subprocess
import time
import unittest
from unittest import mock

from tests.helpers import TempDirTest, has
from fx import graphics, images, media, termcaps
from fx.config import Config


class EncodingTests(unittest.TestCase):
    def test_png_round_trip(self):
        rgb = b"".join(bytes(p) for p in ((x * 7 % 256, y * 11 % 256, (x + y) % 256) for y in range(5) for x in range(6)))
        png = graphics.png_encode(rgb, 6, 5)
        rows, w, h = images._parse_png(png)
        self.assertEqual((w, h), (6, 5))
        self.assertEqual(images.rows_to_bytes(rows), rgb)

    def test_inline_image_escape(self):
        out = graphics.inline_image(b"abc", 10, 4)
        m = re.fullmatch(rb"\x1b\]1337;File=inline=1;size=3;width=10;height=4;preserveAspectRatio=1:(.*)\x07", out)
        self.assertEqual(base64.standard_b64decode(m.group(1)), b"abc")


class DetectionTests(unittest.TestCase):
    def detect(self, env, reply):
        with mock.patch.dict(os.environ, env, clear=False), \
                mock.patch.object(termcaps, "_query", return_value=reply), \
                mock.patch.object(termcaps.os, "isatty", return_value=True):
            return termcaps.detect()

    def test_vscode_only_with_images_on(self):
        on = self.detect({"TERM_PROGRAM": "vscode", "TMUX": ""}, b"\x1b[?62;4;9;22c")
        off = self.detect({"TERM_PROGRAM": "vscode", "TMUX": ""}, b"\x1b[?62;9;22c")
        self.assertTrue(on.iterm)
        self.assertEqual(on.best, "iterm")
        self.assertFalse(off.iterm)
        self.assertTrue(self.detect({"TERM_PROGRAM": "iTerm.app", "TMUX": ""}, b"").iterm)


class ConfigTests(TempDirTest):
    def test_iterm_accepted(self):
        cfg = Config(self.write("c.ini", "[options]\nimage_renderer = iterm\n"))
        self.assertEqual((cfg.image_renderer, cfg.warnings), ("iterm", []))


@unittest.skipUnless(has("ffmpeg"), "ffmpeg not installed")
class JpegFramesTests(TempDirTest):
    def test_frames_are_whole_jpegs(self):
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=10:duration=1",
                        "-pix_fmt", "yuv420p", self.path("c.mp4")], check=True)
        reader = media.FrameReader(self.path("c.mp4"), 0, 160, 90, 10, max_queue=20, fmt="jpeg")
        deadline = time.time() + 5
        while not reader.done and time.time() < deadline:
            time.sleep(0.05)
        frames = list(reader.frames)
        reader.stop()
        self.assertGreaterEqual(len(frames), 9)
        for _, data in frames:
            self.assertTrue(data.startswith(b"\xff\xd8") and data.endswith(b"\xff\xd9"))
        try:
            from PIL import Image
            import io
            self.assertEqual(Image.open(io.BytesIO(frames[0][1])).size, (160, 90))
        except ImportError:
            pass


if __name__ == "__main__":
    unittest.main()
