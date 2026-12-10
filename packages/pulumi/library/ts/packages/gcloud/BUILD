load("@aspect_rules_js//js:defs.bzl", "js_library")
load("@aspect_rules_js//npm:defs.bzl", "npm_package")
load("@npm//:defs.bzl", "npm_link_all_packages")

# Links this package's own deps (@pulumi/command) for
# //packages/pulumi/library/ts:tsc_all_packages_test.
npm_link_all_packages(name = "node_modules")

# Minimal packaging target so aspect_rules_js can link this pnpm workspace
# package into the virtual store. The full ts_project build (compiled dist/)
# is deferred — the package builds/tests natively via pnpm+vitest, and
# pulumi/library is gazelle-excluded, so this file is maintained by hand.
npm_package(
    name = "pkg",
    srcs = ["package.json"] + glob(
        ["src/**"],
        allow_empty = True,
    ),
    visibility = ["//visibility:public"],
)

# Sources compiled by //packages/pulumi/library/ts:tsc_all_packages_test.
js_library(
    name = "tsc_srcs",
    srcs = [
        "package.json",
        "tsconfig.json",
    ] + glob(
        ["src/**"],
        allow_empty = True,
    ),
    visibility = ["//packages/pulumi/library/ts:__pkg__"],
)
