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

"""Vitruvian Pilot extension (dev.vitruvian.pilot): a voice and screen agent built on Freefall.

Hand-written: Gazelle has no Swift or Rust here. Swift/macOS targets are tagged
`manual` and constrained to Apple toolchains so Linux `bazel test //...` runs the
platform-independent version, publisher and upstream checks while the macOS
pipeline unit (`xcode-27`) builds and tests Swift, conformance, and minos.

Upstream's macOS client (`upstream/app/Sources/Freefall{Core,Client}`) is
compiled as is, in Swift 5 mode as upstream builds it, and linked into bin/tool.
Its Python brain is not vendored: it is being replaced by Rust behind the
protocol in `upstream/protocol/` (see README.md).
"""

# gazelle:ignore

load("@build_bazel_rules_swift//swift:swift_binary.bzl", "swift_binary")
load("@build_bazel_rules_swift//swift:swift_library.bzl", "swift_library")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("//packages/upstream-track:defs.bzl", "upstream_tracking")
load("//tools/apple:defs.bzl", "APPLE_TOOLCHAIN_ONLY")
load("//tools/swift-test-preferences:defs.bzl", "swift_test")
load(":tool_folder.bzl", "vitruvian_pilot_folder")

package(default_visibility = ["//apps/extensions/atrium/vitruvian-pilot:__subpackages__"])

MACOS_ONLY = ["@platforms//os:macos"]

# Upstream Freefall: protocol, parser, mapping, safety (pure Foundation).
swift_library(
    name = "FreefallCore",
    srcs = glob(["upstream/app/Sources/FreefallCore/**/*.swift"]),
    module_name = "FreefallCore",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
)

# Upstream Freefall: capture, accessibility, input, overlay (macOS frameworks).
swift_library(
    name = "FreefallClient",
    srcs = glob(["upstream/app/Sources/FreefallClient/**/*.swift"]),
    module_name = "FreefallClient",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [":FreefallCore"],
)

# FoundationModels (macOS 26+) and ImagePlayground (macOS 15.1+) are newer
# than Vitruvian Atrium's oldest supported macOS (14.0): weak-link and disable
# autolinking so bin/tool still starts on macOS 14.0. :minos_test verifies.
FOUNDATION_MODELS_WEAK_COPTS = [
    "-Xfrontend",
    "-disable-autolink-framework",
    "-Xfrontend",
    "FoundationModels",
]

FOUNDATION_MODELS_WEAK_LINKOPTS = [
    "-Wl,-weak_framework,FoundationModels",
]

PILOT_TOOL_WEAK_COPTS = FOUNDATION_MODELS_WEAK_COPTS + [
    "-Xfrontend",
    "-disable-autolink-framework",
    "-Xfrontend",
    "ImagePlayground",
]

PILOT_TOOL_WEAK_LINKOPTS = FOUNDATION_MODELS_WEAK_LINKOPTS + [
    "-Wl,-weak_framework,ImagePlayground",
]

