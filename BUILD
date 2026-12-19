"""Targets in the repository root"""

load("@aspect_rules_js//js:defs.bzl", "js_library")
load("@gazelle//:def.bzl", "gazelle")
load("@npm//:defs.bzl", "npm_link_all_packages")
load("@pip//:requirements.bzl", "all_whl_requirements")
load("@rules_multirun//:defs.bzl", "multirun")
load("@rules_python_gazelle_plugin//manifest:defs.bzl", "gazelle_python_manifest")
load("@rules_python_gazelle_plugin//modules_mapping:def.bzl", "modules_mapping")
load("//tools/doctor:defs.bzl", "doctor")

# TODO: remove once https://github.com/aspect-build/aspect-cli/issues/560 done
# gazelle:js_npm_package_target_name pkg
npm_link_all_packages(name = "node_modules")

js_library(
    name = "eslintrc",
    srcs = ["eslint.config.mjs"],
    visibility = ["//:__subpackages__"],
    deps = [
        ":node_modules/@eslint/js",
        ":node_modules/typescript-eslint",
    ],
)

js_library(
    name = "prettier_config",
    srcs = ["prettier.config.cjs"],
    visibility = ["//tools/format:__pkg__"],
    deps = [],
)

js_library(
    name = "prettier_ignore",
    srcs = [".prettierignore"],
    visibility = ["//tools/format:__pkg__"],
    deps = [],
)

exports_files(
    [
        ".clang-tidy",
        "ktlint-baseline.xml",
        ".editorconfig",
        "pmd.xml",
        ".shellcheckrc",
        ".clippy.toml",
        # Read by //catalog/userkit:catalog_test: published catalog files must
        # stay byte-exact, so the formatter has to leave them alone.
        ".gitattributes",
    ],
    visibility = ["//:__subpackages__"],
)

# The pinned Maven resolution, exported so //tools/maven can assert things
# about it. Narrow visibility: this is the lock file, not a dependency -- a
# target that wants a jar should depend on @maven//:<artifact>.
exports_files(
    ["maven_install.json"],
    visibility = ["//tools/maven:__pkg__"],
)

# The pnpm workspace file, exported so mini-party's mirror_catalog_test can
# check the versions its mirror export writes in place of `catalog:`.
exports_files(
    ["pnpm-workspace.yaml"],
    visibility = ["//apps/web/mini-party:__pkg__"],
)

# The same file for the Claude helper's workspace test, which checks the
# Agent SDK's optional platform binaries stay ignored. A jest_test can't take a
# source file from another package as data (rules_js copies data to bin only
# for its own package), so it gets a js_library instead of exports_files.
js_library(
    name = "pnpm_workspace_yaml",
    srcs = ["pnpm-workspace.yaml"],
    visibility = ["//apps/desktop/vitruvian-code/macos/claude-helper:__pkg__"],
)

exports_files(
    [".nvmrc"],
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
)

js_library(
    name = "nvmrc",
    srcs = [".nvmrc"],
    visibility = ["//apps/desktop/vitruvian-code/macos/claude-helper:__pkg__"],
)

js_library(
    name = "module_bazel",
    srcs = ["MODULE.bazel"],
    visibility = ["//apps/desktop/vitruvian-code/macos/claude-helper:__pkg__"],
)

exports_files(
    ["pnpm-lock.yaml"],
    visibility = ["//tools/ci:__pkg__"],
)

# The module file, exported so oauth-user-inspector's dockerfile_test and the
# CI runner image's parity test can check their Dockerfiles use this file's
# Rust toolchain.
exports_files(
    ["MODULE.bazel"],
    visibility = [
        "//apps/web/oauth-user-inspector:__pkg__",
        "//tools/ci-runner:__pkg__",
    ],
)

# Exported so setup-bazel's bazelisk_cache_key_test verifies the live
# bazelisk Actions cache key hash computed from .bazelversion.
exports_files(
    [".bazelversion"],
    visibility = ["//.github/actions/setup-bazel:__pkg__"],
)

