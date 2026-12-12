"""Rename many files at once by editing their names in a text editor.

plan() checks the edited list and returns what to rename; apply() renames in
two steps (each file to a temporary name, then to its new name) so swaps and
rotations such as a->b, b->a work. No curses here."""

import os
import uuid

from .errors import PreviewError
from .fs import check_name


class BulkRenameError(PreviewError):
    pass


def parse(text):
    """Names from the edited text: one per line, trailing blank lines ignored."""
    lines = text.split("\n")
    while lines and not lines[-1].strip():
        lines.pop()
    return lines


def plan(directory, old_names, new_names):
    """[(old, new)] for names that changed. Raises BulkRenameError if unsafe."""
    if len(new_names) != len(old_names):
        raise BulkRenameError(f"expected {len(old_names)} names, got {len(new_names)}; "
                              "keep one line per file and don't add or remove lines")
    for name in new_names:
        err = check_name(name)
        if err:
            raise BulkRenameError(f"{err}: {name!r}")
    if len(set(new_names)) != len(new_names):
        dup = next(n for n in new_names if new_names.count(n) > 1)
        raise BulkRenameError(f"two files would both be called {dup}")
    pairs = [(o, n) for o, n in zip(old_names, new_names) if o != n]
    moving = set(old_names)
    for _, new in pairs:
        if new not in moving and os.path.lexists(os.path.join(directory, new)):
            raise BulkRenameError(f"{new} already exists")
    return pairs


def apply(directory, pairs):
    """Rename every (old, new) pair. On failure, put back what was done and raise."""
    token = uuid.uuid4().hex[:8]
    temps = []
    try:
        for i, (old, _) in enumerate(pairs):
            tmp = f".fx-rename-{token}-{i}"
            os.rename(os.path.join(directory, old), os.path.join(directory, tmp))
            temps.append((old, tmp))
        done = []
        for (old, new), (_, tmp) in zip(pairs, temps):
            os.rename(os.path.join(directory, tmp), os.path.join(directory, new))
            done.append((old, new))
    except OSError as e:
        # undo whatever happened: finished renames, then remaining temporary names
        for old, tmp in temps:
            for candidate in (tmp,) + tuple(n for o, n in pairs if o == old):
                src = os.path.join(directory, candidate)
                if os.path.lexists(src) and not os.path.lexists(os.path.join(directory, old)):
                    try:
                        os.rename(src, os.path.join(directory, old))
                    except OSError:
                        pass
        raise BulkRenameError(e.strerror or str(e))
