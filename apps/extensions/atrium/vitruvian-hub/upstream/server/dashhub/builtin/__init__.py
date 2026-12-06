import sys

from .flow import Flow
from .sound import Sound
from .system import System
from .timers import Timers

BUILTIN = [Flow, Sound, System, Timers]
if sys.platform == "win32":
    from .inputs import Keyboard, Mouse
    from .windows import Windows

    BUILTIN[1:1] = [Windows, Keyboard, Mouse]
elif sys.platform.startswith("linux"):
    from .inputs import Keyboard, Mouse
    from .linux import Linux

    BUILTIN[1:1] = [Linux, Keyboard, Mouse]
elif sys.platform == "darwin":
    from .macos import MacOS

    BUILTIN[1:1] = [MacOS]
