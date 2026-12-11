"""Background file jobs with progress: copy, move, extract from archives, compress.

A Job runs on its own thread and reports bytes and files done. The UI polls
JobManager.finished() to reload folders and record undo steps when a job
ends; cancelling stops at the next chunk and removes the half-written file."""

import os
import shutil
import stat
import threading

from . import fs

CHUNK = 1024 * 1024


class Cancelled(Exception):
    pass


class Job:
    def __init__(self, kind, label, work):
        self.kind, self.label = kind, label
        self.work = work               # work(job) does the job
        self.total_bytes = self.done_bytes = 0
        self.total_files = self.done_files = 0
        self.state = "waiting"         # counting, running, done, failed, cancelled
        self.errors = []
        self.created = []              # paths the job created (for undo)
        self.moved = []                # (from, to) pairs for moves (for undo)
        self.cancel_event = threading.Event()
        self.thread = None

    @property
    def percent(self):
        if self.total_bytes:
            return min(100, int(self.done_bytes * 100 / self.total_bytes))
        if self.total_files:
            return min(100, int(self.done_files * 100 / self.total_files))
        return 0 if self.state in ("waiting", "counting", "running") else 100

    @property
    def active(self):
        return self.state in ("waiting", "counting", "running")

    def check(self):
        if self.cancel_event.is_set():
            raise Cancelled()

    def cancel(self):
        self.cancel_event.set()

    def status(self):
        if self.state == "counting":
            return f"{self.kind}: counting…"
        return f"{self.kind} {self.percent}% {self.done_files}/{self.total_files}"

    def _run(self):
        try:
            self.work(self)
            self.state = "cancelled" if self.cancel_event.is_set() else ("failed" if self.errors and not
                                                                         (self.created or self.moved) else "done")
        except Cancelled:
            self.state = "cancelled"
        except Exception as e:  # report, never crash the UI thread
            self.errors.append(str(e) or e.__class__.__name__)
            self.state = "failed"


class JobManager:
    def __init__(self):
        self.jobs = []
        self._reported = set()

    def start(self, job):
        self.jobs.append(job)
        job.thread = threading.Thread(target=job._run, daemon=True)
        job.thread.start()
        return job

    @property
    def busy(self):
        return any(j.active for j in self.jobs)

    def running(self):
        return [j for j in self.jobs if j.active]

    def finished(self):
        """Jobs that ended since the last call."""
        out = [j for j in self.jobs if not j.active and id(j) not in self._reported]
        self._reported.update(id(j) for j in out)
        self.jobs = [j for j in self.jobs if j.active or id(j) not in self._reported] + \
            [j for j in self.jobs if not j.active][-10:]  # keep a short history
        self.jobs = list(dict.fromkeys(self.jobs))
        return out


# ---------------------------------------------------------------------------
# copying and moving
# ---------------------------------------------------------------------------

def _measure(job, paths):
    job.state = "counting"
    for p in paths:
        job.check()
        if os.path.isdir(p) and not os.path.islink(p):
            for root, dirs, files in os.walk(p):
                job.check()
                for f in files:
                    try:
                        job.total_bytes += os.lstat(os.path.join(root, f)).st_size
                    except OSError:
                        pass
                    job.total_files += 1
        else:
            try:
                job.total_bytes += os.lstat(p).st_size
            except OSError:
                pass
            job.total_files += 1
    job.state = "running"


def _copy_file(job, src, dst):
    if os.path.islink(src):
        os.symlink(os.readlink(src), dst)
        job.done_files += 1
        return
    try:
        with open(src, "rb") as fin, open(dst, "xb") as fout:
            while True:
                job.check()
                chunk = fin.read(CHUNK)
                if not chunk:
                    break
                fout.write(chunk)
                job.done_bytes += len(chunk)
        shutil.copystat(src, dst, follow_symlinks=False)
    except Cancelled:
        try:
            os.remove(dst)  # no half-copied files
        except OSError:
            pass
        raise
    job.done_files += 1


