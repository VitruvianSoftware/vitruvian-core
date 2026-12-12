// swift-tools-version: 5.9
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
    name: "VitruvianSpeaker",
    platforms: [.macOS(.v14)],
    products: [
        // The tool for the Vitruvian app; the app itself is the executable
        // target below, built by `swift build` as before.
        .executable(name: "vitruvian-speaker-tool", targets: ["VitruvianSpeakerTool"]),
    ],
    dependencies: [
        // The Vitruvian tool kit, for the tool targets below. The kit's
        // `ToolWaker` came with 1.1.0, the `choice` block and
        // `App.supports` with 1.3.0, the `chips` block with 1.8.0, and the
        // `Tool.serve` autoreleasepool drain fix with 1.9.4
        // (`atrium-extension/src/version_test.rs` holds this line to all three).
        .package(url: "https://github.com/VitruvianSoftware/vitruvian-sdk", from: "1.9.4"),
        .package(path: "../../../packages/colab-gpu"),
        .package(path: "../../../packages/macos-permissions"),
        .package(path: "../../../packages/macos-test-support"),
    ],
    targets: [
        .target(
            name: "VitruvianSpeakerCore",
            dependencies: [
                .product(name: "ColabGPU", package: "colab-gpu"),
                .product(name: "MacPermissions", package: "macos-permissions"),
            ],
            path: "Sources/VitruvianSpeakerCore"
        ),
        .executableTarget(
            name: "VitruvianSpeaker",
            dependencies: [
                "VitruvianSpeakerCore",
                .product(name: "MacPermissions", package: "macos-permissions"),
            ],
            path: "Sources/VitruvianSpeaker"
        ),
        // The Speaker tool for the Vitruvian app: its core, its
        // program and its tests. MUST MIRROR BUILD, target for target.
        .target(
            name: "VitruvianSpeakerToolCore",
            dependencies: [
                "VitruvianSpeakerCore",
                .product(name: "VitruvianToolKit", package: "vitruvian-sdk"),
                .product(name: "VitruvianToolProtocol", package: "vitruvian-sdk"),
            ],
            path: "Sources/VitruvianSpeakerToolCore"
        ),
        .executableTarget(
            name: "VitruvianSpeakerTool",
            dependencies: ["VitruvianSpeakerCore", "VitruvianSpeakerToolCore"],
            path: "Sources/VitruvianSpeakerTool"
        ),
        // One hang guard per test, shared by its waits (BUILD's twin).
        .target(
            name: "VitruvianSpeakerTestSupport",
            path: "Tests/VitruvianSpeakerTestSupport"
        ),
        .testTarget(
            name: "VitruvianSpeakerToolTests",
            dependencies: ["VitruvianSpeakerCore", "VitruvianSpeakerTestSupport", "VitruvianSpeakerToolCore"],
            path: "Tests/VitruvianSpeakerToolTests"
        ),
        .testTarget(
            name: "VitruvianSpeakerTests",
            dependencies: [
                "VitruvianSpeakerCore",
                "VitruvianSpeakerTestSupport",
                .product(name: "ColabGPU", package: "colab-gpu"),
                .product(name: "MacPermissions", package: "macos-permissions"),
                .product(name: "MacTestSupport", package: "macos-test-support"),
            ],
            path: "Tests/VitruvianSpeakerTests"
        ),
    ]
)
