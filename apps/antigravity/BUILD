# Copyright (c) 2026 VitruvianSoftware
#
# SPDX-License-Identifier: MIT

"""Checks across the Antigravity plugins under plugins/."""

load("@aspect_rules_js//js:defs.bzl", "js_library", "js_test")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("//tools/pipeline:defs.bzl", "pipeline_unit")

PLUGINS = [
    "ext-marketplace",
    "gh-watch",
    "hookify",
    "live-context",
    "ralph-loop",
    "receipts-report",
    "savvy-fleet",
    "security-guidance",
    "worktree-band",
]

# Plugins under plugins/ that have their own BUILD file but no hooks/ directory.
NO_HOOK_PLUGINS = [
    "vitruvian-dark-themes",
    "vitruvian-orchestrator",
]

# Generated hook files inside any new plugin folder that does not yet have its
# own BUILD file (Bazel's glob() stops at subpackage boundaries, so this reaches
# folders without a BUILD file).
UNLISTED_HOOK_FILES = glob(
    [
        "plugins/*/hooks/rust-hook.sh",
        "plugins/*/hooks/src/json.rs",
        "plugins/*/sidecars/panel/lib/openui-runtime.mjs",
        "plugins/*/sidecars/panel/lib/sidecar-runtime.mjs",
    ],
    allow_empty = True,
)

# Direct plugin subpackages (folders with their own BUILD file). Bazel's glob()
# cannot descend into subpackages, so subpackages() ensures a new plugin with a
# BUILD file cannot silently bypass hooks_drift_test either.
PLUGIN_SUBPACKAGES = [
    p[len("plugins/"):]
    for p in subpackages(include = ["plugins/*"])
]

exports_files(
    ["plugins/README.md"],
    visibility = ["//apps/antigravity/plugins/ext-marketplace:__pkg__"],
)

CONFORMANCE = ["//apps/antigravity/plugins/%s:conformance_files" % p for p in PLUGINS]

# The files the tests read reach them in $CONFORMANCE_FILES, not as
# arguments: libtest would take arguments as test-name filters.
CONFORMANCE_ENV = {
    "CONFORMANCE_FILES": " ".join(["$(rootpaths %s)" % c for c in CONFORMANCE]),
}

# The no-hook plugins' generated files (their sidecar runtime), which only
# hooks_drift_test reads.
NO_HOOK_CONFORMANCE = ["//apps/antigravity/plugins/%s:conformance_files" % p for p in NO_HOOK_PLUGINS]

DRIFT_CONFORMANCE = CONFORMANCE + NO_HOOK_CONFORMANCE

# Every hooks.json has the shape Antigravity loads (a wrong entry gets the
# whole file skipped), and no PreToolUse hook can fall back to `{}`, which
# Antigravity treats as a denial.
rust_test(
    name = "hooks_json_test",
    size = "small",
    srcs = ["hooks_json_test.rs"],
    crate_root = "hooks_json_test.rs",
    data = CONFORMANCE,
    edition = "2021",
    env = CONFORMANCE_ENV,
    deps = ["@crates//:serde_json"],
)

# The version-consistency test every plugin runs as :version_rs_test, and the
# launcher test every hook plugin runs as :rust_hook_test against its own
# folder (one script, not a generated copy per plugin: it only runs here).
exports_files(
    [
        "hook_rust_hook_test.sh",
        "plugin_version_test.rs",
    ],
    visibility = ["//apps/antigravity/plugins:__subpackages__"],
)

# Canonical hook sources and generator/drift check across Antigravity plugins.
rust_test(
    name = "hook_json_helper_test",
    size = "small",
    srcs = ["hook_json_helper.rs"],
    crate_root = "hook_json_helper.rs",
    edition = "2021",
)

rust_library(
    name = "hooks_gen_lib",
    srcs = ["hooks_gen_lib.rs"],
    crate_name = "hooks_gen",
    crate_root = "hooks_gen_lib.rs",
    edition = "2021",
)

rust_binary(
    name = "hooks-gen",
    srcs = ["hooks_gen.rs"],
    edition = "2021",
    deps = [":hooks_gen_lib"],
)

