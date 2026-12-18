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
    /// Whether to mirror the phone's live screen or a hidden virtual display.
    var mode: MirrorDisplayMode = .phoneScreen
}

/// The phone mirror window and everything around it: the session, sound,
/// clipboard, the bridge for dragging out, menus and title bar buttons.
final class MirrorWindowController: NSObject, NSApplicationDelegate, NSWindowDelegate, MirrorViewHost {
    let options: WindowOptions
    let adb: Adb
    private var session: MirrorSession
    let bridge: BridgeClient
    let renderer = VideoRenderer()
    let audio = AudioPlayer()
    let inbox: DropInbox
    private var window: NSWindow!
    private var view: MirrorView!
    private var displayID: Int?
    private var mode: MirrorDisplayMode
    private var pinned: Bool
    private let generationLock = NSLock()
    private var sessionGeneration: UInt64 = 0
    private var clipboardSequence: UInt64 = 1
    private var lastChangeCountFromPhone = -1
    private var lastChangeCountSent = -1
    private var sized = false
    private var homeButton: NSButton?
    private var modeButton: NSButton?
    private var pinButton: NSButton?
    private var phoneScreenMenuItem: NSMenuItem?
    private var hiddenScreenMenuItem: NSMenuItem?
    private var pinMenuItem: NSMenuItem?

    init(options: WindowOptions) {
        self.options = options
        self.mode = options.mode
        self.pinned = MirrorWindowPreferences.loadPinned()
        adb = Adb(url: options.adb, serial: options.serial)
        session = MirrorSession(adb: adb, jar: options.jar, mode: options.mode)
        session.display = options.display
        bridge = BridgeClient(adb: adb, package: options.phonePackage)
        inbox = DropInbox(directory: FileManager.default.temporaryDirectory
            .appendingPathComponent("vitruvian-phone-mirror-\(ProcessInfo.processInfo.processIdentifier)"))
        super.init()
    }

    private func nextGeneration() -> UInt64 {
        generationLock.lock()
        defer { generationLock.unlock() }
        sessionGeneration &+= 1
        return sessionGeneration
    }

    private func isCurrent(_ generation: UInt64) -> Bool {
        generationLock.lock()
        defer { generationLock.unlock() }
        return sessionGeneration == generation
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
        bridge.onLog = { Self.log($0) }
        bridge.onMessage = { [weak self] message, payload in self?.bridgeMessage(message, payload: payload) }

        NSApp.activate(ignoringOtherApps: true)
        startSession(mode: mode, launchGridOnHiddenDisplay: false, isInitial: true)
    }

    private func startSession(mode newMode: MirrorDisplayMode, launchGridOnHiddenDisplay: Bool, isInitial: Bool) {
        let gen = nextGeneration()
        let oldSession = isInitial ? nil : session
        let oldDisplayID = isInitial ? nil : displayID

        displayID = nil
        sized = false
        audio.stop()
        inbox.reset()

        let next = MirrorSession(adb: adb, jar: options.jar, mode: newMode)
        next.display = options.display
        next.onLog = { Self.log($0) }
        next.onVideo = { [weak self] event in
            guard let self, self.isCurrent(gen) else { return }
            if case let .session(w, h) = event {
                DispatchQueue.main.async {
                    guard self.isCurrent(gen) else { return }
                    self.resize(videoWidth: w, videoHeight: h)
                }
            }
            self.renderer.handle(event)
        }
        audio.onFirstSound = { Self.log("[mirror] sound: playing") }
        next.onAudioCodec = { [weak self] codec in
            guard let self, self.isCurrent(gen) else { return }
            self.audio.start(codec: codec)
        }
        next.onAudio = { [weak self] event in
            guard let self, self.isCurrent(gen) else { return }
            self.audio.handle(event)
        }
        next.onDeviceMessage = { [weak self] message in
            guard let self, self.isCurrent(gen) else { return }
            if case .clipboard(let text) = message {
                DispatchQueue.main.async {
                    guard self.isCurrent(gen) else { return }
                    self.clipboardFromPhone(text)
                }
            }
        }
        next.onDisplayID = { [weak self] id in
            guard let self, self.isCurrent(gen) else { return }
            DispatchQueue.main.async {
                guard self.isCurrent(gen) else { return }
                self.displayID = id
            }
            DispatchQueue.global().async { [weak self] in
                guard let self, self.isCurrent(gen) else { return }
                self.bridge.start(displayID: id)
                if launchGridOnHiddenDisplay, id != PhoneMirrorPlan.phoneDisplay, self.isCurrent(gen) {
                    self.launchAppGrid(onDisplay: id)
                }
            }
        }
        next.onEnded = { [weak self] why in
            guard let self, self.isCurrent(gen) else { return }
            Self.log("[mirror] ended: \(why)")
            DispatchQueue.main.async {
                guard self.isCurrent(gen) else { return }
                self.view.showToast(why, seconds: 5)
                DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
                    guard self.isCurrent(gen) else { return }
                    NSApp.terminate(nil)
                }
            }
        }
        session = next

