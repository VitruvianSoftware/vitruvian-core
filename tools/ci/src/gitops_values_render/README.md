# Gitops Values Render

## Overview
Renders every remote chart an ArgoCD Application deploys with a values file from
this repo, and every chart in this repo that one deploys, and fails if:

- the chart does not render with those values (its `values.schema.json`
  included), which would freeze the Application at its last good state;
- it renders a kind the Application's AppProject does not allow, which would
  make ArgoCD refuse the whole sync. The message names the kind, the template
  and the list to add it to. The rules are in `kinds.rs`.

It can't see a kind a chart renders only when the cluster offers some API
(`.Capabilities.APIVersions`). Manifests outside a chart are checked by
`check_project_kind_allowlist` in `//tools/conformance`.

## Interface
- `[lib.rs:run]`

## Invariants
- [lib.rs:547]: `assert!(is_http(b"http://example.com/charts"));`
- [lib.rs:548]: `assert!(is_http(b"https://charts.example.com"));`
- [lib.rs:549]: `assert!(!is_http(b"ghcr.io/org/charts"));`

## Side Effects
- Pulls the remote charts into a temporary folder, which it removes.

## Verification
- Run: `bazel test //tools/ci:gitops_values_render_lib_test`
- On the real tree (needs `helm`, PyYAML and the network):
  `bazel run //tools/ci:gitops_values_render`
