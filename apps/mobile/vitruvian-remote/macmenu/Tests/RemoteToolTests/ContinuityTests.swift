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
import RemoteMenuCore
import RemoteToolCore
import VitruvianToolKit
import VitruvianToolProtocol
import XCTest

private final class FakePasteboardReader: PasteboardReading, @unchecked Sendable {
    private let lock = NSLock()
    private var current = PasteboardSnapshot(changeCount: 1, text: "initial", isConcealedOrTransient: false)

    func update(_ snap: PasteboardSnapshot) {
        lock.lock()
        current = snap
        lock.unlock()
    }

    func snapshot() -> PasteboardSnapshot {
        lock.lock()
        defer { lock.unlock() }
        return current
    }
}

private final class RecordedPosts: @unchecked Sendable {
    private let lock = NSLock()
    var items: [(path: String, body: [String: Any])] = []

    func append(path: String, body: [String: Any]) {
        lock.lock()
        items.append((path, body))
        lock.unlock()
    }

    func all() -> [(path: String, body: [String: Any])] {
        lock.lock()
        defer { lock.unlock() }
        return items
    }
}

final class ContinuityTests: XCTestCase {
    func testClipboardWatcherSkipsConcealedAndSuppressesRemoteEcho() {
        let reader = FakePasteboardReader()
        let watcher = ClipboardWatcher(reader: reader)

        // First poll seeds changeCount without pushing initial contents.
        XCTAssertNil(watcher.pollOnce())

        // Concealed (password manager) update is ignored.
        reader.update(PasteboardSnapshot(changeCount: 2, text: "s3cr3t-pass", isConcealedOrTransient: true))
        XCTAssertNil(watcher.pollOnce())

        // Remote echo is suppressed once.
        watcher.suppressRemoteEcho(text: "from-phone")
        reader.update(PasteboardSnapshot(changeCount: 3, text: "from-phone", isConcealedOrTransient: false))
        XCTAssertNil(watcher.pollOnce())

        // Genuine local Mac change emits text + SHA-256.
        reader.update(PasteboardSnapshot(changeCount: 4, text: "hello-mac", isConcealedOrTransient: false))
        let change = watcher.pollOnce()
        XCTAssertEqual(change?.text, "hello-mac")
        XCTAssertEqual(change?.sha256, ClipboardWatcher.sha256Hex("hello-mac"))

        // Same hash on a bumped changeCount is not re-pushed.
        reader.update(PasteboardSnapshot(changeCount: 5, text: "hello-mac", isConcealedOrTransient: false))
        XCTAssertNil(watcher.pollOnce())
    }

