from dataclasses import replace
from uuid import uuid4

from .store import Session

DIMENSIONS = ("app", "category", "project", "language", "editor", "branch", "game", "file")


class Timeline:
    def __init__(self):
        self.row = None
        self.finished = []
        self.saved_end = None
        self.seen = None

    def stop(self):
        if self.row and self.row.end > self.row.start and self.row.end != self.saved_end:
            self.finished.append(self.row)
        self.row = self.saved_end = self.seen = None

    def observe(self, at, context, *, idle_for=0, interrupted=False):
        if interrupted or (self.seen is not None and at < self.seen):
            self.stop()
        kind = "idle" if idle_for > 0 else "active"
        fields = {k: (context or {}).get(k, "") if kind == "active" else "" for k in DIMENSIONS}
        boundary = at
        if kind == "idle" and self.seen is not None:
            boundary = min(at, max(self.seen, at - idle_for))
        if self.row and self.row.kind == kind and all(getattr(self.row, k) == v for k, v in fields.items()) and (context or idle_for > 0):
            self.row = replace(self.row, end=at)
        else:
            if self.row:
                self.row = replace(self.row, end=max(self.row.end, boundary))
                self.stop()
            if context or idle_for > 0:
                self.row = Session(uuid4().hex, boundary, at, kind=kind, **fields)
        self.seen = at

    def pending(self):
        active = self.row and self.row.end > self.row.start and self.row.end != self.saved_end
        return [*self.finished, *([self.row] if active else [])]

    def ack(self):
        self.finished.clear()
        if self.row:
            self.saved_end = self.row.end
