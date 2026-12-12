"""Video and audio: details, thumbnails, and the processes that play them. No curses.

Everything here uses FFmpeg's programs: ffprobe for details, ffmpeg for
thumbnails and for decoding video frames to raw pixels, ffplay for sound."""

import atexit
import json
import os
import shutil
import signal
import subprocess
import tempfile
import threading
from collections import deque

from .errors import PreviewError

VIDEO_EXTS = {".mp4", ".m4v", ".mkv", ".webm", ".mov", ".avi", ".wmv", ".flv", ".mpg", ".mpeg",
              ".m2ts", ".mts", ".3gp", ".ogv", ".vob", ".divx", ".asf"}
AUDIO_EXTS = {".mp3", ".flac", ".ogg", ".oga", ".opus", ".m4a", ".aac", ".wav", ".wma", ".aiff",
              ".aif", ".alac", ".ape", ".mka", ".wv", ".mid", ".midi"}


class MediaError(PreviewError):
    pass


def is_video(name):
    return os.path.splitext(name)[1].lower() in VIDEO_EXTS


def is_audio(name):
    return os.path.splitext(name)[1].lower() in AUDIO_EXTS


def is_media(name):
    return is_video(name) or is_audio(name)


def have_ffmpeg():
    return bool(shutil.which("ffmpeg") and shutil.which("ffprobe"))


def have_ffplay():
    return bool(shutil.which("ffplay"))


def fmt_time(seconds):
    seconds = max(0, int(seconds))
    h, rest = divmod(seconds, 3600)
    m, s = divmod(rest, 60)
    return f"{h}:{m:02}:{s:02}" if h else f"{m}:{s:02}"


# ---------------------------------------------------------------------------
# details
# ---------------------------------------------------------------------------

class MediaInfo:
    def __init__(self):
        self.duration = 0.0
        self.width = self.height = 0
        self.fps = 0.0
        self.vcodec = self.acodec = ""
        self.has_video = self.has_audio = False
        self.has_cover = False  # an attached picture (album art)
        self.tags = {}

    def summary(self):
        parts = []
        if self.has_video and not self.has_cover:
            parts.append(f"{self.width}×{self.height}")
        if self.duration:
            parts.append(fmt_time(self.duration))
        codecs = "/".join(c for c in (self.vcodec if not self.has_cover else "", self.acodec) if c)
        if codecs:
            parts.append(codecs)
        if self.fps and self.has_video and not self.has_cover:
            parts.append(f"{self.fps:g} fps")
        return "  ·  ".join(parts)


_probe_cache = {}
_probe_lock = threading.Lock()


def probe(path):
    """Details from ffprobe, remembered per file version (the preview, the
    picture job, the info popup and the player all ask for them)."""
    try:
        st = os.stat(path)
        key = (path, st.st_size, st.st_mtime_ns)
    except OSError:
        key = None
    with _probe_lock:
        info = _probe_cache.get(key) if key else None
    if info is None:
        info = _probe(path)
        if key:
            with _probe_lock:
                if len(_probe_cache) >= 64:
                    _probe_cache.pop(next(iter(_probe_cache)))
                _probe_cache[key] = info
    return info


