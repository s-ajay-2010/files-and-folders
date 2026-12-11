"""Picture decoding, scaling and colour quantising for terminal previews. No curses calls.

Pictures are drawn with half-block characters: each terminal cell shows two
pixels stacked vertically (the top one as the foreground of '▀', the bottom
one as the background), which makes pixels roughly square.

Decoders, tried in order:
  1. Pillow, if installed          (almost every format)
  2. ImageMagick (magick/convert)  (almost every format)
  3. built-in, standard library    (PNG, BMP, PPM/PGM)

Decoding runs on a background thread (ImageLoader) so the UI never blocks."""

import os
import shutil
import struct
import subprocess
import threading
import zlib
from collections import Counter, OrderedDict

IMAGE_EXTS = {".png", ".jpg", ".jpeg", ".jpe", ".gif", ".bmp", ".webp", ".tif", ".tiff",
              ".ppm", ".pgm", ".pnm", ".ico", ".heic", ".heif", ".avif", ".tga", ".jxl"}
BUILTIN_EXTS = {".png", ".bmp", ".ppm", ".pgm", ".pnm"}
BACKGROUND = (24, 24, 24)  # transparent pixels are blended onto this
BACKGROUND_RGBA = BACKGROUND + (255,)
BUILTIN_MAX_PIXELS = 4_000_000  # pure-Python PNG decoding is slow beyond this


class ImageError(Exception):
    pass


def is_image(name):
    return os.path.splitext(name)[1].lower() in IMAGE_EXTS


# ---------------------------------------------------------------------------
# Fitting and colour mapping
# ---------------------------------------------------------------------------

def fit(w, h, max_w, max_h):
    """Largest size with w:h aspect that fits in max_w x max_h (may enlarge)."""
    if w <= 0 or h <= 0:
        return 1, 1
    scale = min(max_w / w, max_h / h)
    return max(1, int(w * scale)), max(1, int(h * scale))


_LEVELS = [0, 95, 135, 175, 215, 255]


