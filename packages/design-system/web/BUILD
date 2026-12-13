# Copyright (c) 2026 VitruvianSoftware
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in
# all copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

# @vitruviansoftware/design-system: Vitruvian, the shared design language --
# CSS token layer + React component library + Storybook.
#
# This BUILD is hand-authored for the same reason as //vitruvian-slack-mcp and
# //apps/suites/vitruvian-tabs/shared: a single co-located ts_project whose tsconfig (rootDir
# ./src, outDir ./dist) resolves consistently, plus a Storybook devserver the
# aspect JS/TS Gazelle extension does not model. Gazelle would rewrite this
# file (leaving a broken empty src glob), emit a separate src/BUILD, and try to
# generate targets for the .storybook/ config.
# gazelle:ignore
# gazelle:exclude src
# gazelle:exclude .storybook
# gazelle:exclude tools

load("@aspect_rules_js//js:defs.bzl", "js_binary", "js_test")
load("@aspect_rules_js//npm:defs.bzl", "npm_package")
load("@aspect_rules_swc//swc:defs.bzl", "swc")
load("@aspect_rules_ts//ts:defs.bzl", "ts_project")
load("@bazel_skylib//lib:partial.bzl", "partial")
load("@npm//:defs.bzl", "npm_link_all_packages")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("//tools/doctor:defs.bzl", "doctor")
load("//tools/pipeline:defs.bzl", "pipeline_unit")

# Shared platform design system: visible to all workspace packages across
# the monorepo, preventing unvetted external dependency linkage.
package(default_visibility = ["//:__subpackages__"])

npm_link_all_packages(name = "node_modules")

# tokens.json is the single source of truth for the design language's values,
# and //packages/design-system/android regenerates its Kotlin token layer from
# it. Exported so that drift check can read the file as a Bazel input rather
# than reaching across the tree at runtime.
exports_files([
    "src/Icons.tsx",
    "src/Illustrations.tsx",
    "src/a2ui/catalog.json",
    "src/tokens.json",
])

# The plain-CSS half of the design system, for pages that load stylesheets
# directly rather than through a bundler (for example the Vitruvian Userkit
# extension's popup): tokens.css with the fonts and brand art it references.
filegroup(
    name = "css_assets",
    srcs = ["src/tokens.css"] + glob([
        "src/brand/**",
        "src/fonts/**",
    ]),
)

# Stories are dev-only: they must not land in dist/ or in the published
# package, so they are excluded from the library. Storybook's build only
# strips their types (esbuild), so the `typecheck` script -- run by the
# storybook-image workflow -- is what actually checks them, not this target.
#
# tsconfig.json deliberately uses module=esnext + moduleResolution=bundler
# rather than nodenext, matching //vitruvian-slack-mcp (the repo's other "type":"module"
# package). Under nodenext tsc decides ESM-vs-CJS by reading the nearest
# package.json, which is not an input to this action's sandbox, so every file
# is treated as CommonJS and every export fails verbatimModuleSyntax (TS1295).
# esnext is unconditionally ESM, so the question never arises. Relative imports
# still carry .js extensions: bundler resolution allows them, and the emitted
# dist/ needs them to be loadable as real Node ESM.
ts_project(
    name = "lib",
    srcs = glob(
        [
            "src/**/*.ts",
            "src/**/*.tsx",
        ],
        exclude = ["src/**/*.stories.tsx"],
    ) + ["src/a2ui/catalog.json"],
    declaration = True,
    declaration_map = True,
    out_dir = "dist",
    resolve_json_module = True,
    root_dir = "src",
    source_map = True,
    # ts_project's own out_dir/root_dir govern tsc's declaration-only emit;
    # they are NOT forwarded to a custom `transpiler` (aspect_rules_ts's
    # common_kwargs passed to the transpiler carries only tags/visibility/
    # testonly). Left as bare `swc`, SWC defaults to mirroring root_dir's
    # layout in place (e.g. src/index.ts -> src/index.js), landing real JS
    # outside out_dir entirely while only declarations reach dist/ -- so
    # package.json's "main"/exports (dist/index.js) resolves for every
    # pnpm/tsc-built consumer but not for anything Bazel bundles. partial.make
    # passes the same out_dir/root_dir straight through to swc so both build
    # paths agree on one layout.
    transpiler = partial.make(
        swc,
        out_dir = "dist",
        root_dir = "src",
    ),
    tsconfig = "tsconfig.json",
    deps = [
        ":node_modules/@types/react",
        ":node_modules/@types/react-dom",
        ":node_modules/react",
    ],
)

