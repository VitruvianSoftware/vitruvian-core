# swift-linux

Compiles the repository's Swift with swift.org's Linux toolchain, to catch a compile error
without a Mac.

Every `swift_library` here is Apple-only (`APPLE_TOOLCHAIN_ONLY` in `//tools/apple:defs.bzl`):
a Linux build skips it, so on a Linux machine or in a cloud session a Swift error used to show
up only when the macOS CI lane ran, many minutes after the push. A `swift_linux_module`
compiles the same sources with Swift 6.4 for Linux (`@swift_linux_x86_64`, pinned in
`MODULE.bazel` beside `.xcode-version`'s Xcode 27.0), through the type checker and Swift 6's
data-race checks, and emits the module for the modules that import it. Nothing is linked and
nothing runs.

```sh
bazel test //apps/extensions/atrium/vitruvian-scribe:linux_typecheck
```

## What it covers

Vitruvian Scribe: `ScribeToolCore`, the `scribe-tool` executable and the unit tests, with the
packages they import (`VitruvianToolProtocol`, `VitruvianToolKit`, `ColabGPU`,
`AgentTelemetry`, `MCPServerKit`). Each package declares its `*_linux` module beside its
`swift_library`, from the same sources.

It is not a CI gate: the macOS lane still builds and tests everything for real, and the
toolchain is a 1.1 GB download, fetched only when one of these targets is built (they are all
tagged `manual`). Run it before pushing a Swift change from Linux.

## Writing Swift that compiles on both

- Keep code that needs an Apple-only framework (Core Audio, AVFoundation, CryptoKit, Security,
  AppKit) behind `#if canImport(...)`, and the protocols and logic around it outside, so the
  rest still compiles.
- `URLSession` and friends live in `FoundationNetworking` on Linux: add
  `#if canImport(FoundationNetworking) import FoundationNetworking #endif` after
  `import Foundation`.
- `Darwin` is `Glibc` on Linux: `#if canImport(Darwin) import Darwin #elseif canImport(Glibc)
  import Glibc #endif`.
- The portable code's uses of CryptoKit's `SHA256` and of `SQLite3` compile against the
  stand-ins in `shims/`. They are declarations only and are never linked. `SQLite3` reads the
  system's `sqlite3.h` (Debian and Ubuntu: `libsqlite3-dev`).

Warnings are suppressed: Linux and macOS warn about different things, and the macOS build
reports its own.

## Adding a module

```starlark
load("//tools/swift-linux:defs.bzl", "SWIFT_LINUX_ONLY", "swift_linux_module")

swift_linux_module(
    name = "MyLibrary_linux",
    srcs = glob(["Sources/MyLibrary/**/*.swift"]),
    module_name = "MyLibrary",
    swift_version = "6",  # "5" when the swift_library has no swift.enable_v6
    tags = ["manual"],
    target_compatible_with = SWIFT_LINUX_ONLY,
    deps = ["//packages/vitruvian-sdk:VitruvianToolKit_linux"],
)
```

A C module (a directory with `module.modulemap`) is a `swift_linux_c_module`. Wrap the leaves in
a `build_test` (`@bazel_skylib//rules:build_test.bzl`) to run them with `bazel test`.

## Moving the toolchain

When `.xcode-version` moves to an Xcode with a newer Swift, move `swift_linux_x86_64` in
`MODULE.bazel` to that Swift's Ubuntu 24.04 release: check the archive against swift.org's
`.sig` with the keys at https://www.swift.org/keys/all-keys.asc, then pin its `sha256`.
