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
import RemoteMenuCore
import UniformTypeIdentifiers

struct WindowOptions {
    var adb: URL
    var serial: String
    var title: String
    var jar: URL
    var phonePackage: String
    /// The hidden screen's `<width>x<height>/<dpi>`, or empty for the phone's own.
    var display: String
}

/// The phone mirror window and everything around it: the session, sound,
/// clipboard, the bridge for dragging out, menus and title bar buttons.
final class MirrorWindowController: NSObject, NSApplicationDelegate, NSWindowDelegate, MirrorViewHost {
    let options: WindowOptions
    let adb: Adb
    let session: MirrorSession
    let bridge: BridgeClient
    let renderer = VideoRenderer()
    let audio = AudioPlayer()
    let inbox: DropInbox
    private var window: NSWindow!
    private var view: MirrorView!
    private var displayID: Int?
    private var clipboardSequence: UInt64 = 1
    private var lastChangeCountFromPhone = -1
    private var lastChangeCountSent = -1
    private var sized = false

    init(options: WindowOptions) {
        self.options = options
        adb = Adb(url: options.adb, serial: options.serial)
        session = MirrorSession(adb: adb, jar: options.jar)
        session.display = options.display
        bridge = BridgeClient(adb: adb, package: options.phonePackage)
        inbox = DropInbox(directory: FileManager.default.temporaryDirectory
            .appendingPathComponent("vitruvian-phone-mirror-\(ProcessInfo.processInfo.processIdentifier)"))
        super.init()
    }

    static func log(_ line: String) {
        print(line)
        fflush(stdout)
    }

    // MARK: Lifecycle

