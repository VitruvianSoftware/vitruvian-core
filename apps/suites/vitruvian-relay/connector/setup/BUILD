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

# //apps/suites/vitruvian-relay/connector/setup: the Vitruvian Desktop Relay setup
# window. A small SwiftUI app that vrelay ships in Contents/Helpers/ of its own app
# and opens for `vrelay permissions`. It shows the shared MacPermissions window,
# filled with the permissions the relay agent needs.
#
#   bazel build --config=macos-app //apps/suites/vitruvian-relay/connector/setup:VitruvianDesktopRelaySetup
#   bazel test  --config=macos-app //apps/suites/vitruvian-relay/connector/setup/...
#
# Swift has no Gazelle, so this file is hand-written. Everything here is macOS-only
# and the app is `manual`; the rest is compatible only with the Apple toolchain, so a
# Linux `bazel build //...` skips it.

load("@build_bazel_rules_apple//apple:macos.bzl", "macos_application")
load("@build_bazel_rules_swift//swift:swift_library.bzl", "swift_library")
load("//tools/apple:defs.bzl", "APPLE_TOOLCHAIN_ONLY")
load("//tools/swift-test-preferences:defs.bzl", "swift_test")

# The names the window asks with. vrelay's own tests check that it takes them.
# Not named .txt: CI takes a change to only .txt files for docs, and runs no tests.
exports_files(
    ["ask-keys.list"],
    visibility = ["//apps/suites/vitruvian-relay/connector:__pkg__"],
)

# What the window shows and how it reaches vrelay: the rows, the bridge, the asker.
# Swift 6 mode, as the MacPermissions package and the other Swift apps.
swift_library(
    name = "VrelaySetupCore",
    srcs = glob(["Sources/VrelaySetupCore/**/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "VrelaySetupCore",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = ["//packages/macos-permissions:MacPermissions"],
)

# The @main app. Kept apart from the core so the tests link without a second main.
swift_library(
    name = "VrelaySetupLib",
    srcs = glob(["Sources/VrelaySetup/**/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "VrelaySetup",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":VrelaySetupCore",
        "//packages/macos-permissions:MacPermissions",
    ],
)

swift_test(
    name = "VrelaySetupTests",
    size = "small",
    srcs = glob(["Tests/**/*.swift"]),
    data = [
        "Info.plist",
        "ask-keys.list",
    ],
    features = ["swift.enable_v6"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":VrelaySetupCore",
        "//packages/macos-permissions:MacPermissions",
    ],
)

# bazel-bin/apps/suites/vitruvian-relay/connector/setup/VitruvianDesktopRelaySetup.zip,
# holding "Vitruvian Desktop Relay Setup.app". `manual` because macos_application
# transitions to a darwin platform, so target_compatible_with cannot keep it out of a
# Linux `//...`. Ad-hoc signed here; the release signs it again before the outer app.
macos_application(
    name = "VitruvianDesktopRelaySetup",
    bundle_id = "dev.vitruvian.vrelay.setup",
    bundle_name = "Vitruvian Desktop Relay Setup",
    executable_name = "VitruvianDesktopRelaySetup",
    infoplists = ["Info.plist"],
    minimum_os_version = "14.0",
    # The app's icon is the connector's own, used by label and not copied.
    resources = ["//apps/suites/vitruvian-relay/connector/scripts:macos/AppIcon.icns"],
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    visibility = ["//apps/suites/vitruvian-relay:__subpackages__"],
    deps = [":VrelaySetupLib"],
)
