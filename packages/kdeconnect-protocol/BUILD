# Copyright (c) 2026 VitruvianSoftware
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in all
# all copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

"""Clean-room MIT Rust implementation of the KDE Connect v7/v8 LAN protocol."""

# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_clippy", "rust_library", "rust_test")
load("//tools/pipeline:defs.bzl", "pipeline_unit")

rust_library(
    name = "kdeconnect_protocol",
    srcs = [
        "src/error.rs",
        "src/identity.rs",
        "src/lib.rs",
        "src/packet.rs",
        "src/pair.rs",
        "src/tls.rs",
        "src/transfer.rs",
    ],
    crate_name = "kdeconnect_protocol",
    crate_root = "src/lib.rs",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    visibility = ["//visibility:public"],
    deps = [
        "@crates//:base64-0.22.1",
        "@crates//:hex-0.4.3",
        "@crates//:ring-0.17.14",
        "@crates//:rustls",
        "@crates//:serde",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "kdeconnect_protocol_test",
    size = "small",
    crate = ":kdeconnect_protocol",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
)

rust_clippy(
    name = "kdeconnect_protocol_clippy",
    testonly = True,
    deps = [
        ":kdeconnect_protocol",
        ":kdeconnect_protocol_test",
    ],
)

test_suite(
    name = "unit_tests",
    tests = [":kdeconnect_protocol_test"],
)

pipeline_unit(
    name = "kdeconnect-protocol",
    persona = "backend",
    runner = "ubuntu-26.04",
    test_targets = [
        ":unit_tests",
        ":kdeconnect_protocol_clippy",
    ],
    tier = "L1",
    timeout_minutes = 15,
)