rust_test(
    name = "hooks_drift_test",
    size = "small",
    crate = ":hooks_gen_lib",
    data = [
        "hook_json_helper.rs",
        "hook_rust_hook.sh",
        "sidecar_runtime.mjs",
        "//packages/openui:js/openui-runtime.mjs",
    ] + DRIFT_CONFORMANCE + UNLISTED_HOOK_FILES,
    edition = "2021",
    env = dict(
        CONFORMANCE_FILES = " ".join(["$(rootpaths %s)" % c for c in DRIFT_CONFORMANCE]),
        NO_HOOK_PLUGINS = " ".join(NO_HOOK_PLUGINS),
        PLUGIN_SUBPACKAGES = " ".join(PLUGIN_SUBPACKAGES),
        UNLISTED_HOOK_FILES = " ".join(["$(rootpaths %s)" % f for f in UNLISTED_HOOK_FILES]),
    ),
)

# Canonical sidecar server runtime that hooks-gen copies into every plugin's
# sidecars/panel/lib/sidecar-runtime.mjs.
js_library(
    name = "sidecar_runtime",
    srcs = ["sidecar_runtime.mjs"],
)

js_test(
    name = "sidecar_runtime_test",
    size = "small",
    data = [":sidecar_runtime"],
    entry_point = "sidecar_runtime.test.mjs",
)

# Preserved label that .github/workflows/presubmit.yaml runs (generated from the
# pipeline_unit below) without editing .github/. Contains:
# - :hook_json_helper_test (unit tests for the canonical hook JSON helper)
# - :hooks_drift_test (generator, missing-file, drift, and unlisted-plugin checks)
# - :sidecar_runtime_test (unit tests for the canonical sidecar server runtime)
test_suite(
    name = "shared_files_test",
    tests = [
        ":hook_json_helper_test",
        ":hooks_drift_test",
        ":sidecar_runtime_test",
    ],
)

