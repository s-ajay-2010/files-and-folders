"""A simple undo history for file changes made in fx.

Each entry is a label and a function that reverses the change. Undo runs
the newest one; if reversing fails (say, a restored name is taken again),
the entry is dropped and the error is reported."""


class UndoStack:
    LIMIT = 50

    def __init__(self):
        self.entries = []

    def push(self, label, reverse):
        self.entries.append((label, reverse))
        del self.entries[:-self.LIMIT]

    def __bool__(self):
        return bool(self.entries)

    def peek(self):
        return self.entries[-1][0] if self.entries else None

    def undo(self):
        """Reverse the newest change. Returns its label; exceptions propagate."""
        label, reverse = self.entries.pop()
        reverse()
        return label
