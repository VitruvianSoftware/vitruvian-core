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

import Foundation
import MacTestSupport
import XCTest

final class ScratchDefaultsTests: XCTestCase {
    private let variable = "SWIFT_TEST_PREFERENCES_CONTAINER"

    private func uniqueName() -> String { "dev.vitruvian.macos-test-support.\(UUID().uuidString)" }

    private func realPreferencesFile(_ name: String) -> URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Preferences/\(name).plist")
    }

    /// What one opening saves, the next opening of the same suite sees, as
    /// the app's next launch would.
    func testASuiteOpenedAgainSeesWhatWasSaved() throws {
        let name = uniqueName()
        let first = try XCTUnwrap(ScratchDefaults.suite(named: name))
        first.set("kept", forKey: "word")
        XCTAssertEqual(ScratchDefaults.suite(named: name)?.string(forKey: "word"), "kept")
        XCTAssertNil(ScratchDefaults.suite(named: uniqueName())?.string(forKey: "word"), "another suite is empty")
    }

    /// Run outside Bazel (no container variable), a suite saves into this
    /// process's own folder under the temporary directory, never into the
    /// account's ~/Library/Preferences.
    func testOutsideBazelASuiteSavesUnderTheTemporaryDirectory() throws {
        let saved = getenv(variable).map { String(cString: $0) }
        unsetenv(variable)
        defer { if let saved { setenv(variable, saved, 1) } }

        let folder = try XCTUnwrap(ScratchDefaults.ownContainerFolder, "this macOS has the container initializer")
        XCTAssertTrue(folder.path.hasPrefix(FileManager.default.temporaryDirectory.path))
        let name = uniqueName()
        let suite = try XCTUnwrap(ScratchDefaults.suite(named: name))
        suite.set(42, forKey: "answer")
        XCTAssertEqual(ScratchDefaults.suite(named: name)?.integer(forKey: "answer"), 42)
        XCTAssertFalse(FileManager.default.fileExists(atPath: realPreferencesFile(name).path),
                       "nothing lands in ~/Library/Preferences")
    }
}