def _probe(path):
    if not have_ffmpeg():
        raise MediaError("install ffmpeg to preview and play videos")
    try:
        out = subprocess.run(["ffprobe", "-v", "error", "-print_format", "json", "-show_format",
                              "-show_streams", path], capture_output=True, timeout=15)
    except (OSError, subprocess.SubprocessError) as e:
        raise MediaError(f"ffprobe failed ({e.__class__.__name__})")
    if out.returncode != 0:
        msg = out.stderr.decode(errors="replace").strip().splitlines()
        text = msg[-1] if msg else "not a media file"
        raise MediaError(text.replace(path + ": ", "").strip())
    data = json.loads(out.stdout or b"{}")
    info = MediaInfo()
    fmt = data.get("format", {})
    try:
        info.duration = float(fmt.get("duration") or 0)
    except ValueError:
        pass
    info.tags = {k.lower(): v for k, v in (fmt.get("tags") or {}).items()}
    for s in data.get("streams", []):
        kind = s.get("codec_type")
        if kind == "video" and not info.has_video:
            info.has_video = True
            info.has_cover = bool((s.get("disposition") or {}).get("attached_pic"))
            info.vcodec = s.get("codec_name", "")
            info.width, info.height = int(s.get("width") or 0), int(s.get("height") or 0)
            num, _, den = (s.get("avg_frame_rate") or "0/1").partition("/")
            try:
                info.fps = round(float(num) / float(den or 1), 2) if float(den or 1) else 0.0
            except ValueError:
                pass
        elif kind == "audio" and not info.has_audio:
            info.has_audio = True
            info.acodec = s.get("codec_name", "")
            if not info.duration:
                try:
                    info.duration = float(s.get("duration") or 0)
                except ValueError:
                    pass
    if not (info.has_video or info.has_audio):
        raise MediaError("no audio or video in this file")
    return info


# ---------------------------------------------------------------------------
# thumbnails
# ---------------------------------------------------------------------------

_tmpdir = None


def _tmp():
    global _tmpdir
    if _tmpdir is None:
        _tmpdir = tempfile.mkdtemp(prefix="fx-media-")
        atexit.register(shutil.rmtree, _tmpdir, True)
    return _tmpdir


def thumbnail(path, info, long_side):
    """A picture of a representative frame (or the album art). Returns its path.

    PPM, not PNG: nothing to compress or decompress, which saves ~50 ms."""
    if not info.has_video:
        raise MediaError("no picture (audio only)")
    long_side = max(64, min(int(long_side), 1920))
    st = os.stat(path)
    out = os.path.join(_tmp(), f"{abs(hash((path, st.st_mtime, long_side)))}.ppm")
    if os.path.exists(out):
        return out
    # a frame ~10% in avoids black intros; album art has no time line
    at = [] if info.has_cover or not info.duration else ["-ss", f"{min(info.duration * 0.1, 60):.2f}"]
    scale = f"scale='if(gt(iw,ih),{long_side},-2)':'if(gt(iw,ih),-2,{long_side})'"
    # one decoder thread: starting a pool of them costs more than one frame takes
    cmd = (["ffmpeg", "-v", "error", "-y", "-threads", "1"] + at + ["-i", path, "-map", "0:v:0", "-frames:v", "1",
           "-vf", scale, out])
    try:
        r = subprocess.run(cmd, capture_output=True, timeout=30)
    except (OSError, subprocess.SubprocessError) as e:
        raise MediaError(f"ffmpeg failed ({e.__class__.__name__})")
    if r.returncode != 0 or not os.path.exists(out):
        msg = r.stderr.decode(errors="replace").strip().splitlines()
        raise MediaError(msg[-1] if msg else "could not read a frame")
    return out


# ---------------------------------------------------------------------------
# playback processes
# ---------------------------------------------------------------------------

def _stop(proc):
    """End a player process (and anything it started) and reap it."""
    if not proc:
        return
    if proc.stdout:
        try:
            proc.stdout.close()  # a writer blocked on a full pipe gets EPIPE and exits
        except OSError:
            pass
    if proc.poll() is not None:
        return
    for sig, wait in ((signal.SIGTERM, 0.5), (signal.SIGKILL, 2)):
        try:
            os.killpg(proc.pid, sig)
        except (ProcessLookupError, PermissionError):
            pass
        try:
            proc.wait(timeout=wait)
            return
        except subprocess.TimeoutExpired:
            continue


