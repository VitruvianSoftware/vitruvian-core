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


"""Per-display keys for Cast displays. Vitruvian Hub only (see local-changes.tsv).

DashHub trusts a Cast display by its network address alone. That is enough for
music and lights, but not for approving Claude Code's tool calls: a device that
later gets the display's address (a DHCP lease handed on, or someone on the
network faking it) would be trusted too. So each registered display also gets a
key, carried in the address Hub casts to it (`k=`), which only Hub can make.

The key is an HMAC of the display's address under the Hub's admin token, which
Vitruvian Hub's supervisor makes fresh each time Atrium starts it and never
shows to a screen. HMAC with its own label means a key reveals nothing about the
token or another display's key. With no admin token (plain DashHub) there are no
keys and nothing changes.

What a key does not stop: the page talks to Hub over plain http on the home
network, so someone able to read that traffic can copy the key.
"""

import hashlib
import hmac
import os

PARAM = "k"
HEADER = "X-Vitruvian-Screen-Key"
UNKEYED = "#unkeyed"
_LABEL = b"vitruvian-hub screen key v1\0"


def key(ip):
    """The key for the display at `ip`, or "" when keys are off."""
    secret = os.environ.get("VITRUVIAN_HUB_ADMIN_TOKEN", "")
    if not secret or not ip:
        return ""
    return hmac.new(secret.encode(), _LABEL + str(ip).encode(), hashlib.sha256).hexdigest()[:32]


def valid(ip, given):
    """Whether `given` is the key for `ip`. Always False when keys are off."""
    expected = key(ip)
    return bool(expected) and isinstance(given, str) and hmac.compare_digest(given.encode(), expected.encode())


def mark(ip, query, seen):
    """What a page shows (cast.shown), marked when it lacks its display's key.

    CastKeeper reloads a display whose page doesn't show what it should, so a
    display cast before keys existed, or with an old key, is recast with its key.
    """
    return seen if not key(ip) or valid(ip, query.get(PARAM)) else seen + UNKEYED
