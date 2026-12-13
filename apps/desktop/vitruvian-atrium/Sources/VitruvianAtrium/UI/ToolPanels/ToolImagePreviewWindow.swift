// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import AppKit
import Combine
import SwiftUI
import UniformTypeIdentifiers
import VitruvianAtriumCore
import VitruvianAtriumDesign
import VitruvianAtriumServices
import VitruvianToolProtocol

/// The floating panel the preview is drawn in: over the island and over a
/// full-screen app, on every Space, taking the keyboard so Esc closes it,
/// without bringing the app forward.
package final class ToolImagePreviewPanel: OverlayPanel {
    /// One above the island's own level, so the island stays open beneath.
    package static let level = NSWindow.Level(rawValue: NSWindow.Level.statusBar.rawValue + 2)

    var onCancel: (() -> Void)?

    package override var canBecomeKey: Bool { true }
    package override var canBecomeMain: Bool { false }

    package override func cancelOperation(_ sender: Any?) {
        onCancel?()
    }
}

/// The size and place of the preview's panel on a screen. Plain values, for
/// the tests.
package enum ToolImagePreviewLook {
    /// The largest the panel is, and the share of the screen it takes at most.
    package static let largest = CGSize(width: 1100, height: 820)
    package static let smallest = CGSize(width: 420, height: 320)
    package static let screenShare: CGFloat = 0.82

    /// The panel's frame, centred in `visible`, the screen's room.
    package static func frame(in visible: CGRect) -> CGRect {
        let width = max(smallest.width, min(largest.width, visible.width * screenShare))
        let height = max(smallest.height, min(largest.height, visible.height * screenShare))
        return CGRect(x: (visible.midX - width / 2).rounded(), y: (visible.midY - height / 2).rounded(),
                      width: width, height: height)
    }
}

/// What the preview's view draws, from the host's preview: the picture,
/// read once for each new one, its bytes, its size, and the person's zoom.
@MainActor
package final class ToolImagePreviewModel: ObservableObject {
    @Published package private(set) var preview: ToolPanelHost.ImagePreview?
    @Published package private(set) var picture: NSImage?
    @Published package private(set) var data: Data?
    @Published package private(set) var pixels: CGSize?
    @Published package var zoom: ImagePreviewZoom = .fit
    @Published package var copied = false

    package init() {}

    /// Takes the host's newest preview. A new preview starts fitted; a new
    /// picture for the same one (the tool's full size) is read again.
    package func show(_ next: ToolPanelHost.ImagePreview?) {
        let isNew = next?.number != preview?.number
        let newPicture = isNew || next?.image != preview?.image
        preview = next
        if isNew {
            zoom = .fit
            copied = false
        }
        guard newPicture else { return }
        load(next?.image)
    }

    private func load(_ image: ToolPanelImage?) {
        let bytes = ImagePreviewFile.bytes(of: image)
        data = bytes
        picture = bytes.flatMap(NSImage.init(data:))
        pixels = bytes.flatMap(ImagePreviewFile.pixelSize(of:)) ?? picture?.size
    }
}

