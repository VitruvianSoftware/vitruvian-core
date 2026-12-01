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

Put define_kt_toolchain here, not in //tools/toolchains. This package is not
registered yet: the change that declares the first toolchain here also adds
"//tools/toolchains/kotlin:all" to register_toolchains in MODULE.bazel, which
puts it ahead of rules_kotlin's own default. Until then rules_kotlin's default
applies. (Registering it ahead of time would change MODULE.bazel, and a
MODULE.bazel change runs every unit.) //tools/conformance:check fails if a
toolchain is declared here and not registered.
"""