# Exported so setup-bazel's tests verify bazel-repo-cache-keys, bazel-repo-cache-warm and
# bazel-repo-cache.yaml.
exports_files(
    [
        ".github/actions/bazel-repo-cache-keys/action.yml",
        ".github/actions/bazel-repo-cache-warm/action.yml",
        ".github/workflows/bazel-repo-cache.yaml",
    ],
    visibility = ["//.github/actions/setup-bazel:__pkg__"],
)

# Read by the vrelay installer's tests (scripts/src/workflow_tests.rs): the
# release workflow must check its tag before the checkout and the secrets, check
# out `refs/tags/...`, scope its permissions per job and handle the Apple key
# under a private umask. One file, so a change to any other workflow does not
# run that unit.
filegroup(
    name = "vrelay_release_workflow",
    srcs = [".github/workflows/vitruvian-relay-connector-release.yaml"],
    visibility = ["//apps/suites/vitruvian-relay/connector/scripts:__pkg__"],
)

# Read by the Grafana dashboards' tests (tests/src/queue_targets.rs). The CI
# dashboard's "Queue targets" row draws the merge queue's targets from the doc
# as lines, and counts closed pull requests and queue entries by the runs of
# these two workflows, so a change to any of the three has to keep the row true.
filegroup(
    name = "queue_targets_sources",
    srcs = [
        ".github/workflows/ci.yaml",
        ".github/workflows/prune-pr-caches.yaml",
        "docs/engineering/ci-cd-approach.md",
    ],
    visibility = ["//gitops/argocd/platform/grafana-dashboards/tests:__pkg__"],
)

# Exported so android-emulator's tests verify android-emulator-cache.yaml parity.
exports_files(
    [".github/workflows/android-emulator-cache.yaml"],
    visibility = ["//.github/actions/android-emulator:__pkg__"],
)

# Exported so setup-go's tests verify go-cache.yaml and go.mod.
exports_files(
    [
        ".github/workflows/go-cache.yaml",
        "go.mod",
    ],
    visibility = ["//.github/actions/setup-go:__pkg__"],
)

# agent-guard's hook files. .claude is in .bazelignore (Claude Code keeps
# worktrees under it), but a file named from this package still resolves.
# //tools/agent-guard:agent_guard_test fails if agent-guard is unwired from either.
exports_files(
    [".agents/hooks.json"],
    visibility = ["//tools/agent-guard:__pkg__"],
)

exports_files(
    [
        ".agents/roster/agents.tsv",
        ".agents/roster/generic/roles.tsv",
        ".agents/roster/generic/tiers.tsv",
        ".agents/roster/tiers.tsv",
        ".agents/roster/team-notes.md",
        ".agents/roster/skills/orchestrate/antigravity.md",
        ".agents/roster/skills/orchestrate/claude-code.md",
        ".agents/roster/skills/orchestrate/opencode.md",
        ".agents/roster/skills/team-setup/antigravity.md",
        ".agents/roster/skills/team-setup/claude-code.md",
        ".agents/roster/skills/team-setup/opencode.md",
        ".agents/team.json",
    ],
    visibility = [
        "//apps/antigravity/plugins/vitruvian-orchestrator:__pkg__",
        "//apps/claude-code/plugins/vitruvian-orchestrator:__pkg__",
        "//apps/opencode/plugins/vitruvian-orchestrator:__pkg__",
        "//tools/agent-roster:__pkg__",
    ],
)

