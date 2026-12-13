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

"""Unit tests for DashHub agents approval_hook.py reply handling."""

import importlib.util
from pathlib import Path
import unittest

_HOOK_PATH = (
    Path(__file__).resolve().parent.parent
    / "upstream"
    / "plugins"
    / "agents"
    / "approval_hook.py"
)
_SPEC = importlib.util.spec_from_file_location("agents_approval_hook", _HOOK_PATH)
assert _SPEC is not None and _SPEC.loader is not None
_HOOK = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(_HOOK)


class ApprovalHookReplyTest(unittest.TestCase):
    def test_antigravity_pretooluse_does_not_force_ask(self):
        self.assertEqual(_HOOK.reply("antigravity", "PreToolUse", None), {})
        self.assertEqual(_HOOK.reply("antigravity", "PostToolUse", None), {})
        self.assertEqual(_HOOK.reply("antigravity", "UserPromptSubmit", None), {})
        self.assertEqual(_HOOK.reply("antigravity", "Stop", None), {})

    def test_gemini_returns_empty_dict(self):
        self.assertEqual(_HOOK.reply("gemini", "BeforeTool", None), {})

    def test_copilot_permission_request(self):
        self.assertEqual(
            _HOOK.reply("copilot", "PermissionRequest", None),
            {"permissionDecision": "ask"},
        )
        self.assertEqual(
            _HOOK.reply(
                "copilot",
                "PermissionRequest",
                {"hookSpecificOutput": {"decision": {"behavior": "allow"}}},
            ),
            {"permissionDecision": "allow"},
        )
        self.assertEqual(_HOOK.reply("copilot", "PostToolUse", None), {})


if __name__ == "__main__":
    unittest.main()
