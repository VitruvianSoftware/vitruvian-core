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

/// How many notices of each name this process has finished handling.
///
/// A notice crosses processes (`DistributedNotificationCenter`) and is
/// handled later, on the main actor, so a test cannot see when "nothing
/// happened" is final. It waits for this count to go up instead: the handler
/// has run and done all it was going to do. Nothing in the app reads it.
///
/// Counted per name across every listener of that name in the process, so a
/// test relies on there being one listener for the names it waits on.
enum HandledNotices {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var counts: [String: Int] = [:]

    /// Notices named `name` handled so far in this process.
    static func count(of name: Notification.Name) -> Int {
        lock.withLock { counts[name.rawValue, default: 0] }
    }

    /// Called by a listener once its handler has run.
    static func handled(_ name: Notification.Name) {
        lock.withLock { counts[name.rawValue, default: 0] += 1 }
    }
}
