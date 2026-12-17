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
#
# Formal monorepo architectural layer definitions and package groups.

PLATFORM_TOOLS_PACKAGES = [
    "//tools/...",
    "//.aspect/...",
    "//",
]

INFRASTRUCTURE_PACKAGES = [
    "//infrastructure/...",
    "//gitops/...",
]

SHARED_PACKAGES = [
    "//packages/...",
]

APPLICATION_PACKAGES = [
    "//apps/...",
]

LAYER_PLATFORM_TOOLS = 0
LAYER_INFRA = 1
LAYER_SHARED_PACKAGES = 2
LAYER_APPS = 3

LAYER_NAMES = {
    LAYER_PLATFORM_TOOLS: "platform_tools",
    LAYER_INFRA: "infra",
    LAYER_SHARED_PACKAGES: "shared_packages",
    LAYER_APPS: "apps",
}