class FrameReader:
    """Decodes video with ffmpeg into raw RGB frames of a fixed size on a thread.

    frames holds (timestamp in seconds, bytes); it is kept short so memory
    stays small and seeking is quick."""

    def __init__(self, path, start, width, height, fps, max_queue=6, fmt="rgb", pool=None, colours=128):
        """fmt: 'rgb' raw pixels (for fx to encode), 'jpeg' (ffmpeg encodes; for
        terminals that take images and decode them natively) or 'sixel'
        (ffmpeg picks a palette per frame and dithers, then pool, a
        SixelPool, turns the indexed pixels into sixel in parallel)."""
        self.fmt, self.pool = fmt, pool
        self.width, self.height, self.fps = width, height, fps
        self.frame_bytes = width * height * 3 if fmt != "sixel" else width * height + 1024
        self.start = start
        self.frames = deque()
        self.max_queue = max_queue
        self.cond = threading.Condition()
        self.done = False
        self.stopped = False
        vf = f"fps={fps:g},scale={width}:{height}:flags=area"
        if fmt == "sixel":
            # a palette made for each frame, applied with ordered dithering; output
            # is one index byte per pixel followed by the 256-entry palette (BGRA)
            # (the palette is built from a quarter-size copy: twice as fast, same colours)
            sw, sh = max(2, width // 4), max(2, height // 4)
            vf += (f",split[a][b];[a]scale={sw}:{sh}:flags=area,"
                   f"palettegen=stats_mode=single:max_colors={colours}:reserve_transparent=0[p];"
                   "[b][p]paletteuse=new=1:dither=bayer:bayer_scale=3")
            output = ["-f", "rawvideo", "-pix_fmt", "pal8", "-"]
        elif fmt == "jpeg":
            output = ["-f", "image2pipe", "-c:v", "mjpeg", "-q:v", "5", "-"]
        else:
            output = ["-f", "rawvideo", "-pix_fmt", "rgb24", "-"]
        if fmt == "sixel":
            # a filter graph reads its input by label and makes its own output
            filters = ["-filter_complex", "[0:v:0]" + vf]
        else:
            filters = ["-map", "0:v:0", "-vf", vf]
        self.proc = subprocess.Popen(
            ["ffmpeg", "-v", "quiet", "-nostdin", "-ss", f"{start:.3f}", "-i", path] + filters + output,
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL,
            start_new_session=True)
        self.thread = threading.Thread(target=self._read, daemon=True)
        self.thread.start()

    def _raw_frames(self, stream):
        while not self.stopped:
            chunks, need = [], self.frame_bytes
            while need:
                chunk = stream.read(need)
                if not chunk:
                    return  # end of video
                chunks.append(chunk)
                need -= len(chunk)
            yield b"".join(chunks)

    def _jpeg_frames(self, stream):
        """Split ffmpeg's MJPEG stream at the JPEG start/end markers (inside a
        JPEG, 0xFF bytes are escaped, so FF D9 only appears at the end)."""
        buf = b""
        while not self.stopped:
            chunk = stream.read1(1 << 16) if hasattr(stream, "read1") else stream.read(1 << 16)
            if not chunk:
                return
            buf += chunk
            while True:
                start = buf.find(b"\xff\xd8")
                end = buf.find(b"\xff\xd9", start + 2) if start >= 0 else -1
                if end < 0:
                    if start > 0:
                        buf = buf[start:]
                    break
                yield buf[start:end + 2]
                buf = buf[end + 2:]

    def _sixel_frames(self, stream):
        """Indexed frames, encoded to sixel by the pool in parallel, in order."""
        pending = deque()
        w, h = self.width, self.height
        for raw in self._raw_frames(stream):
            pending.append(self.pool.encode(raw, w, h))
            while len(pending) > self.pool.workers + 1 or (pending and pending[0].done()):
                yield pending.popleft().result()
        while pending and not self.stopped:
            yield pending.popleft().result()

    def _read(self):
        index = 0
        stream = self.proc.stdout
        frames = (self._jpeg_frames(stream) if self.fmt == "jpeg" else
                  self._sixel_frames(stream) if self.fmt == "sixel" else self._raw_frames(stream))
        for data in frames:
            if self.stopped:
                break
            with self.cond:
                while len(self.frames) >= self.max_queue and not self.stopped:
                    self.cond.wait(0.2)
                if self.stopped:
                    break
                self.frames.append((self.start + index / self.fps, data))
                self.cond.notify_all()
            index += 1
        with self.cond:
            self.done = True
            self.cond.notify_all()

    def take(self, now):
        """The newest frame due at time now (dropping older late ones), or None."""
        frame = None
        with self.cond:
            while self.frames and self.frames[0][0] <= now:
                frame = self.frames.popleft()
            self.cond.notify_all()
        return frame

    def next_time(self):
        with self.cond:
            return self.frames[0][0] if self.frames else None

    @property
    def finished(self):
        with self.cond:
            return self.done and not self.frames

    def stop(self):
        self.stopped = True
        with self.cond:
            self.cond.notify_all()
        _stop(self.proc)


class AudioPlayer:
    """Plays a file's sound from a position with ffplay (no window)."""

    def __init__(self):
        self.proc = None

    def play(self, path, start, volume):
        self.stop()
        if not have_ffplay():
            return False
        self.proc = subprocess.Popen(
            ["ffplay", "-nodisp", "-autoexit", "-loglevel", "quiet", "-ss", f"{start:.3f}",
             "-volume", str(int(volume)), path],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            start_new_session=True)
        return True

    def stop(self):
        _stop(self.proc)
        self.proc = None


# ---------------------------------------------------------------------------
# sixel video: encoding in parallel worker processes
# ---------------------------------------------------------------------------

def _encode_sixel(raw, w, h):
    """Runs in a worker process: indexed pixels + BGRA palette -> sixel bytes."""
    from .graphics import sixel_indexed
    pal = raw[w * h:]
    palette = [(pal[4 * i + 2], pal[4 * i + 1], pal[4 * i]) for i in range(256)]
    return sixel_indexed(raw[:w * h], palette, w, h)


def _warm():
    """Runs in a worker process: load what encoding needs before the first frame."""
    from . import graphics  # noqa: F401
    import numpy  # noqa: F401


_numpy = None


def sixel_video_possible():
    """numpy is installed (found without importing it: that takes ~0.1 s)."""
    global _numpy
    if _numpy is None:
        import importlib.util
        _numpy = importlib.util.find_spec("numpy") is not None
    return _numpy


_shared_pool = None


def shared_sixel_pool():
    """The session's sixel encoders, started on first use and kept until fx
    exits, so playing a video doesn't wait for processes to start. Showing a
    video's preview calls this too, to have them ready before Enter."""
    global _shared_pool
    pool = _shared_pool
    if pool is None or pool.broken():
        if pool is not None:
            pool.close()
        else:
            atexit.register(lambda: _shared_pool and _shared_pool.close())
        pool = _shared_pool = SixelPool()
        pool.warm()
    return pool


class SixelPool:
    """A few worker processes that turn video frames into sixel. Separate
    processes (not threads) so encoding runs truly in parallel."""

    def __init__(self, workers=None):
        import concurrent.futures
        import multiprocessing
        self.workers = workers or max(1, min(3, (os.cpu_count() or 2) - 1))
        # spawn, not fork: fx has threads running, and forking those is unsafe
        self.executor = concurrent.futures.ProcessPoolExecutor(
            self.workers, mp_context=multiprocessing.get_context("spawn"))

    def warm(self):
        """Start every worker now (the executor would start them one by one,
        as frames arrive) and load numpy in each."""
        for _ in range(self.workers):
            self.executor.submit(_warm)

    def broken(self):
        return bool(getattr(self.executor, "_broken", False))

    def encode(self, raw, w, h):
        return self.executor.submit(_encode_sixel, raw, w, h)

    def close(self):
        self.executor.shutdown(wait=False, cancel_futures=True)
