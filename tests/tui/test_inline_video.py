"""Inline-image playback and pictures, and text-mode frames that send only changes."""

import base64
import re
import subprocess
import unittest

from tests.helpers import TempDirTest, has, make_png
from tests.tui.harness import FX, needs_pyte, no_sound_path

FRAME = re.compile(rb"\x1b\]1337;File=inline=1;size=(\d+);width=(\d+);height=(\d+);preserveAspectRatio=1:"
                   rb"([A-Za-z0-9+/=]+)\x07")


@needs_pyte
class InlineTests(TempDirTest):
    def fx(self, renderer):
        # VIM_CONFIG turns picture previews off; these tests need them
        return FX(self.tmp, config=f"[options]\nkeymap = vim\nimage_renderer = {renderer}\n", home=self.path(".home"),
                  env={"PATH": no_sound_path()})

    @unittest.skipUnless(has("ffmpeg") and has("ffprobe"), "ffmpeg not installed")
    def test_video_frames_are_jpegs(self):
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=4",
                        "-pix_fmt", "yuv420p", self.path("clip.mp4")], check=True)
        with self.fx("iterm") as fx:
            fx.press("/").type("clip").press("<enter>")
            fx.pump(1.0)
            fx.raw = b""
            fx.press("<enter>")
            fx.pump(1.5)
            frames = FRAME.findall(fx.raw)
            self.assertGreater(len(frames), 5)
            size, cols, rows, data = frames[-1]
            jpeg = base64.standard_b64decode(data)
            self.assertTrue(jpeg.startswith(b"\xff\xd8") and jpeg.endswith(b"\xff\xd9"))
            self.assertEqual(int(size), len(jpeg))
            self.assertAlmostEqual(int(cols) * 8 / (int(rows) * 16), 16 / 9, delta=0.1)  # video's shape
            fx.press("q")

    def test_picture_preview_is_png(self):
        make_png(self.path("pic.png"), 40, 20)
        with self.fx("iterm") as fx:
            fx.press("/").type("pic").press("<enter>")
            fx.pump(1.0)
            frames = FRAME.findall(fx.raw)
            self.assertTrue(frames)
            self.assertTrue(base64.standard_b64decode(frames[-1][3]).startswith(b"\x89PNG"))

    @unittest.skipUnless(has("ffmpeg") and has("ffprobe"), "ffmpeg not installed")
    def test_text_mode_sends_only_changes(self):
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "color=c=teal:size=320x180:rate=30:duration=4",
                        "-pix_fmt", "yuv420p", self.path("still.mp4")], check=True)
        with self.fx("truecolor") as fx:
            fx.press("/").type("still").press("<enter>")
            fx.pump(1.0)
            fx.press("<enter>")
            fx.pump(1.0)                       # first frame drawn
            fx.raw = b""
            fx.pump(1.0)                       # ~30 identical frames
            self.assertLessEqual(fx.raw.count(b"\x1b[38;2;"), 2)  # nothing re-sent
            fx.press("q")


if __name__ == "__main__":
    unittest.main()
