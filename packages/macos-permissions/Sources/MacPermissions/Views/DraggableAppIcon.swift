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

/// An app's icon that the person drags into System Settings. The drag carries
/// the app's file URL. An open hand over it, a closed hand while pressed; a
/// drag starts after 4 points of movement, and a cancelled drag slides back.
public struct DraggableAppIcon: View {
    private let appURL: URL
    private let destination: String
    private let size: CGFloat
    private let onDragBegan: () -> Void
    private let onDragEnded: (_ dropped: Bool) -> Void
    private let anchor: GhostAnchor?

    public init(appURL: URL) {
        self.init(appURL: appURL, destination: "the list in System Settings")
    }

    /// `destination` says where to drag it, for VoiceOver and the tooltip.
    /// `onDragBegan` and `onDragEnded` run as a real drag starts and ends;
    /// `onDragEnded` says whether the drop was taken. `anchor` is told where
    /// the icon is, for the ghost drag that starts from it.
    init(
        appURL: URL, destination: String, size: CGFloat = GuideConstants.dragIconSize,
        onDragBegan: @escaping () -> Void = {}, onDragEnded: @escaping (_ dropped: Bool) -> Void = { _ in },
        anchor: GhostAnchor? = nil
    ) {
        self.appURL = appURL
        self.destination = destination
        self.size = size
        self.onDragBegan = onDragBegan
        self.onDragEnded = onDragEnded
        self.anchor = anchor
    }

    public var body: some View {
        AppIconDragRepresentable(
            appURL: appURL, label: Self.accessibilityLabel(appURL: appURL, destination: destination),
            help: Self.help(destination: destination), onDragBegan: onDragBegan, onDragEnded: onDragEnded,
            anchor: anchor)
            .frame(width: size, height: size)
    }

    /// What it is and where it goes.
    static func accessibilityLabel(appURL: URL, destination: String) -> String {
        "\(appURL.deletingPathExtension().lastPathComponent) app icon. Drag it into \(destination)."
    }

    static func help(destination: String) -> String {
        "Drag into \(destination)"
    }
}

private struct AppIconDragRepresentable: NSViewRepresentable {
    let appURL: URL
    let label: String
    let help: String
    let onDragBegan: () -> Void
    let onDragEnded: (_ dropped: Bool) -> Void
    let anchor: GhostAnchor?

    func makeNSView(context: Context) -> AppIconDragSource {
        let view = AppIconDragSource(appURL: appURL)
        update(view)
        return view
    }

    func updateNSView(_ view: AppIconDragSource, context: Context) {
        if view.appURL != appURL { view.appURL = appURL }
        update(view)
    }

    private func update(_ view: AppIconDragSource) {
        view.setAccessibilityLabel(label)
        view.setAccessibilityHelp(help)
        view.toolTip = help
        view.onDragBegan = onDragBegan
        view.onDragEnded = onDragEnded
        if let anchor {
            if anchor.view !== view { anchor.view = view }
            // SwiftUI updates the icon when a view above it changes, and may
            // move it by moving that view rather than this one, so look again
            // each time (once per run-loop turn). The drop guide's polls look too.
            anchor.changed()
        }
        view.onPlacementChanged = { [weak anchor, weak view] in
            if let view, anchor?.view === view { anchor?.changed() }
        }
    }
}

/// Whether the pointer has moved far enough from where it went down for a press to become a drag.
enum DragThreshold {
    static func isReached(from start: CGPoint, to point: CGPoint) -> Bool {
        hypot(point.x - start.x, point.y - start.y) >= GuideConstants.dragThreshold
    }
}

/// The icon as an AppKit view, so the drag is an `NSDraggingSession` the
/// guidance can follow from start to end.
final class AppIconDragSource: NSImageView, NSDraggingSource {
    var appURL: URL {
        didSet { image = Self.icon(for: appURL) }
    }

    var onDragBegan: () -> Void = {}
    /// Whether the drop was taken: false when it was cancelled or refused.
    var onDragEnded: (_ dropped: Bool) -> Void = { _ in }
    /// Runs when the icon goes into a window or moves in it, so the ghost drag can start from where it is now.
    var onPlacementChanged: () -> Void = {}
    /// Where the button went down, in this view's coordinates; nil when it isn't down.
    private var pressedAt: CGPoint?
    private(set) var isDragging = false

    init(appURL: URL) {
        self.appURL = appURL
        super.init(frame: .zero)
        image = Self.icon(for: appURL)
        imageScaling = .scaleProportionallyUpOrDown
        isEditable = false
        // It is a drag source only: nothing drops onto it.
        unregisterDraggedTypes()
        setAccessibilityRole(.image)
    }

    required init?(coder: NSCoder) { nil }

    private static func icon(for appURL: URL) -> NSImage {
        NSWorkspace.shared.icon(forFile: appURL.path(percentEncoded: false))
    }

    // The panel doesn't activate the app: the first click must still start a drag.
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    // The panel moves by its background; pressing the icon must not move it.
    override var mouseDownCanMoveWindow: Bool { false }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        onPlacementChanged()
    }

    override func setFrameOrigin(_ newOrigin: NSPoint) {
        super.setFrameOrigin(newOrigin)
        onPlacementChanged()
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        onPlacementChanged()
    }

    override func resetCursorRects() {
        addCursorRect(bounds, cursor: .openHand)
    }

    override func mouseDown(with event: NSEvent) {
        pressedAt = convert(event.locationInWindow, from: nil)
        NSCursor.closedHand.set()
    }

    override func mouseDragged(with event: NSEvent) {
        guard let pressedAt, !isDragging else { return }
        let point = convert(event.locationInWindow, from: nil)
        guard DragThreshold.isReached(from: pressedAt, to: point) else { return }
        self.pressedAt = nil
        let session = beginDraggingSession(with: [draggingItem()], event: event, source: self)
        session.animatesToStartingPositionsOnCancelOrFail = true
    }

    override func mouseUp(with event: NSEvent) {
        pressedAt = nil
        NSCursor.openHand.set()
    }

    /// The app's file URL, dragged from the icon as it is drawn.
    func draggingItem() -> NSDraggingItem {
        let item = NSDraggingItem(pasteboardWriter: appURL as NSURL)
        item.setDraggingFrame(drawnImageFrame(), contents: image)
        return item
    }

    /// Where the image is drawn: centred, scaled to fit, its shape kept.
    private func drawnImageFrame() -> NSRect {
        guard let size = image?.size, size.width > 0, size.height > 0 else { return bounds }
        let scale = min(bounds.width / size.width, bounds.height / size.height)
        let drawn = NSSize(width: size.width * scale, height: size.height * scale)
        return NSRect(
            x: bounds.midX - drawn.width / 2, y: bounds.midY - drawn.height / 2, width: drawn.width,
            height: drawn.height)
    }

    // MARK: NSDraggingSource

    func draggingSession(
        _ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext
    ) -> NSDragOperation {
        // Never a move or delete: a drop onto Finder must not take the app away.
        context == .outsideApplication ? [.copy, .link, .generic] : []
    }

    func draggingSession(_ session: NSDraggingSession, willBeginAt screenPoint: NSPoint) {
        isDragging = true
        onDragBegan()
    }

    func draggingSession(_ session: NSDraggingSession, endedAt screenPoint: NSPoint, operation: NSDragOperation) {
        isDragging = false
        NSCursor.arrow.set()
        window?.invalidateCursorRects(for: self)
        onDragEnded(Self.wasTaken(operation))
    }

    /// A drop was taken when the destination did anything with it.
    static func wasTaken(_ operation: NSDragOperation) -> Bool {
        !operation.isEmpty
    }
}
