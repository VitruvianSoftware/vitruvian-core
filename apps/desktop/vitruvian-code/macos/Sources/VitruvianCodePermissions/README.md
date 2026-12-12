# VitruvianCodePermissions

## Overview
The permissions Vitruvian Code shows in its first-run step and in Settings → Permissions, built on the shared `MacPermissions` package (`packages/macos-permissions` in the monorepo, `macos-permissions/` beside `macos/` in the standalone repo). A module of its own so the shared core, and the Atrium tool built on it, stay free of that package.

## Interface
- `[CodePermissions.swift:CodePermissions]`: `requirements()`, the rows in order.

## Verification
- Run: `bazel test --config=macos-app //apps/desktop/vitruvian-code/macos:VitruvianCodeTests --test_filter=CodePermissionsTests`
