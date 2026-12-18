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

# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_clippy", "rust_library", "rust_test")
load("//tools/pipeline:defs.bzl", "pipeline_unit")

# Installs vrelay as a signed LaunchAgent for the person running it:
#   bazel run //apps/suites/vitruvian-relay/connector/scripts:install [-- --unsigned] [-- --node <path>]
#   bazel run //apps/suites/vitruvian-relay/connector/scripts:uninstall
# What goes where is in src/lib.rs. The same `install` binary ships in the
# release tarball, where `install --from <folder>` installs that release.
#
# The release tarball and its checksum (src/package.rs). The release workflow
# runs it with `-c opt` and `--sign`; unsigned it is what the tests run:
#   bazel run -c opt //apps/suites/vitruvian-relay/connector/scripts:package -- --out <dir> [--sign]
# and `:publish` attaches what it wrote to the release.

# The app icon, used by label by the setup app (../setup) so it is not copied.
exports_files(
    ["macos/AppIcon.icns"],
    visibility = ["//apps/suites/vitruvian-relay:__subpackages__"],
)

_DEPS = [
    "//apps/suites/vitruvian-relay/connector:vitruvian_relay_connector",
    "@crates//:libc",
    "@crates//:serde_json",
]

rust_library(
    name = "vrelay_install",
    srcs = [
        "src/bundle.rs",
        "src/bundle_tests.rs",
        "src/layout.rs",
        "src/lib.rs",
        "src/mcpb.rs",
        "src/mcpb_tests.rs",
        "src/package.rs",
        "src/package_tests.rs",
        "src/payload.rs",
        "src/payload_tests.rs",
        "src/publish.rs",
        "src/publish_tests.rs",
        "src/server_json_tests.rs",
        "src/tests.rs",
        "src/workflow_tests.rs",
    ],
    compile_data = [
        "com.vitruvian.vrelay.plist",
        "com.vitruvian.vrelay.update.plist",
        "macos/AppIcon.icns",
        "macos/Info.plist.in",
        "macos/vrelay.entitlements",
        "src/search_probe.mjs",
    ],
    crate_name = "vrelay_install",
    crate_root = "src/lib.rs",
    edition = "2021",
    deps = _DEPS,
)

rust_binary(
    name = "install",
    srcs = ["src/main.rs"],
    crate_root = "src/main.rs",
    data = [
        "com.vitruvian.vrelay.plist",
        "com.vitruvian.vrelay.update.plist",
        "//apps/suites/vitruvian-relay/connector:vrelay",
        "//apps/suites/vitruvian-relay/connector/dc:desktop_commander",
    ],
    edition = "2021",
    deps = _DEPS + [":vrelay_install"],
)

# The release tarball: vrelay, Vitruvian Desktop Relay.app (src/bundle.rs), install,
# both plists, desktop-commander's node_modules and, once connector/plugin/
# exists, plugin/. The plugin
# folder's files come from the connector's `plugin_files` filegroup, so adding
# the folder needs no change here.
rust_binary(
    name = "package",
    srcs = ["src/package_main.rs"],
    crate_root = "src/package_main.rs",
    data = [
        "com.vitruvian.vrelay.plist",
        "com.vitruvian.vrelay.update.plist",
        ":install",
        "//apps/suites/vitruvian-relay/connector:plugin_files",
        "//apps/suites/vitruvian-relay/connector:vrelay",
        "//apps/suites/vitruvian-relay/connector/dc:desktop_commander",
    ],
    edition = "2021",
    visibility = ["//apps/suites/vitruvian-relay/connector/dc:__pkg__"],
    deps = _DEPS + [":vrelay_install"],
)

# Attaches package's two files to the GitHub release and checks GitHub lists
# them (src/publish.rs); the release workflow runs it after notarising:
#   bazel run //apps/suites/vitruvian-relay/connector/scripts:publish -- --tag <tag> --dir <dir>
rust_binary(
    name = "publish",
    srcs = ["src/publish_main.rs"],
    crate_root = "src/publish_main.rs",
    edition = "2021",
    deps = _DEPS + [":vrelay_install"],
)