def _copy_tree(job, src, dst):
    if os.path.isdir(src) and not os.path.islink(src):
        os.makedirs(dst)
        for name in sorted(os.listdir(src)):
            job.check()
            try:
                _copy_tree(job, os.path.join(src, name), os.path.join(dst, name))
            except (OSError, shutil.Error) as e:
                if isinstance(e, Cancelled):
                    raise
                job.errors.append(f"{name}: {getattr(e, 'strerror', None) or e}")
        shutil.copystat(src, dst, follow_symlinks=False)
    else:
        _copy_file(job, src, dst)


def _into_itself(src, dest_dir):
    real = os.path.realpath(src)
    return os.path.isdir(src) and (os.path.realpath(dest_dir) + os.sep).startswith(real + os.sep)


def copy_job(paths, dest_dir, move=False):
    def work(job):
        if not move:
            _measure(job, paths)
        else:
            job.total_files = len(paths)
            job.state = "running"
        for src in paths:
            job.check()
            name = os.path.basename(src)
            if _into_itself(src, dest_dir):
                job.errors.append(f"{name}: cannot put a folder inside itself")
                continue
            dst = fs.unique_dest(dest_dir, name)
            try:
                if move:
                    try:
                        os.rename(src, dst)  # same filesystem: instant
                        job.done_files += 1
                    except OSError as e:
                        if e.errno != 18:  # EXDEV: different filesystem, copy then delete
                            raise
                        _measure(job, [src])
                        _copy_tree(job, src, dst)
                        if os.path.isdir(src) and not os.path.islink(src):
                            shutil.rmtree(src)
                        else:
                            os.remove(src)
                    job.moved.append((src, dst))
                else:
                    _copy_tree(job, src, dst)
                    job.created.append(dst)
            except Cancelled:
                if os.path.isdir(dst) and not move:
                    shutil.rmtree(dst, True)  # drop the half-copied folder
                raise
            except (OSError, shutil.Error) as e:
                job.errors.append(f"{name}: {getattr(e, 'strerror', None) or e}")
    verb = "move" if move else "copy"
    return Job(verb, f"{verb} {len(paths)} item(s) to {os.path.basename(dest_dir) or dest_dir}", work)


def extract_job(entries, dest_dir):
    """Copy archive members (fx.archives.MemberEntry) out into dest_dir."""
    def work(job):
        job.state = "running"
        for e in entries:
            members = [m for m in e.archive.files() if m.name == e.member.name
                       or m.name.startswith(e.member.name + "/")]
            job.total_files += len(members)
            job.total_bytes += sum(m.size for m in members)
        for e in entries:
            job.check()
            dst = fs.unique_dest(dest_dir, e.name)
            try:
                _extract(job, e.archive, e.member.name, dst)
                job.created.append(dst)
            except Cancelled:
                if os.path.isdir(dst):
                    shutil.rmtree(dst, True)
                elif os.path.exists(dst):
                    os.remove(dst)
                raise
            except Exception as ex:  # archive errors, OSError
                job.errors.append(f"{e.name}: {getattr(ex, 'strerror', None) or ex}")
    return Job("extract", f"extract {len(entries)} item(s)", work)


def _extract(job, archive, name, dst):
    m = archive.index[name]
    job.check()
    if m.is_dir:
        os.makedirs(dst, exist_ok=True)
        for child in archive.children(name):
            _extract(job, archive, child.name, os.path.join(dst, os.path.basename(child.name)))
        return
    if m.link is not None:
        return
    data = archive.read(name)
    with open(dst, "wb") as f:
        f.write(data)
    if m.mtime:
        os.utime(dst, (m.mtime, m.mtime))
    job.done_bytes += m.size
    job.done_files += 1


def compress_job(paths, dest):
    from .archives import create

    def work(job):
        _measure(job, paths)
        try:
            create(paths, dest, job)
        except Cancelled:
            if os.path.exists(dest):
                os.remove(dest)
            raise
        job.created.append(dest)
    return Job("compress", f"compress {len(paths)} item(s) into {os.path.basename(dest)}", work)


def is_regular(path):
    try:
        return stat.S_ISREG(os.lstat(path).st_mode)
    except OSError:
        return False
