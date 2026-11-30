load("@aspect_rules_js//js:defs.bzl", "js_library")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("@rules_shell//shell:sh_test.bzl", "sh_test")
load("//tools/doctor:defs.bzl", "doctor")

# gazelle:ignore

# Inter-app boundary (#82): default targets to vitruvian-code-internal visibility
# so other top-level apps can't depend on internals.
package(default_visibility = ["//apps/desktop/vitruvian-code:__subpackages__"])

# The examples both the bot's tests and the Mac apps' tests read
# (testdata/README.md).
alias(
    name = "testdata",
    actual = ":testdata_files",
)

filegroup(
    name = "testdata_files",
    srcs = glob([
        "testdata/*.json",
        "testdata/acp/*.ndjson",
        # A recorded ACP registry index (ACPRegistryTests).
        "testdata/acp/*.json",
        # The fake `claude` and the recorded turns it replays (ClaudeSDKConnectionTests).
        "testdata/claude-sdk/*.json",
        "testdata/claude-sdk/*.mjs",
    ]),
)

# The mirror's release workflow. It never runs in this repository, so
# //tools/ci:vitruvian_code_release_rehearsal_test reads it to keep the rehearsal
# (.github/workflows/vitruvian-code-mirror-toolchain.yaml) running the same steps.
#
# A filegroup, not exports_files, on purpose: CI picks the tests to run by
# asking what depends on the rules of each changed package
# (tools/pipeline/plan), and a bare exported file is not a rule. Exported that
# way, a change to release.yml alone would not run the test that reads it.
filegroup(
    name = "release_workflow",
    srcs = [".github/workflows/release.yml"],
    visibility = ["//tools/ci:__pkg__"],
)

filegroup(
    name = "sign_and_notarize_script",
    srcs = ["scripts/sign-and-notarize.sh"],
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
)

js_library(
    name = "third_party_notices",
    srcs = ["THIRD_PARTY_NOTICES.md"],
    visibility = ["//apps/desktop/vitruvian-code/macos/claude-helper:__pkg__"],
)

rust_library(
    name = "bot_lib",
    srcs = ["//apps/desktop/vitruvian-code/src:bot_lib.rs"],
    crate_name = "vitruvian_code_bot",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
)

rust_binary(
    name = "bot",
    srcs = ["//apps/desktop/vitruvian-code/src:bot_main.rs"],
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
    deps = [":bot_lib"],
)

rust_test(
    name = "bot_lib_test",
    size = "small",
    crate = ":bot_lib",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
)

# Developer-environment check: `bazel run //apps/desktop/vitruvian-code:doctor`. swift/python3
# are optional (used by the native/agent tooling paths).
doctor(
    name = "doctor",
    label = "vitruvian-code",
    optional = [
        "swift",
        "python3",
    ],
    required = [
        "bazel",
        "git",
    ],
)

# The tool's version test (macos/atrium-extension/src/version_test.rs) holds release-please
# to writing the tool's version where the app's goes. A filegroup for the
# reason release_workflow is one.
filegroup(
    name = "release_please_config",
    srcs = ["release-please-config.json"],
    visibility = ["//apps/desktop/vitruvian-code/macos:__pkg__"],
)

filegroup(
    name = "release_please_manifest",
    srcs = [".release-please-manifest.json"],
    visibility = ["//catalog:__pkg__"],
)

# The mirror's Sponsor button. The stripe stack's donations_pages_test.go
# checks it opens a donate page that a Payment Link backs.
exports_files(
    [
        ".github/FUNDING.yml",
    ],
    visibility = ["//infrastructure/pulumi/platform/stripe:__pkg__"],
)

sh_test(
    name = "agent_docs_test",
    size = "small",
    srcs = ["//tools/conformance:skill_docs_check.sh"],
    args = [
        "--root",
        "apps/desktop/vitruvian-code",
        "apps/desktop/vitruvian-code/rules/AGENTS.md",
        "apps/desktop/vitruvian-code/README.md",
    ],
    data = [
        "README.md",
        "docs/designs/vitruvian-code-acp.md",
        "rules/AGENTS.md",
        "scripts/README.md",
        "scripts/sign-and-notarize.sh",
        "//apps/desktop/vitruvian-code/macos:docs_files",
        "//apps/desktop/vitruvian-code/src:docs_files",
    ],
)

# Read by the Backstage backend's catalog and scorecard tests
# (//apps/web/backstage/packages/backend:unit_tests).
js_library(
    name = "catalog_info",
    srcs = ["catalog-info.yaml"],
    visibility = ["//apps/web/backstage/packages/backend:__pkg__"],
)

# The notary helper the release signs with: a hung or failed submission is
# stopped and retried, a verdict is final (the notary-submit block in
# scripts/sign-and-notarize.sh).
sh_test(
    name = "notary_submit_test",
    size = "small",
    srcs = ["scripts/notary-submit_test.sh"],
    data = ["scripts/sign-and-notarize.sh"],
    target_compatible_with = ["@platforms//os:macos"],
)