rust_binary(
    name = "uninstall",
    srcs = ["src/main.rs"],
    crate_root = "src/main.rs",
    edition = "2021",
    rustc_env = {"VRELAY_SCRIPT": "uninstall"},
    deps = _DEPS + [":vrelay_install"],
)

# Against fakes in a temporary home: no launchd, no keychain, no npm fetch.
rust_test(
    name = "vrelay_install_test",
    size = "small",
    crate = ":vrelay_install",
    # mcpb_tests checks the real Claude Desktop extension's files;
    # server_json_tests the registry entry against the release it describes.
    data = [
        "//:vrelay_release_workflow",
        "//apps/suites/vitruvian-relay/connector:README.md",
        "//apps/suites/vitruvian-relay/connector:plugin_files",
        "//apps/suites/vitruvian-relay/connector:release-please-config.json",
        "//apps/suites/vitruvian-relay/connector:server.json",
        "//apps/suites/vitruvian-relay/connector:src/version.rs",
    ],
)

# Clippy over the code and its tests; a lint error fails the unit.
rust_clippy(
    name = "vrelay_install_clippy",
    testonly = True,
    deps = [
        ":install",
        ":package",
        ":publish",
        ":uninstall",
        ":vrelay_install",
        ":vrelay_install_test",
    ],
)

test_suite(
    name = "unit_tests",
    tests = [":vrelay_install_test"],
)

# The placement against the real pinned package (a ~600-package fetch on a
# cold cache), and the search check run by the hermetic Node. It builds only layout.rs, so it runs with dc/'s own unit
# (connector/dc/BUILD), not on every connector change.
rust_test(
    name = "package_layout_test",
    size = "medium",
    srcs = [
        "src/layout.rs",
        "src/package_test.rs",
    ],
    compile_data = ["src/search_probe.mjs"],
    crate_root = "src/package_test.rs",
    data = [
        "//apps/suites/vitruvian-relay/connector/dc:desktop_commander",
        "@nodejs_toolchains//:resolved_toolchain",
    ],
    edition = "2021",
    env = {"VRELAY_TEST_NODE": "$(NODE_PATH)"},
    toolchains = ["@nodejs_toolchains//:resolved_toolchain"],
    visibility = ["//apps/suites/vitruvian-relay/connector/dc:__pkg__"],
)

# The real `package` target, unsigned: the tarball and checksum it writes (a
# ~600-package fetch, so it runs with dc/'s unit, like the placement test).
# Large: each package run copies, seals and packs desktop-commander's ~93,000
# files (756 MB), twice a run, and the test unpacks and hashes them again.
# The time goes on the disk, so it grows with whatever else is writing: on a
# busy Mac it ran past medium's 300 s in 10 of 10 runs.
rust_test(
    name = "package_tarball_test",
    size = "large",
    srcs = [
        "src/layout.rs",
        "src/package_tarball_test.rs",
    ],
    crate_root = "src/package_tarball_test.rs",
    data = [
        ":package",
        "//apps/suites/vitruvian-relay/connector:src/version.rs",
        "//apps/suites/vitruvian-relay/connector/dc:desktop_commander",
        "@nodejs_toolchains//:resolved_toolchain",
    ],
    edition = "2021",
    env = {"VRELAY_TEST_NODE": "$(NODE_PATH)"},
    toolchains = ["@nodejs_toolchains//:resolved_toolchain"],
    visibility = ["//apps/suites/vitruvian-relay/connector/dc:__pkg__"],
    deps = _DEPS,
)

rust_clippy(
    name = "package_tarball_clippy",
    testonly = True,
    visibility = ["//apps/suites/vitruvian-relay/connector/dc:__pkg__"],
    deps = [":package_tarball_test"],
)

# Clippy for the placement test, which runs in dc/'s unit.
rust_clippy(
    name = "package_layout_clippy",
    testonly = True,
    visibility = ["//apps/suites/vitruvian-relay/connector/dc:__pkg__"],
    deps = [":package_layout_test"],
)

pipeline_unit(
    name = "vrelay-install",
    persona = "backend",
    runner = "ubuntu-26.04",
    test_targets = [
        ":unit_tests",
        ":vrelay_install_clippy",
    ],
    tier = "L1",
    timeout_minutes = 15,
)
