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

import AppKit
import MacTestSupport
import SwiftUI
import XCTest

@MainActor
final class AppearanceSnapshotTests: XCTestCase {
    private var directory: URL!

    override func setUp() async throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("AppearanceSnapshotTests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: directory)
    }

    /// One PNG per appearance, light then dark, as wide as asked and as tall
    /// as the view needs; its pixels are its points times the screen's scale.
    func testItDrawsALightAndADarkPNG() throws {
        let images = try AppearanceSnapshot.render("label", width: 240, into: directory) {
            Text("A line of text").padding(20)
        }
        XCTAssertEqual(images.map(\.url.lastPathComponent), ["label-light.png", "label-dark.png"])
        for image in images {
            XCTAssertTrue(FileManager.default.fileExists(atPath: image.url.path))
            XCTAssertEqual(image.points.width, 240)
            XCTAssertGreaterThan(image.points.height, 20, "as tall as the text and its padding")
            let scale = image.pixels.width / image.points.width
            XCTAssertTrue(scale == 1 || scale == 2 || scale == 3, "pixels follow the screen, got \(scale)")
            XCTAssertEqual(image.pixels.height, image.points.height * scale)
            let decoded = try XCTUnwrap(NSBitmapImageRep(data: Data(contentsOf: image.url)))
            XCTAssertEqual(decoded.pixelsWide, Int(image.pixels.width))
        }
    }

    /// A height given is the height drawn, and `prepare` sees the hosting
    /// view once per appearance.
    func testAGivenHeightIsKeptAndPrepareRunsForEachAppearance() throws {
        var prepared: [NSView] = []
        let images = try AppearanceSnapshot.render(
            "fixed", width: 120, height: 80, into: directory, prepare: { prepared.append($0) }
        ) {
            Color.red
        }
        XCTAssertEqual(images.map(\.points), [NSSize(width: 120, height: 80), NSSize(width: 120, height: 80)])
        XCTAssertEqual(prepared.count, 2)
        XCTAssertEqual(prepared.map { $0.appearance?.name }, [.aqua, .darkAqua])
    }

    /// The light and dark images differ: the background follows the
    /// appearance.
    func testTheDarkImageIsDarker() throws {
        let images = try AppearanceSnapshot.render("plain", width: 40, height: 40, into: directory) {
            Color.clear
        }
        func brightness(_ url: URL) throws -> CGFloat {
            let rep = try XCTUnwrap(NSBitmapImageRep(data: Data(contentsOf: url)))
            let colour = try XCTUnwrap(rep.colorAt(x: rep.pixelsWide / 2, y: rep.pixelsHigh / 2)?
                .usingColorSpace(.deviceRGB))
            return colour.brightnessComponent
        }
        XCTAssertGreaterThan(try brightness(images[0].url), try brightness(images[1].url))
    }

    /// Under Bazel the PNGs go to the test's undeclared outputs; outside it,
    /// to the named folder under the temporary directory.
    func testTheOutputDirectoryIsBazelsOrTheFallback() {
        let folder = AppearanceSnapshot.outputDirectory(fallback: "MacTestSupportTests")
        if let outputs = ProcessInfo.processInfo.environment["TEST_UNDECLARED_OUTPUTS_DIR"] {
            XCTAssertEqual(folder.standardizedFileURL.path, URL(fileURLWithPath: outputs).standardizedFileURL.path)
        } else {
            XCTAssertEqual(folder.lastPathComponent, "MacTestSupportTests")
        }
        var isFolder: ObjCBool = false
        XCTAssertTrue(FileManager.default.fileExists(atPath: folder.path, isDirectory: &isFolder) && isFolder.boolValue)
    }
}