# Linked into consumers' node_modules by npm_translate_lock (pnpm workspace
# package); rules_js 3.x expects the target to be named "pkg".
#
# The stylesheets, vendored woff2 fonts, and tokens.json are shipped from
# src/ -- they are not compiled, and the package's exports map points at
# src/*.css and src/tokens.json. dist/ holds only the JS + .d.ts.
npm_package(
    name = "pkg",
    srcs = [
        "package.json",
        "src/a2ui/catalog.json",
        "src/tokens.css",
        "src/tokens.json",
        "src/vitruvian.css",
        ":lib",
    ] + glob([
        "src/brand/**",
        "src/fonts/**",
    ]),
    visibility = ["//visibility:public"],
)

ts_project(
    name = "stories_typecheck",
    testonly = True,
    srcs = glob([
        "src/**/*.ts",
        "src/**/*.tsx",
        ".storybook/preview.tsx",
    ]),
    extends = "tsconfig.json",
    no_emit = True,
    resolve_json_module = True,
    tsconfig = "tsconfig.stories.json",
    validate = False,
    deps = [
        ":node_modules/@storybook/addon-a11y",
        ":node_modules/@storybook/addon-docs",
        ":node_modules/@storybook/react-vite",
        ":node_modules/@tailwindcss/vite",
        ":node_modules/@types/react",
        ":node_modules/@types/react-dom",
        ":node_modules/react",
        ":node_modules/react-dom",
        ":node_modules/storybook",
        ":node_modules/vite",
    ],
)

rust_library(
    name = "tokens_sync_lib",
    srcs = ["tools/src/lib.rs"],
    crate_name = "design_tokens_sync",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
)

rust_binary(
    name = "tokens_sync",
    srcs = ["tools/src/main.rs"],
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    deps = [":tokens_sync_lib"],
)

rust_test(
    name = "tokens_sync_test",
    size = "small",
    crate = ":tokens_sync_lib",
    data = [
        "src/index.ts",
        "src/tokens.css",
        "src/tokens.json",
        "src/tokens.ts",
        "src/vitruvian.css",
    ] + glob([
        "src/brand/**",
        "src/fonts/**",
    ]),
    edition = "2021",
)

# The Storybook devserver: `bazel run //packages/design-system/web:storybook`.
# Not a build target -- Storybook is a dev tool, and its vite pipeline is not
# modelled in Bazel. The static export (`build-storybook`) is deliberately left
# to pnpm until someone needs it in CI; see the note in README.md.
js_binary(
    name = "storybook",
    args = [
        "dev",
        "-p",
        "6006",
        "--no-open",
    ],
    data = [
        "package.json",
        "tsconfig.json",
        ":node_modules/@storybook/addon-a11y",
        ":node_modules/@storybook/addon-docs",
        ":node_modules/@storybook/react-vite",
        ":node_modules/@tailwindcss/vite",
        ":node_modules/react",
        ":node_modules/react-dom",
        ":node_modules/storybook",
        ":node_modules/tailwindcss",
        ":node_modules/vite",
    ] + glob([
        ".storybook/**",
        "src/**",
    ]),
    entry_point = ":node_modules/storybook/dir",
)

# Developer-environment check: `bazel run //packages/design-system/web:doctor`.
doctor(
    name = "doctor",
    label = "design-system (Vitruvian)",
    required = [
        "bazel",
        "git",
        "node",
        "pnpm",
    ],
)

js_test(
    name = "a2ui_catalog_test",
    size = "small",
    data = [
        "src/a2ui/catalog.json",
        ":lib",
        ":node_modules/react",
        ":node_modules/react-dom",
    ],
    entry_point = "src/a2ui/a2ui.test.mjs",
)

pipeline_unit(
    name = "design-system",
    persona = "frontend",
    runner = "ubuntu-26.04",
    test_targets = [
        ":a2ui_catalog_test",
        ":lib",
        ":stories_typecheck",
        ":tokens_sync_test",
    ],
    tier = "L1",
    timeout_minutes = 15,
)
