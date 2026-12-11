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
    name: "MacPermissions",
    platforms: [.macOS(.v14)],
    products: [
        .library(name: "MacPermissions", targets: ["MacPermissions"]),
    ],
    dependencies: [
        // The tests' scratch UserDefaults suites (BUILD's //packages/macos-test-support:MacTestSupport).
        // A mirror that copies this package also copies macos-test-support beside it, so the path holds.
        .package(path: "../macos-test-support"),
    ],
    targets: [
        // MUST MIRROR packages/macos-permissions/BUILD. Standalone mirrors
        // build this package with SwiftPM, while the monorepo builds it with Bazel.
        .target(
            name: "MacPermissions",
            path: "Sources/MacPermissions"
        ),
        .testTarget(
            name: "MacPermissionsTests",
            dependencies: [
                "MacPermissions",
                .product(name: "MacTestSupport", package: "macos-test-support"),
            ],
            path: "Tests/MacPermissionsTests"
        ),
    ]
)