# Generated agent files verified by //tools/agent-roster:agent_roster_lib_test
# against .agents/team.json. .claude and .opencode are in .bazelignore, so
# explicit filenames are listed here (same pattern as .claude/settings.json).
filegroup(
    name = "roster_generated_agents",
    srcs = [
        ".agents/agents/{}.md".format(a)
        for a in [
            "aegis",
            "atlas",
            "beacon",
            "compass",
            "forge",
            "pace",
            "quill",
            "ridge",
            "scout",
            "wren",
        ]
    ] + [
        ".claude/agents/{}.md".format(a)
        for a in [
            "aegis",
            "atlas",
            "beacon",
            "compass",
            "forge",
            "pace",
            "quill",
            "ridge",
            "scout",
            "wren",
        ]
    ] + [
        ".opencode/agents/{}.md".format(a)
        for a in [
            "aegis",
            "atlas",
            "beacon",
            "compass",
            "forge",
            "pace",
            "quill",
            "ridge",
            "scout",
            "wren",
        ]
    ],
    visibility = [
        "//apps/antigravity/plugins/vitruvian-orchestrator:__pkg__",
        "//apps/claude-code/plugins/vitruvian-orchestrator:__pkg__",
        "//apps/opencode/plugins/vitruvian-orchestrator:__pkg__",
        "//tools/agent-roster:__pkg__",
    ],
)

filegroup(
    name = "roster_generic_sources",
    srcs = [
        ".agents/roster/generic/roles.tsv",
        ".agents/roster/generic/tiers.tsv",
        ".agents/roster/team-notes.md",
    ] + glob([".agents/roster/generic/prompts/*.md"]),
    visibility = ["//tools/agent-roster:__pkg__"],
)

# //tools/ci's hook tests read settings.json too, to check each hook is wired.
exports_files(
    [".claude/settings.json"],
    visibility = [
        "//tools/agent-guard:__pkg__",
        "//tools/ci:__pkg__",
    ],
)

# The Claude Code hooks //tools/ci's rust_tests run for real
# (block_queue_bypass_test, kube_setup_test, session_start_test).
exports_files(
    [
        ".claude/block-queue-bypass.sh",
        ".claude/kube-setup.sh",
        ".claude/session-start.sh",
    ],
    visibility = ["//tools/ci:__pkg__"],
)

# The cloud-session tailnet hook that //tools/cloud-bootstrap:configure-tailscale
# writes; its test checks this file is what the tool writes. //tools/ci's
# session_start_test checks the session-start hook runs it.
exports_files(
    [".claude/tailscale-up.sh"],
    visibility = [
        "//tools/ci:__pkg__",
        "//tools/cloud-bootstrap:__pkg__",
    ],
)

exports_files(
    [
        ".claude-plugin/marketplace.json",
    ],
    visibility = ["//tools/sync-site-tools:__pkg__"],
)

# .github/ has no BUILD file, so its workflows belong to THIS package and must
# be exported to be reachable as a `data` dep.
#
# //tools/delivery/gen's tests read the GENERATED delivery workflows and the
# REUSABLE workflows it calls, mechanically, on every test run: the generated
# file must pass each callee exactly the inputs that callee declares, and the
# promotion soak gate must scan a job name that actually exists. Reading frozen
# copies instead would let the real files drift apart while the tests stayed
# green, which is the failure these guards exist to catch. Narrow visibility:
# this is not an invitation for other targets to depend on workflow files.
#
# The per-app LEGACY entries are gone: Phase 3 deleted those workflows, so the
# only workflow files left here are the reusables the generated workflows
# call and release-hold.yaml (which names generated job ids). The generated
# per-app workflows themselves come through //:workflow_files below, so a new
# app's file needs no entry here.
# The delivery guards scan the WHOLE workflow surface, not a hand-listed subset:
# "no workflow actively references a deleted one" is only a real property if the
# scan sees every workflow, and a per-file list would silently stop covering the
# next one somebody adds. Same for the composite actions: the generated file
# passes them inputs, and an input the action does not declare fails the run.
filegroup(
    name = "workflow_files",
    srcs = glob([".github/workflows/*.yaml"]),
    visibility = [
        "//.github/actions/setup-go:__pkg__",
        "//catalog:__pkg__",
        "//packages/upstream-track:__pkg__",
        "//tools/ci:__pkg__",
        "//tools/ci/actionpins:__pkg__",
        "//tools/conformance:__pkg__",
        "//tools/delivery/gen:__pkg__",
    ],
)

