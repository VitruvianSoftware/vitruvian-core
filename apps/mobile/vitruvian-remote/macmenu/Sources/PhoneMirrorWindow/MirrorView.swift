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
import MirrorKit
import UniformTypeIdentifiers

/// What the view asks of the window it sits in.
protocol MirrorViewHost: AnyObject {
    func send(_ message: ControlMessage)
    /// Runs after everything sent so far has gone out.
    func afterSent(_ body: @escaping @Sendable () -> Void)
    func goHome()
    func goBack()
    func showRecents()
    func paste()
    func sendFiles(_ urls: [URL])
    func makeDragItem(mimeTypes: [String], label: String?, at point: NSPoint) -> NSDraggingItem
    func dragOutEnded(_ operation: NSDragOperation)
}

/// The phone's screen: draws the video and turns the Mac's input into the
/// phone's (docs/phone-mirror.md, "The window").
final class MirrorView: NSView, NSDraggingSource {
    weak var host: MirrorViewHost?
    var geometry = MirrorGeometry(viewSize: .zero, videoWidth: 0, videoHeight: 0)
    var handoff = DragHandoff()
    private let videoLayer: CALayer
    private var heldKeycodes: [UInt16: Int32] = [:]
    private let toast = NSTextField(labelWithString: "")
    private let toastBox = NSVisualEffectView()
    private var toastTimer: Timer?
    let shelf = ShelfView()

    init(videoLayer: CALayer) {
        self.videoLayer = videoLayer
        super.init(frame: NSRect(x: 0, y: 0, width: 400, height: 860))
        wantsLayer = true
        layer?.backgroundColor = NSColor.black.cgColor
        videoLayer.frame = bounds
        videoLayer.autoresizingMask = [.layerWidthSizable, .layerHeightSizable]
        layer?.addSublayer(videoLayer)
        registerForDraggedTypes([.fileURL])

        toastBox.material = .hudWindow
        toastBox.state = .active
        toastBox.blendingMode = .withinWindow
        toastBox.wantsLayer = true
        toastBox.layer?.cornerRadius = 10
        toastBox.isHidden = true
        toastBox.translatesAutoresizingMaskIntoConstraints = false
        toast.translatesAutoresizingMaskIntoConstraints = false
        toast.alignment = .center
        toast.lineBreakMode = .byWordWrapping
        toast.maximumNumberOfLines = 3
        toastBox.addSubview(toast)
        addSubview(toastBox)
        addSubview(shelf)
        NSLayoutConstraint.activate([
            toast.leadingAnchor.constraint(equalTo: toastBox.leadingAnchor, constant: 12),
            toast.trailingAnchor.constraint(equalTo: toastBox.trailingAnchor, constant: -12),
            toast.topAnchor.constraint(equalTo: toastBox.topAnchor, constant: 8),
            toast.bottomAnchor.constraint(equalTo: toastBox.bottomAnchor, constant: -8),
            toastBox.centerXAnchor.constraint(equalTo: centerXAnchor),
            toastBox.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -24),
            toastBox.widthAnchor.constraint(lessThanOrEqualTo: widthAnchor, constant: -32),
            shelf.centerXAnchor.constraint(equalTo: centerXAnchor),
            shelf.bottomAnchor.constraint(equalTo: toastBox.topAnchor, constant: -12),
            shelf.widthAnchor.constraint(lessThanOrEqualTo: widthAnchor, constant: -32),
        ])
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func layout() {
        super.layout()
        geometry.viewSize = bounds.size
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        videoLayer.frame = bounds
        CATransaction.commit()
    }

    func showToast(_ text: String, seconds: TimeInterval = 3) {
        toast.stringValue = text
        toastBox.isHidden = false
        toastTimer?.invalidate()
        toastTimer = Timer.scheduledTimer(withTimeInterval: seconds, repeats: false) { [weak self] _ in
            self?.toastBox.isHidden = true
        }
    }

    // MARK: Touch

    private var ready: Bool { geometry.videoWidth > 0 && geometry.videoHeight > 0 }

    private func local(_ event: NSEvent) -> NSPoint {
        convert(event.locationInWindow, from: nil)
    }

    override func mouseDown(with event: NSEvent) {
        guard ready else { return }
        window?.makeFirstResponder(self)
        run(handoff.mouseDown(at: geometry.videoPoint(local(event))), event: event)
    }

    override func mouseDragged(with event: NSEvent) {
        guard ready else { return }
        let p = local(event)
        run(handoff.mouseDragged(to: geometry.videoPoint(p), inside: geometry.contains(p), geometry: geometry), event: event)
    }

    override func mouseUp(with event: NSEvent) {
        guard ready else { return }
        run(handoff.mouseUp(at: geometry.videoPoint(local(event))), event: event)
    }

