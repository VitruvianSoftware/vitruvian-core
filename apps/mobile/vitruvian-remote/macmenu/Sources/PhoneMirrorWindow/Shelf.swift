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

/// The shelf along the bottom of the mirror window: what was shared to the
/// Mac from inside the mirror (Share → Vitruvian Remote), each a chip to drag
/// onto the Desktop, Finder or any app (docs/phone-mirror.md).
final class ShelfView: NSStackView {
    init() {
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .centerX
        spacing = 6
        translatesAutoresizingMaskIntoConstraints = false
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    func add(_ chip: ShelfChip) {
        chip.onDone = { [weak self, weak chip] in
            guard let chip else { return }
            self?.removeArrangedSubview(chip)
            chip.removeFromSuperview()
        }
        addArrangedSubview(chip)
    }
}

/// One shared item: receiving, then ready to drag out.
final class ShelfChip: NSView, NSDraggingSource {
    private let label = NSTextField(labelWithString: "")
    private let icon = NSImageView()
    private let close = NSButton()
    private(set) var file: URL?
    private let name: String
    var onDone: () -> Void = {}

    init(item: BridgeItem) {
        name = DropNaming.fileName(for: item)
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = 10
        layer?.backgroundColor = NSColor.windowBackgroundColor.withAlphaComponent(0.92).cgColor
        layer?.borderColor = NSColor.separatorColor.cgColor
        layer?.borderWidth = 1
        translatesAutoresizingMaskIntoConstraints = false

        let type = item.mime.flatMap { UTType(mimeType: $0) } ?? .data
        icon.image = NSWorkspace.shared.icon(for: type)
        icon.translatesAutoresizingMaskIntoConstraints = false
        label.translatesAutoresizingMaskIntoConstraints = false
        label.lineBreakMode = .byTruncatingMiddle
        label.stringValue = "Receiving \(name)…"
        close.image = NSImage(systemSymbolName: "xmark.circle.fill", accessibilityDescription: "Remove")
        close.isBordered = false
        close.target = self
        close.action = #selector(remove)
        close.translatesAutoresizingMaskIntoConstraints = false
        addSubview(icon)
        addSubview(label)
        addSubview(close)
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 44),
            widthAnchor.constraint(lessThanOrEqualToConstant: 320),
            icon.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 8),
            icon.centerYAnchor.constraint(equalTo: centerYAnchor),
            icon.widthAnchor.constraint(equalToConstant: 32),
            icon.heightAnchor.constraint(equalToConstant: 32),
            label.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 8),
            label.centerYAnchor.constraint(equalTo: centerYAnchor),
            close.leadingAnchor.constraint(equalTo: label.trailingAnchor, constant: 8),
            close.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
            close.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    func ready(_ url: URL) {
        // Keep the phone's name: Finder names the copy after the file.
        let named = url.deletingLastPathComponent().appendingPathComponent(name)
        try? FileManager.default.removeItem(at: named)
        file = (try? FileManager.default.moveItem(at: url, to: named)).map { named } ?? url
        label.stringValue = "\(name) — drag to the Mac"
        toolTip = "Drag onto the Desktop, a Finder window or an app"
    }

    func failed(_ why: String) {
        label.stringValue = "\(name): \(why)"
    }

    @objc private func remove() {
        if let file { try? FileManager.default.removeItem(at: file) }
        onDone()
    }

    override func mouseDragged(with event: NSEvent) {
        guard let file else { return }
        let item = NSDraggingItem(pasteboardWriter: file as NSURL)
        item.setDraggingFrame(icon.frame, contents: icon.image)
        beginDraggingSession(with: [item], event: event, source: self)
    }

    func draggingSession(_ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext) -> NSDragOperation {
        context == .outsideApplication ? .copy : []
    }

    func draggingSession(_ session: NSDraggingSession, endedAt screenPoint: NSPoint, operation: NSDragOperation) {
        guard !operation.isEmpty else { return }
        // The receiving app may still be copying: let go of the file later.
        let file = self.file
        DispatchQueue.main.asyncAfter(deadline: .now() + 60) {
            if let file { try? FileManager.default.removeItem(at: file) }
        }
        self.file = nil
        onDone()
    }
}