def _cube_index(v):
    if v < 48:
        return 0
    if v < 115:
        return 1
    return min(5, (v - 35) // 40)


def rgb_to_256(r, g, b):
    """Nearest xterm-256 colour (colour cube or grey ramp)."""
    ri, gi, bi = _cube_index(r), _cube_index(g), _cube_index(b)
    cr, cg, cb = _LEVELS[ri], _LEVELS[gi], _LEVELS[bi]
    cube_d = (cr - r) ** 2 + (cg - g) ** 2 + (cb - b) ** 2
    avg = (r + g + b) // 3
    gray_i = 0 if avg < 8 else min(23, (avg - 3) // 10)
    gv = 8 + 10 * gray_i
    gray_d = (gv - r) ** 2 + (gv - g) ** 2 + (gv - b) ** 2
    # Only use the grey ramp for nearly neutral pixels: plain distance often
    # prefers grey for dark saturated colours, which washes pictures out.
    if max(r, g, b) - min(r, g, b) > 16 and cube_d < 3 * gray_d:
        return 16 + 36 * ri + 6 * gi + bi
    return 232 + gray_i if gray_d < cube_d else 16 + 36 * ri + 6 * gi + bi


def make_quantizer(ncolors):
    """Returns a function (r, g, b) -> colour index for a terminal with ncolors."""
    if ncolors >= 256:
        cache = {}

        def q256(r, g, b):
            key = (r >> 2, g >> 2, b >> 2)
            c = cache.get(key)
            if c is None:
                c = cache[key] = rgb_to_256(r, g, b)
            return c
        return q256
    from .themes import approx_rgb  # plain data helper, no curses calls
    palette = [approx_rgb(i) for i in range(min(16, ncolors))]

    def qsmall(r, g, b):
        return min(range(len(palette)),
                   key=lambda i: (palette[i][0] - r) ** 2 + (palette[i][1] - g) ** 2 + (palette[i][2] - b) ** 2)
    return qsmall


def limit_pairs(cells, budget, ncolors):
    """Keep at most budget distinct (fg, bg) cells: the most common stay,
    the rest become their nearest kept neighbour."""
    counts = Counter(c for row in cells for c in row)
    if len(counts) <= budget:
        return cells
    from .themes import approx_rgb
    rgb = {-1: BACKGROUND}
    for i in range(min(256, ncolors)):
        rgb[i] = approx_rgb(i)
    keep = [c for c, _ in counts.most_common(budget)]
    keep_rgb = [rgb[f] + rgb[b] for f, b in keep]
    mapping = {c: c for c in keep}
    for combo in counts:
        if combo in mapping:
            continue
        r1, g1, b1 = rgb[combo[0]]
        r2, g2, b2 = rgb[combo[1]]
        best, best_d = combo, None
        for k, (kr1, kg1, kb1, kr2, kg2, kb2) in zip(keep, keep_rgb):
            d = ((kr1 - r1) ** 2 + (kg1 - g1) ** 2 + (kb1 - b1) ** 2
                 + (kr2 - r2) ** 2 + (kg2 - g2) ** 2 + (kb2 - b2) ** 2)
            if best_d is None or d < best_d:
                best, best_d = k, d
                if d == 0:
                    break
        mapping[combo] = best
    return [[mapping[c] for c in row] for row in cells]


def to_cells(pixels, width, height, ncolors, half=True):
    """RGB rows -> rows of (fg, bg) colour indices, one entry per terminal cell.

    half=True: two pixel rows per cell (needs many colour pairs).
    half=False: one pixel row per cell, drawn as background only."""
    q = make_quantizer(ncolors)
    cells = []
    if half:
        for y in range(0, height, 2):
            top = pixels[y]
            bottom = pixels[y + 1] if y + 1 < height else None
            row = []
            for x in range(width):
                fg = q(*top[x])
                bg = q(*bottom[x]) if bottom else -1
                row.append((fg, bg))
            cells.append(row)
    else:
        for y in range(height):
            cells.append([(q(*p), q(*p)) for p in pixels[y]])
    return cells


# ---------------------------------------------------------------------------
# Decoders: each returns (pixels, width, height, (orig_w, orig_h), format)
# where pixels is a list of rows of (r, g, b) at the fitted size.
# ---------------------------------------------------------------------------

def _decode_pillow(path, max_w, max_h):
    try:
        from PIL import Image, ImageOps
    except ImportError:
        raise ImageError("Pillow not installed")
    try:
        with Image.open(path) as img:
            fmt = img.format or "?"
            orig = img.size
            tw, th = fit(*orig, max_w, max_h)
            if hasattr(img, "draft") and fmt == "JPEG":
                img.draft("RGB", (tw * 2, th * 2))  # fast JPEG downscale while decoding
            img = ImageOps.exif_transpose(img)
            tw, th = fit(*img.size, max_w, max_h)
            if img.mode in ("RGBA", "LA", "PA") or (img.mode == "P" and "transparency" in img.info):
                img = img.convert("RGBA")
                bg = Image.new("RGBA", img.size, BACKGROUND_RGBA)
                img = Image.alpha_composite(bg, img)
            resample = getattr(getattr(Image, "Resampling", Image), "BOX", 4)
            img = img.convert("RGB").resize((tw, th), resample)
            data = img.tobytes()
    except ImageError:
        raise
    except Exception as e:  # Pillow raises many kinds
        raise ImageError(str(e) or e.__class__.__name__)
    rows = [[tuple(data[(y * tw + x) * 3:(y * tw + x) * 3 + 3]) for x in range(tw)] for y in range(th)]
    return rows, tw, th, orig, fmt



def _magick_cmd():
    if shutil.which("magick"):
        return ["magick"]
    if shutil.which("convert"):
        return ["convert"]
    return None


def _decode_magick(path, max_w, max_h):
    cmd = _magick_cmd()
    if not cmd:
        raise ImageError("ImageMagick not installed")
    identify = (["magick", "identify"] if cmd == ["magick"] else ["identify"])
    try:
        out = subprocess.run(identify + ["-format", "%w %h %m\n", path + "[0]"], capture_output=True,
                             timeout=10, check=True).stdout.decode(errors="replace").split()
        orig, fmt = (int(out[0]), int(out[1])), out[2]
        bg = "#%02x%02x%02x" % BACKGROUND
        ppm = subprocess.run(cmd + [path + "[0]", "-auto-orient", "-background", bg, "-flatten",
                                    "-resize", f"{max_w}x{max_h}", "-depth", "8", "ppm:-"],
                             capture_output=True, timeout=20, check=True).stdout
    except (subprocess.SubprocessError, OSError, ValueError, IndexError) as e:
        raise ImageError(f"ImageMagick could not read it ({e.__class__.__name__})")
    pixels, w, h = _parse_pnm(ppm)
    # ImageMagick only fits; enlarge small pictures the same way the other decoders do
    tw, th = fit(w, h, max_w, max_h)
    if (tw, th) != (w, h):
        pixels = scale(pixels, w, h, tw, th)
    return pixels, tw, th, orig, fmt


def _decode_builtin(path, max_w, max_h):
    ext = os.path.splitext(path)[1].lower()
    with open(path, "rb") as f:
        data = f.read()
    if data[:8] == b"\x89PNG\r\n\x1a\n":
        pixels, w, h = _parse_png(data)
        fmt = "PNG"
    elif data[:2] == b"BM":
        pixels, w, h = _parse_bmp(data)
        fmt = "BMP"
    elif data[:2] in (b"P5", b"P6"):
        pixels, w, h = _parse_pnm(data)
        fmt = "PNM"
    else:
        hint = "" if ext in BUILTIN_EXTS else " (install Pillow or ImageMagick for this format)"
        raise ImageError("unsupported format" + hint)
    tw, th = fit(w, h, max_w, max_h)
    return scale(pixels, w, h, tw, th), tw, th, (w, h), fmt


def decode(path, max_w, max_h):
    """Decode and fit a picture. Returns (pixels, w, h, orig_size, format, backend)."""
    errors = []
    for backend, fn in (("Pillow", _decode_pillow), ("ImageMagick", _decode_magick),
                        ("built-in", _decode_builtin)):
        try:
            return fn(path, max_w, max_h) + (backend,)
        except ImageError as e:
            errors.append(str(e))
        except OSError as e:
            raise ImageError(e.strerror or str(e))
    # report the most useful message: the last decoder's, or a format hint
    raise ImageError(errors[-1] if errors else "cannot decode")


# ---------------------------------------------------------------------------
# Scaling
# ---------------------------------------------------------------------------

def scale(pixels, w, h, tw, th):
    """Resize RGB rows to tw x th: box-average when shrinking, nearest when enlarging."""
    if (w, h) == (tw, th):
        return pixels
    out = []
    for ty in range(th):
        y0 = ty * h // th
        y1 = max(y0 + 1, (ty + 1) * h // th)
        ys = range(y0, y1, max(1, (y1 - y0) // 3))  # at most ~3 sample rows
        row = []
        for tx in range(tw):
            x0 = tx * w // tw
            x1 = max(x0 + 1, (tx + 1) * w // tw)
            xs = range(x0, x1, max(1, (x1 - x0) // 3))
            r = g = b = n = 0
            for y in ys:
                src = pixels[y]
                for x in xs:
                    p = src[x]
                    r += p[0]
                    g += p[1]
                    b += p[2]
                    n += 1
            row.append((r // n, g // n, b // n))
        out.append(row)
    return out


# ---------------------------------------------------------------------------
# Built-in format parsers
# ---------------------------------------------------------------------------

def _blend(r, g, b, a):
    br, bgc, bb = BACKGROUND
    return ((r * a + br * (255 - a)) // 255, (g * a + bgc * (255 - a)) // 255,
            (b * a + bb * (255 - a)) // 255)


def _parse_png(data):
    pos = 8
    idat, palette, trns = [], None, None
    w = h = depth = ctype = interlace = None
    while pos + 8 <= len(data):
        length, ctype_bytes = struct.unpack(">I4s", data[pos:pos + 8])
        chunk = data[pos + 8:pos + 8 + length]
        pos += 12 + length
        if ctype_bytes == b"IHDR":
            w, h, depth, ctype, _, _, interlace = struct.unpack(">IIBBBBB", chunk)
        elif ctype_bytes == b"PLTE":
            palette = [tuple(chunk[i:i + 3]) for i in range(0, len(chunk) - 2, 3)]
        elif ctype_bytes == b"tRNS":
            trns = chunk
        elif ctype_bytes == b"IDAT":
            idat.append(chunk)
        elif ctype_bytes == b"IEND":
            break
    if w is None:
        raise ImageError("broken PNG")
    if interlace:
        raise ImageError("interlaced PNG (install Pillow or ImageMagick)")
    if w * h > BUILTIN_MAX_PIXELS:
        raise ImageError(f"{w}×{h} is too large for the built-in decoder (install Pillow)")
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}.get(ctype)
    if channels is None or depth not in (1, 2, 4, 8, 16):
        raise ImageError("unsupported PNG type")
    try:
        raw = zlib.decompress(b"".join(idat))
    except zlib.error:
        raise ImageError("broken PNG data")
    bits = channels * depth
    stride = (w * bits + 7) // 8
    bpp = max(1, bits // 8)
    prev = bytearray(stride)
    rows = []
    i = 0
    for _ in range(h):
        ftype = raw[i]
        line = bytearray(raw[i + 1:i + 1 + stride])
        i += 1 + stride
        if ftype == 1:
            for x in range(bpp, stride):
                line[x] = (line[x] + line[x - bpp]) & 255
        elif ftype == 2:
            line = bytearray((a + b) & 255 for a, b in zip(line, prev))
        elif ftype == 3:
            for x in range(stride):
                left = line[x - bpp] if x >= bpp else 0
                line[x] = (line[x] + ((left + prev[x]) >> 1)) & 255
        elif ftype == 4:
            for x in range(stride):
                a = line[x - bpp] if x >= bpp else 0
                b = prev[x]
                c = prev[x - bpp] if x >= bpp else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pred = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
                line[x] = (line[x] + pred) & 255
        rows.append(_png_row(line, w, depth, ctype, palette, trns))
        prev = line
    return rows, w, h


def _png_row(line, w, depth, ctype, palette, trns):
    if depth == 16:
        line = line[::2]  # keep the high byte of each sample
        depth = 8
    if depth < 8:  # unpack 1/2/4-bit samples
        per = 8 // depth
        mask = (1 << depth) - 1
        samples = []
        for byte in line:
            for k in range(per):
                samples.append((byte >> (8 - depth * (k + 1))) & mask)
        line = samples[:w]  # sub-byte depths only occur for grey and palette
        if ctype == 0:
            line = [v * 255 // mask for v in line]
    if ctype == 2:
        return [(line[3 * x], line[3 * x + 1], line[3 * x + 2]) for x in range(w)]
    if ctype == 6:
        return [_blend(line[4 * x], line[4 * x + 1], line[4 * x + 2], line[4 * x + 3]) for x in range(w)]
    if ctype == 0:
        return [(line[x],) * 3 for x in range(w)]
    if ctype == 4:
        return [_blend(line[2 * x], line[2 * x], line[2 * x], line[2 * x + 1]) for x in range(w)]
    # palette
    out = []
    for x in range(w):
        idx = line[x]
        r, g, b = palette[idx] if palette and idx < len(palette) else (0, 0, 0)
        a = trns[idx] if trns and idx < len(trns) else 255
        out.append(_blend(r, g, b, a) if a < 255 else (r, g, b))
    return out


def _parse_bmp(data):
    offset = struct.unpack("<I", data[10:14])[0]
    w, h = struct.unpack("<ii", data[18:26])
    bpp, compression = struct.unpack("<HI", data[28:34])
    if bpp not in (24, 32) or compression not in (0, 3):
        raise ImageError(f"{bpp}-bit BMP is not supported by the built-in decoder")
    top_down = h < 0
    h = abs(h)
    if w * h > BUILTIN_MAX_PIXELS:
        raise ImageError("BMP too large for the built-in decoder")
    step = bpp // 8
    stride = (w * step + 3) & ~3
    # 32-bit BMPs may carry alpha; an all-zero alpha channel means "opaque"
    has_alpha = bpp == 32 and any(data[offset + 3:offset + h * stride:4])
    rows = []
    for y in range(h):
        start = offset + y * stride
        line = data[start:start + w * step]
        if has_alpha:
            rows.append([_blend(line[4 * x + 2], line[4 * x + 1], line[4 * x], line[4 * x + 3]) for x in range(w)])
        else:
            rows.append([(line[x * step + 2], line[x * step + 1], line[x * step]) for x in range(w)])
    if not top_down:
        rows.reverse()
    return rows, w, h


def _parse_pnm(data):
    """Binary PPM (P6) / PGM (P5), 8-bit."""
    tokens, pos = [], 2
    while len(tokens) < 3:
        while data[pos:pos + 1].isspace():
            pos += 1
        if data[pos:pos + 1] == b"#":
            pos = data.index(b"\n", pos) + 1
            continue
        start = pos
        while not data[pos:pos + 1].isspace():
            pos += 1
        tokens.append(int(data[start:pos]))
    pos += 1
    w, h, maxval = tokens
    if maxval > 255:
        raise ImageError("16-bit PNM is not supported")
    gray = data[:2] == b"P5"
    step = 1 if gray else 3
    px = data[pos:pos + w * h * step]
    if maxval != 255:
        px = bytes(v * 255 // maxval for v in px)
    if gray:
        rows = [[(px[y * w + x],) * 3 for x in range(w)] for y in range(h)]
    else:
        rows = [[tuple(px[(y * w + x) * 3:(y * w + x) * 3 + 3]) for x in range(w)] for y in range(h)]
    return rows, w, h


# ---------------------------------------------------------------------------
# Background loading
# ---------------------------------------------------------------------------

class ImageResult:
    def __init__(self, cells=None, info="", error=""):
        self.cells, self.info, self.error = cells, info, error


class ImageLoader:
    """Decodes one picture at a time on a worker thread, newest request wins."""

    def __init__(self, cache_size=24):
        self.cache = OrderedDict()
        self.cache_size = cache_size
        self.wanted = None
        self.lock = threading.Lock()
        self.wake = threading.Event()
        self.thread = None

    @property
    def busy(self):
        with self.lock:
            return self.wanted is not None

    def request(self, path, mtime, cols, rows, ncolors, budget):
        """Returns an ImageResult, or None while it is being decoded.

        budget: how many distinct (fg, bg) cell colours the terminal can show."""
        key = (path, mtime, cols, rows, ncolors, budget)
        with self.lock:
            if key in self.cache:
                self.cache.move_to_end(key)
                return self.cache[key]
            self.wanted = key
        if self.thread is None:
            self.thread = threading.Thread(target=self._work, daemon=True)
            self.thread.start()
        self.wake.set()
        return None

    def _work(self):
        while True:
            self.wake.wait()
            self.wake.clear()
            with self.lock:
                job = self.wanted
            if job is None:
                continue
            key = job
            result = self._decode(key)
            with self.lock:
                self.cache[key] = result
                while len(self.cache) > self.cache_size:
                    self.cache.popitem(last=False)
                if self.wanted == job:
                    self.wanted = None

    @staticmethod
    def _decode(key):
        path, _, cols, rows, ncolors, budget = key
        try:
            pixels, w, h, orig, fmt, backend = decode(path, cols, rows * 2)
            cells = limit_pairs(to_cells(pixels, w, h, ncolors), budget, ncolors)
        except ImageError as e:
            return ImageResult(error=str(e))
        except Exception as e:  # never let a bad file kill the worker
            return ImageResult(error=f"cannot preview ({e.__class__.__name__})")
        return ImageResult(cells, f"{orig[0]}×{orig[1]} {fmt.upper()}  ·  via {backend}")
