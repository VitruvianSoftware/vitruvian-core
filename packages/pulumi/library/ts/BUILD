load("@aspect_rules_js//js:defs.bzl", "js_test")
load("@aspect_rules_js//npm:defs.bzl", "npm_package")
load("@npm//:defs.bzl", "npm_link_all_packages")

npm_link_all_packages(name = "node_modules")

# Minimal packaging target for the private ts/ meta-package so aspect_rules_js
# can link it into the virtual store. See a package BUILD for context.
npm_package(
    name = "pkg",
    srcs = ["package.json"],
    visibility = ["//visibility:public"],
)

filegroup(
    name = "docs_files",
    srcs = ["vitest.config.ts"],
    visibility = ["//packages/pulumi/library/go:__pkg__"],
)

# Compiles every package the way the standalone pulumi-library mirror's
# release.yml does (`npm run build`: tsc in all packages, network and
# project-factory first) with the monorepo's pinned TypeScript, then the root
# `tsc --noEmit` lint. Without it a TypeScript bump or @pulumi/gcp type change
# can break the mirror's release while every monorepo check stays green
# (PagerDuty #285: TS 6 rejects moduleResolution=node10 and inferred rootDir).
# The runner is excluded from the export (tools/copybara/copy.bara.sky,
# origin_only_exclude), like this BUILD file.
js_test(
    name = "tsc_all_packages_test",
    size = "medium",
    data = [
        "tsconfig.json",
        ":node_modules/@pulumi/gcp",
        ":node_modules/@pulumi/pulumi",
        ":node_modules/@pulumi/random",
        ":node_modules/@types/node",
        ":node_modules/typescript",
        "//packages/pulumi/library/ts/packages/gcloud:node_modules/@pulumi/command",
    ] + [
        "//packages/pulumi/library/ts/packages/app:tsc_srcs",
        "//packages/pulumi/library/ts/packages/bootstrap:tsc_srcs",
        "//packages/pulumi/library/ts/packages/budget:tsc_srcs",
        "//packages/pulumi/library/ts/packages/cai-monitoring:tsc_srcs",
        "//packages/pulumi/library/ts/packages/cb-private-pool:tsc_srcs",
        "//packages/pulumi/library/ts/packages/centralized-logging:tsc_srcs",
        "//packages/pulumi/library/ts/packages/cicd:tsc_srcs",
        "//packages/pulumi/library/ts/packages/cloud-dns:tsc_srcs",
        "//packages/pulumi/library/ts/packages/cloud-functions:tsc_srcs",
        "//packages/pulumi/library/ts/packages/cloud-router:tsc_srcs",
        "//packages/pulumi/library/ts/packages/cloud-storage:tsc_srcs",
        "//packages/pulumi/library/ts/packages/compute-instance:tsc_srcs",
        "//packages/pulumi/library/ts/packages/data:tsc_srcs",
        "//packages/pulumi/library/ts/packages/dns-hub:tsc_srcs",
        "//packages/pulumi/library/ts/packages/gcloud:tsc_srcs",
        "//packages/pulumi/library/ts/packages/google-group:tsc_srcs",
        "//packages/pulumi/library/ts/packages/hierarchical-firewall-policy:tsc_srcs",
        "//packages/pulumi/library/ts/packages/instance-template:tsc_srcs",
        "//packages/pulumi/library/ts/packages/kms:tsc_srcs",
        "//packages/pulumi/library/ts/packages/log-export:tsc_srcs",
        "//packages/pulumi/library/ts/packages/network:tsc_srcs",
        "//packages/pulumi/library/ts/packages/network-firewall-policy:tsc_srcs",
        "//packages/pulumi/library/ts/packages/network-peering:tsc_srcs",
        "//packages/pulumi/library/ts/packages/org-policy:tsc_srcs",
        "//packages/pulumi/library/ts/packages/parent-iam:tsc_srcs",
        "//packages/pulumi/library/ts/packages/private-service-connect:tsc_srcs",
        "//packages/pulumi/library/ts/packages/project-factory:tsc_srcs",
        "//packages/pulumi/library/ts/packages/pubsub:tsc_srcs",
        "//packages/pulumi/library/ts/packages/simple-bucket:tsc_srcs",
        "//packages/pulumi/library/ts/packages/vpc-service-controls:tsc_srcs",
        "//packages/pulumi/library/ts/packages/vpn-ha:tsc_srcs",
    ],
    entry_point = "tsc_all_packages_test.mjs",
)