    func testClipboardWatcherDetectsImagesEnforces10MiBCapAndSuppressesEcho() throws {
        let reader = FakePasteboardReader()
        let watcher = ClipboardWatcher(reader: reader)
        XCTAssertNil(watcher.pollPayloadOnce())

        let pngBytes = try XCTUnwrap(Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="))
        let pngHash = ClipboardWatcher.sha256Hex(pngBytes)

        // Concealed image must be skipped.
        reader.update(PasteboardSnapshot(
            changeCount: 2,
            text: nil,
            imageData: pngBytes,
            imageMime: "image/png",
            isConcealedOrTransient: true
        ))
        XCTAssertNil(watcher.pollPayloadOnce())

        // Remote image echo suppressed via SHA-256 hash.
        watcher.suppressRemoteEcho(hash: pngHash)
        reader.update(PasteboardSnapshot(
            changeCount: 3,
            text: nil,
            imageData: pngBytes,
            imageMime: "image/png",
            isConcealedOrTransient: false
        ))
        XCTAssertNil(watcher.pollPayloadOnce())

        // Fresh image emits .image payload once.
        let jpegBytes = Data([0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10])
        let jpegHash = ClipboardWatcher.sha256Hex(jpegBytes)
        reader.update(PasteboardSnapshot(
            changeCount: 4,
            text: nil,
            imageData: jpegBytes,
            imageMime: "image/jpeg",
            isConcealedOrTransient: false
        ))
        let emitted = watcher.pollPayloadOnce()
        XCTAssertEqual(emitted, .image(data: jpegBytes, mime: "image/jpeg", sha256: jpegHash))
        reader.update(PasteboardSnapshot(
            changeCount: 5,
            text: nil,
            imageData: jpegBytes,
            imageMime: "image/jpeg",
            isConcealedOrTransient: false
        ))
        XCTAssertNil(watcher.pollPayloadOnce())

        // Over 10 MiB image is ignored cleanly.
        let oversized = Data(repeating: 0xAB, count: ClipboardWatcher.maxImageBytes + 1)
        reader.update(PasteboardSnapshot(
            changeCount: 6,
            text: nil,
            imageData: oversized,
            imageMime: "image/png",
            isConcealedOrTransient: false
        ))
        XCTAssertNil(watcher.pollPayloadOnce())
    }

    func testShareFinderSelectionAndClipboardImageClientPush() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("remote-finder-share-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let dataDir = tmp.appendingPathComponent("data", isDirectory: true)
        let toolDir = tmp.appendingPathComponent("tool", isDirectory: true)
        try FileManager.default.createDirectory(at: dataDir.appendingPathComponent("config"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: toolDir.appendingPathComponent("bin"), withIntermediateDirectories: true)
        let profile = RemoteProfile.extension(dataFolder: dataDir, toolFolder: toolDir, home: tmp)
        try Data("test-bearer-token\n".utf8).write(to: profile.tokenURL)

        let selectedFile = tmp.appendingPathComponent("FinderDoc.pdf")
        try Data("pdf-bytes".utf8).write(to: selectedFile)

        let recorded = RecordedPosts()
        let continuityClient = ContinuityClient(tokenURL: profile.tokenURL) { _, url, _, body in
            let obj = (body.flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any]) ?? [:]
            recorded.append(path: url.path, body: obj)
            return .success(ContinuityClient.HTTPResponse(status: 200, body: Data("{\"ok\":true,\"name\":\"FinderDoc.pdf\"}".utf8)))
        }

        let snapshot = StatusSnapshot(
            state: .running(version: "0.1.75"),
            health: AgentHealth(ok: true, agentVersion: "0.1.75", paired: true),
            phone: PhoneLink(connected: true, device: .init(model: "Pixel 9", android: "16")),
            tailnetReachable: true
        )

        let controller = RemoteToolController(
            profile: profile,
            home: tmp,
            supervisor: AgentSupervisor(profile: profile, home: tmp, allowChildSpawn: false),
            continuityClient: continuityClient,
            resolveFinderOrClipboardFiles: { [selectedFile] },
            pollSnapshot: { snapshot },
            resolveTailscaleAddress: { "100.64.0.12" },
            checkStandaloneInstalled: { false }
        )
        defer { controller.stop() }
        _ = controller.reconcileProcessAndPoll()

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.withoutEscapingSlashes]
        let island = String(data: try encoder.encode(controller.islandPage()), encoding: .utf8) ?? ""
        XCTAssertTrue(island.contains(RemotePages.Block.islandShareFinderOrClipboard))

        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandShareFinderOrClipboard, kind: .tap))
        let sharePost = try XCTUnwrap(recorded.all().first { $0.path == "/v1/phone/share" })
        XCTAssertEqual(sharePost.body["kind"] as? String, "file")
        XCTAssertEqual(sharePost.body["path"] as? String, selectedFile.path)

        let pngBytes = try XCTUnwrap(Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="))
        let imgHash = ClipboardWatcher.sha256Hex(pngBytes)
        let pushed = continuityClient.pushClipboardImageToPhone(data: pngBytes, mime: "image/png", sha256: imgHash)
        XCTAssertEqual(try pushed.get(), false)
        let imgPost = try XCTUnwrap(recorded.all().first { $0.path == "/v1/phone/clipboard/image" })
        XCTAssertEqual(imgPost.body["mime"] as? String, "image/png")
        XCTAssertEqual(imgPost.body["sha256"] as? String, imgHash)
    }

    func testIslandAndSettingsRenderTelemetryFindMacAndClipboardSync() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("remote-cont-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let dataDir = tmp.appendingPathComponent("data", isDirectory: true)
        let toolDir = tmp.appendingPathComponent("tool", isDirectory: true)
        try FileManager.default.createDirectory(at: dataDir.appendingPathComponent("config"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: toolDir.appendingPathComponent("bin"), withIntermediateDirectories: true)
        let profile = RemoteProfile.extension(dataFolder: dataDir, toolFolder: toolDir, home: tmp)
        try Data("test-bearer-token\n".utf8).write(to: profile.tokenURL)

        let recorded = RecordedPosts()
        let continuityClient = ContinuityClient(tokenURL: profile.tokenURL) { _, url, _, body in
            let obj = (body.flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any]) ?? [:]
            recorded.append(path: url.path, body: obj)
            return .success(ContinuityClient.HTTPResponse(status: 200, body: Data("{\"ok\":true,\"ringing\":true}".utf8)))
        }

        let snapshot = StatusSnapshot(
            state: .running(version: "0.1.66"),
            health: AgentHealth(ok: true, agentVersion: "0.1.66", paired: true),
            phone: PhoneLink(
                connected: true,
                device: .init(model: "Pixel Fold", android: "16"),
                tools: ["phone.ping", "phone.ring"],
                battery: PhoneBattery(percent: 84, charging: true),
                connectivity: PhoneConnectivity(type: "wifi", name: "Studio", signalLevel: 4, metered: false)
            ),
            tailnetReachable: true,
            findMac: FindMacStatus(ringing: true, message: "Ringing from Pixel Fold")
        )

        let shareFile = tmp.appendingPathComponent("hello.txt")
        try Data("hi".utf8).write(to: shareFile)

        let controller = RemoteToolController(
            profile: profile,
            home: tmp,
            supervisor: AgentSupervisor(profile: profile, home: tmp, allowChildSpawn: false),
            continuityClient: continuityClient,
            pickShareFile: { shareFile },
            pollSnapshot: { snapshot },
            resolveTailscaleAddress: { "100.64.0.12" },
            checkStandaloneInstalled: { false }
        )
        defer { controller.stop() }

        _ = controller.reconcileProcessAndPoll()
        let mark = RemotePages.statusMark(for: controller.currentState())
        XCTAssertEqual(mark.state, .attention)
        XCTAssertEqual(mark.text, "Ringing from Pixel Fold")

        let island = controller.islandPage()
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.withoutEscapingSlashes]
        let encoded = String(data: try encoder.encode(island), encoding: .utf8) ?? ""
        XCTAssertTrue(encoded.contains("84% charging"))
        XCTAssertTrue(encoded.contains("Wi-Fi (Studio) 4/4"))
        XCTAssertTrue(encoded.contains(RemotePages.Block.islandDismissFindMac))
        XCTAssertTrue(encoded.contains(RemotePages.Block.islandPingPhone))
        XCTAssertTrue(encoded.contains(RemotePages.Block.islandRingPhone))
        XCTAssertTrue(encoded.contains(RemotePages.Block.islandShareFile))

        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandPingPhone, kind: .tap))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandRingPhone, kind: .tap))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandShareFile, kind: .tap))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandDismissFindMac, kind: .tap))
        _ = controller.handleSettingsEvent(
            PanelEvent(block: RemotePages.Block.clipboardSyncToggle, kind: .toggle, value: .bool(true))
        )

        let paths = recorded.all().map(\.path)
        XCTAssertTrue(paths.contains("/v1/phone/ping"))
        XCTAssertTrue(paths.contains("/v1/phone/ring"))
        XCTAssertTrue(paths.contains("/v1/phone/share"))
        XCTAssertTrue(paths.contains("/v1/find-mac"))
        XCTAssertTrue(paths.contains("/v1/clipboard/sync"))
        XCTAssertTrue(controller.settingsStore.load().clipboardSyncEnabled)
    }

    func testKeyboardURLSharingAndMultiPhoneSwitcher() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("remote-kbd-url-multi-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let dataDir = tmp.appendingPathComponent("data", isDirectory: true)
        let toolDir = tmp.appendingPathComponent("tool", isDirectory: true)
        try FileManager.default.createDirectory(at: dataDir.appendingPathComponent("config"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: toolDir.appendingPathComponent("bin"), withIntermediateDirectories: true)
        let profile = RemoteProfile.extension(dataFolder: dataDir, toolFolder: toolDir, home: tmp)
        try Data("test-bearer-token\n".utf8).write(to: profile.tokenURL)

        let recorded = RecordedPosts()
        let phone1 = PhoneLink.Device(id: "uuid-1", name: "Pixel Fold", model: "Pixel Fold", android: "16")
        let phone2 = PhoneLink.Device(id: "uuid-2", name: "Pixel 9", model: "Pixel 9", android: "16")

        let continuityClient = ContinuityClient(tokenURL: profile.tokenURL) { _, url, _, body in
            let obj = (body.flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any]) ?? [:]
            recorded.append(path: url.path, body: obj)
            if url.path == "/v1/phone/primary" {
                let targetId = obj["device_id"] as? String
                let active = targetId == "uuid-1" ? phone1 : phone2
                let resp = #"{"connected":true,"device":{"id":"\#(active.id!)","name":"\#(active.name!)","model":"\#(active.model!)","android":"16"},"devices":[{"id":"uuid-1","name":"Pixel Fold","model":"Pixel Fold"},{"id":"uuid-2","name":"Pixel 9","model":"Pixel 9"}]}"#
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(resp.utf8)))
            }
            if url.path == "/v1/phone/keyboard" {
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(#"{"ok":true,"mode":"ime_input_connection","bytes":5}"#.utf8)))
            }
            return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(#"{"ok":true}"#.utf8)))
        }

        // URL validation helper check.
        XCTAssertEqual(ContinuityClient.extractHTTPURL(from: "  https://vitruviansoftware.dev/docs  "), "https://vitruviansoftware.dev/docs")
        XCTAssertNil(ContinuityClient.extractHTTPURL(from: "not a url"))
        XCTAssertNil(ContinuityClient.extractHTTPURL(from: "file:///etc/passwd"))

        // Single phone must not render the Active Phone switcher.
        let singleState = RemotePages.State(
            profile: profile,
            snapshot: StatusSnapshot(
                state: .running(version: "0.1.88"),
                health: AgentHealth(ok: true, agentVersion: "0.1.88", paired: true),
                phone: PhoneLink(connected: true, device: phone1, devices: [phone1])
            )
        )
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.withoutEscapingSlashes]
        let singleEncoded = String(data: try encoder.encode(RemotePages.islandPage(singleState)), encoding: .utf8) ?? ""
        XCTAssertFalse(singleEncoded.contains(RemotePages.Block.islandSelectPhonePrefix))

        // Multi-phone snapshot renders switcher, URL field, and Remote Keyboard controls.
        let multiSnapshot = StatusSnapshot(
            state: .running(version: "0.1.88"),
            health: AgentHealth(ok: true, agentVersion: "0.1.88", paired: true),
            phone: PhoneLink(connected: true, device: phone2, devices: [phone1, phone2])
        )
        let controller = RemoteToolController(
            profile: profile,
            home: tmp,
            supervisor: AgentSupervisor(profile: profile, home: tmp, allowChildSpawn: false),
            continuityClient: continuityClient,
            slice4Client: Slice4Client(continuityClient: continuityClient),
            readClipboardString: { "https://example.org/copied" },
            pollSnapshot: { multiSnapshot },
            checkStandaloneInstalled: { false }
        )
        defer { controller.stop() }

        let island = controller.islandPage()
        let encoded = String(data: try encoder.encode(island), encoding: .utf8) ?? ""
        XCTAssertTrue(encoded.contains("\(RemotePages.Block.islandSelectPhonePrefix)uuid-1"))
        XCTAssertTrue(encoded.contains("\(RemotePages.Block.islandSelectPhonePrefix)uuid-2"))
        XCTAssertTrue(encoded.contains(RemotePages.Block.islandShareUrlField))
        XCTAssertTrue(encoded.contains(RemotePages.Block.islandShareUrlSubmit))
        XCTAssertTrue(encoded.contains(RemotePages.Block.islandPhoneKeyboardField))
        XCTAssertTrue(encoded.contains(RemotePages.Block.islandPhoneKeyboardSendEnter))

        // Switch primary phone.
        _ = controller.handleIslandEvent(PanelEvent(block: "\(RemotePages.Block.islandSelectPhonePrefix)uuid-1", kind: .tap))
        let primaryPost = try XCTUnwrap(recorded.all().first { $0.path == "/v1/phone/primary" })
        XCTAssertEqual(primaryPost.body["device_id"] as? String, "uuid-1")
        XCTAssertEqual(controller.lastSnapshot.phone?.device?.id, "uuid-1")

        // Send typed URL from field.
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandShareUrlField, kind: .change, value: .string("https://vitruviansoftware.dev")))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandShareUrlSubmit, kind: .tap))
        let urlPost = try XCTUnwrap(recorded.all().first { $0.path == "/v1/phone/share" })
        XCTAssertEqual(urlPost.body["kind"] as? String, "url")
        XCTAssertEqual(urlPost.body["url"] as? String, "https://vitruviansoftware.dev")
        XCTAssertEqual(controller.shareUrlDraft, "")

        // Type on phone + Enter & Backspace.
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandPhoneKeyboardField, kind: .change, value: .string("hello")))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandPhoneKeyboardSendEnter, kind: .tap))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandPhoneKeyboardBackspace, kind: .tap))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandPhoneKeyboardClear, kind: .tap))
        let kbdPosts = recorded.all().filter { $0.path == "/v1/phone/keyboard" }
        XCTAssertEqual(kbdPosts.count, 3)
        XCTAssertEqual(kbdPosts[0].body["text"] as? String, "hello")
        XCTAssertEqual(kbdPosts[0].body["key"] as? String, "enter")
        XCTAssertEqual(kbdPosts[1].body["key"] as? String, "backspace")
        XCTAssertEqual(kbdPosts[2].body["clear"] as? Bool, true)
        XCTAssertEqual(controller.phoneKeyboardDraft, "")

        // KDE Connect LAN Send Copied URL button -> /v1/kdeconnect/share.
        _ = controller.handleIslandEvent(PanelEvent(block: "\(RemotePages.Block.islandKdeShareUrlPrefix)fedora_1", kind: .tap))
        let kdeSharePost = try XCTUnwrap(recorded.all().first { $0.path == "/v1/kdeconnect/share" })
        XCTAssertEqual(kdeSharePost.body["device_id"] as? String, "fedora_1")
        XCTAssertEqual(kdeSharePost.body["url"] as? String, "https://example.org/copied")
    }

    func testPhonePointerNavTextShareAndContactsVCardExport() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("remote-ptr-vcard-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let dataDir = tmp.appendingPathComponent("data", isDirectory: true)
        let toolDir = tmp.appendingPathComponent("tool", isDirectory: true)
        try FileManager.default.createDirectory(at: dataDir.appendingPathComponent("config"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: toolDir.appendingPathComponent("bin"), withIntermediateDirectories: true)
        let profile = RemoteProfile.extension(dataFolder: dataDir, toolFolder: toolDir, home: tmp)
        try Data("test-bearer-token\n".utf8).write(to: profile.tokenURL)

        let vcardSample = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Alice\r\nTEL;TYPE=CELL:+15551234567\r\nEND:VCARD\r\n"
        let recorded = RecordedPosts()
        let continuityClient = ContinuityClient(tokenURL: profile.tokenURL) { method, url, _, body in
            let obj = (body.flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any]) ?? [:]
            recorded.append(path: "\(method) \(url.path)", body: obj)
            if url.path == "/v1/phone/contacts/vcard" {
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(vcardSample.utf8)))
            }
            return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(#"{"ok":true}"#.utf8)))
        }

        let phone1 = PhoneLink.Device(id: "uuid-1", name: "Pixel Fold", model: "Pixel Fold", android: "17")
        let snapshot = StatusSnapshot(
            state: .running(version: "0.1.91"),
            health: AgentHealth(ok: true, agentVersion: "0.1.91", paired: true),
            phone: PhoneLink(connected: true, device: phone1, devices: [phone1])
        )
        let savedPath = tmp.appendingPathComponent("vitruvian-phone-contacts.vcf")
        let controller = RemoteToolController(
            profile: profile,
            home: tmp,
            supervisor: AgentSupervisor(profile: profile, home: tmp, allowChildSpawn: false),
            continuityClient: continuityClient,
            commsClient: CommsClient(continuityClient: continuityClient),
            readClipboardString: { "Hello copied phone text" },
            saveDownloadedFile: { filename, data in
                let target = tmp.appendingPathComponent(filename)
                try? data.write(to: target)
                return target
            },
            pollSnapshot: { snapshot },
            checkStandaloneInstalled: { false }
        )
        defer { controller.stop() }

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.withoutEscapingSlashes]
        let islandEncoded = String(data: try encoder.encode(controller.islandPage()), encoding: .utf8) ?? ""
        XCTAssertTrue(islandEncoded.contains(RemotePages.Block.islandShareText))
        XCTAssertTrue(islandEncoded.contains(RemotePages.Block.islandPhoneNavBack))
        XCTAssertTrue(islandEncoded.contains(RemotePages.Block.islandPhoneNavHome))
        XCTAssertTrue(islandEncoded.contains(RemotePages.Block.islandPhoneNavRecents))

        let smsEncoded = String(data: try encoder.encode(controller.smsPage()), encoding: .utf8) ?? ""
        XCTAssertTrue(smsEncoded.contains(RemotePages.Block.smsExportContactsVCard))

        // Island: Send copied text + Phone navigation buttons.
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandShareText, kind: .tap))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandPhoneNavBack, kind: .tap))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandPhoneNavQuickSettings, kind: .tap))

        // Client tap & swipe helpers.
        try continuityClient.sendPhonePointerTap(x: 100, y: 200, longPress: true).get()
        try continuityClient.sendPhonePointerSwipe(x1: 50, y1: 400, x2: 50, y2: 100, ms: 250).get()

        // SMS panel: Export Contacts (.vcf).
        _ = controller.handleSmsEvent(PanelEvent(block: RemotePages.Block.smsExportContactsVCard, kind: .tap))
        XCTAssertEqual(try String(contentsOf: savedPath, encoding: .utf8), vcardSample)

        let posts = recorded.all()
        let textShare = try XCTUnwrap(posts.first { $0.path == "POST /v1/phone/share" })
        XCTAssertEqual(textShare.body["kind"] as? String, "text")
        XCTAssertEqual(textShare.body["text"] as? String, "Hello copied phone text")

        let ptrPosts = posts.filter { $0.path == "POST /v1/phone/pointer" }
        XCTAssertEqual(ptrPosts.count, 4)
        XCTAssertEqual(ptrPosts[0].body["key"] as? String, "back")
        XCTAssertEqual(ptrPosts[1].body["key"] as? String, "quick_settings")
        XCTAssertEqual(ptrPosts[2].body["long_press"] as? Bool, true)
        XCTAssertEqual(ptrPosts[3].body["x2"] as? Int, 50)
        XCTAssertTrue(posts.contains { $0.path == "GET /v1/phone/contacts/vcard" })
    }
}
