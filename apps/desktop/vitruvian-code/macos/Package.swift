// swift-tools-version: 6.0
// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

import PackageDescription

let package = Package(
    name: "VitruvianCode",
    platforms: [.macOS(.v14)],
    products: [
        .executable(name: "VitruvianCode", targets: ["VitruvianCode"]),
        // The tool for the Vitruvian app; the app is built by `swift build`
        // as the executable target below, as before.
        .executable(name: "vitruvian-code-tool", targets: ["VitruvianCodeTool"]),
    ],
    dependencies: [
        // The Vitruvian tool kit, for the tool target below. The tool needs
        // 1.9.0: `onSlot`, `dockToSlot`, `showNotice`, `Panel.onClose`, and
        // `picker: "folder"` came with 1.9.0 (`atrium-extension/src/version_test.rs` holds
        // this line to it).
        .package(url: "https://github.com/VitruvianSoftware/vitruvian-sdk", from: "1.9.0"),
        // The code blocks' syntax colours, shared with Vitruvian Courier. It
        // lives outside this folder (packages/syntax-highlight), so the mirror
        // gets its own copy at ../syntax-highlight and tools/copybara/copy.bara.sky
        // rewrites this path to match; mirror_build_test lays the files out the
        // same way before it runs `swift build`.
        .package(path: "../../../../packages/syntax-highlight"),
        // The tests' scratch UserDefaults suites, shared with Vitruvian
        // Courier (packages/macos-test-support); the mirror gets its own copy
        // at ../macos-test-support the same way.
        .package(path: "../../../../packages/macos-test-support"),
        // The permissions step and Settings tab, shared with Vitruvian
        // Courier and Speaker (packages/macos-permissions/swift); the mirror
        // gets its own copy at ../macos-permissions the same way. Named, because
        // a path package is otherwise known by its folder's name, which is
        // `swift` here and `macos-permissions` in the mirror: the name keeps
        // the `.product(…, package: "MacPermissions")` lines below the same in both.
        .package(name: "MacPermissions", path: "../../../../packages/macos-permissions/swift"),
    ],
    targets: [
        // MUST MIRROR apps/desktop/vitruvian-code/macos/BUILD. These sources have TWO build
        // definitions -- Bazel for the monorepo, SwiftPM for the exported
        // standalone (VitruvianSoftware/vitruvian-code) -- and only the Bazel one
        // runs in this repo's CI. When this manifest omitted the shared core
        // target, the monorepo Bazel build stayed green here while EVERY
        // release build on the mirror failed with a missing-module error,
        // from 2026-07-11 until 2026-08-20.
        // Nothing was watching the mirror, so nothing said so (#1511, #1851).
        // A target added to BUILD must be added here in the same change.
        .target(
            name: "VitruvianCodeCore",
            path: "Sources/VitruvianCodeCore"
        ),
        // The shared chat view. Swift 6 mode, as the core.
        // Its resources are BUILD's `shared_ui_resources`, file for file.
        // SwiftPM writes them to VitruvianCode_VitruvianCodeUI.bundle beside the
        // executable; scripts/src/bundle.rs copies that folder into the app, and
        // VitruvianCodeMermaidPage looks for it by that name.
        .target(
            name: "VitruvianCodeUI",
            dependencies: [
                "VitruvianCodeCore",
                .product(name: "SyntaxHighlight", package: "syntax-highlight"),
            ],
            path: "Sources/VitruvianCodeUI",
            resources: [
                .copy("Resources/mermaid.min.js"),
                .copy("Resources/mermaid-LICENSE.txt"),
            ]
        ),
        // The Code tool for the Vitruvian app: its core, on the two
        // shared libraries and the kit. Swift 6 mode, as the core.
        .target(
            name: "VitruvianCodeToolCore",
            dependencies: [
                "VitruvianCodeCore",
                .product(name: "VitruvianToolKit", package: "vitruvian-sdk"),
                .product(name: "VitruvianToolProtocol", package: "vitruvian-sdk"),
            ],
            path: "Sources/VitruvianCodeToolCore"
        ),
        // The tool's program. Swift 6 mode, as the core.
        .executableTarget(
            name: "VitruvianCodeTool",
            dependencies: [
                "VitruvianCodeCore",
                "VitruvianCodeToolCore",
                "VitruvianCodeUI",
                .product(name: "VitruvianToolKit", package: "vitruvian-sdk"),
                .product(name: "VitruvianToolProtocol", package: "vitruvian-sdk"),
            ],
            path: "Sources/VitruvianCodeTool",
            // The tool folder may hold 256 MB, and Node alone takes 215. Local symbols
            // (`-x`) and the debug map (`-S`) are about half of this program, and
            // nothing reads them at run time. `-x` alone leaves the debug map in.
            linkerSettings: [.unsafeFlags(["-Xlinker", "-x", "-Xlinker", "-S"], .when(configuration: .release))]
        ),
        // The permissions the app shows up front and in Settings. A module of
        // its own so the core and the tool stay free of the package. Swift 6
        // mode, as the package.
        .target(
            name: "VitruvianCodePermissions",
            dependencies: [.product(name: "MacPermissions", package: "MacPermissions")],
            path: "Sources/VitruvianCodePermissions"
        ),
        .executableTarget(
            name: "VitruvianCode",
            dependencies: [
                "VitruvianCodeCore",
                "VitruvianCodePermissions",
                "VitruvianCodeUI",
                .product(name: "MacPermissions", package: "MacPermissions"),
            ],
            path: "Sources/VitruvianCode",
            // The app shell is Swift 5 code. Only the shared core is Swift 6.
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        // The same tests BUILD's VitruvianCodeTests runs, over the two shared
        // libraries (the app has `@main`, so it cannot be linked into a test). Swift 5 mode
        // because that is how Bazel compiles them. They find the shared
        // sources and `../testdata` from their own file's path, so nothing is
        // copied; `swift build` does not compile this target.
        // The tool's tests, Swift 6 mode as the core they test.
        .testTarget(
            name: "VitruvianCodeToolTests",
            dependencies: [
                "VitruvianCodeCore",
                "VitruvianCodeToolCore",
                .product(name: "MacTestSupport", package: "macos-test-support"),
            ],
            path: "Tests/VitruvianCodeToolTests"
        ),
        .testTarget(
            name: "VitruvianCodeTests",
            dependencies: [
                "VitruvianCodeCore",
                "VitruvianCodePermissions",
                "VitruvianCodeUI",
                .product(name: "MacPermissions", package: "MacPermissions"),
                .product(name: "MacTestSupport", package: "macos-test-support"),
            ],
            path: "Tests",
            // The tool's tests are the target above, on the tool's core.
            exclude: ["VitruvianCodeToolTests"],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
    ]
)
