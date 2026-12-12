"""Full-screen video and audio player inside fx.

Video frames come from media.FrameReader and are written straight to the
terminal (kitty graphics, or half blocks in true/256 colour); the title,
progress bar and key hints are drawn with curses around them. Sound plays
through ffplay. One clock drives both: frames that arrive late are dropped
so the picture keeps up with the sound."""

import curses
import os
import time

from . import graphics, media
from .images import Target

SEEK_SMALL, SEEK_BIG = 5, 30
HINTS = " Space pause   ←/→ 5s   ↑/↓ 30s   m mute   -/+ volume   q back"


class Player:
    def __init__(self, explorer, entry):
        self.explorer = explorer
        self.ui = explorer.ui
        self.entry = entry
        self.path = entry.local_path()
        self.info = media.probe(self.path)
        self.video = self.info.has_video and not self.info.has_cover
        self.audio = media.AudioPlayer()
        self.reader = None
        self.volume = 100
        self.muted = False
        self.paused = False
        self.ended = False
        self.clock_base = 0.0   # media time when the clock last (re)started
        self.wall_base = 0.0
        self.pos = 0.0          # media time of what is on screen
        self.kitty_ids = (90001, 90002)
        self.kitty_turn = 0
        self.kitty_shown = None
        self.message = ""
        self.pool = None  # sixel encoders, started when needed
        # kitty can read frames from shared memory when it runs on this machine
        local = not (os.environ.get("SSH_CONNECTION") or os.environ.get("SSH_TTY"))
        self.shm = "/dev/shm" if local and os.path.isdir("/dev/shm") else None
        self.frame_no = 0

    # ---------- clock ----------
    def now(self):
        if self.paused or self.ended:
            return self.pos
        return self.clock_base + (time.monotonic() - self.wall_base)

    def start_at(self, t):
        """(Re)start decoding and sound from media time t."""
        duration = self.info.duration or 0
        t = max(0.0, min(t, max(0.0, duration - 0.5))) if duration else max(0.0, t)
        self.stop_streams()
        self.pos = t
        self.ended = False
        if self.video:
            mode = self.mode()
            if mode == "sixel" and self.pool is None:
                self.pool = media.SixelPool()
            self.reader = media.FrameReader(self.path, t, *self.frame_size(), self.fps(),
                                            fmt={"iterm": "jpeg", "sixel": "sixel"}.get(mode, "rgb"),
                                            pool=self.pool)
        self.last_rows = {}  # text mode: rows already on screen, to send only changes
        if self.info.has_audio and not self.muted and not self.paused:
            if not self.audio.play(self.path, t, self.volume):
                self.message = "install ffplay (part of FFmpeg) for sound"
        self.clock_base, self.wall_base = t, time.monotonic()

    def stop_streams(self):
        if self.reader:
            self.reader.stop()
            self.reader = None
        self.audio.stop()

    # ---------- geometry ----------
    def mode(self):
        if self.explorer.picture_mode() == "kitty":
            return "kitty"
        if self.explorer.picture_mode() == "iterm":
            return "iterm"  # JPEG frames from ffmpeg, decoded by the terminal
        if self.explorer.picture_mode() == "sixel" and media.sixel_video_possible():
            return "sixel"  # real pixels (foot, xterm…): ffmpeg dithers, workers encode
        caps = self.ui.caps
        if caps.truecolor or self.explorer.picture_mode() in ("truecolor", "sixel"):
            return "truecolor"
        return "256"

    def area(self):
        h, w = self.ui.size()
        return 1, 0, w, max(1, h - 3)  # y, x, cols, rows

    def frame_size(self):
        """Pixel size to decode frames at, for the current renderer and area."""
        _, _, cols, rows = self.area()
        cw, ch = self.ui.caps.cell_px or (8, 16)
        vw, vh = self.info.width or 16, self.info.height or 9
        if self.mode() == "kitty":
            tw, th = Target(min(cols * cw, 800), min(rows * ch, 450)).size(vw, vh)
        elif self.mode() == "sixel":
            # real pixels at the terminal's own size (sixel isn't scaled), capped
            # so the encoders keep up with 30 fps
            tw, th = Target(min(cols * cw, 960), min(rows * ch, 540)).size(vw, vh)
            tw, th = tw - tw % 2, max(6, th - th % 6)
        elif self.mode() == "iterm":
            tw, th = Target(min(cols * cw, 960), min(rows * ch, 540)).size(vw, vh)  # plenty for a terminal pane
            tw, th = tw - tw % 2, th - th % 2  # MJPEG wants even sizes
        else:
            tw, th = Target(cols, rows * 2, px_aspect=(ch / cw) / 2).size(vw, vh)
            th -= th % 2  # half blocks need pairs of rows
        return max(2, tw), max(2, th)

    def fps(self):
        src = self.info.fps or 25
        return min(src, 24 if self.mode() == "kitty" else 30)

    # ---------- drawing ----------
    def draw_chrome(self):
        ui = self.ui
        ui.scr.erase()
        self.last_rows = {}  # the screen is being cleared: the next frame must be sent whole
        h, w = ui.size()
        title = self.info.tags.get("title") or self.entry.name
        artist = self.info.tags.get("artist")
        ui.bar(0, f" {title}" + (f"  —  {artist}" if artist else "") + f"   {self.info.summary()}", "header")
        if not self.video:
            lines = [title] + [self.info.tags[k] for k in ("artist", "album", "date") if self.info.tags.get(k)]
            top = max(2, (h - 3 - len(lines)) // 2)
            for i, line in enumerate(lines):
                ui.put(top + i, max(0, (w - len(line)) // 2), line, ui.style("dir" if i == 0 else "text"))
        self.draw_progress()
        ui.bar(h - 1, HINTS, "status")
        ui.scr.refresh()

    def draw_progress(self):
        ui = self.ui
        h, w = ui.size()
        duration = self.info.duration
        state = "⏸" if self.paused else ("■" if self.ended else "▶")
        vol = "muted" if self.muted else f"vol {self.volume}%"
        left = f" {state} {media.fmt_time(self.now())} / {media.fmt_time(duration) if duration else '?'} "
        right = f" {vol} " + (f" {self.message} " if self.message else "")
        width = max(0, w - len(left) - len(right) - 1)
        done = int(width * min(1.0, self.now() / duration)) if duration else 0
        bar = "━" * done + "─" * (width - done)
        ui.put(h - 2, 0, (left + bar + right).ljust(w), ui.style("status"))
        ui.scr.refresh()

    def show_frame(self, t, rgb):
        y, x, cols, rows = self.area()
        tw, th = self.reader.width, self.reader.height
        if self.mode() == "sixel":
            cw, ch = self.ui.caps.cell_px or (8, 16)
            used_cols, used_rows = -(-tw // cw), -(-th // ch)
            goto = b"\x1b[%d;%dH" % (y + 1 + max(0, (rows - used_rows) // 2), x + 1 + max(0, (cols - used_cols) // 2))
            self.ui.write_raw(goto + rgb)  # already sixel, from the worker pool
        elif self.mode() == "iterm":
            # the terminal scales the JPEG itself: ask for the largest box with the
            # video's shape that fits (cells are about twice as tall as wide)
            cw, ch = self.ui.caps.cell_px or (8, 16)
            used_cols = cols
            used_rows = max(1, round(cols * cw * th / tw / ch))
            if used_rows > rows:
                used_rows, used_cols = rows, max(1, round(rows * ch * tw / th / cw))
            goto = b"\x1b[%d;%dH" % (y + 1 + max(0, (rows - used_rows) // 2), x + 1 + max(0, (cols - used_cols) // 2))
            self.ui.write_raw(goto + graphics.inline_image(rgb, used_cols, used_rows))
        elif self.mode() == "kitty":
            cw, ch = self.ui.caps.cell_px or (8, 16)
            used_cols, used_rows = -(-tw // cw), -(-th // ch)
            goto = b"\x1b[%d;%dH" % (y + 1 + max(0, (rows - used_rows) // 2), x + 1 + max(0, (cols - used_cols) // 2))
            new = self.kitty_ids[self.kitty_turn]
            shm = None
            if self.shm:
                # kitty only deletes files whose name says they are for it
                self.frame_no += 1
                shm = os.path.join(self.shm, f"fx-tty-graphics-protocol-{os.getpid()}-{self.frame_no % 8}")
            self.ui.write_raw(goto + graphics.kitty_frame(rgb, tw, th, new, self.kitty_shown, shm))
            self.kitty_shown, self.kitty_turn = new, 1 - self.kitty_turn
        else:
            lines = graphics.halfblock_lines(rgb, tw, th, truecolor=self.mode() == "truecolor")
            top = y + max(0, (rows - len(lines)) // 2)
            left = x + max(0, (cols - tw) // 2)
            # only rows that changed since the last frame: in still parts of a
            # video this saves the terminal most of its work
            last = self.last_rows
            out = [b"\x1b[%d;%dH" % (top + 1 + i, left + 1) + line
                   for i, line in enumerate(lines) if last.get(i) != line]
            self.last_rows = dict(enumerate(lines))
            if out:
                self.ui.write_raw(b"".join(out))
        self.pos = t

    # ---------- loop ----------
    def run(self):
        self.ui.hide_graphics()
        self.draw_chrome()
        self.start_at(0.0)
        last_bar = 0.0
        try:
            while True:
                if self.reader and not self.paused and not self.ended:
                    frame = self.reader.take(self.now())
                    if frame:
                        self.show_frame(*frame)
                    if self.reader.finished:
                        self.finish()
                elif not self.video and not self.paused and not self.ended:
                    self.pos = self.now()
                    if self.info.duration and self.pos >= self.info.duration:
                        self.finish()
                if time.monotonic() - last_bar > 0.25:
                    self.draw_progress()
                    last_bar = time.monotonic()
                wait = 0.25
                if self.reader and not self.paused and not self.ended:
                    nxt = self.reader.next_time()
                    wait = 0.01 if nxt is None else max(0.001, min(0.25, nxt - self.now()))
                raw, name = self.ui.read_key(max(1, int(wait * 1000)))
                if name is None:
                    continue
                if name == "mouse":
                    if raw.kind == "back":  # the mouse's back button leaves the player
                        return
                    continue
                if not self.handle(name):
                    return
        finally:
            self.stop_streams()
            if self.pool is not None:
                self.pool.close()
            if self.kitty_shown is not None:
                self.ui.write_raw(graphics.KITTY_DELETE_ALL)
            if self.shm:  # kitty deletes frames it reads; clear any it didn't
                for i in range(8):
                    try:
                        os.remove(os.path.join(self.shm, f"fx-tty-graphics-protocol-{os.getpid()}-{i}"))
                    except OSError:
                        pass
            self.ui.scr.clear()  # full repaint: forget every frame we drew
            self.ui.invalidate_graphics()

    def finish(self):
        self.ended = True
        self.pos = self.info.duration or self.pos
        self.audio.stop()
        self.message = "finished · Space to replay"

    def handle(self, name):
        """Returns False to leave the player."""
        self.message = ""
        if name in ("q", "esc", "Q") or self.explorer.cfg.keymap.action(name) == "quit":
            return False
        if name == "resize":
            self.draw_chrome()
            self.start_at(self.now())
        elif name == "space":
            if self.ended:
                self.paused = False
                self.start_at(0.0)
            elif self.paused:
                self.paused = False
                self.start_at(self.pos)
            else:
                self.pos = self.now()
                self.paused = True
                self.stop_streams()
        elif name in ("right", "left", "up", "down", "l", "h", "j", "k"):
            step = {"right": SEEK_SMALL, "l": SEEK_SMALL, "left": -SEEK_SMALL, "h": -SEEK_SMALL,
                    "up": SEEK_BIG, "k": SEEK_BIG, "down": -SEEK_BIG, "j": -SEEK_BIG}[name]
            target = self.now() + step
            self.paused = False
            self.start_at(target)
            self.message = f"{'+' if step > 0 else '−'}{abs(step)}s"
        elif name == "m":
            self.muted = not self.muted
            if self.muted:
                self.audio.stop()
            elif not self.paused and not self.ended:
                self.audio.play(self.path, self.now(), self.volume)
            self.message = "muted" if self.muted else "sound on"
        elif name in ("+", "=", "-", "_"):
            self.volume = max(0, min(100, self.volume + (10 if name in ("+", "=") else -10)))
            if not self.muted and not self.paused and not self.ended:
                self.audio.play(self.path, self.now(), self.volume)
        if name != "resize":
            self.draw_progress()
        return True


def play(explorer, entry):
    if not media.have_ffmpeg():
        explorer.error("Install ffmpeg to play videos and audio (or press o to use your desktop player)")
        return
    try:
        Player(explorer, entry).run()
    except media.MediaError as e:
        explorer.error(f"Cannot play {entry.name}: {e}")
    except curses.error:
        pass