/// The picture a tool's panel shows large (`ToolPanelHost.preview`), in a
/// panel of its own centred on the screen the pointer is on. It opens when
/// the host has a preview and closes when it has none; the person closes it
/// with Esc or its Close button, which tells the host.
@MainActor
package final class ToolImagePreviewWindow: NSObject {
    package static let shared = ToolImagePreviewWindow()

    private var panel: ToolImagePreviewPanel?
    private let model = ToolImagePreviewModel()
    private let temporary = ImagePreviewTempFiles()
    private var watching: AnyCancellable?
    private var quitting: NSObjectProtocol?

    /// Starts following the host's preview. Called once, at launch.
    package func start() {
        guard watching == nil else { return }
        watching = ToolPanelHost.shared.$preview.receive(on: DispatchQueue.main).sink { [weak self] preview in
            MainActor.assumeIsolated { self?.follow(preview) }
        }
        quitting = NotificationCenter.default.addObserver(forName: NSApplication.willTerminateNotification,
                                                          object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.temporary.removeAll() }
        }
    }

    private func follow(_ preview: ToolPanelHost.ImagePreview?) {
        let opening = preview != nil && preview?.number != model.preview?.number
        model.show(preview)
        guard preview != nil else {
            panel?.orderOut(nil)
            temporary.removeAll()
            return
        }
        let panel = panel ?? makePanel()
        self.panel = panel
        if opening || !panel.isVisible {
            let screen = NSScreen.screens.first { $0.frame.contains(NSEvent.mouseLocation) } ?? NSScreen.main
            if let visible = screen?.visibleFrame { panel.setFrame(ToolImagePreviewLook.frame(in: visible), display: false) }
            panel.orderFrontRegardless()
            panel.makeKey()
        }
    }

    private func close() {
        guard let number = model.preview?.number else { return }
        ToolPanelHost.shared.closePreview(number)
    }

    private func makePanel() -> ToolImagePreviewPanel {
        let panel = ToolImagePreviewPanel(contentRect: NSRect(origin: .zero, size: ToolImagePreviewLook.smallest),
                                          styleMask: [.borderless, .nonactivatingPanel, .resizable],
                                          backing: .buffered, defer: false)
        panel.level = ToolImagePreviewPanel.level
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.hidesOnDeactivate = false
        panel.isReleasedWhenClosed = false
        panel.isMovableByWindowBackground = true
        panel.minSize = ToolImagePreviewLook.smallest
        panel.onCancel = { [weak self] in self?.close() }
        let actions = ToolImagePreviewActions(
            close: { [weak self] in self?.close() },
            copy: { [weak self] in self?.copy() },
            save: { [weak self] in self?.save() },
            openInPreview: { [weak self] in self?.openInPreview() })
        panel.contentViewController = NSHostingController(rootView: ToolImagePreviewView(model: model, actions: actions))
        return panel
    }

    // MARK: - What the toolbar does

    private var fileName: String {
        let words = ImagePreviewStrings.of(L10n.shared.language)
        let title = model.preview.map { ImagePreviewTitle.line($0, language: L10n.shared.language.rawValue, words: words) }
        return ImagePreviewFile.sanitizedName(title, extension: ImagePreviewFile.fileExtension(of: model.preview?.image,
                                                                                               data: model.data))
    }

    /// The picture's bytes as they are, or a PNG of what is drawn.
    private var bytes: Data? {
        if let data = model.data { return data }
        guard let tiff = model.picture?.tiffRepresentation, let bitmap = NSBitmapImageRep(data: tiff) else { return nil }
        return bitmap.representation(using: .png, properties: [:])
    }

    private func copy() {
        guard let picture = model.picture else { return NSSound.beep() }
        let board = NSPasteboard.general
        board.clearContents()
        board.writeObjects([picture])
        if let data = model.data, ImagePreviewFile.kind(of: data) == "png" { board.setData(data, forType: .png) }
        model.copied = true
        let number = model.preview?.number
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.4) { [weak self] in
            MainActor.assumeIsolated {
                guard let self, self.model.preview?.number == number else { return }
                self.model.copied = false
            }
        }
    }

    private func save() {
        guard let bytes else { return NSSound.beep() }
        let name = fileName
        let saving = NSSavePanel()
        saving.nameFieldStringValue = name
        saving.canCreateDirectories = true
        if let type = UTType(filenameExtension: (name as NSString).pathExtension) { saving.allowedContentTypes = [type] }
        // AppKit resets a panel's level when it activates the app or makes the
        // panel key, so raise it above the preview once running and after each
        // reset (as `NSSavePanel.runAboveIsland` does for the island).
        let level = NSWindow.Level(rawValue: ToolImagePreviewPanel.level.rawValue + 1)
        saving.level = level
        let raise: (Notification) -> Void = { [weak saving] _ in
            MainActor.assumeIsolated { saving?.level = level }
        }
        let observers = [NSWindow.didBecomeKeyNotification, NSApplication.didBecomeActiveNotification].map {
            NotificationCenter.default.addObserver(forName: $0, object: nil, queue: .main, using: raise)
        }
        DispatchQueue.main.async { [weak saving] in
            MainActor.assumeIsolated { saving?.level = level }
        }
        NSApp.activate(ignoringOtherApps: true)
        saving.begin { [weak self] answer in
            MainActor.assumeIsolated {
                observers.forEach(NotificationCenter.default.removeObserver)
                if let panel = self?.panel, panel.isVisible { panel.makeKey() }
                guard answer == .OK, let url = saving.url else { return }
                if (try? bytes.write(to: url, options: .atomic)) == nil { NSSound.beep() }
            }
        }
    }

    private func openInPreview() {
        guard let bytes, let file = try? temporary.write(bytes, named: fileName) else { return NSSound.beep() }
        let workspace = NSWorkspace.shared
        if let preview = workspace.urlForApplication(withBundleIdentifier: "com.apple.Preview") {
            workspace.open([file], withApplicationAt: preview, configuration: NSWorkspace.OpenConfiguration())
        } else {
            workspace.open(file)
        }
    }
}

/// The buttons' work, done by the window, which owns the panel.
struct ToolImagePreviewActions {
    let close: () -> Void
    let copy: () -> Void
    let save: () -> Void
    let openInPreview: () -> Void
}