swift_library(
    name = "PilotToolCore",
    srcs = glob(["Sources/PilotToolCore/*.swift"]),
    copts = FOUNDATION_MODELS_WEAK_COPTS,
    linkopts = FOUNDATION_MODELS_WEAK_LINKOPTS,
    module_name = "PilotToolCore",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":FreefallClient",
        ":FreefallCore",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# With Pilot's agent against the real Rust brain: its self-test (the
# scripted Demo model in dry-run, blank frames) needs no permission.
swift_test(
    name = "PilotToolCoreTests",
    size = "small",
    srcs = glob(["Tests/PilotToolCoreTests/*.swift"]),
    data = [
        "vitruvian-tool.json",
        ":pilot-brain",
    ],
    env = {
        # Patch 001: the client's visible name comes from here.
        "FREEFALL_BRAND_NAME": "Pilot Under Test",
        "PILOT_BRAIN": "$(rootpath :pilot-brain)",
    },
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":FreefallClient",
        ":PilotToolCore",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

swift_binary(
    name = "pilot-tool",
    srcs = glob(["Sources/PilotTool/*.swift"]),
    copts = PILOT_TOOL_WEAK_COPTS,
    linkopts = PILOT_TOOL_WEAK_LINKOPTS,
    module_name = "PilotTool",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":FreefallClient",
        ":FreefallCore",
        ":PilotToolCore",
        # Push-to-talk: Vitruvian Scribe's offline dictation (Sources/PilotTool/Voice.swift).
        "//apps/extensions/atrium/vitruvian-scribe:ScribeToolCore",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# What ships beside bin/tool: upstream's license and the client-brain wire
# contract, and the license of Opensky's phrases the brain holds. Upstream's
# Swift sources are compiled in, not shipped.
filegroup(
    name = "upstream_runtime_files",
    srcs = [
        "brain/src/instant/OPENSKY_LICENSE",
        "upstream/LICENSE",
    ] + glob(["upstream/protocol/**"]),
)

vitruvian_pilot_folder(
    name = "tool-folder",
    binary = ":pilot-tool",
    helpers = [":pilot-brain"],
    license_file = "LICENSE",
    manifest = "vitruvian-tool.json",
    notices_file = "THIRD_PARTY_NOTICES.md",
    out_name = "built/vitruvian-pilot",
    tags = ["manual"],
    target_compatible_with = MACOS_ONLY,
    upstream = [":upstream_runtime_files"],
    visibility = ["//visibility:public"],
    voice = ["//apps/extensions/atrium/vitruvian-scribe:voice_assets"],
)

# Atrium's size and item limits, `vitruvian-tool validate`, and the SDK's
# Protocol 2 conformance suite against the assembled folder, with
# VITRUVIAN_PILOT_DRY_RUN=1 so nothing touches the screen.
rust_test(
    name = "vitruvian_pilot_test",
    size = "small",
    srcs = ["scripts/src/vitruvian_pilot_test.rs"],
    data = [
        ":tool-folder",
        "//packages/vitruvian-sdk:conformance",
        "//packages/vitruvian-sdk:vitruvian-tool",
    ],
    edition = "2021",
    env = {
        "TOOL_FOLDER": "$(rootpath :tool-folder)",
        "CONFORMANCE_BIN": "$(rootpath //packages/vitruvian-sdk:conformance)",
        "VALIDATE_BIN": "$(rootpath //packages/vitruvian-sdk:vitruvian-tool)",
    },
    tags = [
        "block-network",
        "manual",
    ],
    target_compatible_with = MACOS_ONLY,
)

# Holds bin/tool's and bin/pilot-brain's LC_BUILD_VERSION minos <= Vitruvian Atrium's LSMinimumSystemVersion.
rust_test(
    name = "minos_test",
    size = "small",
    srcs = ["scripts/src/minos_test.rs"],
    data = [
        ":pilot-brain",
        ":pilot-tool",
    ],
    edition = "2021",
    env = {
        "BRAIN_PATH": "$(rootpath :pilot-brain)",
        "TOOL_PATH": "$(rootpath :pilot-tool)",
    },
    tags = ["manual"],
    target_compatible_with = MACOS_ONLY,
    deps = [
        "//catalog:catalog_lib",
        "//packages/atrium-extension-scripts:atrium_extension_scripts",
    ],
)

# Linux-safe: checks vitruvian-tool.json release-please layout + lockstep with
# release-please-config.json, .release-please-manifest.json, and Version.swift.
rust_test(
    name = "version_test",
    size = "small",
    srcs = ["scripts/src/version_test.rs"],
    data = [
        ".release-please-manifest.json",
        "Sources/PilotToolCore/Version.swift",
        "release-please-config.json",
        "vitruvian-tool.json",
    ],
    edition = "2021",
    env = {
        "MANIFEST_PATH": "$(rootpath vitruvian-tool.json)",
        "RP_CONFIG_PATH": "$(rootpath release-please-config.json)",
        "RP_MANIFEST_PATH": "$(rootpath .release-please-manifest.json)",
        "VERSION_SWIFT_PATH": "$(rootpath Sources/PilotToolCore/Version.swift)",
    },
    deps = ["//packages/atrium-extension-scripts:atrium_extension_scripts"],
)

rust_library(
    name = "publish_tool_lib",
    srcs = ["scripts/src/publish_tool/lib.rs"],
    crate_name = "publish_tool_lib",
    edition = "2021",
    deps = ["//packages/atrium-extension-scripts:atrium_extension_scripts"],
)

rust_binary(
    name = "publish-tool",
    srcs = ["scripts/src/publish_tool/main.rs"],
    edition = "2021",
    deps = [":publish_tool_lib"],
)

rust_test(
    name = "publish_tool_lib_test",
    size = "small",
    crate = ":publish_tool_lib",
    data = ["vitruvian-tool.json"],
)

# Presubmit runs this package's Mac tests in the batched mac-tools unit in
# packages/vitruvian-sdk/consumers/BUILD, which shares one scarce Mac runner.

filegroup(
    name = "release_please_manifest",
    srcs = [".release-please-manifest.json"],
    visibility = ["//catalog:__pkg__"],
)

# ---------------------------------------------------------------------------
# The Rust brain.
#
# Upstream has begun moving its Python brain to Rust itself: the wire
# contract (clients/protocol), Python's text and regex semantics
# (brain/pycompat), the command line grammar (brain/lines) and the safety
# gate (brain/gate). Each is vendored unmodified and built here; their parity
# tests compare the Rust code with answers the Python brain wrote
# (tests/fixtures/*.json). Pilot's own brain (brain/) is built on top.
#
# Cargo sets CARGO_MANIFEST_DIR to the crate's folder and upstream's tests
# read their fixtures from there. Tests run from the runfiles root, so the
# same folder, relative, is where Bazel puts the data.

FREEFALL_RUST_EDITION = "2024"

rust_library(
    name = "freefall_protocol",
    srcs = glob(["upstream/clients/protocol/src/*.rs"]),
    crate_name = "freefall_protocol",
    crate_root = "upstream/clients/protocol/src/lib.rs",
    edition = FREEFALL_RUST_EDITION,
    deps = [
        "@crates//:serde",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "freefall_protocol_unit_test",
    size = "small",
    crate = ":freefall_protocol",
)

rust_test(
    name = "freefall_protocol_spec_test",
    size = "small",
    srcs = ["upstream/clients/protocol/tests/spec.rs"],
    data = ["upstream/protocol/freefall-protocol.v1.json"],
    edition = FREEFALL_RUST_EDITION,
    rustc_env = {"CARGO_MANIFEST_DIR": "apps/extensions/atrium/vitruvian-pilot/upstream/clients/protocol"},
    deps = [
        ":freefall_protocol",
        "@crates//:serde",
        "@crates//:serde_json",
    ],
)

rust_library(
    name = "freefall_pycompat",
    srcs = glob(["upstream/clients/brain/pycompat/src/*.rs"]),
    crate_name = "freefall_pycompat",
    crate_root = "upstream/clients/brain/pycompat/src/lib.rs",
    edition = FREEFALL_RUST_EDITION,
    deps = ["@crates//:fancy-regex"],
)

rust_test(
    name = "freefall_pycompat_unit_test",
    size = "small",
    crate = ":freefall_pycompat",
)

rust_library(
    name = "freefall_lines",
    srcs = glob(["upstream/clients/brain/lines/src/*.rs"]),
    crate_name = "freefall_lines",
    crate_root = "upstream/clients/brain/lines/src/lib.rs",
    edition = FREEFALL_RUST_EDITION,
    deps = [
        ":freefall_pycompat",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "freefall_lines_unit_test",
    size = "small",
    crate = ":freefall_lines",
)

[rust_test(
    name = "freefall_lines_{}_test".format(name),
    size = "medium",
    srcs = ["upstream/clients/brain/lines/tests/{}.rs".format(name)],
    data = ["upstream/clients/brain/lines/tests/fixtures/lines_cases.json"],
    edition = FREEFALL_RUST_EDITION,
    rustc_env = {"CARGO_MANIFEST_DIR": "apps/extensions/atrium/vitruvian-pilot/upstream/clients/brain/lines"},
    deps = [
        ":freefall_lines",
        ":freefall_pycompat",
        "@crates//:serde_json",
    ],
) for name in [
    "parity",
    "act_parity",
]]

rust_library(
    name = "freefall_gate",
    srcs = glob(["upstream/clients/brain/gate/src/*.rs"]),
    crate_name = "freefall_gate",
    crate_root = "upstream/clients/brain/gate/src/lib.rs",
    edition = FREEFALL_RUST_EDITION,
    deps = [
        ":freefall_lines",
        ":freefall_pycompat",
        "@crates//:fancy-regex",
        "@crates//:regex",
    ],
)

rust_test(
    name = "freefall_gate_unit_test",
    size = "small",
    # deny.rs's tests read the decoy fixture (include_str!) with serde_json.
    compile_data = ["upstream/clients/brain/gate/tests/fixtures/decoys.json"],
    crate = ":freefall_gate",
    deps = ["@crates//:serde_json"],
)

[rust_test(
    name = "freefall_gate_{}_test".format(name),
    size = "medium",
    srcs = ["upstream/clients/brain/gate/tests/{}.rs".format(name)],
    data = glob([
        "upstream/clients/brain/gate/tests/*.json",
        "upstream/clients/brain/gate/tests/fixtures/*.json",
    ]),
    edition = FREEFALL_RUST_EDITION,
    rustc_env = {"CARGO_MANIFEST_DIR": "apps/extensions/atrium/vitruvian-pilot/upstream/clients/brain/gate"},
    deps = [
        ":freefall_gate",
        ":freefall_lines",
        ":freefall_pycompat",
        "@crates//:fancy-regex",
        "@crates//:serde",
        "@crates//:serde_json",
    ],
) for name in [
    "parity",
    "backtracking",
    "config_parity",
]]

# Pilot's brain: the session around upstream's crates.
PILOT_BRAIN_DEPS = [
    ":freefall_gate",
    ":freefall_lines",
    ":freefall_protocol",
    ":freefall_pycompat",
    "@crates//:serde",
    "@crates//:futures-util",
    "@crates//:base64",
    "@crates//:getrandom",
    "@crates//:hmac",
    "@crates//:image",
    "@crates//:serde_json",
    "@crates//:sha2",
    "@crates//:fancy-regex",
    "@crates//:icu_casemap",
    "@crates//:icu_normalizer",
    "@crates//:icu_properties",
    "@crates//:libc",
    "@crates//:rustls",
    "@crates//:tokio",
    "@crates//:tokio-tungstenite",
    "@crates//:ureq",
    "@crates//:webpki-roots",
]

rust_library(
    name = "pilot_brain",
    srcs = glob(
        ["brain/src/**/*.rs"],
        exclude = ["brain/src/main.rs"],
    ),
    # OpenSky's instant-command phrases (brain/src/instant/i18n.rs).
    compile_data = ["brain/src/instant/opensky_phrases.json"],
    crate_name = "pilot_brain",
    crate_root = "brain/src/lib.rs",
    edition = FREEFALL_RUST_EDITION,
    deps = PILOT_BRAIN_DEPS,
)

rust_test(
    name = "pilot_brain_unit_test",
    size = "small",
    crate = ":pilot_brain",
)

rust_binary(
    name = "pilot-brain",
    srcs = ["brain/src/main.rs"],
    edition = FREEFALL_RUST_EDITION,
    deps = [
        ":freefall_protocol",
        ":pilot_brain",
        "@crates//:tokio",
    ],
)

# The Rust brain against sessions recorded from the Python brain: the same
# events and the same model calls (brain/tests/fixtures/record_scenarios.py
# writes the fixtures).
rust_test(
    name = "pilot_brain_gate_parity_test",
    size = "small",
    srcs = [
        "brain/tests/gate_parity.rs",
        "brain/tests/support/brand.rs",
    ],
    crate_root = "brain/tests/gate_parity.rs",
    data = ["brain/tests/fixtures/gate.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"GATE": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/gate.json"},
    deps = [
        ":freefall_gate",
        ":freefall_lines",
        ":pilot_brain",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "pilot_brain_stream_guard_parity_test",
    size = "small",
    srcs = ["brain/tests/stream_guard_parity.rs"],
    crate_root = "brain/tests/stream_guard_parity.rs",
    data = ["brain/tests/fixtures/stream_guard.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"STREAM_GUARD": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/stream_guard.json"},
    deps = [
        ":pilot_brain",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "pilot_brain_modes_parity_test",
    size = "small",
    srcs = ["brain/tests/modes_parity.rs"],
    crate_root = "brain/tests/modes_parity.rs",
    data = ["brain/tests/fixtures/modes.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"MODES": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/modes.json"},
    deps = [
        ":freefall_lines",
        ":pilot_brain",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "pilot_brain_loop_pieces_parity_test",
    size = "small",
    srcs = ["brain/tests/loop_pieces_parity.rs"],
    crate_root = "brain/tests/loop_pieces_parity.rs",
    data = ["brain/tests/fixtures/loop_pieces.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"LOOP_PIECES": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/loop_pieces.json"},
    deps = [
        ":freefall_lines",
        ":pilot_brain",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "pilot_brain_risk_parity_test",
    size = "small",
    srcs = [
        "brain/tests/risk_parity.rs",
        "brain/tests/support/vendor.rs",
    ],
    crate_root = "brain/tests/risk_parity.rs",
    data = ["brain/tests/fixtures/risk.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"RISK": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/risk.json"},
    deps = [
        ":freefall_gate",
        ":freefall_lines",
        ":pilot_brain",
        "@crates//:base64",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "pilot_brain_egress_parity_test",
    size = "small",
    srcs = ["brain/tests/egress_parity.rs"],
    data = ["brain/tests/fixtures/egress.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"EGRESS": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/egress.json"},
    deps = [
        ":pilot_brain",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "pilot_brain_typed_text_parity_test",
    size = "small",
    srcs = ["brain/tests/typed_text_parity.rs"],
    data = ["brain/tests/fixtures/typed_text.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"TYPED_TEXT": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/typed_text.json"},
    deps = [
        ":pilot_brain",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "pilot_brain_instant_parity_test",
    size = "small",
    srcs = [
        "brain/tests/instant_parity.rs",
        "brain/tests/support/brand.rs",
    ],
    crate_root = "brain/tests/instant_parity.rs",
    data = ["brain/tests/fixtures/instant.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"INSTANT": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/instant.json"},
    deps = [
        ":pilot_brain",
        "@crates//:serde_json",
    ],
)

# The pointer pieces against the Python answers: wire bytes, decoding,
# gestures, lanes, URL checks (brain/tests/fixtures/record_pointer.py).
# The recorder's scripted dexter-server, ported, for the tests that need one.
rust_library(
    name = "pilot_fake_dexter",
    testonly = True,
    srcs = ["brain/tests/support/fake_dexter.rs"],
    crate_name = "pilot_fake_dexter",
    edition = FREEFALL_RUST_EDITION,
    deps = [
        ":pilot_brain",
        "@crates//:futures-util",
        "@crates//:image",
        "@crates//:serde_json",
        "@crates//:tokio",
        "@crates//:tokio-tungstenite",
    ],
)

# The pointer client against the pinned Python: pacing, the frame Dexter
# sees, the privacy check, and whole runs against a scripted dexter-server
# (brain/tests/fixtures/record_pointer_lane.py writes the fixture).
rust_test(
    name = "pilot_brain_pointer_lane_parity_test",
    size = "small",
    srcs = ["brain/tests/pointer_lane_parity.rs"],
    data = ["brain/tests/fixtures/pointer_lane.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"POINTER_LANE": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/pointer_lane.json"},
    deps = [
        ":pilot_brain",
        ":pilot_fake_dexter",
        "@crates//:base64",
        "@crates//:image",
        "@crates//:serde_json",
        "@crates//:sha2",
        "@crates//:tokio",
    ],
)

rust_test(
    name = "pilot_brain_pointer_parity_test",
    size = "small",
    srcs = ["brain/tests/pointer_parity.rs"],
    data = ["brain/tests/fixtures/pointer.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"POINTER": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/pointer.json"},
    deps = [
        ":pilot_brain",
        "@crates//:serde_json",
        "@crates//:sha2",
    ],
)

# Routines against the Python answers: reading, matching, recording,
# resolving (brain/tests/fixtures/record_routines.py writes the fixture).
rust_test(
    name = "pilot_brain_routines_parity_test",
    size = "small",
    srcs = ["brain/tests/routines_parity.rs"],
    data = ["brain/tests/fixtures/routines.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"ROUTINES": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/routines.json"},
    deps = [
        ":freefall_lines",
        ":pilot_brain",
        "@crates//:serde_json",
    ],
)

# Per-app notes against the Python store, plain_note and `freefall notes`
# (brain/tests/fixtures/record_app_notes.py writes the fixture).
rust_test(
    name = "pilot_brain_app_notes_parity_test",
    size = "small",
    srcs = ["brain/tests/app_notes_parity.rs"],
    data = ["brain/tests/fixtures/app_notes.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"APP_NOTES": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/app_notes.json"},
    deps = [
        ":pilot_brain",
        "@crates//:base64",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "pilot_brain_element_gate_parity_test",
    size = "small",
    srcs = [
        "brain/tests/element_gate_parity.rs",
        "brain/tests/support/brand.rs",
    ],
    crate_root = "brain/tests/element_gate_parity.rs",
    data = ["brain/tests/fixtures/element_gate.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"ELEMENT_GATE": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/element_gate.json"},
    deps = [
        ":freefall_gate",
        ":freefall_lines",
        ":pilot_brain",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "pilot_brain_provider_parity_test",
    size = "small",
    srcs = [
        "brain/tests/provider_parity.rs",
        "brain/tests/support/vendor.rs",
    ],
    crate_root = "brain/tests/provider_parity.rs",
    data = ["brain/tests/fixtures/providers.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"PROVIDERS": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/providers.json"},
    deps = [
        ":pilot_brain",
        "@crates//:base64",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "pilot_brain_parity_test",
    size = "medium",
    srcs = [
        "brain/tests/support/brand.rs",
        "brain/tests/turn_parity.rs",
    ],
    crate_root = "brain/tests/turn_parity.rs",
    data = glob(["brain/tests/fixtures/scenarios/*.json"]),
    edition = FREEFALL_RUST_EDITION,
    env = {"SCENARIOS": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/scenarios"},
    deps = [
        ":pilot_brain",
        ":pilot_fake_dexter",
        "@crates//:base64",
        "@crates//:image",
        "@crates//:serde_json",
        "@crates//:tokio",
    ],
)

rust_test(
    name = "pilot_brain_server_test",
    size = "small",
    srcs = ["brain/tests/server.rs"],
    edition = FREEFALL_RUST_EDITION,
    deps = [
        ":freefall_protocol",
        ":pilot_brain",
        "@crates//:futures-util",
        "@crates//:image",
        "@crates//:serde_json",
        "@crates//:tokio",
        "@crates//:tokio-tungstenite",
    ],
)

# Live mode end to end with the offline fake backend: a session driven as
# the app drives it, and one over a real WebSocket on loopback.
rust_test(
    name = "pilot_brain_live_test",
    size = "small",
    srcs = ["brain/tests/live.rs"],
    edition = FREEFALL_RUST_EDITION,
    deps = [
        ":freefall_protocol",
        ":pilot_brain",
        "@crates//:futures-util",
        "@crates//:image",
        "@crates//:serde_json",
        "@crates//:tokio",
        "@crates//:tokio-tungstenite",
    ],
)

rust_test(
    name = "pilot_brain_live_echo_parity_test",
    size = "small",
    srcs = ["brain/tests/live_echo_parity.rs"],
    data = ["brain/tests/fixtures/live_echo.json"],
    edition = FREEFALL_RUST_EDITION,
    env = {"LIVE_ECHO": "apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/live_echo.json"},
    deps = [
        ":pilot_brain",
        "@crates//:base64",
        "@crates//:serde_json",
        "@crates//:sha2",
    ],
)

# The owner-only control channel MCP clients reach the app's session
# through (brain/src/control.rs, `pilot-brain mcp`): a real brain, an app
# session over WebSocket, requests over the control socket.
rust_test(
    name = "pilot_brain_control_test",
    size = "small",
    srcs = ["brain/tests/control.rs"],
    edition = FREEFALL_RUST_EDITION,
    deps = [
        ":freefall_protocol",
        ":pilot_brain",
        "@crates//:futures-util",
        "@crates//:image",
        "@crates//:serde_json",
        "@crates//:tokio",
        "@crates//:tokio-tungstenite",
    ],
)

upstream_tracking(
    required_paths = [
        "assets/",
        "app/Resources/",
        "src/",
    ],
    upstream_branch = "main",
    upstream_name = "Freefall",
    upstream_url = "https://github.com/walidboulanouar/freefall",
    watch_hints = {
        "app/Package.swift": "Upstream changed how its Swift client builds (frameworks, language mode, macOS floor): mirror it in BUILD's FreefallCore/FreefallClient targets and re-run :minos_test.",
        "clients/brain/": "Upstream changed its Rust brain crates (vendored): run the freefall_*_test parity tests and :pilot_brain_parity_test; adopt a new crate if it ports more of the brain.",
        "clients/protocol/": "Upstream changed the Rust protocol crate (vendored): run :freefall_protocol_spec_test and :pilot_brain_parity_test.",
        "protocol/": "The client-brain wire contract changed: the Rust brain and PilotToolCore must speak the new version.",
        "src/freefall/": "Upstream's Python brain changed behaviour: re-record brain/tests/fixtures/scenarios/ (record_scenarios.py), then port the change to the Rust brain or record why not.",
        "tests/": "Upstream's brain tests changed: they are the parity oracle for the Rust brain.",
    },
)
