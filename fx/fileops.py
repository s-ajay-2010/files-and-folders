"""File-changing actions of the Files tab: create, rename (one or many), copy,
cut, paste, trash, delete, compress, undo and the jobs list.

Explorer inherits this mixin. Copies, moves, extractions and compression
run as background jobs (fx/jobs.py); poll_jobs() is called on every redraw
to reload folders and record undo steps when they finish."""

import os
import shutil
import tempfile

from . import bulkrename, fs, jobs, trash
from .archives import create_format
from .fs import human_size
from .keys import display_key
from .undo import UndoStack

ARCHIVE_TYPES = ".zip  .tar.gz  .tar.xz  .tar.zst  .tar"


class FileOps:
    def init_fileops(self):
        self.clipboard = []
        self.clip_op = None
        self.jobs = jobs.JobManager()
        self.undo = UndoStack()

    # ---------- helpers ----------
    def undo_hint(self):
        keys = self.cfg.keymap.keys_for("undo")
        return f" · {display_key(keys[0])} to undo" if keys else ""

    def _trash_paths(self, paths):
        """Trash several paths. Returns (items, errors)."""
        items, errors = [], []
        for p in paths:
            try:
                items.append(trash.trash(p))
            except (trash.TrashError, OSError) as e:
                errors.append(f"{os.path.basename(p)}: {getattr(e, 'strerror', None) or e}")
        return items, errors

    def _push_restore(self, label, items):
        if items:
            def reverse():
                for item in reversed(items):
                    trash.restore(item)
            self.undo.push(label, reverse)

    # ---------- create / rename ----------
    def do_new_file(self):
        if not self.read_only("create files"):
            self._create("New file: ", fs.make_file, "")

    def do_new_dir(self):
        if not self.read_only("create folders"):
            self._create("New directory: ", fs.make_dir, "/")

    def _create(self, label, make, suffix):
        name = self.ui.prompt(label)
        if name is None:
            return
        err = fs.check_name(name)
        if err:
            self.error(err)
            return
        try:
            make(self.cwd, name)
            path = os.path.join(self.cwd, name)
            self.undo.push(f"create {name}", lambda: trash.trash(path))
            self.info(f"Created {name}{suffix}")
        except OSError as e:
            self.error(str(e) if isinstance(e, FileExistsError) and not e.strerror else f"Error: {e.strerror}")
        self.load(select=name)

    def do_rename(self):
        if self.read_only("rename"):
            return
        if len(self.marked) >= 2:
            self.bulk_rename()
            return
        e = self.current()
        if not e:
            return
        name = self.ui.prompt("Rename to: ", e.name)
        if name is None or name == e.name:
            return
        err = fs.check_name(name)
        if err:
            self.error(err)
            return
        try:
            fs.rename(e.path, name)
            old, new = e.path, os.path.join(self.cwd, name)
            self.undo.push(f"rename to {name}", lambda: fs.rename(new, os.path.basename(old)))
            self.info(f"Renamed to {name}")
        except OSError as ex:
            self.error(str(ex) if not ex.strerror else f"Error: {ex.strerror}")
        self.load(select=name)

    def bulk_rename(self):
        """Edit the marked names in $EDITOR, one per line, then rename them all."""
        names = [e.name for e in self.selection()]
        fd, tmp = tempfile.mkstemp(prefix="fx-rename-", suffix=".txt")
        with os.fdopen(fd, "w") as f:
            f.write("\n".join(names) + "\n")
        try:
            self.edit(tmp)
            with open(tmp) as f:
                new_names = bulkrename.parse(f.read())
        finally:
            os.remove(tmp)
        directory = self.cwd
        try:
            pairs = bulkrename.plan(directory, names, new_names)
            if not pairs:
                self.info("No names changed")
                return
            bulkrename.apply(directory, pairs)
        except bulkrename.BulkRenameError as e:
            self.error(f"Nothing renamed: {e}")
            return
        back = [(new, old) for old, new in pairs]
        self.undo.push(f"rename {len(pairs)} items", lambda: bulkrename.apply(directory, back))
        self.marked.clear()
        self.load(select=pairs[0][1])
        self.info(f"Renamed {len(pairs)} item(s){self.undo_hint()}")

    # ---------- clipboard ----------
    def do_copy(self):
        self._yank("copy")

    def do_cut(self):
        if not self.read_only("cut (move) files"):
            self._yank("cut")

    def _yank(self, op):
        entries = self.selection()
        if not entries:
            return
        self.clipboard, self.clip_op = entries, op
        self.marked.clear()
        paste = self.cfg.keymap.keys_for("paste")
        hint = f" — press {display_key(paste[0])} to paste" if paste else ""
        self.info(f"{'Copied' if op == 'copy' else 'Cut'} {len(entries)} item(s){hint}")

    def paste_target(self):
        """Where paste puts files: the other pane in dual mode, else here."""
        return self.cwd

    def do_paste(self):
        if not self.clipboard:
            self.error("Clipboard is empty")
            return
        if self.read_only("paste"):
            return
        dest = self.paste_target()
        real = [e.path for e in self.clipboard if not e.in_archive]
        members = [e for e in self.clipboard if e.in_archive]
        if real:
            self.jobs.start(jobs.copy_job(real, dest, move=self.clip_op == "cut"))
        if members:
            self.jobs.start(jobs.extract_job(members, dest))
        if self.clip_op == "cut":
            self.clipboard, self.clip_op = [], None
        self.poll_jobs(wait=0.3)  # small pastes finish right away

    # ---------- deleting ----------
    def do_delete(self):
        """Move to the trash (or delete for good when trash is turned off)."""
        if self.read_only("delete"):
            return
        if not self.cfg.trash:
            self.do_delete_forever()
            return
        paths = [e.path for e in self.selection()]
        if not paths:
            return
        items, errors = self._trash_paths(paths)
        self.marked.clear()
        self._push_restore(f"trash {len(items)} item(s)", items)
        msg = f"Moved {len(items)} item(s) to trash{self.undo_hint() if items else ''}"
        if errors:
            keys = self.cfg.keymap.keys_for("delete_forever")
            hint = f" (press {display_key(keys[0])} to delete for good)" if keys else ""
            self.error(f"{msg}; {errors[0]}{hint}")
        else:
            self.info(msg)
        self.load()

    def do_delete_forever(self):
        if self.read_only("delete"):
            return
        paths = [e.path for e in self.selection()]
        if not paths:
            return
        what = os.path.basename(paths[0]) if len(paths) == 1 else f"{len(paths)} items"
        if not self.ui.confirm(f"Delete {what} permanently? This can't be undone"):
            self.info("Cancelled")
            return
        failed = fs.delete_paths(paths)
        self.marked.clear()
        msg = f"Deleted {len(paths) - failed} item(s)"
        self.error(f"{msg}, {failed} failed") if failed else self.info(msg)
        self.load()

    # ---------- compress ----------
    def do_compress(self):
        if self.read_only("create archives"):
            return
        entries = self.selection()
        if not entries:
            return
        base = entries[0].name if len(entries) == 1 else os.path.basename(self.cwd) or "archive"
        base = base.split(".")[0] if not entries[0].is_dir and len(entries) == 1 else base
        name = self.ui.prompt(f"Archive name ({ARCHIVE_TYPES}): ", base + ".zip")
        if not name:
            return
        name = name.strip()
        if create_format(name) is None:
            self.error(f"Name must end in one of: {ARCHIVE_TYPES}")
            return
        err = fs.check_name(name)
        dest = os.path.join(self.cwd, name)
        if err or os.path.lexists(dest):
            self.error(err or f"{name} already exists")
            return
        self.marked.clear()
        self.jobs.start(jobs.compress_job([e.path for e in entries], dest))
        self.poll_jobs(wait=0.3)

    # ---------- jobs ----------
    def poll_jobs(self, wait=0.0):
        """Handle jobs that have finished (optionally waiting briefly for them)."""
        if wait:
            import time
            end = time.monotonic() + wait
            while self.jobs.busy and time.monotonic() < end:
                time.sleep(0.02)
        for job in self.jobs.finished():
            self.job_finished(job)

    def job_finished(self, job):
        n = len(job.created) + len(job.moved)
        if job.state == "cancelled":
            self.info(f"Cancelled {job.kind}; {n} item(s) finished before that")
        elif job.kind == "compress" and job.created:
            created = job.created[0]
            self.undo.push(f"create {os.path.basename(created)}", lambda: trash.trash(created))
            self.info(f"Created {os.path.basename(created)} ({human_size(os.path.getsize(created))})"
                      f"{self.undo_hint()}")
        else:
            msg = f"Pasted {n} item(s)"
            if job.created:
                created = list(job.created)
                self.undo.push(f"paste {len(created)} item(s)",
                               lambda: [trash.trash(p) for p in reversed(created) if os.path.lexists(p)])
            if job.moved:
                moved = list(job.moved)
                self.undo.push(f"move {len(moved)} item(s)",
                               lambda: [shutil.move(new, old) for old, new in reversed(moved)])
            if job.errors:
                self.error(f"{msg}; error: {job.errors[0]}")
            else:
                self.info(msg + (self.undo_hint() if n else ""))
        last = (job.created or [new for _, new in job.moved] or [None])[-1]
        for pane in self.panes:
            if not pane.stack and last and os.path.dirname(last) == pane.cwd:
                pane.load(select=os.path.basename(last))
            else:
                pane.reload_keep()

    def jobs_status(self):
        running = self.jobs.running()
        if not running:
            return ""
        first = running[0]
        more = f" +{len(running) - 1}" if len(running) > 1 else ""
        return f"⟳ {first.status()}{more}"

    def do_jobs(self):
        jobs_list = list(self.jobs.jobs)
        if not jobs_list:
            self.info("No background jobs")
            return
        labels = [f"{j.state:<9} {j.percent:>3}%  {j.label}" for j in jobs_list]
        i = self.ui.popup_list("jobs · Enter cancels a running job", labels, 0, redraw=self.repaint)
        if i is None:
            return
        job = jobs_list[i]
        if job.active:
            self.repaint()
            if self.ui.confirm(f"Cancel: {job.label}?"):
                job.cancel()
                self.info("Cancelling…")
        else:
            self.info(f"{job.label}: {job.state}" + (f" ({job.errors[0]})" if job.errors else ""))

    # ---------- undo ----------
    def do_undo(self):
        if not self.undo:
            self.info("Nothing to undo")
            return
        try:
            label = self.undo.undo()
            self.info(f"Undid: {label}")
        except Exception as e:  # restore/rename failures: report them
            self.error(f"Couldn't undo: {getattr(e, 'strerror', None) or e}")
        for pane in self.panes:
            pane.reload_keep()