    private func run(_ steps: [DragHandoff.Step], event: NSEvent) {
        for step in steps {
            switch step {
            case .touchDown(let p):
                host?.send(.injectTouch(action: Android.motionDown, pointerID: Android.pointerMouse, point: p, pressure: 1,
                                        actionButton: Android.buttonPrimary, buttons: Android.buttonPrimary))
            case .touchMove(let p):
                host?.send(.injectTouch(action: Android.motionMove, pointerID: Android.pointerMouse, point: p, pressure: 1,
                                        actionButton: 0, buttons: Android.buttonPrimary))
            case .touchUp(let p):
                // In a handoff the lift follows a move onto the edge strip;
                // give Android a beat to see the drag over it first.
                if handoff.state == .handedOff { host?.afterSent { usleep(60_000) } }
                host?.send(.injectTouch(action: Android.motionUp, pointerID: Android.pointerMouse, point: p, pressure: 0,
                                        actionButton: Android.buttonPrimary, buttons: 0))
            case let .beginMacDrag(mimeTypes, label):
                guard let host else { continue }
                let item = host.makeDragItem(mimeTypes: mimeTypes, label: label, at: local(event))
                let session = beginDraggingSession(with: [item], event: event, source: self)
                session.animatesToStartingPositionsOnCancelOrFail = false
            }
        }
    }

    override func rightMouseDown(with event: NSEvent) { host?.goBack() }

    override func otherMouseDown(with event: NSEvent) {
        if event.buttonNumber == 2 { host?.goHome() }
    }

    override func scrollWheel(with event: NSEvent) {
        guard ready else { return }
        let axes = ScrollMapping.axes(deltaX: event.scrollingDeltaX, deltaY: event.scrollingDeltaY,
                                      precise: event.hasPreciseScrollingDeltas)
        guard axes.horizontal != 0 || axes.vertical != 0 else { return }
        host?.send(.injectScroll(point: geometry.videoPoint(local(event)), horizontal: axes.horizontal,
                                 vertical: axes.vertical, buttons: 0))
    }

    // MARK: Keys

    static func modifiers(_ flags: NSEvent.ModifierFlags) -> MacModifiers {
        var m: MacModifiers = []
        if flags.contains(.shift) { m.insert(.shift) }
        if flags.contains(.control) { m.insert(.control) }
        if flags.contains(.option) { m.insert(.option) }
        if flags.contains(.command) { m.insert(.command) }
        if flags.contains(.capsLock) { m.insert(.capsLock) }
        return m
    }

    override func keyDown(with event: NSEvent) {
        forward(event)
    }

    override func keyUp(with event: NSEvent) {
        guard let keycode = heldKeycodes.removeValue(forKey: event.keyCode) else { return }
        host?.send(.injectKeycode(action: Android.keyUp, keycode: keycode, repeatCount: 0,
                                  metaState: KeyMapping.metaState(Self.modifiers(event.modifierFlags))))
    }

    private func forward(_ event: NSEvent) {
        let mods = Self.modifiers(event.modifierFlags)
        switch KeyMapping.route(keyCode: event.keyCode, modifiers: mods, characters: event.characters) {
        case let .keycode(code, meta):
            heldKeycodes[event.keyCode] = code
            host?.send(.injectKeycode(action: Android.keyDown, keycode: code, repeatCount: event.isARepeat ? 1 : 0, metaState: meta))
            if mods.contains(.command) {
                // AppKit sends no key up for a ⌘ chord; finish the press now.
                heldKeycodes[event.keyCode] = nil
                host?.send(.injectKeycode(action: Android.keyUp, keycode: code, repeatCount: 0, metaState: meta))
            }
        case .text(let text):
            host?.send(.injectText(text))
        case .none:
            break
        }
    }

    /// ⌘ chords: the menu's shortcuts first, then the window's extra ones
    /// (iPhone Mirroring's ⌘1 and ⌘2, and ⌘[), and anything else goes to the
    /// phone as Ctrl+key.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard event.type == .keyDown, event.modifierFlags.contains(.command) else { return super.performKeyEquivalent(with: event) }
        if NSApp.mainMenu?.performKeyEquivalent(with: event) == true { return true }
        switch event.charactersIgnoringModifiers {
        case "1": host?.goHome(); return true
        case "2": host?.showRecents(); return true
        case "[": host?.goBack(); return true
        default:
            forward(event)
            return true
        }
    }

    // MARK: Mac → phone files

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        fileURLs(sender).isEmpty ? [] : .copy
    }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        let urls = fileURLs(sender)
        guard !urls.isEmpty else { return false }
        host?.sendFiles(urls)
        return true
    }

    private func fileURLs(_ info: NSDraggingInfo) -> [URL] {
        // Our own drag out must not bounce back onto the phone.
        if info.draggingSource as? MirrorView === self { return [] }
        return info.draggingPasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
    }

    // MARK: Phone → Mac drag

    func draggingSession(_ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext) -> NSDragOperation {
        context == .outsideApplication ? .copy : []
    }

    func draggingSession(_ session: NSDraggingSession, endedAt screenPoint: NSPoint, operation: NSDragOperation) {
        handoff.macDragEnded()
        host?.dragOutEnded(operation)
    }
}