filegroup(
    name = "composite_actions",
    # Only action.yml: every composite in this repo uses that spelling, and an
    # empty glob arm is a hard error under --incompatible_disallow_empty_glob.
    srcs = glob([".github/actions/*/action.yml"]),
    visibility = [
        "//tools/ci:__pkg__",
        "//tools/conformance:__pkg__",
        "//tools/delivery/gen:__pkg__",
    ],
)

# Every file under .github, whatever its name or extension:
# //tools/ci:workflow_rustc_test scans all of them for a step that installs
# Rust, so a new workflow spelled .yml or a helper script beside an action
# cannot sit outside the scan (#4183).
filegroup(
    name = "github_files",
    srcs = glob([".github/**"]),
    visibility = ["//tools/ci:__pkg__"],
)

filegroup(
    name = "pins_manifest",
    srcs = [".github/actions/pins/action.yml"],
    visibility = ["//visibility:public"],
)

exports_files(
    [
        ".github/workflows/_changelog-summary.yaml",
        ".github/workflows/_deploy-cloud-run.yaml",
        ".github/workflows/_identity-stack-apply.yaml",
        ".github/workflows/release-hold.yaml",
    ],
    visibility = ["//tools/delivery/gen:__pkg__"],
)

# Read by //gitops/argocd/platform/headscale's test, which keeps the nodes and ports
# the homelab tunnel tries in step with the Headscale ACL that lets tag:ci reach them,
# and verifies zitadel-tunnel-setup delegates to homelab-tunnel-setup.
exports_files(
    [
        ".github/actions/homelab-tunnel-setup/action.yml",
        ".github/actions/zitadel-tunnel-setup/action.yml",
    ],
    visibility = ["//gitops/argocd/platform/headscale:__pkg__"],
)

# The rehearsal of the standalone Vitruvian Code's release, read by the test that
# keeps it running the same steps as the release workflow the mirror runs.
exports_files(
    [
        ".github/actions/rust-cache-dir/action.yml",
        ".github/workflows/vitruvian-code-mirror-toolchain.yaml",
    ],
    visibility = ["//tools/ci:__pkg__"],
)

# The check that a pull request names the products it releases. Its test holds
# the workflow to what the check is no use without: it runs again when the
# title is edited, and it reports on every pull request and queue entry.
exports_files(
    [".github/workflows/release-scope.yaml"],
    visibility = ["//tools/release-scope:__pkg__"],
)

# gazelle:prefix github.com/VitruvianSoftware/vitruvian-core

# It's faster to avoid type-checking in a devserver when using monorepo packages.
# If you commonly ship your npm packages outside the repo, change this to "npm_package"
# gazelle:js_package_rule_kind js_library

