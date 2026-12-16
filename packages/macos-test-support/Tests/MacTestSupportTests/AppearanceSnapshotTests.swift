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

    /// What the view's first layout leaves for later still lands before the
    /// picture is taken: a main-queue block, a task on the main actor, and a
    /// run-loop timer due within the settle budget. Each turns the view from
    /// red to green, so a picture taken too early is red.
    func testWorkLeftForLaterIsDrawn() throws {
        for later in LaterSwatch.Later.allCases {
            // A new swatch per appearance (the closure runs once for each), so the dark one is checked on its own.
            let images = try AppearanceSnapshot.render("later-\(later)", width: 40, height: 40, into: directory) {
                LaterSwatch(box: LaterSwatch.Box(), later: later)
            }
            for image in images {
                let rep = try XCTUnwrap(NSBitmapImageRep(data: Data(contentsOf: image.url)))
                let colour = try XCTUnwrap(rep.colorAt(x: rep.pixelsWide / 2, y: rep.pixelsHigh / 2)?
                    .usingColorSpace(.deviceRGB))
                XCTAssertGreaterThan(colour.greenComponent, colour.redComponent,
                                     "\(later) \(image.url.lastPathComponent) was drawn before the work landed")
            }
        }
    }

    /// With nothing waiting, settling stops as soon as the run loop is quiet
    /// and says so, rather than spending its whole budget (it returns false
    /// only when the budget runs out).
    func testSettlingAQuietViewReturnsEarly() {
        let host = NSHostingView(rootView: Text("Still"))
        host.frame = NSRect(x: 0, y: 0, width: 100, height: 30)
        // Let anything creating the view queued drain first.
        AppearanceSnapshot.settle(host)
        XCTAssertTrue(AppearanceSnapshot.settle(host), "a quiet view should not wait out the budget")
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

/// Red until work it leaves for later lands, then green.
private struct LaterSwatch: View {
    @MainActor final class Box: ObservableObject {
        @Published var done = false
    }

    enum Later: CaseIterable { case mainQueue, task, timer }

    @ObservedObject var box: Box
    let later: Later

    var body: some View {
        (box.done ? Color.green : Color.red)
            .onAppear {
                let box = box
                switch later {
                case .mainQueue:
                    DispatchQueue.main.async { MainActor.assumeIsolated { box.done = true } }
                case .task:
                    Task { @MainActor in box.done = true }
                case .timer:
                    // Due well inside the settle budget: the fixed passes this replaced would have let it fire.
                    Timer.scheduledTimer(withTimeInterval: AppearanceSnapshot.settleBudget / 4, repeats: false) { _ in
                        MainActor.assumeIsolated { box.done = true }
                    }
                }
            }
    }
}
