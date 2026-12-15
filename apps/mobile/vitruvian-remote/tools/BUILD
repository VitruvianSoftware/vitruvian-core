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

# Release helpers for //apps/mobile/vitruvian-remote. Its own package so the app
# package's glob(["src/main/kotlin/**/*.kt"]) never sweeps them in. The launch
# test that used to live here is now //packages/android-launch-test.
#
# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

package(default_visibility = ["//apps/mobile/vitruvian-remote:__subpackages__"])

rust_library(
    name = "vitruvian_remote_tools_lib",
    srcs = [
        "src/lib.rs",
        "src/ownership_proof.rs",
        "src/publish.rs",
        "src/release_keygen.rs",
        "src/signing.rs",
        "src/verify_release.rs",
    ],
    crate_name = "vitruvian_remote_tools_lib",
    edition = "2021",
)

rust_binary(
    name = "publish",
    srcs = ["src/publish_main.rs"],
    edition = "2021",
    deps = [":vitruvian_remote_tools_lib"],
)

# Creates the release signing key, once: //apps/mobile/vitruvian-remote/docs/release-signing.md.
rust_binary(
    name = "release-keygen",
    srcs = ["src/release_keygen_main.rs"],
    edition = "2021",
    deps = [":vitruvian_remote_tools_lib"],
)

# The Android Developer Console's proof-of-key APK for registering the package.
rust_binary(
    name = "ownership-proof",
    srcs = ["src/ownership_proof_main.rs"],
    edition = "2021",
    deps = [":vitruvian_remote_tools_lib"],
)

# Checks the release phones are offered: the live feed, its APK, and the signer.
rust_binary(
    name = "verify-release",
    srcs = ["src/verify_release_main.rs"],
    edition = "2021",
    deps = [":vitruvian_remote_tools_lib"],
)

rust_test(
    name = "vitruvian_remote_tools_lib_test",
    size = "small",
    crate = ":vitruvian_remote_tools_lib",
    edition = "2021",
)
