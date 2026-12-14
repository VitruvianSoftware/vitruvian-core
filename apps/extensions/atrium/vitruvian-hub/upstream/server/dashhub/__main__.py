import faulthandler
import os
import shutil
import sys
import threading
import time

from .paths import LOG


LIMIT = 1_000_000
KEEP_OLD = 14 * 86400


class Stamped:
    def __init__(self, file, old=None):
        self.file = file
        self.old = old
        self.fresh = True
        self.size = os.fstat(file.fileno()).st_size
        self.lock = threading.RLock()

    def write(self, text):
        with self.lock:
            for line in text.splitlines(keepends=True):
                if self.fresh:
                    self.file.write(time.strftime("%Y-%m-%d %H:%M:%S "))
                    self.size += 20
                self.file.write(line)
                self.fresh = line.endswith("\n")
            self.size += len(text)
            if self.old and self.fresh and self.size > LIMIT:
                self.turn()
        return len(text)

    def turn(self):
        # Copied then emptied in place: faulthandler writes to this same handle, and Windows will not rename an open file.
        try:
            self.file.flush()
            shutil.copyfile(self.file.name, self.old)
            self.file.truncate(0)
        except OSError:
            pass
        self.size = 0

    def __getattr__(self, name):
        return getattr(self.file, name)


def run_script():
    import runpy

    from .paths import PLUGINS

    i = sys.argv.index("--script")
    path = (PLUGINS / sys.argv[i + 1]).resolve()
    if PLUGINS.resolve() not in path.parents or path.suffix != ".py" or not path.is_file():
        sys.exit(f"Unknown script: {sys.argv[i + 1]}")
    sys.argv = [str(path), *sys.argv[i + 2:]]
    runpy.run_path(str(path), run_name="__main__")


def main():
    from multiprocessing import freeze_support

    freeze_support()
    if sys.argv[1:] == ["--vision-worker"]:
        from .vision_worker import run_stdio

        return run_stdio()
    if "--script" in sys.argv:
        return run_script()
    managed = "--managed" in sys.argv
    if managed:
        LOG.parent.mkdir(parents=True, exist_ok=True)
        old = LOG.with_suffix(".old.log")
        try:
            if time.time() - old.stat().st_mtime > KEEP_OLD:
                old.unlink()
        except OSError:
            pass
        log = open(LOG, "a", encoding="utf-8", buffering=1)
        faulthandler.enable(log)
        sys.stdout = sys.stderr = Stamped(log, old)
        if os.environ.get("DASHHUB_LAST_EXIT"):
            print(f"The previous server stopped: {os.environ.pop('DASHHUB_LAST_EXIT')}.")
    from .web import serve

    serve(managed)


if __name__ == "__main__":
    main()
