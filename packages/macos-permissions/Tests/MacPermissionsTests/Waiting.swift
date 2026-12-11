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

/// Waits until `condition` holds, checking every 20 ms, for up to `deadline`.
/// Returns at the deadline without failing: the caller asserts what it needs.
@MainActor
func waitUntil(_ condition: () -> Bool, deadline: Duration = .seconds(2)) async throws {
    let end = ContinuousClock.now + deadline
    while !condition(), ContinuousClock.now < end {
        try await Task.sleep(for: .milliseconds(20))
    }
}

/// The count once it has stopped changing for `quiet`; nil if it is still
/// changing at the deadline.
@MainActor
func settledCount(
    _ count: () -> Int, quiet: Duration = .milliseconds(250), deadline: Duration = .seconds(3)
) async throws -> Int? {
    let end = ContinuousClock.now + deadline
    var last = count()
    var unchangedSince = ContinuousClock.now
    while ContinuousClock.now < end {
        try await Task.sleep(for: .milliseconds(25))
        let current = count()
        if current != last {
            last = current
            unchangedSince = ContinuousClock.now
        } else if ContinuousClock.now - unchangedSince >= quiet {
            return current
        }
    }
    return nil
}
