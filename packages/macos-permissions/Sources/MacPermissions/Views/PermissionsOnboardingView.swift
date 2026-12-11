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

import SwiftUI

/// The first-run step: why the app wants each permission, its live state, and
/// a way on. Blocks nothing: "Skip for now" is always there.
public struct PermissionsOnboardingView: View {
    private let appName: String
    private let center: PermissionCenter
    private let onFinish: () -> Void
    /// The docked panel's drag section; nil outside the panel.
    private let guide: DragGuideModel?
    /// The tallest the list gets before it scrolls; nil for no cap, when the
    /// window holding the view keeps it within its screen.
    private let listMaxHeight: CGFloat?

    /// The list's cap where nothing else limits the view: a height that fits small screens.
    static let defaultListMaxHeight: CGFloat = 520

    /// `onFinish` runs on both "Continue" and "Skip for now".
    public init(appName: String, center: PermissionCenter, onFinish: @escaping () -> Void) {
        self.init(appName: appName, center: center, guide: nil, onFinish: onFinish)
    }

    init(
        appName: String, center: PermissionCenter, guide: DragGuideModel?,
        listMaxHeight: CGFloat? = defaultListMaxHeight, onFinish: @escaping () -> Void
    ) {
        self.appName = appName
        self.center = center
        self.guide = guide
        self.listMaxHeight = listMaxHeight
        self.onFinish = onFinish
    }

    public var body: some View {
        VStack(spacing: 0) {
            VStack(spacing: 6) {
                Text("Grant System Permissions")
                    .font(.title2.weight(.semibold))
                Text("So \(appName) doesn't stop to ask while you're using it.")
                    .foregroundStyle(.secondary)
            }
            .multilineTextAlignment(.center)
            .padding(.horizontal, 24)
            .padding(.top, 20)
            .padding(.bottom, 16)

            Divider()
            if let guide {
                DragSectionSlot(guide: guide)
            }
            ScrollView {
                PermissionsList(center: center)
                    .padding(.horizontal, 24)
                    .padding(.vertical, 12)
                    .modifier(DragSectionRow(guide: guide))
            }
            // As tall as the rows, up to the cap if there is one.
            .frame(maxHeight: listMaxHeight ?? .infinity)
            Divider()

            HStack {
                Spacer()
                Button("Skip for now", action: onFinish)
                    .keyboardShortcut(.cancelAction)
                Button("Continue", action: onFinish)
                    .keyboardShortcut(.defaultAction)
            }
            .padding(16)
        }
    }
}

/// The drag section and its divider, while there is one.
private struct DragSectionSlot: View {
    @ObservedObject var guide: DragGuideModel

    var body: some View {
        if let section = guide.section {
            DragSection(
                permission: section.permission, status: section.status, appURL: section.appURL,
                openPanelVisible: guide.openPanelVisible, droppedIntoOpenPanel: guide.droppedIntoOpenPanel,
                osVersion: guide.osVersion, onDragBegan: { guide.dragBegan() },
                onDragEnded: { guide.dragEnded(dropped: $0) }, anchor: guide.ghost.anchor)
            Divider()
        }
    }
}

/// Tells the rows which one the drag section is for.
private struct DragSectionRow: ViewModifier {
    let guide: DragGuideModel?

    func body(content: Content) -> some View {
        if let guide {
            content.modifier(Observed(guide: guide))
        } else {
            content
        }
    }

    private struct Observed: ViewModifier {
        @ObservedObject var guide: DragGuideModel

        func body(content: Content) -> some View {
            content
                .environment(\.dragSectionRowID, guide.section?.rowID)
                .environment(\.macOSVersion, guide.osVersion)
        }
    }
}