/// The preview: a dark glass header with the title, the size in pixels and
/// the tools, the picture under it, zoomable and scrolled when larger than
/// the panel, and the tool's caption at the bottom.
private struct ToolImagePreviewView: View {
    @ObservedObject var model: ToolImagePreviewModel
    @ObservedObject private var l10n = L10n.shared
    let actions: ToolImagePreviewActions
    @State private var viewport: CGSize = .zero

    private var words: ImagePreviewStrings { .of(l10n.language) }
    private var pixels: CGSize { model.pixels ?? .zero }
    private var scale: Double { model.zoom.scale(image: pixels, viewport: viewport) }

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider().opacity(0.4)
            picture
            if let caption = model.preview?.caption?.text(for: l10n.language.rawValue), !caption.isEmpty {
                Divider().opacity(0.4)
                Text(verbatim: ToolOwnWords.oneLine(caption))
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
            }
        }
        .background(HUDBackdrop(cornerRadius: 16, contrast: .high))
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        .environment(\.colorScheme, .dark)
        .onExitCommand(perform: actions.close)
    }

    private var header: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: model.preview.map { ImagePreviewTitle.line($0, language: l10n.language.rawValue,
                                                                          words: words) } ?? words.untitled)
                    .font(.system(size: 13, weight: .semibold))
                    .lineLimit(1)
                    .truncationMode(.middle)
                HStack(spacing: 6) {
                    if model.pixels != nil {
                        Text(verbatim: ImagePreviewFile.dimensions(pixels))
                    }
                    Text(verbatim: ImagePreviewZoom.percent(scale))
                    if model.preview?.loading == true {
                        ProgressView().controlSize(.mini)
                        Text(verbatim: words.loading)
                    }
                }
                .font(.system(size: 11).monospacedDigit())
                .foregroundStyle(.secondary)
            }
            Spacer(minLength: 12)
            if model.copied {
                Text(verbatim: words.copied)
                    .font(.system(size: 11, weight: .medium))
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(Color.accentColor.opacity(0.35), in: Capsule())
                    .transition(.opacity)
            }
            tool("minus.magnifyingglass", words.zoomOut) { model.zoom = model.zoom.zoomedOut(image: pixels, viewport: viewport) }
            Button { model.zoom = model.zoom.toggled } label: {
                Text(verbatim: model.zoom.toggleLabel(words)).font(.system(size: 11, weight: .medium)).frame(minWidth: 36)
            }
            .buttonStyle(NotchButtonStyle(cornerRadius: 6))
            tool("plus.magnifyingglass", words.zoomIn) { model.zoom = model.zoom.zoomedIn(image: pixels, viewport: viewport) }
            Divider().frame(height: 16)
            tool("doc.on.doc", words.copy, action: actions.copy)
            tool("square.and.arrow.down", words.save, action: actions.save)
            tool("arrow.up.forward.app", words.openInPreview, action: actions.openInPreview)
            Button(action: actions.close) {
                Image(systemName: "xmark").font(.system(size: 12, weight: .semibold)).frame(width: 24, height: 22)
            }
            .buttonStyle(NotchButtonStyle(cornerRadius: 6))
            .keyboardShortcut(.cancelAction)
            .help(words.close)
            .accessibilityLabel(Text(verbatim: words.close))
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .animation(.easeOut(duration: 0.15), value: model.copied)
    }

    private func tool(_ symbol: String, _ name: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: 12, weight: .medium)).frame(width: 24, height: 22)
        }
        .buttonStyle(NotchButtonStyle(cornerRadius: 6))
        .help(name)
        .accessibilityLabel(Text(verbatim: name))
    }

    private var picture: some View {
        GeometryReader { geometry in
            let room = CGSize(width: max(1, geometry.size.width - 24), height: max(1, geometry.size.height - 24))
            ScrollView([.horizontal, .vertical]) {
                Group {
                    if let image = model.picture {
                        Image(nsImage: image)
                            .resizable()
                            .interpolation(scale >= 2 ? .none : .high)
                            .frame(width: pixels.width * scale, height: pixels.height * scale)
                            .accessibilityLabel(Text(verbatim: model.preview?.alt ?? words.untitled))
                    } else {
                        ProgressView().controlSize(.regular)
                    }
                }
                .frame(minWidth: geometry.size.width, minHeight: geometry.size.height)
            }
            .contentShape(Rectangle())
            .onTapGesture(count: 2) { model.zoom = model.zoom.toggled }
            .onAppear { viewport = room }
            .onChange(of: geometry.size) { _, _ in viewport = room }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
