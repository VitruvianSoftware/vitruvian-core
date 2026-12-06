import asyncio
import sys

if sys.platform == "win32":
    from .. import winput
else:
    from .. import linput as winput
from ..api import Plugin, action, button, field


class Keyboard(Plugin):
    id = "keyboard"
    name = "core.keyboard"
    icon = "keyboard"
    description = "core.shortcuts_and_text_typing"
    presets = [
        button("core.shortcut", "keyboard", "keyboard.hotkey", keys=""),
        button("core.text", "type", "keyboard.text", text=""),
        button("core.volume", "volume", "keyboard.hotkey", keys="volumeup"),
        button("core.volume_2", "volume", "keyboard.hotkey", keys="volumedown"),
        button("core.screenshot", "camera", "keyboard.hotkey", keys="win+shift+s"),
        button("core.desktop", "monitor", "keyboard.hotkey", keys="win+d"),
        button("core.copy", "copy", "keyboard.hotkey", keys="ctrl+c"),
        button("core.paste", "layers", "keyboard.hotkey", keys="ctrl+v"),
    ]

    @action(
        "hotkey",
        "core.send_a_shortcut",
        icon="keyboard",
        fields=[
            field(
                "keys",
                "core.shortcut",
                kind="keys",
                help="core.examples_ctrl_shift_m_alt_f4",
            ),
        ],
    )
    async def hotkey(self, keys=""):
        await asyncio.to_thread(winput.hotkey, keys)

    @action(
        "text",
        "core.type_text",
        icon="type",
        fields=[field("text", "core.text", kind="textarea")],
    )
    async def text(self, text=""):
        await asyncio.to_thread(winput.type_text, text)


class Mouse(Plugin):
    id = "mouse"
    name = "core.mouse"
    icon = "mouse"
    description = "core.clicks_scroll_wheel_and_pointer_movement"
    presets = [
        button("core.click", "mouse", "mouse.click", button="left", double=False),
        button("core.scroll", "chevron-down", "mouse.scroll", notches=-3),
    ]

    @action(
        "click",
        "core.click_2",
        icon="mouse",
        fields=[
            field(
                "button",
                "core.button",
                kind="select",
                choices=[
                    ["left", "core.left"],
                    ["right", "core.right"],
                    ["middle", "core.middle"],
                ],
                default="left",
            ),
            field("double", "core.double_click", kind="bool", default=False),
        ],
    )
    async def click(self, button="left", double=False):
        await asyncio.to_thread(winput.click, button, double)

    @action(
        "scroll",
        "core.scroll_2",
        icon="mouse",
        fields=[
            field(
                "notches",
                "core.notches_negative_to_scroll_down",
                kind="number",
                default=-3,
            ),
        ],
    )
    async def scroll(self, notches=-3):
        await asyncio.to_thread(winput.scroll, notches)

    @action(
        "move",
        "core.move_the_pointer",
        icon="mouse",
        fields=[
            field("x", "core.x", kind="number", default=0),
            field("y", "core.y", kind="number", default=0),
            field(
                "relative",
                "core.relative_to_the_current_position",
                kind="bool",
                default=False,
            ),
        ],
    )
    async def move(self, x=0, y=0, relative=False):
        await asyncio.to_thread(winput.move, x, y, relative)
