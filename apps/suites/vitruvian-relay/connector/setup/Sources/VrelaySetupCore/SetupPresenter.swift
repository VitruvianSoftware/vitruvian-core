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

/// What showing the setup window does, every time: at launch, and when the app
/// is opened again (the Dock, `open`, `vrelay permissions` while it runs).
@MainActor
public struct SetupPresenter {
    private let starter: SystemEventsStarter
    private let refresh: @MainActor @Sendable () async -> Void
    private let show: @MainActor () -> Void

    /// `refresh` reads the rows again; `show` shows the window or brings it forward.
    public init(
        starter: SystemEventsStarter = SystemEventsStarter(),
        refresh: @escaping @MainActor @Sendable () async -> Void,
        show: @escaping @MainActor () -> Void
    ) {
        self.starter = starter
        self.refresh = refresh
        self.show = show
    }

    /// Starts System Events if it isn't running (it may have quit since the
    /// app opened), then shows the window. The AppleScript row can only be
    /// read while System Events runs, so once a launch from here is done the
    /// rows are read again rather than waiting for the next poll.
    public func present() {
        let refresh = refresh
        starter.startIfNeeded { _ in
            Task { @MainActor in await refresh() }
        }
        show()
    }
}
