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

"""The Kotlin toolchain, in a package of its own.

A change here reaches only the packages that compile Kotlin. The presubmit
planner (tools/pipeline/plan, SCOPED_TOOLCHAINS in gates.rs) runs the units of
every package whose BUILD file names rules_kotlin, and nothing else. A
change to the shared //tools/toolchains package runs every unit instead.

Put define_kt_toolchain here, not in //tools/toolchains. MODULE.bazel
registers "//tools/toolchains/kotlin:all", which puts it ahead of
rules_kotlin's own default. //tools/conformance:check fails if a toolchain is
declared here and not registered.
"""

load("@rules_kotlin//kotlin:core.bzl", "define_kt_toolchain")

# Kotlin compiles for JVM 11. Compose 1.13 ships class files built for JVM 11
# and inlines them into our code, and Kotlin refuses to inline bytecode from a
# newer target than the one it is producing; rules_kotlin's default target is
# 1.8 ("cannot inline bytecode built with JVM target 11 into bytecode that is
# being built with JVM target 1.8"). Android's D8 desugars 11 for every minSdk
# we ship, and the Java toolchain here is 17, so nothing else changes.
define_kt_toolchain(
    name = "kotlin_toolchain",
    jvm_target = "11",
)
