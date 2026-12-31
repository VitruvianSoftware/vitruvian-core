# Gitops Values Render

## Overview
Renders every chart an ArgoCD Application or ApplicationSet under `gitops/`
deploys, remote or in this repo, with the values, release name and namespace
ArgoCD gives it, and fails if:

- the chart does not render with those values (its `values.schema.json`
  included), which would freeze the Application at its last good state;
- it renders a kind the Application's AppProject does not allow, which would
  make ArgoCD refuse the whole sync. The message names the kind, the template
  and the list to add it to. The rules are in `kinds.rs`;
- it renders a kind that is on neither list in `kinds.rs` (cluster-scoped or
  namespaced): only the cluster knows which it is, so someone has to say;
- an Application uses something this can't work out exactly, such as a template
  expression in its name or values, or a range of chart versions.

It can't see a kind a chart renders only when the cluster offers some API
(`.Capabilities.APIVersions`). Of the manifests outside a chart, those under
`gitops/argocd/applications` are checked against their project's
`namespaceResourceWhitelist` by `check_project_kind_allowlist` in
`//tools/conformance`; nothing checks the others.

## Interface
- `[lib.rs:run]`

## Side Effects
- Pulls the remote charts, each once, into `CHART_CACHE_DIR` if that is set (and
  uses what is there already, and removes the ones no Application uses any more),
  or else into a temporary folder, which it removes. Give two runs at once a
  folder each.

## Verification
- Run: `bazel test //tools/ci:gitops_values_render_lib_test`
- On the real tree (needs `helm`, PyYAML and the network):
  `bazel run //tools/ci:gitops_values_render`