    func applicationDidFinishLaunching(_ notification: Notification) {
        buildMenu()
        buildWindow()
        renderer.requestKeyFrame = { [weak self] in self?.session.send(.resetVideo) }
        session.onLog = { Self.log($0) }
        session.onVideo = { [weak self] event in
            if case let .session(w, h) = event {
                DispatchQueue.main.async { self?.resize(videoWidth: w, videoHeight: h) }
            }
            self?.renderer.handle(event)
        }
        audio.onFirstSound = { Self.log("[mirror] sound: playing") }
        session.onAudioCodec = { [weak self] in self?.audio.start(codec: $0) }
        session.onAudio = { [weak self] in self?.audio.handle($0) }
        session.onDeviceMessage = { [weak self] message in
            if case .clipboard(let text) = message {
                DispatchQueue.main.async { self?.clipboardFromPhone(text) }
            }
        }
        session.onDisplayID = { [weak self] id in
            DispatchQueue.main.async { self?.displayID = id }
            DispatchQueue.global().async { self?.bridge.start(displayID: id) }
        }
        session.onEnded = { [weak self] why in
            Self.log("[mirror] ended: \(why)")
            DispatchQueue.main.async {
                self?.view.showToast(why, seconds: 5)
                DispatchQueue.main.asyncAfter(deadline: .now() + 2) { NSApp.terminate(nil) }
            }
        }
        bridge.onLog = { Self.log($0) }
        bridge.onMessage = { [weak self] message, payload in self?.bridgeMessage(message, payload: payload) }

        NSApp.activate(ignoringOtherApps: true)
        view.showToast("Connecting to \(options.title)…", seconds: 30)
        let session = self.session
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            do {
                try session.start()
                Self.log("[mirror] connected to \(session.deviceName)")
                DispatchQueue.main.async { self?.view.showToast("Connected", seconds: 1) }
            } catch {
                let message = (error as? MirrorSession.StartError)?.message ?? error.localizedDescription
                Self.log("ERROR: \(message)")
                DispatchQueue.main.async {
                    self?.view.showToast(message, seconds: 10)
                    DispatchQueue.main.asyncAfter(deadline: .now() + 4) { NSApp.terminate(nil) }
                }
            }
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    func applicationWillTerminate(_ notification: Notification) {
        // Before the hidden screen goes and Android hands its apps to the
        // phone's own screen: the grid has no business there.
        if let id = displayID {
            let adb = self.adb
            PhoneMirrorPlan.clearGrids(serial: adb.serial, displayID: id) { adb.run($0, timeout: 5).output }
        }
        bridge.stop()
        session.stop()
        audio.stop()
        inbox.reset()
    }

    func windowDidBecomeKey(_ notification: Notification) {
        clipboardToPhone(paste: false, force: false)
    }

    // MARK: Window

    private func buildWindow() {
        view = MirrorView(videoLayer: renderer.layer)
        view.host = self
        let frame = NSRect(x: 0, y: 0, width: 400, height: 860)
        window = NSWindow(contentRect: frame, styleMask: [.titled, .closable, .miniaturizable, .resizable],
                          backing: .buffered, defer: false)
        window.title = options.title
        window.contentView = view
        window.delegate = self
        window.isReleasedWhenClosed = false
        window.collectionBehavior = [.fullScreenNone]
        window.titlebarAppearsTransparent = true
        window.backgroundColor = .black
        window.setFrameAutosaveName("VitruvianPhoneMirror")
        let accessory = NSTitlebarAccessoryViewController()
        accessory.layoutAttribute = .trailing
        accessory.view = titleButtons()
        window.addTitlebarAccessoryViewController(accessory)
        window.center()
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(view)
    }

    private func titleButtons() -> NSView {
        func button(_ symbol: String, _ tip: String, _ action: Selector) -> NSButton {
            let image = NSImage(systemSymbolName: symbol, accessibilityDescription: tip) ?? NSImage()
            let b = NSButton(image: image, target: self, action: action)
            b.isBordered = false
            b.toolTip = tip
            b.contentTintColor = .secondaryLabelColor
            return b
        }
        let stack = NSStackView(views: [
            button("chevron.backward", "Back (⌘B)", #selector(back(_:))),
            button("circle.grid.3x3", "Phone apps (⌘H)", #selector(home(_:))),
            button("square.on.square", "Recent apps (⌘S)", #selector(recents(_:))),
        ])
        stack.spacing = 10
        stack.edgeInsets = NSEdgeInsets(top: 0, left: 0, bottom: 0, right: 10)
        stack.frame = NSRect(x: 0, y: 0, width: 110, height: 28)
        return stack
    }

    private func resize(videoWidth: Int, videoHeight: Int) {
        view.geometry.videoWidth = videoWidth
        view.geometry.videoHeight = videoHeight
        view.geometry.viewSize = view.bounds.size
        window.contentAspectRatio = NSSize(width: videoWidth, height: videoHeight)
        let visible = (window.screen ?? NSScreen.main)?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        // The first frame sets the size; a rotation or fold keeps the height.
        let maxHeight = sized ? max(view.bounds.height, 400) : visible.height * 0.85
        let size = MirrorGeometry.windowSize(videoWidth: videoWidth, videoHeight: videoHeight,
                                             maxWidth: visible.width * 0.85, maxHeight: maxHeight)
        var frame = window.frameRect(forContentRect: NSRect(origin: .zero, size: size))
        frame.origin = NSPoint(x: window.frame.midX - frame.width / 2, y: window.frame.maxY - frame.height)
        if !sized {
            frame.origin = NSPoint(x: visible.midX - frame.width / 2, y: visible.midY - frame.height / 2)
        }
        sized = true
        window.setFrame(window.constrainFrameRect(frame, to: window.screen), display: true, animate: false)
    }

    // MARK: Menu

    private func buildMenu() {
        let main = NSMenu()
        func add(_ menu: NSMenu, _ title: String, _ action: Selector?, _ key: String, _ mods: NSEvent.ModifierFlags = [.command]) {
            let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
            item.keyEquivalentModifierMask = mods
            item.target = action.map { _ in self }
            menu.addItem(item)
        }
        let appItem = NSMenuItem()
        let appMenu = NSMenu()
        let quit = NSMenuItem(title: "Quit Phone Mirror", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        appMenu.addItem(quit)
        appItem.submenu = appMenu
        main.addItem(appItem)

        let editItem = NSMenuItem()
        let edit = NSMenu(title: "Edit")
        add(edit, "Cut", #selector(phoneCut(_:)), "x")
        add(edit, "Copy", #selector(phoneCopy(_:)), "c")
        add(edit, "Paste", #selector(phonePaste(_:)), "v")
        add(edit, "Select All", #selector(phoneSelectAll(_:)), "a")
        editItem.submenu = edit
        main.addItem(editItem)

        let phoneItem = NSMenuItem()
        let phone = NSMenu(title: "Phone")
        add(phone, "Back", #selector(back(_:)), "b")
        add(phone, "Phone Apps", #selector(home(_:)), "h")
        add(phone, "Recent Apps", #selector(recents(_:)), "s")
        phoneItem.submenu = phone
        main.addItem(phoneItem)

        let windowItem = NSMenuItem()
        let windowMenu = NSMenu(title: "Window")
        windowMenu.addItem(NSMenuItem(title: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m"))
        windowMenu.addItem(NSMenuItem(title: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w"))
        windowItem.submenu = windowMenu
        main.addItem(windowItem)
        NSApp.mainMenu = main
        NSApp.windowsMenu = windowMenu
    }

    @objc func back(_ sender: Any?) { goBack() }
    @objc func home(_ sender: Any?) { goHome() }
    @objc func recents(_ sender: Any?) { showRecents() }
    // As scrcpy does: the phone presses Copy (or Cut), waits for it, and
    // sends back what is then on its clipboard.
    @objc func phoneCut(_ sender: Any?) { session.send(.getClipboard(copyKey: ControlMessage.copyKeyCut)) }
    @objc func phoneCopy(_ sender: Any?) { session.send(.getClipboard(copyKey: ControlMessage.copyKeyCopy)) }
    @objc func phonePaste(_ sender: Any?) { paste() }
    @objc func phoneSelectAll(_ sender: Any?) { pressKey(29, meta: Android.metaCtrl) }

    // MARK: MirrorViewHost

    func send(_ message: ControlMessage) {
        session.send(message)
    }

    func afterSent(_ body: @escaping @Sendable () -> Void) {
        session.afterSent(body)
    }

    private func pressKey(_ keycode: Int32, meta: Int32 = 0) {
        session.send(.injectKeycode(action: Android.keyDown, keycode: keycode, repeatCount: 0, metaState: meta))
        session.send(.injectKeycode(action: Android.keyUp, keycode: keycode, repeatCount: 0, metaState: meta))
    }

    func goBack() { pressKey(KeyMapping.back) }

    func showRecents() { pressKey(KeyMapping.appSwitch) }

    /// Home on the hidden screen is bare wallpaper; Remote's app grid is the
    /// home that is useful there.
    func goHome() {
        guard let id = displayID else { return pressKey(KeyMapping.home) }
        let adb = self.adb, package = options.phonePackage
        DispatchQueue.global().async { [weak self] in
            PhoneMirrorPlan.clearGrids(serial: adb.serial, displayID: PhoneMirrorPlan.phoneDisplay) { adb.run($0, timeout: 10).output }
            let launch = PhoneMirrorPlan.launchOnHiddenScreen(
                serial: adb.serial, displayID: id, component: PhoneMirrorPlan.gridComponent(package: package),
                run: { adb.run($0, timeout: 10).output }, pause: { usleep(250_000) })
            guard let why = PhoneMirrorPlan.gridFailure(launch) else { return }
            Self.log("[mirror] app grid: \(launch)")
            DispatchQueue.main.async { self?.view.showToast(why, seconds: 6) }
        }
    }

    func paste() {
        clipboardToPhone(paste: true, force: true)
    }

    func sendFiles(_ urls: [URL]) {
        let adb = self.adb
        let plan = FileSend.plan(urls.map(\.path))
        view.showToast(urls.count == 1 ? "Sending \(urls[0].lastPathComponent) to the phone…" : "Sending \(urls.count) files to the phone…", seconds: 60)
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            var failures: [String] = []
            for action in plan {
                let res = adb.run(FileSend.adbArguments(serial: adb.serial, action), timeout: 600)
                switch action {
                case .install(let path):
                    if !res.output.contains("Success") { failures.append((path as NSString).lastPathComponent) }
                case let .push(local, remote):
                    if res.ok { self?.session.send(.scanFile(remote)) } else { failures.append((local as NSString).lastPathComponent) }
                }
            }
            DispatchQueue.main.async {
                if failures.isEmpty {
                    let installs = plan.filter { if case .install = $0 { return true }; return false }.count
                    self?.view.showToast(installs == plan.count ? "Installed on the phone." : "Sent to the phone's Download folder.")
                } else {
                    self?.view.showToast("Couldn't send \(failures.joined(separator: ", ")).", seconds: 6)
                }
            }
        }
    }

    // MARK: Clipboard

    private func clipboardFromPhone(_ text: String) {
        let pb = NSPasteboard.general
        if pb.string(forType: .string) == text { return }
        pb.clearContents()
        pb.setString(text, forType: .string)
        lastChangeCountFromPhone = pb.changeCount
    }

    private func clipboardToPhone(paste: Bool, force: Bool) {
        let pb = NSPasteboard.general
        let count = pb.changeCount
        guard let text = pb.string(forType: .string) else {
            if paste { pressKey(KeyMapping.paste) }
            return
        }
        if !force, count == lastChangeCountFromPhone || count == lastChangeCountSent { return }
        lastChangeCountSent = count
        clipboardSequence += 1
        session.send(.setClipboard(sequence: clipboardSequence, paste: paste, text: text))
    }

    // MARK: Dragging out

    /// The latest share made inside the mirror; its pieces follow its `offer`.
    private var offerInbox: DropInbox?

    private func bridgeMessage(_ message: BridgeMessage, payload: Data?) {
        if message.type == "offer" {
            let inbox = DropInbox(directory: FileManager.default.temporaryDirectory
                .appendingPathComponent("vitruvian-phone-mirror-shelf-\(UUID().uuidString)"))
            inbox.receive(message, payload: payload)
            offerInbox = inbox
            DispatchQueue.main.async { self.shelve(message.items ?? [], from: inbox) }
            return
        }
        if message.offer == true {
            offerInbox?.receive(message, payload: payload)
            return
        }
        switch message.type {
        case "drag-started":
            inbox.reset()
            DispatchQueue.main.async { self.view.handoff.phoneDragStarted(mimeTypes: message.mimeTypes ?? [], label: message.label) }
        case "drag-ended":
            DispatchQueue.main.async { self.view.handoff.phoneDragEnded() }
        default:
            inbox.receive(message, payload: payload)
        }
    }

    private lazy var promises = PromiseWriter(inbox: inbox) { [weak self] text in
        DispatchQueue.main.async { self?.view.showToast(text, seconds: 5) }
    }

    func makeDragItem(mimeTypes: [String], label: String?, at point: NSPoint) -> NSDraggingItem {
        let item: NSDraggingItem
        let type: UTType
        if DragHandoff.isTextOnly(mimeTypes) {
            type = .plainText
            let pb = NSPasteboardItem()
            pb.setDataProvider(promises, forTypes: [.string])
            item = NSDraggingItem(pasteboardWriter: pb)
        } else {
            type = mimeTypes.lazy.compactMap { UTType(mimeType: $0) }.first ?? .data
            item = NSDraggingItem(pasteboardWriter: NSFilePromiseProvider(fileType: type.identifier, delegate: promises))
        }
        let icon = NSWorkspace.shared.icon(for: type)
        icon.size = NSSize(width: 64, height: 64)
        item.setDraggingFrame(NSRect(x: point.x - 32, y: point.y - 32, width: 64, height: 64), contents: icon)
        return item
    }

    /// Puts a share made inside the mirror on the shelf: files as chips to
    /// drag out, text straight onto the Mac's clipboard.
    private func shelve(_ items: [BridgeItem], from inbox: DropInbox) {
        let text = items.filter(\.isText).compactMap(\.text).joined(separator: "\n")
        if !text.isEmpty {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
            lastChangeCountFromPhone = NSPasteboard.general.changeCount
            view.showToast("Copied to the Mac's clipboard.")
        }
        for item in items where !item.isText {
            let chip = ShelfChip(item: item)
            view.shelf.add(chip)
            DispatchQueue.global(qos: .userInitiated).async {
                let result = inbox.waitForItem(item.index, stall: 30)
                DispatchQueue.main.async {
                    switch result {
                    case .success(let arrived):
                        if let file = arrived.file { chip.ready(file) }
                    case .failure(let error):
                        chip.failed(error.message)
                    }
                }
            }
        }
    }

    func dragOutEnded(_ operation: NSDragOperation) {
        if operation.isEmpty { view.showToast("Drag cancelled; the item stays on the phone.") }
    }
}

/// Writes what the phone dropped where the Mac drag landed, as the bytes
/// arrive (docs/phone-mirror.md, step 5).
final class PromiseWriter: NSObject, NSFilePromiseProviderDelegate, NSPasteboardItemDataProvider {
    let inbox: DropInbox
    let report: (String) -> Void
    private let queue: OperationQueue = {
        let q = OperationQueue()
        q.qualityOfService = .userInitiated
        return q
    }()

    init(inbox: DropInbox, report: @escaping (String) -> Void) {
        self.inbox = inbox
        self.report = report
    }

    func filePromiseProvider(_ provider: NSFilePromiseProvider, fileNameForType fileType: String) -> String {
        // The phone says what it dropped a moment after the handoff.
        if case .success(let items) = inbox.waitForDrop(timeout: 5), let first = items.first(where: { !$0.isText }) {
            return DropNaming.fileName(for: first)
        }
        let ext = UTType(fileType)?.preferredFilenameExtension
        return ext.map { "Phone item.\($0)" } ?? "Phone item"
    }

    func filePromiseProvider(_ provider: NSFilePromiseProvider, writePromiseTo url: URL, completionHandler: @escaping (Error?) -> Void) {
        let items: [BridgeItem]
        switch inbox.waitForDrop(timeout: 15) {
        case .success(let found): items = found.filter { !$0.isText }.sorted { $0.index < $1.index }
        case .failure(let error):
            report("Couldn't bring it from the phone: \(error.message)")
            return completionHandler(error)
        }
        let fm = FileManager.default
        for (n, item) in items.enumerated() {
            let destination = n == 0 ? url : DropNaming.unique(DropNaming.fileName(for: item), in: url.deletingLastPathComponent()) {
                fm.fileExists(atPath: $0.path)
            }
            switch inbox.waitForItem(item.index, stall: 30) {
            case .success(let arrived):
                guard let file = arrived.file else { continue }
                do {
                    if fm.fileExists(atPath: destination.path) { try fm.removeItem(at: destination) }
                    try fm.moveItem(at: file, to: destination)
                } catch {
                    report("Couldn't save \(destination.lastPathComponent): \(error.localizedDescription)")
                    return completionHandler(error)
                }
            case .failure(let error):
                report("Couldn't bring \(DropNaming.fileName(for: item)) from the phone: \(error.message)")
                return completionHandler(error)
            }
        }
        if items.isEmpty {
            report("The phone dropped nothing that is a file.")
            return completionHandler(DropError.phone("nothing to write"))
        }
        report(items.count == 1 ? "Brought \(url.lastPathComponent) from the phone." : "Brought \(items.count) items from the phone.")
        completionHandler(nil)
    }

    func operationQueue(for filePromiseProvider: NSFilePromiseProvider) -> OperationQueue {
        queue
    }

    func pasteboard(_ pasteboard: NSPasteboard?, item: NSPasteboardItem, provideDataForType type: NSPasteboard.PasteboardType) {
        guard case .success(let items) = inbox.waitForDrop(timeout: 5) else { return }
        let text = items.filter(\.isText).compactMap(\.text).joined(separator: "\n")
        if !text.isEmpty { item.setString(text, forType: type) }
    }
}