# We prefer BUILD instead of BUILD.bazel
# gazelle:build_file_name BUILD
# gazelle:exclude tools/githooks/*
# gazelle:exclude .agents
# infrastructure/pulumi is a separate Go module (not in //:go.work), deployed
# via `pulumi up` and never Bazel-built. Keep gazelle out of it entirely.
# gazelle:exclude infrastructure
# tools/pulumi holds a hand-authored macro (defs.bzl) + wrapper scripts; gazelle
# would otherwise generate a bzl_library with an unresolvable rules_shell dep.
# gazelle:exclude tools/pulumi
# tools/gitops is the same: a hand-authored macro (defs.bzl) + wrapper script
# loading rules_shell; exclude it for the identical bzl_library dep reason.
# gazelle:exclude tools/gitops
# tools/doctor is the same: a hand-authored macro (defs.bzl) + the doctor.sh
# engine loading rules_shell; exclude it for the identical bzl_library dep reason.
# gazelle:exclude tools/doctor
# tools/lint-naming is a standalone python harness with intentional violation test fixtures.
# gazelle:exclude tools/lint-naming
# pulumi/library is a grafted external library (Apache-2.0) with a multi-module
# Go tree (own go.mod per component) and a pnpm-workspace TS tree. Its Go BUILD
# files are hand-authored; its TS packages are built/tested natively (vitest)
# with Bazel ts_project targets deferred to a follow-up. Keep gazelle out so it
# does not fight the hand-authored/absent BUILD files.
# gazelle:exclude packages/pulumi/library
# pulumi/examples holds the reference foundation stages — standalone Pulumi
# projects (own go.mod, resolving the in-tree library via replace directives,
# not in //:go.work) wrapped by hand-authored pulumi_project BUILD files, same
# as infrastructure/pulumi. Keep gazelle out of the subtree.
# gazelle:exclude packages/pulumi/examples
# packages/pycompat/vitruvian-pycompat/testdata holds the standalone golden-fixture
# generator invoked manually against Python 3.12; keep gazelle from generating a
# py_binary BUILD file there (vitruvian_pycompat_test reads testdata/json_golden.jsonl directly).
# gazelle:exclude packages/pycompat/vitruvian-pycompat/testdata
# tools/release-scope/testdata holds the CPython 3.12 parity-fixture generator, run by hand
# with /opt/homebrew/bin/python3.12; keep gazelle from generating a py_binary BUILD file there.
# gazelle:exclude tools/release-scope/testdata
# packages/jq/scripts holds the standalone parity-case generator invoked manually
# against local jq 1.8.2; keep gazelle from generating a py_binary BUILD file there.
# gazelle:exclude packages/jq/scripts
# apps contains subtrees with hand-authored BUILD files or non-Go toolchains.
# Keep Gazelle out of non-Go app subtrees, while letting Gazelle manage apps/cli/vitruvian-devx
# and apps/desktop/vitruvian-courier (Go modules). The other apps are listed one by one
# because Gazelle cannot un-exclude a child of an excluded directory.
# gazelle:exclude apps/antigravity
# gazelle:exclude apps/cli/vitruvian-homelab
# gazelle:exclude apps/desktop/vitruvian-speaker
# gazelle:exclude apps/desktop/vitruvian-atrium
# gazelle:exclude apps/desktop/vitruvian-code
# gazelle:exclude apps/extensions/atrium/vitruvian-github
# gazelle:exclude apps/extensions/atrium/vitruvian-hub
# gazelle:exclude apps/extensions/atrium/vitruvian-pilot
# gazelle:exclude apps/extensions/atrium/vitruvian-scribe
# gazelle:exclude apps/extensions/atrium/vitruvian-telemetry
# gazelle:exclude apps/extensions/atrium/vitruvian-tv
# gazelle:exclude apps/embedded
# gazelle:exclude apps/mcp
# gazelle:exclude apps/mobile
# gazelle:exclude apps/suites
# gazelle:exclude apps/web

gazelle(
    name = "gazelle",
    env = {
        "ENABLE_LANGUAGES": ",".join([
            "starlark",
            "go",
            # NB: "kotlin" is intentionally omitted. The repo contains no Kotlin
            # sources, and the Kotlin Gazelle extension generates a
            # kt_jvm_library named after each package directory, which collides
            # with the existing go_library/go_binary/ts_project targets in the
            # grafted Go (homelab, devx) and TypeScript (vitruvian-slack-mcp) projects --
            # aborting `bazel run //:gazelle` repo-wide. Re-add it here if/when
            # actual Kotlin sources are introduced.
            "python",
            "js",
            "cc",
        ]),
    },
    gazelle = "@multitool//tools/gazelle",
)

# One-command BUILD/source hygiene: regenerate BUILD files (gazelle), refresh the
# Python deps manifest, then format everything (//tools/format = buildifier + every
# per-language formatter). Sequential so the formatter sees gazelle's freshly
# written BUILD files. Run `bazel run //:tidy`; the Tidy Check CI job fails a PR
# when running this would change anything.
multirun(
    name = "tidy",
    commands = [
        "//tools/agent-roster:write",
        ":gazelle",
        ":gazelle_python_manifest.update",
        "//tools/format",
    ],
    jobs = 1,  # sequential: gazelle writes BUILD files, then format formats them
)