        let toastMessage: String
        if isInitial {
            toastMessage = "Connecting to \(options.title)…"
        } else {
            toastMessage = newMode == .phoneScreen ? "Switching to Phone Screen…" : "Switching to Hidden Screen…"
        }
        view.showToast(toastMessage, seconds: 30)

        let adb = self.adb
        let bridge = self.bridge
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            if let oldSession {
                if let oldDisplayID, oldDisplayID != PhoneMirrorPlan.phoneDisplay {
                    PhoneMirrorPlan.clearGrids(serial: adb.serial, displayID: oldDisplayID) { adb.run($0, timeout: 5).output }
                }
                bridge.stop()
                oldSession.stop()
            }
            guard let self, self.isCurrent(gen) else { return }
            do {
                try next.start()
                Self.log("[mirror] connected to \(next.deviceName) (\(newMode.rawValue))")
                DispatchQueue.main.async {
                    guard self.isCurrent(gen) else { return }
                    let connectedMessage = isInitial
                        ? "Connected"
                        : (newMode == .phoneScreen ? "Showing Phone Screen" : "Showing Hidden Screen")
                    self.view.showToast(connectedMessage, seconds: 1.5)
                }
            } catch {
                guard self.isCurrent(gen) else { return }
                let message = (error as? MirrorSession.StartError)?.message ?? error.localizedDescription
                Self.log("ERROR: \(message)")
                DispatchQueue.main.async {
                    guard self.isCurrent(gen) else { return }
                    self.view.showToast(message, seconds: 10)
                    DispatchQueue.main.asyncAfter(deadline: .now() + 4) {
                        guard self.isCurrent(gen) else { return }
                        NSApp.terminate(nil)
                    }
                }
            }
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    func applicationWillTerminate(_ notification: Notification) {
        // Before the hidden screen goes and Android hands its apps to the
        // phone's own screen: the grid has no business there.
        if let id = displayID, id != PhoneMirrorPlan.phoneDisplay {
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
        applyModeUI()
        applyPinned()
        window.center()
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(view)
    }

    private func applyPinned() {
        window?.level = pinned ? .floating : .normal
        let symbol = pinned ? "pin.fill" : "pin"
        let tip = pinned ? "Unpin Window (⌥⌘P)" : "Keep Window on Top (⌥⌘P)"
        pinButton?.image = NSImage(systemSymbolName: symbol, accessibilityDescription: tip) ?? NSImage()
        pinButton?.toolTip = tip
        pinButton?.contentTintColor = pinned ? .controlAccentColor : .secondaryLabelColor
        pinMenuItem?.state = pinned ? .on : .off
    }

    private func applyModeUI() {
        let isHidden = (mode == .hiddenScreen)
        let homeSymbol = isHidden ? "circle.grid.3x3" : "house"
        let homeTip = isHidden ? "Phone apps (⌘H)" : "Home (⌘H)"
        homeButton?.image = NSImage(systemSymbolName: homeSymbol, accessibilityDescription: homeTip) ?? NSImage()
        homeButton?.toolTip = homeTip

        let modeSymbol = isHidden ? "eye.slash" : "iphone"
        let modeTip = isHidden
            ? "Showing Hidden Screen while locked (click for Phone Screen, ⌥⌘M)"
            : "Showing Phone Screen (click for Hidden Screen, ⌥⌘M)"
        modeButton?.image = NSImage(systemSymbolName: modeSymbol, accessibilityDescription: modeTip) ?? NSImage()
        modeButton?.toolTip = modeTip
        modeButton?.contentTintColor = isHidden ? .controlAccentColor : .secondaryLabelColor

        phoneScreenMenuItem?.state = isHidden ? .off : .on
        hiddenScreenMenuItem?.state = isHidden ? .on : .off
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
        let home = button("house", "Home (⌘H)", #selector(home(_:)))
        let modeToggle = button("iphone", "Showing Phone Screen (click for Hidden Screen, ⌥⌘M)", #selector(toggleDisplayMode(_:)))
        let pin = button("pin", "Keep Window on Top (⌥⌘P)", #selector(togglePinned(_:)))
        homeButton = home
        modeButton = modeToggle
        pinButton = pin
        let stack = NSStackView(views: [
            button("chevron.backward", "Back (⌘B)", #selector(back(_:))),
            home,
            button("square.on.square", "Recent apps (⌘S)", #selector(recents(_:))),
            modeToggle,
            pin,
        ])
        stack.spacing = 10
        stack.edgeInsets = NSEdgeInsets(top: 0, left: 0, bottom: 0, right: 10)
        stack.frame = NSRect(x: 0, y: 0, width: 178, height: 28)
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
        add(phone, "Home / Phone Apps", #selector(home(_:)), "h")
        add(phone, "Recent Apps", #selector(recents(_:)), "s")
        phone.addItem(.separator())
        let phoneScreen = NSMenuItem(title: "Phone Screen", action: #selector(usePhoneScreen(_:)), keyEquivalent: "")
        phoneScreen.target = self
        phone.addItem(phoneScreen)
        phoneScreenMenuItem = phoneScreen
        let hiddenScreen = NSMenuItem(title: "Hidden Screen (Keep Phone Locked)", action: #selector(useHiddenScreen(_:)), keyEquivalent: "")
        hiddenScreen.target = self
        phone.addItem(hiddenScreen)
        hiddenScreenMenuItem = hiddenScreen
        add(phone, "Switch Display Mode", #selector(toggleDisplayMode(_:)), "m", [.command, .option])
        phoneItem.submenu = phone
        main.addItem(phoneItem)

        let windowItem = NSMenuItem()
        let windowMenu = NSMenu(title: "Window")
        let keepOnTop = NSMenuItem(title: "Keep on Top", action: #selector(togglePinned(_:)), keyEquivalent: "p")
        keepOnTop.keyEquivalentModifierMask = [.command, .option]
        keepOnTop.target = self
        windowMenu.addItem(keepOnTop)
        pinMenuItem = keepOnTop
        windowMenu.addItem(.separator())
        windowMenu.addItem(NSMenuItem(title: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m"))
        windowMenu.addItem(NSMenuItem(title: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w"))
        windowItem.submenu = windowMenu
        main.addItem(windowItem)
        NSApp.mainMenu = main
        NSApp.windowsMenu = windowMenu
        applyModeUI()
        applyPinned()
    }

    @objc func back(_ sender: Any?) { goBack() }
    @objc func home(_ sender: Any?) { goHome() }
    @objc func recents(_ sender: Any?) { showRecents() }
    @objc func togglePinned(_ sender: Any?) {
        pinned.toggle()
        MirrorWindowPreferences.savePinned(pinned)
        applyPinned()
        view.showToast(pinned ? "Pinned on top" : "Unpinned", seconds: 1.5)
    }
    @objc func toggleDisplayMode(_ sender: Any?) {
        switchDisplayMode(to: mode == .phoneScreen ? .hiddenScreen : .phoneScreen)
    }
    @objc func usePhoneScreen(_ sender: Any?) {
        switchDisplayMode(to: .phoneScreen)
    }
    @objc func useHiddenScreen(_ sender: Any?) {
        switchDisplayMode(to: .hiddenScreen)
    }
    private func switchDisplayMode(to target: MirrorDisplayMode) {
        guard target != mode else { return }
        mode = target
        MirrorWindowPreferences.saveDisplayMode(target)
        applyModeUI()
        startSession(mode: target, launchGridOnHiddenDisplay: target == .hiddenScreen, isInitial: false)
    }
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

    /// On the phone's real screen, presses Android's Home button. On a hidden
    /// screen, Home is bare wallpaper, so Remote opens its app grid instead.
    func goHome() {
        guard mode == .hiddenScreen, let id = displayID, id != PhoneMirrorPlan.phoneDisplay else {
            return pressKey(KeyMapping.home)
        }
        DispatchQueue.global().async { [weak self] in
            self?.launchAppGrid(onDisplay: id)
        }
    }

    private func launchAppGrid(onDisplay id: Int) {
        let adb = self.adb, package = options.phonePackage
        PhoneMirrorPlan.clearGrids(serial: adb.serial, displayID: PhoneMirrorPlan.phoneDisplay) { adb.run($0, timeout: 10).output }
        let launch = PhoneMirrorPlan.launchOnHiddenScreen(
            serial: adb.serial, displayID: id, component: PhoneMirrorPlan.gridComponent(package: package),
            run: { adb.run($0, timeout: 10).output }, pause: { usleep(250_000) })
        guard let why = PhoneMirrorPlan.gridFailure(launch) else { return }
        Self.log("[mirror] app grid: \(launch)")
        DispatchQueue.main.async { self.view.showToast(why, seconds: 6) }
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
