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

# Starts `vrelay mcp` for the Claude Desktop extension: the vrelay that is
# installed on this Mac, so it is always the version the connector runs, and a
# clear message when there is none. Run by /bin/sh (manifest.json), so it
# needs no executable bit. The three lines below are the same command every
# other manifest in this plugin runs (agents_tests holds that).
v="$HOME/.local/share/vrelay/vrelay"
[ -x "$v" ] || v="$(command -v vrelay)" || {
	echo "vitruvian-desktop-relay-mcp: the vrelay connector is not installed. Install it: https://github.com/VitruvianSoftware/vitruvian-core/tree/main/apps/suites/vitruvian-relay/connector#install-and-remove" >&2
	exit 127
}
exec "$v" mcp
