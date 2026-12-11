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
import SwiftUI

/// Every requirement as a row: the required ones first, then the optional ones
/// under an "Optional" header. Keeps the statuses live while a person can see it.
public struct PermissionsList: View {
    @ObservedObject private var center: PermissionCenter
    @State private var live = LiveUpdates()

    public init(center: PermissionCenter) {
        self.center = center
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            rows(center.requiredRequirements)
            if !center.optionalRequirements.isEmpty {
                Text("Optional")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .padding(.top, center.requiredRequirements.isEmpty ? 0 : 18)
                    .padding(.bottom, 4)
                rows(center.optionalRequirements)
            }
        }
        .background(WindowCloseReader { live.isWindowClosed = $0 })
        .onAppear {
            live.center = center
            live.isAppeared = true
        }
        .onDisappear { live.isAppeared = false }
    }

    private func rows(_ requirements: [PermissionRequirement]) -> some View {
        ForEach(Array(requirements.enumerated()), id: \.element.id) { index, requirement in
            if index > 0 { Divider().padding(.leading, 40) }
            PermissionRow(
                requirement: requirement,
                status: center.statuses[requirement.id],
                isAsking: center.asking.contains(requirement.id),
                isAnyAsking: center.isAnyAsking,
                onAllow: { Task { await center.request(requirement.id) } },
                onOpenSettings: { center.openSettings(requirement.id) })
        }
    }
}

/// Holds the list's live-update token and turns polling on while the list is
/// shown and its window is open. A class, so changing it from a window
/// notification doesn't redraw the list.
@MainActor
private final class LiveUpdates {
    let token = UUID()
    weak var center: PermissionCenter?
    var isAppeared = false { didSet { apply() } }
    /// True when the list has no open window: it closed, or the list was taken out of it.
    var isWindowClosed = false { didSet { apply() } }

    private func apply() {
        guard let center else { return }
        if isAppeared && !isWindowClosed {
            center.beginLiveUpdates(token)
        } else {
            center.endLiveUpdates(token)
        }
    }
}

/// Reports when the window the list sits in closes, and when it is back on
/// screen. SwiftUI doesn't send onDisappear when an AppKit window hosting it
/// closes, or onAppear when that window is shown again, so without this a
/// closed Settings window would keep checking statuses every few seconds.
struct WindowCloseReader: NSViewRepresentable {
    let onChange: @MainActor (_ isClosed: Bool) -> Void

    func makeNSView(context: Context) -> ReaderView {
        let view = ReaderView()
        view.onChange = onChange
        return view
    }

    func updateNSView(_ view: ReaderView, context: Context) {
        view.onChange = onChange
    }

    final class ReaderView: NSView {
        var onChange: (@MainActor (_ isClosed: Bool) -> Void)?
        // Touched only on the main actor, except to tear down in deinit.
        nonisolated(unsafe) private var observers: [any NSObjectProtocol] = []

        deinit {
            observers.forEach(NotificationCenter.default.removeObserver)
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            observers.forEach(NotificationCenter.default.removeObserver)
            observers = []
            // Out of a window: stop, even if SwiftUI never says it disappeared.
            guard let window else {
                onChange?(true)
                return
            }
            onChange?(false)
            let notifications = NotificationCenter.default
            observers.append(
                notifications.addObserver(forName: NSWindow.willCloseNotification, object: window, queue: .main) {
                    [weak self] _ in
                    MainActor.assumeIsolated { self?.onChange?(true) }
                })
            // Either one arrives when a closed window is shown again.
            for name in [NSWindow.didBecomeKeyNotification, NSWindow.didChangeOcclusionStateNotification] {
                observers.append(
                    notifications.addObserver(forName: name, object: window, queue: .main) { [weak self] _ in
                        MainActor.assumeIsolated {
                            guard let self, let window = self.window else { return }
                            self.onChange?(!window.isVisible)
                        }
                    })
            }
        }
    }
}
