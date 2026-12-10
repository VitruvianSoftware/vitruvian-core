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

// The one way the tests of Vitruvian Code and Vitruvian Courier open a
// UserDefaults suite. `bazel run //tools/conformance:check` fails a test that
// calls UserDefaults(suiteName:) itself.

import Foundation
import ObjectiveC

/// UserDefaults suites for tests, kept out of the account's real
/// ~/Library/Preferences.
///
/// A suite a test saves would otherwise stay there as a file for good:
/// taking the domain away leaves the file behind, empty. On 2026-11-02 some
/// 56,000 of them had stopped macOS saving any app's settings.
///
/// Under `bazel test`, //tools/swift-test-preferences already opens every
/// suite in a folder under the test's TEST_TMPDIR, and says so in
/// SWIFT_TEST_PREFERENCES_CONTAINER. Run any other way (`swift test`, Xcode),
/// a suite opened here goes to a folder of this process's own in the
/// temporary directory, through the same container initializer.
public nonisolated enum ScratchDefaults {
    /// The suite called `name`. Opening it again, here or through
    /// `UserDefaults(suiteName:)` in the code under test, sees what was saved,
    /// as the app's next launch would.
    public static func suite(named name: String) -> UserDefaults? {
        if ProcessInfo.processInfo.environment[containerVariable] != nil {
            return UserDefaults(suiteName: name)
        }
        guard let container = ownContainer,
              let method = class_getInstanceMethod(UserDefaults.self, containerInitializer),
              let allocated = UserDefaults.perform(NSSelectorFromString("alloc"))?.takeUnretainedValue()
        else {
            preconditionFailure("ScratchDefaults: no UserDefaults container to keep this test's preferences in")
        }
        // The initializer takes over the allocated object; leaving the one
        // reference unbalanced costs a few bytes for the run, where an extra
        // release would crash.
        typealias Initializer = @convention(c) (AnyObject, Selector, NSString, NSURL) -> UserDefaults?
        let initialize = unsafeBitCast(method_getImplementation(method), to: Initializer.self)
        return initialize(allocated, containerInitializer, name as NSString, container as NSURL)
    }

    /// Where a suite opened outside Bazel keeps its file: a folder of this
    /// process's own under the temporary directory, or nil when this macOS
    /// has no container initializer.
    public static var ownContainerFolder: URL? { ownContainer }

    /// Set by //tools/swift-test-preferences under `bazel test`.
    static let containerVariable = "SWIFT_TEST_PREFERENCES_CONTAINER"

    private static let containerInitializer = NSSelectorFromString("_initWithSuiteName:container:")

    private static let ownContainer: URL? = {
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("swift-test-preferences-\(getpid())-\(UUID().uuidString)", isDirectory: true)
        let preferences = folder.appendingPathComponent("Library/Preferences", isDirectory: true)
        guard UserDefaults.instancesRespond(to: containerInitializer),
              (try? FileManager.default.createDirectory(at: preferences, withIntermediateDirectories: true)) != nil
        else { return nil }
        return folder
    }()
}
