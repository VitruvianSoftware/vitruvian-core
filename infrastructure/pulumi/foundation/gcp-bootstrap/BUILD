load("@aspect_rules_js//js:defs.bzl", "js_library")
load("//tools/pipeline:defs.bzl", "pipeline_unit")
load("//tools/pulumi:defs.bzl", "pulumi_go_test", "pulumi_project")

# Live foundation bootstrap for the vitruviansoftware.dev org. Not gazelle-built /
# not in //:go.work — consumes the PUBLISHED pulumi-library Go modules (no replace;
# dogfoods the mirror-published versions). Backend: Pulumi Cloud (ipv1337).
# Run: bazel run //infrastructure/pulumi/foundation/gcp-bootstrap:preview
pulumi_project(
    name = "gcp-bootstrap",
    dir = "infrastructure/pulumi/foundation/gcp-bootstrap",
)

# `bazel test //infrastructure/pulumi/foundation/gcp-bootstrap:test` runs the
# stack's `go test ./...` locally (see pulumi_go_test() in defs.bzl).
pulumi_go_test(
    # The default (moderate, 300 s) is too tight: the merge queue timed this
    # test out at 300 s. "long" allows 900 s.
    timeout = "long",
    # sa_preview_test.go runs the whole program with the committed stack config.
    extra_data = ["Pulumi.production.yaml"],
)

# The production stack config, which the Backstage backend's workload-identity
# test checks against the deployed chart values.
js_library(
    name = "production_stack_config",
    srcs = ["Pulumi.production.yaml"],
    visibility = ["//apps/web/backstage/packages/backend:__pkg__"],
)

# CI runs :test in this presubmit job and nowhere else: ci.yaml's build-test
# skips tests tagged go-module-cache. The job restores the Go module cache
# go-cache.yaml's warm-go-test-infra job saves on main (every IaC module's
# dependencies) and runs with GOPROXY=off on a hit, so `go test` never waits
# on proxy.golang.org. Same go.sum set as that warm job, which
# go_cache_consistency_test holds it to.
pipeline_unit(
    name = "pulumi-gcp-bootstrap",
    go_module_cache = [
        "infrastructure/pulumi/**/go.sum",
        "apps/*/*/infra/**/go.sum",
        "packages/pulumi/examples/**/go.sum",
    ],
    persona = "infra",
    test_targets = [":test"],
    timeout_minutes = 30,
)
