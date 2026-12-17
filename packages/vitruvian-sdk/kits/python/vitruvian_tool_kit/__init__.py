# Copyright (c) 2026 VitruvianSoftware
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in
# all copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.
"""vitruvian-tool-kit: write a tool for Vitruvian Atrium in Python. See README.md.

Standard library only, Python 3.9 and later: the python3 that the Command Line
Tools put on every Mac, which is the one the app finds.
"""

from .generated.manifest import ToolManifest
from .generated.messages import (
    NoticeTap,
    RPCErrorObject,
    ShapeError,
    UIAction,
    UIBlock,
    UIChipOption,
    UIChoiceOption,
    UIImagePreview,
    UIListRow,
    UIText,
    UITree,
)
from .generated.methods import METHODS, PROTOCOL_VERSION, AppCalls, MethodInfo
from .panels import (
    Panel,
    PanelAnswer,
    PanelEvent,
    actions,
    button,
    chips,
    choice,
    divider,
    field,
    heading,
    image,
    link,
    list_,
    message,
    progress,
    row,
    spacer,
    text,
    toggle,
    tree,
)
from .tool import (
    App,
    AppUnreachable,
    CommandRefused,
    Feature,
    Handler,
    Refusal,
    RefusalCode,
    RPCErrorCode,
    Tool,
)
from .wire import MAX_LINE_BYTES, line_of, message_of

__all__ = [
    "METHODS",
    "MAX_LINE_BYTES",
    "PROTOCOL_VERSION",
    "App",
    "AppCalls",
    "AppUnreachable",
    "CommandRefused",
    "Feature",
    "Handler",
    "MethodInfo",
    "NoticeTap",
    "Panel",
    "PanelAnswer",
    "PanelEvent",
    "RPCErrorCode",
    "RPCErrorObject",
    "Refusal",
    "RefusalCode",
    "ShapeError",
    "Tool",
    "ToolManifest",
    "UIAction",
    "UIBlock",
    "UIChipOption",
    "UIChoiceOption",
    "UIImagePreview",
    "UIListRow",
    "UIText",
    "UITree",
    "actions",
    "button",
    "chips",
    "choice",
    "divider",
    "field",
    "heading",
    "image",
    "line_of",
    "link",
    "list_",
    "message",
    "message_of",
    "progress",
    "row",
    "spacer",
    "text",
    "toggle",
    "tree",
]
