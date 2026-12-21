# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

# .github/workflows is a package of its own so the planner can tell which tests
# a workflow change reaches. It maps a changed file to the package that holds
# it. While these files sat in the root package, that walk found no package at
# all, so a pull request that changed only workflows planned no tests, and
# only the nightly full sweep ran the tests that read them (#6449). Now a
# change here runs exactly the tests whose data names a file here.
#
# Narrow visibility: this is not an invitation for other targets to depend on
# workflow files. Each export names its readers.

# gazelle:ignore

# Every workflow, for the guards that scan the whole surface (see //:workflow_files).
filegroup(
    name = "workflow_files",
    srcs = glob(["*.yaml"]),
    visibility = ["//:__pkg__"],
)

# Every file here but this one, for //:github_files (every file under .github).
filegroup(
    name = "all_files",
    srcs = glob(
        ["**"],
        exclude = ["BUILD"],
    ),
    visibility = ["//:__pkg__"],
)

# setup-bazel's tests verify bazel-repo-cache.yaml.
exports_files(
    ["bazel-repo-cache.yaml"],
    visibility = ["//.github/actions/setup-bazel:__pkg__"],
)

# The vrelay installer's tests, through //:vrelay_release_workflow.
exports_files(
    ["vitruvian-relay-connector-release.yaml"],
    visibility = ["//:__pkg__"],
)

# ci.yaml pins actionlint and gates osv-scan; the Grafana CI dashboard's tests
# read it and prune-pr-caches.yaml through //:queue_targets_sources.
exports_files(
    ["ci.yaml"],
    visibility = [
        "//:__pkg__",
        "//tools/ci:__pkg__",
        "//tools/osv-scan:__pkg__",
    ],
)

exports_files(
    ["prune-pr-caches.yaml"],
    visibility = ["//:__pkg__"],
)

# android-emulator's tests verify android-emulator-cache.yaml parity.
exports_files(
    ["android-emulator-cache.yaml"],
    visibility = ["//.github/actions/android-emulator:__pkg__"],
)

# setup-go's tests verify go-cache.yaml.
exports_files(
    ["go-cache.yaml"],
    visibility = ["//.github/actions/setup-go:__pkg__"],
)

# The rehearsal of the standalone Vitruvian Code's release, read by the test
# that keeps it running the same steps as the release workflow the mirror runs.
exports_files(
    ["vitruvian-code-mirror-toolchain.yaml"],
    visibility = ["//tools/ci:__pkg__"],
)

# The check that a pull request names the products it releases.
exports_files(
    ["release-scope.yaml"],
    visibility = ["//tools/release-scope:__pkg__"],
)

# gods-eye-view's e2e tests check the image workflow and the reusable build it
# calls: multi-arch platforms, the ghcr target, buildx and the layer cache.
exports_files(
    [
        "_node-image-build.yaml",
        "gods-eye-view-image.yaml",
    ],
    visibility = ["//apps/web/gods-eye-view/tests/e2e:__pkg__"],
)
