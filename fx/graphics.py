"""Picture renderers. No curses here: each one turns a decoded picture into
either curses cells or bytes that fx writes straight to the terminal.

  kitty      kitty graphics protocol: real pixels, true colour
  sixel      DEC sixel graphics: real pixels, up to 255 colours per picture
  truecolor  Unicode quadrant blocks with 24-bit colour: 2x2 pixels per cell
  256        half blocks through curses: 1x2 pixels per cell, 256 colours

build() runs on the loader's worker thread; the Overlay helpers produce the
escape sequences the UI writes after each curses refresh."""

import base64
import re
import zlib

from .images import ImageResult, Target, decode, limit_pairs, rgb_to_256, to_cells

# ---------------------------------------------------------------------------
# build: decode + encode for one renderer
# ---------------------------------------------------------------------------


def build(path, mode, cols, rows, cell_px, ncolors=256, budget=232):
    """Render path into a box of cols x rows cells for mode."""
    cw, ch = cell_px or (8, 16)
    ratio = ch / cw  # how much taller a cell is than wide (~2)
    if mode == "256":
        target = Target(cols, rows * 2, px_aspect=ratio / 2, sharpen=True)
        rgb, w, h, orig, fmt, backend = decode(path, target)
        cells = limit_pairs(to_cells(rgb, w, h, ncolors), budget, ncolors)
        size = (w, (h + 1) // 2)
        return ImageResult(cells=cells, size=size, info=_info(orig, fmt, backend))
    if mode == "truecolor":
        target = Target(cols * 2, rows * 2, px_aspect=ratio, sharpen=True)
        rgb, w, h, orig, fmt, backend = decode(path, target)
        lines = quadrant_lines(rgb, w, h)
        return ImageResult(payload=lines, size=((w + 1) // 2, (h + 1) // 2), info=_info(orig, fmt, backend))
    # real pixels: kitty and sixel
    target = Target(cols * cw, rows * ch, enlarge="integer")
    rgb, w, h, orig, fmt, backend = decode(path, target)
    size = (-(-w // cw), -(-h // ch))  # cells covered, rounded up
    if mode == "iterm":
        return ImageResult(payload=InlineImage(png_encode(rgb, w, h)), size=size, info=_info(orig, fmt, backend))
    if mode == "kitty":
        payload = KittyImage(w, h, base64.standard_b64encode(zlib.compress(rgb, 6)))
    else:
        payload = sixel_encode(rgb, w, h)
    return ImageResult(payload=payload, size=size, info=_info(orig, fmt, backend))


def _info(orig, fmt, backend):
    return f"{orig[0]}×{orig[1]} {fmt.upper()}  ·  via {backend}"


# ---------------------------------------------------------------------------
# truecolor quadrant blocks
# ---------------------------------------------------------------------------

# which of the 4 pixels (TL=8, TR=4, BL=2, BR=1) a glyph paints in the foreground
QUADRANTS = {8: "▘", 4: "▝", 2: "▖", 1: "▗", 12: "▀", 3: "▄", 10: "▌", 5: "▐",
             9: "▚", 6: "▞", 14: "▛", 13: "▜", 11: "▙", 7: "▟", 15: "█"}
# split the 4 pixels into two groups; TL is always in the foreground group
PARTITIONS = [8 | m for m in range(7)]  # 8, 9, ..., 14


def _cell(px):
    """Best two-colour quadrant glyph for 4 pixels [(r,g,b) TL, TR, BL, BR].

    Returns (glyph, fg, bg)."""
    best = None
    for mask in PARTITIONS:
        fg_px = [px[i] for i in range(4) if mask & (8 >> i)]
        bg_px = [px[i] for i in range(4) if not mask & (8 >> i)]
        fg = _mean(fg_px)
        bg = _mean(bg_px) if bg_px else fg
        err = _err(fg_px, fg) + _err(bg_px, bg)
        if best is None or err < best[0]:
            best = (err, mask, fg, bg)
            if err == 0:
                break
    _, mask, fg, bg = best
    if mask == 15 or fg == bg:
        return " ", fg, fg
    return QUADRANTS[mask], fg, bg


def _mean(pixels):
    n = len(pixels)
    return (sum(p[0] for p in pixels) // n, sum(p[1] for p in pixels) // n,
            sum(p[2] for p in pixels) // n)


def _err(pixels, c):
    return sum((p[0] - c[0]) ** 2 + (p[1] - c[1]) ** 2 + (p[2] - c[2]) ** 2 for p in pixels)


def quadrant_lines(rgb, w, h):
    """Flat RGB -> one bytes line per cell row, with 24-bit colour escapes."""
    try:
        return _quadrant_lines_np(rgb, w, h)  # ~10x faster, same output
    except ImportError:
        return _quadrant_lines_py(rgb, w, h)


def _quadrant_cells_np(np, rgb, w, h):
    """For every 2x2 cell at once: (mask, fg, bg) arrays, exactly as _cell()
    picks them (first partition with the least error)."""
    a = np.frombuffer(rgb, dtype=np.uint8, count=w * h * 3).reshape(h, w, 3)
    a = np.pad(a, ((0, h % 2), (0, w % 2), (0, 0)), mode="edge").astype(np.int32)  # repeat the edge
    # (rows, cols, 4 pixels TL TR BL BR, 3)
    px = np.stack([a[0::2, 0::2], a[0::2, 1::2], a[1::2, 0::2], a[1::2, 1::2]], axis=2)
    errs, fgs, bgs = [], [], []
    for mask in PARTITIONS:
        sel = np.array([bool(mask & (8 >> i)) for i in range(4)])
        fg_px, bg_px = px[:, :, sel], px[:, :, ~sel]
        fg = fg_px.sum(axis=2) // sel.sum()
        bg = bg_px.sum(axis=2) // (~sel).sum() if (~sel).any() else fg
        err = ((fg_px - fg[:, :, None]) ** 2).sum(axis=(2, 3)) + ((bg_px - bg[:, :, None]) ** 2).sum(axis=(2, 3))
        errs.append(err)
        fgs.append(fg)
        bgs.append(bg)
    best = np.argmin(np.stack(errs), axis=0)  # first of equals, like the loop
    pick = lambda arrs: np.take_along_axis(np.stack(arrs), best[None, :, :, None], axis=0)[0]
    return np.array(PARTITIONS)[best], pick(fgs), pick(bgs)


def _quadrant_lines_np(rgb, w, h):
    import numpy as np
    masks, fg, bg = _quadrant_cells_np(np, rgb, w, h)
    solid = np.all(fg == bg, axis=2)
    masks, fg, bg = masks.tolist(), fg.tolist(), bg.tolist()
    solid = solid.tolist()
    lines = []
    for mrow, frow, brow, srow in zip(masks, fg, bg, solid):
        parts, last = [], None
        for mask, f, b, same in zip(mrow, frow, brow, srow):
            if same:
                glyph, colours = " ", (None, f)
            else:
                glyph, colours = QUADRANTS[mask], (f, b)
            if colours != last:
                if glyph == " ":
                    parts.append("\x1b[48;2;%d;%d;%dm" % tuple(f))
                else:
                    parts.append("\x1b[38;2;%d;%d;%d;48;2;%d;%d;%dm" % (*f, *b))
                last = colours
            parts.append(glyph)
        parts.append("\x1b[0m")
        lines.append("".join(parts).encode())
    return lines


def _quadrant_lines_py(rgb, w, h):
    def px(x, y):
        x, y = min(x, w - 1), min(y, h - 1)  # repeat the edge for odd sizes
        i = (y * w + x) * 3
        return rgb[i], rgb[i + 1], rgb[i + 2]

    lines = []
    for y in range(0, h, 2):
        parts, last = [], None
        for x in range(0, w, 2):
            glyph, fg, bg = _cell([px(x, y), px(x + 1, y), px(x, y + 1), px(x + 1, y + 1)])
            colours = (fg, bg) if glyph != " " else (None, bg)
            if colours != last:
                if glyph == " ":
                    parts.append("\x1b[48;2;%d;%d;%dm" % bg)
                else:
                    parts.append("\x1b[38;2;%d;%d;%d;48;2;%d;%d;%dm" % (fg + bg))
                last = colours
            parts.append(glyph)
        parts.append("\x1b[0m")
        lines.append("".join(parts).encode())
    return lines


# ---------------------------------------------------------------------------
# sixel
# ---------------------------------------------------------------------------

_ADD63 = bytes((i + 63) & 0xFF for i in range(256))
_RUN = re.compile(rb"(.)\1{3,}")


def _palette(rgb, w, h):
    """Reduce to <= 255 colours. Returns (indices bytes, [(r, g, b), ...])."""
    try:
        from PIL import Image
        # fast octree: ~10x quicker than Pillow's default median cut, and closer
        img = Image.frombytes("RGB", (w, h), rgb).quantize(
            255, method=Image.Quantize.FASTOCTREE if hasattr(Image, "Quantize") else 2,
            dither=Image.Dither.FLOYDSTEINBERG if hasattr(Image, "Dither") else 3)
        pal = img.getpalette()[:3 * 256]
        return img.tobytes(), [tuple(pal[i:i + 3]) for i in range(0, len(pal), 3)]
    except ImportError:
        pass
    # without Pillow: map to the xterm-256 cube/greys, then renumber used colours
    used, index, out = {}, [], bytearray(w * h)
    for i in range(w * h):
        c = rgb_to_256(rgb[3 * i], rgb[3 * i + 1], rgb[3 * i + 2])
        k = used.get(c)
        if k is None:
            k = used[c] = len(used)
            index.append(c)
        out[i] = k
    from .themes import approx_rgb
    return bytes(out), [approx_rgb(c) for c in index]


def sixel_encode(rgb, w, h):
    indices, palette = _palette(rgb, w, h)
    try:
        return sixel_indexed(indices, palette, w, h)  # with numpy: ~10x faster
    except ImportError:
        pass
    out = [b'\x1bP0;1;0q"1;1;%d;%d' % (w, h)]
    for i, (r, g, b) in enumerate(palette):
        out.append(b"#%d;2;%d;%d;%d" % (i, r * 100 // 255, g * 100 // 255, b * 100 // 255))
    for band in range(0, h, 6):
        masks = {}
        for dy in range(min(6, h - band)):
            bit = 1 << dy
            row = indices[(band + dy) * w:(band + dy + 1) * w]
            for x, c in enumerate(row):
                m = masks.get(c)
                if m is None:
                    m = masks[c] = bytearray(w)
                m[x] |= bit
        first = True
        for c, m in masks.items():
            line = bytes(m).translate(_ADD63).rstrip(b"?")
            if not line:
                continue
            if not first:
                out.append(b"$")  # back to the start of the band for the next colour
            first = False
            out.append(b"#%d" % c)
            out.append(_RUN.sub(lambda r: b"!%d%s" % (len(r.group(0)), r.group(1)), line))
        out.append(b"-")
    out.append(b"\x1b\\")
    return b"".join(out)


# ---------------------------------------------------------------------------
# inline images (iTerm2's protocol; VS Code, iTerm2, WezTerm)
# ---------------------------------------------------------------------------

def png_encode(rgb, w, h):
    """A PNG from flat RGB bytes, standard library only."""
    import struct

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    stride = w * 3
    raw = b"".join(b"\x00" + rgb[y * stride:(y + 1) * stride] for y in range(h))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 6)) + chunk(b"IEND", b""))


def inline_image(data, cols, rows):
    """OSC 1337 File=…: a PNG or JPEG the terminal decodes itself, fitted into
    cols x rows cells at the cursor."""
    return (b"\x1b]1337;File=inline=1;size=%d;width=%d;height=%d;preserveAspectRatio=1:"
            % (len(data), cols, rows) + base64.standard_b64encode(data) + b"\x07")


class InlineImage:
    def __init__(self, png):
        self.png = png


def _run_bytes(np, values, lengths):
    """Sixel bytes for runs of one character, built entirely in numpy: a run
    of under 4 is the character repeated, a longer one is '!' + count + char.
    Returns (bytes array, byte offset of each run)."""
    longrun = lengths >= 4
    digits = 1 + (lengths >= 10) + (lengths >= 100) + (lengths >= 1000)
    size = np.where(longrun, digits + 2, lengths)
    offset = np.cumsum(size) - size
    buf = np.empty(int(size.sum()), dtype=np.uint8)
    # short runs: the character, repeated
    s_len = lengths[~longrun]
    if s_len.size:
        s_off = np.repeat(offset[~longrun], s_len)
        within = np.arange(s_off.size) - np.repeat(np.cumsum(s_len) - s_len, s_len)
        buf[s_off + within] = np.repeat(values[~longrun], s_len)
    # long runs: '!', the decimal count, the character
    l_off, l_len, l_dig = offset[longrun], lengths[longrun], digits[longrun]
    if l_off.size:
        buf[l_off] = 33  # '!'
        for j in range(4):
            has = l_dig > j
            power = 10 ** (l_dig[has] - 1 - j)
            buf[l_off[has] + 1 + j] = (l_len[has] // power) % 10 + 48
        buf[l_off + 1 + l_dig] = values[longrun]
    return buf, offset


def sixel_indexed(indices, palette, w, h):
    """Sixel from palette-indexed pixels (w*h index bytes) and a palette of
    (r, g, b) tuples, fast enough for video.

    All bands at once, in numpy: a dense (band, colour, column) array gets
    each pixel's bit (1 << row within the band) in six vectorised writes; the
    (band, colour) lines that have pixels are then run-length encoded and
    turned into bytes together. Python only joins each line's bytes.
    Raises ImportError without numpy."""
    import numpy as np
    idx = np.frombuffer(indices, dtype=np.uint8, count=w * h).reshape(h, w)
    # only the colours in use get a plane: a smaller array is a faster one
    used = np.flatnonzero(np.bincount(idx.ravel(), minlength=256))
    lut = np.zeros(256, dtype=np.uint8)
    lut[used] = np.arange(used.size)
    idx = lut[idx]
    bands = (h + 5) // 6
    bits = np.zeros((bands, used.size, w), dtype=np.uint8)
    cols = np.arange(w)[None, :]
    for r in range(6):
        rows = idx[r::6]                                    # row r of every band
        bits[np.arange(rows.shape[0])[:, None], rows, cols] |= 1 << r
    present = np.argwhere(bits.any(axis=2))                 # (band, colour), in band order
    lines = bits[present[:, 0], present[:, 1]] + 63         # 63 = '?', "no pixel here"
    flat = lines.ravel()
    brk = np.empty(flat.size, dtype=bool)                   # runs never cross into the next line
    brk[0] = True
    brk[1:] = flat[1:] != flat[:-1]
    brk[::w] = True
    starts = np.flatnonzero(brk)
    lengths = np.diff(np.append(starts, flat.size))
    values = flat[starts]
    line_of = starts // w
    last = np.append(line_of[1:] != line_of[:-1], True)
    keep = ~(last & (values == 63))                         # a trailing run of '?' adds nothing
    values, lengths, line_of = values[keep], lengths[keep], line_of[keep]
    buf, offset = _run_bytes(np, values, lengths)
    data = buf.tobytes()
    ends = np.append(offset[1:], buf.size).tolist()
    offset = offset.tolist()
    firsts = np.flatnonzero(np.append(True, line_of[1:] != line_of[:-1]))
    bounds = np.append(firsts, line_of.size).tolist()
    line_ids = line_of[firsts].tolist()
    band_of, colour_of = present[:, 0].tolist(), used[present[:, 1]].tolist()

    out = [b'\x1bP0;1;0q"1;1;%d;%d' % (w, h)]
    out += [b"#%d;2;%d;%d;%d" % (c, palette[c][0] * 100 // 255, palette[c][1] * 100 // 255,
                                 palette[c][2] * 100 // 255) for c in used.tolist()]
    band_prev, pieces = 0, []
    for k, line in enumerate(line_ids):
        band = band_of[line]
        if band != band_prev:
            out.append(b"$".join(pieces) + b"-" * (band - band_prev))
            pieces, band_prev = [], band
        pieces.append(b"#%d" % colour_of[line] + data[offset[bounds[k]]:ends[bounds[k + 1] - 1]])
    out.append(b"$".join(pieces) + b"-")
    out.append(b"\x1b\\")
    return b"".join(out)


# ---------------------------------------------------------------------------
# kitty
# ---------------------------------------------------------------------------

class KittyImage:
    """A picture ready to send with the kitty graphics protocol."""

    def __init__(self, w, h, b64):
        self.w, self.h, self.b64 = w, h, b64

    def transmit(self, image_id):
        chunks = [self.b64[i:i + 4096] for i in range(0, len(self.b64), 4096)] or [b""]
        out = []
        for n, chunk in enumerate(chunks):
            more = 1 if n < len(chunks) - 1 else 0
            if n == 0:
                head = b"a=t,f=24,o=z,s=%d,v=%d,i=%d,q=2,m=%d" % (self.w, self.h, image_id, more)
            else:
                head = b"m=%d" % more
            out.append(b"\x1b_G" + head + b";" + chunk + b"\x1b\\")
        return b"".join(out)

    @staticmethod
    def place(image_id):
        # one placement per picture id; C=1 keeps the cursor where it is
        return b"\x1b_Ga=p,i=%d,p=1,C=1,q=2\x1b\\" % image_id


KITTY_DELETE_ALL = b"\x1b_Ga=d,d=a,q=2\x1b\\"    # remove placements, keep data
KITTY_FREE_ALL = b"\x1b_Ga=d,d=A,q=2\x1b\\"      # remove placements and data


# ---------------------------------------------------------------------------
# video frames: fast half blocks written straight to the terminal
# ---------------------------------------------------------------------------

def halfblock_lines(rgb, w, h, truecolor=True):
    """Flat RGB -> one bytes line per cell row of '▀' (top pixel = fg,
    bottom = bg). Cheaper than quadrants, so it keeps up with video.
    Without true colour it uses 256-colour escapes (no curses pair limit)."""
    if truecolor:
        def sgr(top, bottom):
            return "\x1b[38;2;%d;%d;%d;48;2;%d;%d;%dm" % (top + bottom)
    else:
        cache = {}

        def q(c):
            v = cache.get(c)
            if v is None:
                v = cache[c] = rgb_to_256(*c)
            return v

        def sgr(top, bottom):
            return "\x1b[38;5;%d;48;5;%dm" % (q(top), q(bottom))
    row_bytes = w * 3
    lines = []
    for y in range(0, h - 1, 2):
        a = y * row_bytes
        b = a + row_bytes
        parts, last = [], None
        for x in range(0, row_bytes, 3):
            pair = (rgb[a + x], rgb[a + x + 1], rgb[a + x + 2]), (rgb[b + x], rgb[b + x + 1], rgb[b + x + 2])
            if pair != last:
                parts.append(sgr(*pair))
                last = pair
            parts.append("▀")
        parts.append("\x1b[0m")
        lines.append("".join(parts).encode())
    return lines


def kitty_frame(rgb, w, h, image_id, old_id=None, shm_path=None):
    """Show one video frame with kitty graphics: send it under image_id and
    place it, then drop the previous frame (two ids alternate, so there is
    never a moment with nothing on screen).

    shm_path: when the terminal runs on this machine, write the pixels to
    this file in shared memory and send only its name (t=t: kitty reads and
    deletes it). That skips compressing and base64-encoding every frame."""
    if shm_path:
        with open(shm_path, "wb") as f:
            f.write(rgb)
        name = base64.standard_b64encode(shm_path.encode())
        out = (b"\x1b_Ga=t,t=t,f=24,s=%d,v=%d,i=%d,q=2;%s\x1b\\" % (w, h, image_id, name)
               + KittyImage.place(image_id))
    else:
        b64 = base64.standard_b64encode(zlib.compress(rgb, 1))
        out = KittyImage(w, h, b64).transmit(image_id) + KittyImage.place(image_id)
    if old_id is not None:
        out += b"\x1b_Ga=d,d=I,i=%d,q=2\x1b\\" % old_id
    return out


# ---------------------------------------------------------------------------
# what the UI writes after a curses refresh
# ---------------------------------------------------------------------------

class Overlay:
    """A picture drawn outside curses at cell (y, x), covering cols x rows."""

    def __init__(self, mode, y, x, size, payload, key):
        self.mode, self.y, self.x = mode, y, x
        self.cols, self.rows = size
        self.payload, self.key = payload, key

    @property
    def rect(self):
        return (self.y, self.x, self.cols, self.rows)

    def escape(self, kitty_ids):
        """Bytes that draw the overlay. kitty_ids maps keys to sent image ids."""
        goto = b"\x1b[%d;%dH" % (self.y + 1, self.x + 1)
        if self.mode == "truecolor":
            return b"".join(b"\x1b[%d;%dH" % (self.y + 1 + i, self.x + 1) + line
                            for i, line in enumerate(self.payload))
        if self.mode == "sixel":
            return goto + self.payload
        if self.mode == "iterm":
            return goto + inline_image(self.payload.png, self.cols, self.rows)
        # kitty: send the picture once, then just place it
        out = b""
        image_id = kitty_ids.get(self.key)
        if image_id is None:
            image_id = kitty_ids[self.key] = len(kitty_ids) + 1
            out += self.payload.transmit(image_id)
        return out + goto + KittyImage.place(image_id)
