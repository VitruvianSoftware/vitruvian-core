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

"""Multi-ABI Android APK packaging transition for Vitruvian Wand (`arm64-v8a` + `armeabi-v7a` by default)."""

load("@rules_android//providers:providers.bzl", "ApkInfo")

_RELEASE_PLATFORMS = [
    "@rules_android//:arm64-v8a",
    "@rules_android//:armeabi-v7a",
]

def _multi_abi_android_transition_impl(_settings, attr):
    return {
        "//command_line_option:android_platforms": attr.platforms,
    }

_multi_abi_android_transition = transition(
    implementation = _multi_abi_android_transition_impl,
    inputs = [],
    outputs = ["//command_line_option:android_platforms"],
)

def _vitruvian_vitruvian_wand_multi_abi_apk_impl(ctx):
    dep = ctx.attr.apk[0]
    apk_info = dep[ApkInfo]
    out_apk = ctx.outputs.out_apk
    ctx.actions.symlink(
        output = out_apk,
        target_file = apk_info.signed_apk,
    )
    return [
        DefaultInfo(files = depset([out_apk])),
        apk_info,
    ]

vitruvian_wand_multi_abi_apk = rule(
    implementation = _vitruvian_vitruvian_wand_multi_abi_apk_impl,
    attrs = {
        "apk": attr.label(
            mandatory = True,
            cfg = _multi_abi_android_transition,
            providers = [ApkInfo],
        ),
        "platforms": attr.string_list(
            default = _RELEASE_PLATFORMS,
            doc = "The --android_platforms the APK is built for. The default is the release set; the launch test adds x86_64 for the CI emulator.",
        ),
        "_allowlist_function_transition": attr.label(
            default = "@bazel_tools//tools/allowlists/function_transition_allowlist",
        ),
    },
    outputs = {
        "out_apk": "%{name}.apk",
    },
)
