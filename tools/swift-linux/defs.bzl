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

"""Compiles Swift on Linux, where every swift_library here is skipped.

Each swift_library in this repository is Apple-only (APPLE_TOOLCHAIN_ONLY in
//tools/apple:defs.bzl), so a Linux build skips it and a Swift compile error
shows up only in a macOS CI lane. `swift_linux_module` compiles the same
sources with swift.org's Linux toolchain (@swift_linux_x86_64, pinned in
MODULE.bazel) far enough to catch those errors: `swiftc -c` runs the type
checker and the mandatory SIL passes, where Swift 6's data-race checks
live, and emits the module for the modules that import it. Nothing is linked
and nothing runs.

Apple-only frameworks are not on Linux. Code that uses one keeps it behind
`#if canImport(...)`; the little the portable code needs from CryptoKit and
SQLite3 comes from the stand-ins in //tools/swift-linux/shims.
"""

SwiftLinuxModuleInfo = provider(
    doc = "What a Swift module that imports this one needs to compile on Linux.",
    fields = {
        "c_include_dirs": "depset of directories with C module maps, passed as -Xcc -I",
        "files": "depset of every file behind both search paths",
        "search_dirs": "depset of directories with .swiftmodule files, passed as -I",
    },
)

def _merge(deps, search_dirs = [], c_include_dirs = [], files = []):
    infos = [dep[SwiftLinuxModuleInfo] for dep in deps]
    return SwiftLinuxModuleInfo(
        c_include_dirs = depset(c_include_dirs, transitive = [i.c_include_dirs for i in infos]),
        files = depset(files, transitive = [i.files for i in infos]),
        search_dirs = depset(search_dirs, transitive = [i.search_dirs for i in infos]),
    )

def _swift_linux_c_module_impl(ctx):
    directory = "/".join([part for part in [
        ctx.label.workspace_root,
        ctx.label.package,
        ctx.attr.include_dir,
    ] if part])
    return [_merge([], c_include_dirs = [directory], files = ctx.files.hdrs)]

swift_linux_c_module = rule(
    implementation = _swift_linux_c_module_impl,
    doc = "A directory with a C module map that Swift modules import on Linux.",
    attrs = {
        "hdrs": attr.label_list(
            allow_files = True,
            doc = "The module map and every header it reaches.",
            mandatory = True,
        ),
        "include_dir": attr.string(
            doc = "The directory holding module.modulemap, relative to this package.",
        ),
    },
    provides = [SwiftLinuxModuleInfo],
)

def _swift_linux_module_impl(ctx):
    module = ctx.attr.module_name
    directory = ctx.label.name + ".linux"
    swiftmodule = ctx.actions.declare_file("{}/{}.swiftmodule".format(directory, module))
    obj = ctx.actions.declare_file("{}/{}.o".format(directory, module))
    cache = ctx.actions.declare_directory(directory + "/module-cache")
    deps = _merge(ctx.attr.deps)

    args = ctx.actions.args()
    args.add("-c")
    args.add("-wmo")
    args.add("-Onone")
    args.add("-module-name", module)
    args.add("-swift-version", ctx.attr.swift_version)
    if not ctx.attr.executable:
        args.add("-parse-as-library")
    if ctx.attr.testable:
        args.add("-enable-testing")
    args.add("-emit-module")
    args.add("-emit-module-path", swiftmodule)
    args.add("-avoid-emit-module-source-info")
    args.add("-o", obj)
    args.add("-module-cache-path", cache.path)

    # Warnings differ between Linux and macOS (deprecations, unused results
    # of APIs only one side has); the macOS build reports them. This catches
    # errors.
    args.add("-suppress-warnings")
    args.add_all(ctx.attr.defines, before_each = "-D")
    args.add_all(deps.search_dirs, before_each = "-I")
    args.add_all(deps.c_include_dirs, format_each = "-I%s", before_each = "-Xcc")
    args.add_all(ctx.files.srcs)

    ctx.actions.run(
        executable = ctx.executable._swiftc,
        arguments = [args],
        inputs = depset(ctx.files.srcs, transitive = [deps.files, depset(ctx.files._toolchain)]),
        outputs = [swiftmodule, obj, cache],
        mnemonic = "SwiftLinuxCompile",
        progress_message = "Compiling Swift module " + module + " for Linux (%{label})",
    )

    return [
        DefaultInfo(files = depset([swiftmodule])),
        _merge(ctx.attr.deps, search_dirs = [swiftmodule.dirname], files = [swiftmodule]),
    ]

swift_linux_module = rule(
    implementation = _swift_linux_module_impl,
    doc = """Compiles a Swift module with the Linux toolchain, to catch compile errors.

Declare one beside a swift_library, from the same sources, with
`swift_linux_module` targets for its Swift dependencies and
`swift_linux_c_module` targets for its C ones. Building it fails on any error
the compiler reports; `build_test` turns that into a test.""",
    attrs = {
        "defines": attr.string_list(doc = "Compilation conditions, passed with -D."),
        "deps": attr.label_list(
            doc = "The swift_linux_module and swift_linux_c_module targets it imports.",
            providers = [SwiftLinuxModuleInfo],
        ),
        "executable": attr.bool(
            default = False,
            doc = "The sources hold top-level code (main.swift), so -parse-as-library is left off.",
        ),
        "module_name": attr.string(doc = "The module's name, as its swift_library has it.", mandatory = True),
        "srcs": attr.label_list(allow_files = [".swift"], doc = "The module's Swift sources.", mandatory = True),
        "swift_version": attr.string(
            default = "6",
            doc = "The language mode: 6 for a swift_library with swift.enable_v6, otherwise 5.",
            values = ["5", "6"],
        ),
        "testable": attr.bool(
            default = False,
            doc = "Compile with -enable-testing, for a module that tests reach with @testable import.",
        ),
        "_swiftc": attr.label(
            allow_single_file = True,
            cfg = "exec",
            default = "@swift_linux_x86_64//:usr/bin/swiftc",
            executable = True,
        ),
        "_toolchain": attr.label(
            cfg = "exec",
            default = "@swift_linux_x86_64//:toolchain",
        ),
    },
    provides = [SwiftLinuxModuleInfo],
)

# Linux on x86_64 is the one platform swift.org's toolchain is pinned for.
SWIFT_LINUX_ONLY = [
    "@platforms//os:linux",
    "@platforms//cpu:x86_64",
]
