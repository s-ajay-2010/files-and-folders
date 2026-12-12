"""The fast sixel encoder used for video: it must decode back to exactly the
pixels it was given."""

import os
import re
import random
import shutil
import subprocess
import tempfile
import unittest

from fx import graphics, media

try:
    import numpy  # noqa: F401
    HAVE_NUMPY = True
except ImportError:
    HAVE_NUMPY = False


def decode_sixel(data, w, h):
    """A small sixel decoder: returns (pixels as a list of colour numbers,
    None where nothing was drawn; colour number -> (r, g, b) in percent)."""
    assert data.startswith(b"\x1bP") and data.endswith(b"\x1b\\")
    body = data[2:-2]
    body = body[body.index(b"q") + 1:]
    m = re.match(rb'"1;1;(\d+);(\d+)', body)
    assert m and (int(m[1]), int(m[2])) == (w, h), m
    body = body[m.end():]
    pixels = [None] * (w * h)
    colours = {}
    colour, x, band, i = 0, 0, 0, 0
    while i < len(body):
        c = body[i]
        if c == 0x23:  # '#'
            m = re.match(rb"#(\d+)(?:;2;(\d+);(\d+);(\d+))?", body[i:])
            colour = int(m[1])
            if m[2] is not None:
                colours[colour] = (int(m[2]), int(m[3]), int(m[4]))
            i += m.end()
            continue
        if c == 0x24:  # '$'
            x = 0
        elif c == 0x2D:  # '-'
            x, band = 0, band + 1
        elif c == 0x21:  # '!'
            m = re.match(rb"!(\d+)([\x3f-\x7e])", body[i:])
            count, ch = int(m[1]), m[2][0]
            for _ in range(count):
                _put(pixels, w, h, x, band, ch - 63, colour)
                x += 1
            i += m.end()
            continue
        elif 63 <= c <= 126:
            _put(pixels, w, h, x, band, c - 63, colour)
            x += 1
        else:
            raise AssertionError(f"unexpected byte {c!r} at {i}")
        i += 1
    return pixels, colours


def _put(pixels, w, h, x, band, bits, colour):
    assert x < w, "column past the image width"
    for r in range(6):
        if bits >> r & 1:
            y = band * 6 + r
            assert y < h, "row past the image height"
            pixels[y * w + x] = colour


@unittest.skipUnless(HAVE_NUMPY, "numpy not installed")
class SixelIndexedTests(unittest.TestCase):
    def check(self, w, h, ncolours, seed):
        rnd = random.Random(seed)
        # blocks of colour with noise: long runs and short ones, like a dithered frame
        indices = bytearray()
        for y in range(h):
            for x in range(w):
                if rnd.random() < 0.3:
                    indices.append(rnd.randrange(ncolours))
                else:
                    indices.append((x // 17 + y // 11) % ncolours)
        palette = [(rnd.randrange(256), rnd.randrange(256), rnd.randrange(256)) for _ in range(256)]
        data = graphics.sixel_indexed(bytes(indices), palette, w, h)
        pixels, colours = decode_sixel(data, w, h)
        self.assertEqual(pixels, list(indices))
        for c in set(indices):
            self.assertEqual(colours[c], tuple(v * 100 // 255 for v in palette[c]))

    def test_round_trip(self):
        self.check(64, 36, 16, 1)

    def test_odd_sizes_and_many_colours(self):
        self.check(37, 23, 200, 2)   # height not a multiple of 6

    def test_one_colour(self):
        w, h = 30, 12
        data = graphics.sixel_indexed(bytes(w * h), [(255, 0, 0)] * 256, w, h)
        pixels, colours = decode_sixel(data, w, h)
        self.assertEqual(pixels, [0] * (w * h))
        self.assertEqual(colours, {0: (100, 0, 0)})

    def test_long_runs_use_repeat(self):
        w, h = 500, 6
        data = graphics.sixel_indexed(bytes(w * h), [(0, 0, 0)] * 256, w, h)
        self.assertIn(b"!500~", data)


@unittest.skipUnless(HAVE_NUMPY and shutil.which("ffmpeg"), "needs numpy and ffmpeg")
class SixelVideoTests(unittest.TestCase):
    def test_frames_from_ffmpeg(self):
        with tempfile.TemporaryDirectory() as tmp:
            clip = os.path.join(tmp, "clip.mp4")
            subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                            "testsrc=size=160x90:rate=10:duration=1", "-pix_fmt", "yuv420p", clip],
                           check=True)
            pool = media.SixelPool(workers=1)
            try:
                reader = media.FrameReader(clip, 0, 96, 54, 10, fmt="sixel", pool=pool)
                got = []
                with reader.cond:
                    while not (reader.done and not reader.frames) and len(got) < 3:
                        while reader.frames:
                            got.append(reader.frames.popleft())
                        reader.cond.notify_all()
                        reader.cond.wait(0.5)
                reader.stop()
            finally:
                pool.close()
            self.assertGreaterEqual(len(got), 3)
            for when, data in got:
                pixels, _ = decode_sixel(data, 96, 54)
                self.assertNotIn(None, pixels)


@unittest.skipUnless(shutil.which("ffmpeg") and shutil.which("ffprobe"), "needs ffmpeg")
class ProbeAndThumbnailTests(unittest.TestCase):
    def make_clip(self, tmp, name="clip.mp4", size="64x36"):
        clip = os.path.join(tmp, name)
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i",
                        f"testsrc=size={size}:rate=10:duration=1", "-pix_fmt", "yuv420p", clip],
                       check=True)
        return clip

    def test_probe_is_cached_until_the_file_changes(self):
        with tempfile.TemporaryDirectory() as tmp:
            clip = self.make_clip(tmp)
            first = media.probe(clip)
            self.assertIs(media.probe(clip), first)
            self.make_clip(tmp, size="80x48")  # rewritten: new size and time
            st = os.stat(clip)
            os.utime(clip, ns=(st.st_atime_ns, st.st_mtime_ns + 10**9))
            again = media.probe(clip)
            self.assertIsNot(again, first)
            self.assertEqual((again.width, again.height), (80, 48))

    def test_thumbnail_decodes(self):
        from fx import images
        with tempfile.TemporaryDirectory() as tmp:
            clip = self.make_clip(tmp)
            pic = media.thumbnail(clip, media.probe(clip), 64)
            rgb, w, h, orig, fmt = images.decode(pic, images.Target(64, 64))[:5]
            self.assertEqual(orig, (64, 36))
            self.assertEqual(len(rgb), w * h * 3)


if __name__ == "__main__":
    unittest.main()