exports_files(
    ["pyproject.toml"],
    visibility = ["//:__subpackages__"],
)

# CI's gitleaks rules. //tools/secret-scan runs the pinned gitleaks with exactly
# these, and //tools/git:commit and :push run //tools/secret-scan.
exports_files(
    [".gitleaks.toml"],
    visibility = [
        "//tools/git:__pkg__",
        "//tools/secret-scan:__pkg__",
    ],
)

# The workflow that pins actionlint (its `actionlint` job) and gates osv-scan. //tools/ci:actionlint_test fails when its
# version and tools/tools.lock.json's drift apart.
exports_files(
    [".github/workflows/ci.yaml"],
    visibility = [
        "//tools/ci:__pkg__",
        "//tools/osv-scan:__pkg__",
    ],
)

# Produce aspect_rules_py targets rather than rules_python
# gazelle:map_kind py_binary py_binary @aspect_rules_py//py:defs.bzl
# gazelle:map_kind py_library py_library @aspect_rules_py//py:defs.bzl
# gazelle:map_kind py_test py_test //tools/pytest:defs.bzl
#
# Don't walk into virtualenvs when looking for python sources.
# We don't intend to plant BUILD files there.
# gazelle:exclude **/*.venv
#
# Fetches metadata for python packages we depend on.
modules_mapping(
    name = "modules_map",
    wheels = all_whl_requirements,
)

# Provide a mapping from an import to the installed package that provides it.
# Needed to generate BUILD files for .py files.
# This macro produces two targets:
# - //:gazelle_python_manifest.update can be used with `bazel run`
#   to recalculate the manifest
# - //:gazelle_python_manifest.test is a test target ensuring that
#   the manifest doesn't need to be updated
gazelle_python_manifest(
    name = "gazelle_python_manifest",
    modules_mapping = ":modules_map",
    pip_repository_name = "pip",
)

# Core developer-environment overview: `bazel run //:doctor`. Only bazel + git
# are hard-required so this never fails on a partial setup — everything else is
# informational (warns, never gates). Per-app `:doctor` targets tighten the
# required set for their own toolchain.
doctor(
    name = "doctor",
    label = "vitruvian-core (core toolchain)",
    optional = [
        "node",
        "pnpm",
        "go",
        "gh",
        "gcloud",
        "docker",
        "direnv",
    ],
    required = [
        "bazel",
        "git",
    ],
)

# Sponsor buttons (FUNDING.yml) whose folder has no BUILD of its own: the
# monorepo's and pulumi-library's. The stripe stack's donations_pages_test.go
# checks each opens a donate page that a Payment Link backs.
exports_files(
    [
        ".github/FUNDING.yml",
        "packages/pulumi/library/.github/FUNDING.yml",
    ],
    visibility = ["//infrastructure/pulumi/platform/stripe:__pkg__"],
)

exports_files(
    [
        "packages/pulumi/library/.agents/skills/pulumi-library-ci/SKILL.md",
        "packages/pulumi/library/.github/workflows/release.yml",
    ],
    visibility = ["//packages/pulumi/library/go:__pkg__"],
)

# Repo-root files the Backstage backend's tests read: the root catalog, the
# Aspect task file the scaffolder checks for, and what the scorecard facts
# look at (LICENSE, CODEOWNERS, the incident runbook).
js_library(
    name = "backstage_backend_test_data",
    srcs = [
        ".github/CODEOWNERS",
        "LICENSE",
        "MODULE.aspect",
        "catalog-info.yaml",
        "docs/operations/incident-triage-runbook.md",
        "gitops/catalog-info.yaml",
    ],
    visibility = ["//apps/web/backstage/packages/backend:__pkg__"],
)
