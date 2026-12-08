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
}
