"""Pictures, PDFs and video: decoders and encoders that don't need a terminal."""

import base64
import os
import re
import unittest
import zlib

from tests.helpers import TempDirTest, has, make_png, simple_pdf
from fx import graphics, images, media, pdf


class ImageTests(TempDirTest):
    def test_builtin_png_decoder(self):
        p = make_png(self.path("a.png"), 8, 6, (200, 30, 40))
        rgb, w, h, orig, fmt = images._decode_builtin(p, images.Target(8, 6))
        self.assertEqual((w, h, orig, fmt), (8, 6, (8, 6), "PNG"))
        self.assertEqual(tuple(rgb[:3]), (200, 30, 40))

    def test_target_shapes(self):
        self.assertEqual(images.Target(100, 50).size(200, 100), (100, 50))
        self.assertEqual(images.Target(100, 100, px_aspect=2).size(100, 100), (100, 50))
        self.assertEqual(images.Target(100, 100, enlarge="integer").size(10, 10), (100, 100))
        self.assertEqual(images.Target(100, 100, enlarge="integer").size(40, 40), (80, 80))

    def test_rgb_to_256_keeps_hue(self):
        self.assertEqual(images.rgb_to_256(255, 0, 0), 196)
        self.assertEqual(images.rgb_to_256(0, 0, 0), 16)
        dark_purple = images.rgb_to_256(60, 20, 90)
        self.assertLess(dark_purple, 232)  # a colour, not a grey

    def test_limit_pairs(self):
        cells = [[(i, j) for i in range(20)] for j in range(20)]
        limited = images.limit_pairs(cells, 50, 256)
        self.assertLessEqual(len({c for row in limited for c in row}), 50)


class EncoderTests(unittest.TestCase):
    def test_sixel_round_trip_size(self):
        rgb = bytes([255, 0, 0] * 12 * 7)
        data = graphics.sixel_encode(rgb, 12, 7)
        self.assertTrue(data.startswith(b"\x1bP0;1;0q\"1;1;12;7"))
        self.assertTrue(data.endswith(b"\x1b\\"))
        self.assertEqual(data.count(b"-"), 2)  # two 6-pixel bands

    def test_kitty_payload(self):
        rgb = bytes(range(48))
        k = graphics.KittyImage(4, 4, base64.standard_b64encode(zlib.compress(rgb)))
        out = k.transmit(7)
        self.assertIn(b"a=t,f=24,o=z,s=4,v=4,i=7", out)
        b64 = b"".join(re.findall(rb";([A-Za-z0-9+/=]*)\x1b\\", out))
        self.assertEqual(zlib.decompress(base64.standard_b64decode(b64)), rgb)

    def test_quadrants_and_halfblocks(self):
        rgb = bytes([255, 255, 255, 0, 0, 0] * 2)  # 2x2: white black / white black
        line = graphics.quadrant_lines(rgb, 2, 2)[0].decode()
        self.assertIn("▌", line)
        line = graphics.halfblock_lines(bytes([255, 0, 0] + [0, 0, 255]), 1, 2)[0]
        self.assertIn(b"38;2;255;0;0;48;2;0;0;255m", line)


class PdfTests(TempDirTest):
    def test_builtin_parser(self):
        p = simple_pdf(self.path("s.pdf"), "Hello there", "My Title")
        doc = pdf.BuiltinPDF(p)
        self.assertEqual(doc.page_count(), 1)
        self.assertEqual(doc.meta("Title"), "My Title")
        self.assertIn("Hello there", " ".join(doc.page_texts()))

    @unittest.skipUnless(has("pdftotext"), "poppler not installed")
    def test_poppler_text(self):
        p = simple_pdf(self.path("s.pdf"), "Poppler reads this")
        text, via = pdf.text(p)
        self.assertIn("Poppler reads this", text)
        self.assertEqual(via, "Poppler")


@unittest.skipUnless(has("ffmpeg") and has("ffprobe"), "ffmpeg not installed")
class MediaTests(TempDirTest):
    def setUp(self):
        super().setUp()
        import subprocess
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=160x90:rate=10:duration=2",
                        "-pix_fmt", "yuv420p", self.path("clip.mp4")], check=True)

    def test_probe_thumbnail_reader(self):
        info = media.probe(self.path("clip.mp4"))
        self.assertEqual((info.width, info.height), (160, 90))
        self.assertTrue(os.path.exists(media.thumbnail(self.path("clip.mp4"), info, 100)))
        reader = media.FrameReader(self.path("clip.mp4"), 0, 32, 18, 10)
        try:
            import time
            deadline = time.time() + 5
            frame = None
            while frame is None and time.time() < deadline:
                frame = reader.take(10)
                time.sleep(0.05)
            self.assertIsNotNone(frame)
            self.assertEqual(len(frame[1]), 32 * 18 * 3)
        finally:
            reader.stop()
        self.assertIsNotNone(reader.proc.poll())

    def test_bad_file(self):
        self.write("bad.mkv", "nope")
        with self.assertRaises(media.MediaError):
            media.probe(self.path("bad.mkv"))


if __name__ == "__main__":
    unittest.main()
