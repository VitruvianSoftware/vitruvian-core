#!/usr/bin/env bash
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

# Runs tests/e2e.mjs against an assembled extension in Chrome.
#   bazel run //apps/extensions/chrome/vitruvian-userkit:e2e -- <extension dir>
#   tests/e2e.sh <extension dir>        # on the mirror, which has no Bazel
# CHROME_BIN picks the browser (default: google-chrome). Needs Node 22+ and Chrome 137+.
set -euo pipefail
here="$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")" && pwd)"
ext="${1:?usage: e2e.sh <extension dir>}"
# Under `bazel run`, the repo's hermetic Chrome for Testing (see BUILD) unless CHROME_BIN is set.
if [ -z "${CHROME_BIN:-}" ] && [ -n "${USERKIT_HERMETIC_CHROME:-}" ] && [ -x "$USERKIT_HERMETIC_CHROME" ]; then
	CHROME_BIN="$(readlink -f "$USERKIT_HERMETIC_CHROME")"
	export CHROME_BIN
fi
case "$ext" in /*) ;; *) ext="${BUILD_WORKING_DIRECTORY:-$PWD}/$ext" ;; esac
exec node "$here/e2e.mjs" "$ext"
