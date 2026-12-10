import faulthandler
import os
import sys
import time

from .paths import LOG


class Stamped:
    def __init__(self, file):
        self.file = file
        self.fresh = True

    def write(self, text):
        for line in text.splitlines(keepends=True):
            if self.fresh:
                self.file.write(time.strftime("%Y-%m-%d %H:%M:%S "))
            self.file.write(line)
            self.fresh = line.endswith("\n")
        return len(text)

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
        if LOG.exists() and LOG.stat().st_size > 1_000_000:
            LOG.replace(LOG.with_suffix(".old.log"))
        log = open(LOG, "a", encoding="utf-8", buffering=1)
        faulthandler.enable(log)
        sys.stdout = sys.stderr = Stamped(log)
        if os.environ.get("DASHHUB_LAST_EXIT"):
            print(f"The previous server stopped: {os.environ.pop('DASHHUB_LAST_EXIT')}.")
    from .web import serve

    serve(managed)


if __name__ == "__main__":
    main()