# One presubmit unit for the shared conformance checks and every plugin's
# tests. Each plugin used to have its own unit, so a change to a shared
# package such as packages/openui woke ten Linux runners that each spent most
# of their time on checkout and Bazel setup for a few seconds of tests. The
# targets run remotely, so one runner does the same work. A new plugin adds its
# tests here, not a pipeline_unit of its own.
pipeline_unit(
    name = "antigravity-plugins",
    persona = "backend",
    runner = "ubuntu-26.04",
    test_targets = [
        ":hooks_json_test",
        ":shared_files_test",
        "//apps/antigravity/plugins/ext-marketplace:core_test",
        "//apps/antigravity/plugins/ext-marketplace:note-plugin-cmd_test",
        "//apps/antigravity/plugins/ext-marketplace:note_plugin_cmd_lib_test",
        "//apps/antigravity/plugins/ext-marketplace:openui_test",
        "//apps/antigravity/plugins/ext-marketplace:rust_hook_test",
        "//apps/antigravity/plugins/ext-marketplace:sidecar_lib_test",
        "//apps/antigravity/plugins/ext-marketplace:version_rs_test",
        "//apps/antigravity/plugins/gh-watch:actions_test",
        "//apps/antigravity/plugins/gh-watch:decide_test",
        "//apps/antigravity/plugins/gh-watch:flakes_test",
        "//apps/antigravity/plugins/gh-watch:landing_test",
        "//apps/antigravity/plugins/gh-watch:logs_test",
        "//apps/antigravity/plugins/gh-watch:note-pr-create_test",
        "//apps/antigravity/plugins/gh-watch:note_pr_create_lib_test",
        "//apps/antigravity/plugins/gh-watch:notices_test",
        "//apps/antigravity/plugins/gh-watch:openui_test",
        "//apps/antigravity/plugins/gh-watch:pace_test",
        "//apps/antigravity/plugins/gh-watch:reviews_test",
        "//apps/antigravity/plugins/gh-watch:rust_hook_test",
        "//apps/antigravity/plugins/gh-watch:search_test",
        "//apps/antigravity/plugins/gh-watch:sidecar_lib_test",
        "//apps/antigravity/plugins/gh-watch:version_rs_test",
        "//apps/antigravity/plugins/gh-watch:watcher_test",
        "//apps/antigravity/plugins/hookify:core_test",
        "//apps/antigravity/plugins/hookify:evaluate-rules_test",
        "//apps/antigravity/plugins/hookify:evaluate_rules_lib_test",
        "//apps/antigravity/plugins/hookify:openui_test",
        "//apps/antigravity/plugins/hookify:rust_hook_test",
        "//apps/antigravity/plugins/hookify:sidecar_lib_test",
        "//apps/antigravity/plugins/hookify:version_rs_test",
        "//apps/antigravity/plugins/live-context:core_test",
        "//apps/antigravity/plugins/live-context:inject-live-context_test",
        "//apps/antigravity/plugins/live-context:live_context_hooks_lib_test",
        "//apps/antigravity/plugins/live-context:openui_test",
        "//apps/antigravity/plugins/live-context:rust_hook_test",
        "//apps/antigravity/plugins/live-context:sidecar_lib_test",
        "//apps/antigravity/plugins/live-context:verify-response-shape_test",
        "//apps/antigravity/plugins/live-context:version_rs_test",
        "//apps/antigravity/plugins/ralph-loop:core_test",
        "//apps/antigravity/plugins/ralph-loop:openui_test",
        "//apps/antigravity/plugins/ralph-loop:ralph-stop_test",
        "//apps/antigravity/plugins/ralph-loop:ralph_stop_lib_test",
        "//apps/antigravity/plugins/ralph-loop:rust_hook_test",
        "//apps/antigravity/plugins/ralph-loop:sidecar_lib_test",
        "//apps/antigravity/plugins/ralph-loop:version_rs_test",
        "//apps/antigravity/plugins/receipts-report:core_test",
        "//apps/antigravity/plugins/receipts-report:openui_test",
        "//apps/antigravity/plugins/receipts-report:record-turn_test",
        "//apps/antigravity/plugins/receipts-report:record_turn_lib_test",
        "//apps/antigravity/plugins/receipts-report:rust_hook_test",
        "//apps/antigravity/plugins/receipts-report:sidecar_lib_test",
        "//apps/antigravity/plugins/receipts-report:version_rs_test",
        "//apps/antigravity/plugins/savvy-fleet:core_test",
        "//apps/antigravity/plugins/savvy-fleet:drift_test",
        "//apps/antigravity/plugins/savvy-fleet:openui_test",
        "//apps/antigravity/plugins/savvy-fleet:rust_hook_test",
        "//apps/antigravity/plugins/savvy-fleet:sidecar_lib_test",
        "//apps/antigravity/plugins/savvy-fleet:track-subagent_test",
        "//apps/antigravity/plugins/savvy-fleet:track_subagent_lib_test",
        "//apps/antigravity/plugins/savvy-fleet:version_rs_test",
        "//apps/antigravity/plugins/security-guidance:core_test",
        "//apps/antigravity/plugins/security-guidance:openui_test",
        "//apps/antigravity/plugins/security-guidance:rust_hook_test",
        "//apps/antigravity/plugins/security-guidance:security-check_test",
        "//apps/antigravity/plugins/security-guidance:security_check_lib_test",
        "//apps/antigravity/plugins/security-guidance:sidecar_lib_test",
        "//apps/antigravity/plugins/security-guidance:version_rs_test",
        "//apps/antigravity/plugins/vitruvian-dark-themes:themes_test",
        "//apps/antigravity/plugins/vitruvian-orchestrator:ag_ui_test",
        "//apps/antigravity/plugins/vitruvian-orchestrator:drift_test",
        "//apps/antigravity/plugins/vitruvian-orchestrator:panel_test",
        "//apps/antigravity/plugins/vitruvian-orchestrator:server_test",
        "//apps/antigravity/plugins/vitruvian-orchestrator:version_rs_test",
        "//apps/antigravity/plugins/worktree-band:core_test",
        "//apps/antigravity/plugins/worktree-band:openui_test",
        "//apps/antigravity/plugins/worktree-band:rust_hook_test",
        "//apps/antigravity/plugins/worktree-band:session-worktree_test",
        "//apps/antigravity/plugins/worktree-band:session_worktree_lib_test",
        "//apps/antigravity/plugins/worktree-band:sidecar_lib_test",
        "//apps/antigravity/plugins/worktree-band:version_rs_test",
    ],
    tier = "L1",
    timeout_minutes = 30,
)
