// swift-tools-version: 5.9
// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import PackageDescription

// Vitruvian Courier.app. MUST MIRROR BUILD, target for target: VitruvianCourierCore (everything the tests need),
// VitruvianCourier (the app, with @main), VitruvianCourierCoreTests, and VitruvianCourierViewTests, which renders the
// app's views (Bazel builds them without App.swift as :VitruvianCourierViews for it, since a test can't link @main;
// SwiftPM tests the executable target).
//
// `swift run VitruvianCourier` needs an engine: set VITRUVIAN_COURIER_ENGINE_PATH to a built vitruvian-courier-engine,
// and VITRUVIAN_COURIER_DATA_DIR to a scratch folder (never your real data). `scripts/test.sh` runs the tests.
let package = Package(
    name: "VitruvianCourier",
    platforms: [.macOS(.v14)],
    dependencies: [
        // The colours of a message's fenced code blocks, shared with Vitruvian Code (BUILD's
        // //packages/syntax-highlight:SyntaxHighlight).
        .package(path: "../../../../packages/syntax-highlight"),
        // The first-run permissions step and Settings ▸ Permissions, shared with the other Mac apps (BUILD's
        // //packages/macos-permissions:MacPermissions).
        .package(path: "../../../../packages/macos-permissions"),
        // The tests' scratch UserDefaults suites and light and dark snapshots, shared with Vitruvian Code and
        // Speaker (BUILD's //packages/macos-test-support:MacTestSupport).
        .package(path: "../../../../packages/macos-test-support"),
    ],
    targets: [
        .target(
            name: "VitruvianCourierCore",
            dependencies: [
                .product(name: "MacPermissions", package: "macos-permissions"),
            ],
            path: "Sources/VitruvianCourierCore"
        ),
        .executableTarget(
            name: "VitruvianCourier",
            dependencies: [
                "VitruvianCourierCore",
                .product(name: "MacPermissions", package: "macos-permissions"),
                .product(name: "SyntaxHighlight", package: "syntax-highlight"),
            ],
            path: "Sources/VitruvianCourier"
        ),
        .testTarget(
            name: "VitruvianCourierCoreTests",
            dependencies: [
                "VitruvianCourierCore",
                .product(name: "MacPermissions", package: "macos-permissions"),
                .product(name: "MacTestSupport", package: "macos-test-support"),
            ],
            path: "Tests/VitruvianCourierCoreTests"
        ),
        .testTarget(
            name: "VitruvianCourierViewTests",
            dependencies: [
                "VitruvianCourier",
                "VitruvianCourierCore",
                .product(name: "MacPermissions", package: "macos-permissions"),
                .product(name: "MacTestSupport", package: "macos-test-support"),
            ],
            path: "Tests/VitruvianCourierViewTests"
        ),
    ]
)
