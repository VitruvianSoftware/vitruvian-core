// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

import XCTest
import VitruvianToolKit
import VitruvianToolProtocol
@testable import RemoteMenuCore
@testable import RemoteToolCore

final class Slice4Tests: XCTestCase {

    func testKdeconnectLanFlagIsOptInAndOffByDefault() throws {
        let profile = RemoteProfile.extension(
            dataFolder: FileManager.default.temporaryDirectory.appendingPathComponent("s4-data"),
            toolFolder: FileManager.default.temporaryDirectory.appendingPathComponent("s4-tool")
        )
        let defaults = RemoteSettings()
        XCTAssertFalse(defaults.kdeconnectLanEnabled)
        XCTAssertFalse(defaults.agentArguments(for: profile).contains("--kdeconnect-lan"))

        var enabled = defaults
        enabled.kdeconnectLanEnabled = true
        XCTAssertTrue(enabled.agentArguments(for: profile).contains("--kdeconnect-lan"))

        let encoded = try JSONEncoder().encode(enabled)
        let decoded = try JSONDecoder().decode(RemoteSettings.self, from: encoded)
        XCTAssertTrue(decoded.kdeconnectLanEnabled)

        let imported = RemoteSettings.parseProgramArguments(["vitruvian-remote-agent", "--kdeconnect-lan"])
        XCTAssertTrue(imported.settings.kdeconnectLanEnabled)
    }

    func testSlice4ClientDecodesCommandsSafFilesAndKdePeers() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("s4-client-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }
        let tokURL = tmp.appendingPathComponent("token")
        try "secret-tok".write(to: tokURL, atomically: true, encoding: .utf8)

        let client = ContinuityClient(
            baseURL: URL(string: "http://127.0.0.1:8765")!,
            tokenURL: tokURL,
            transport: { method, url, token, body in
                XCTAssertEqual(token, "secret-tok")
                let path = url.path
                if path == "/v1/commands" && method == "GET" {
                    return .success(.init(
                        status: 200,
                        body: Data(#"{"allowlist_only":true,"config_path":"/tmp/commands.json","commands":[{"id":"lock","name":"Lock Screen","description":"Locks the Mac","kind":"shell"}]}"#.utf8)
                    ))
                }
                if path == "/v1/commands/run" && method == "POST" {
                    return .success(.init(
                        status: 200,
                        body: Data(#"{"id":"lock","name":"Lock Screen","exit_code":0,"stdout":"ok","stderr":""}"#.utf8)
                    ))
                }
                if path == "/v1/phone/files/roots" && method == "GET" {
                    return .success(.init(
                        status: 200,
                        body: Data(#"{"roots":[{"root_id":"saf_abc123","display_name":"Downloads","tree_uri_hash":"0123","writable":true}]}"#.utf8)
                    ))
                }
                if path == "/v1/phone/files/list" && method == "GET" {
                    return .success(.init(
                        status: 200,
                        body: Data(#"{"root_id":"saf_abc123","path":"","entries":[{"name":"notes.txt","is_dir":false,"size":12,"mime":"text/plain","modified_ms":1000}]}"#.utf8)
                    ))
                }
                if path == "/v1/phone/files/download" && method == "GET" {
                    return .success(.init(status: 200, body: Data("hello-phone".utf8)))
                }
                if path == "/v1/phone/files/upload" && method == "POST" {
                    let comps = URLComponents(url: url, resolvingAgainstBaseURL: false)
                    let items = Dictionary(uniqueKeysWithValues: (comps?.queryItems ?? []).map { ($0.name, $0.value ?? "") })
                    XCTAssertEqual(items["root_id"], "saf_abc123")
                    XCTAssertEqual(items["path"], "docs/up.txt")
                    XCTAssertNil(items["filename"])
                    XCTAssertNil(items["dir_path"])
                    XCTAssertEqual(body, Data("upload-bytes".utf8))
                    return .success(.init(status: 200, body: Data(#"{"ok":true}"#.utf8)))
                }
                if path == "/v1/phone/files" && method == "DELETE" {
                    return .success(.init(status: 200, body: Data(#"{"deleted":true}"#.utf8)))
                }
                if path == "/v1/kdeconnect/peers" && method == "GET" {
                    return .success(.init(
                        status: 200,
                        body: Data(#"{"enabled":true,"reason":"","local_device_id":"mac","local_device_name":"Studio","tcp_port":1716,"peers":[{"device_id":"p1","name":"Pixel","type":"phone","address":"192.168.1.44","tcp_port":1716,"state":"requested_by_peer","verification_key":"0011 2233 4455 6677 8899 aabb ccdd eeff","trusted":false,"battery_percent":90,"battery_charging":false}]}"#.utf8)
                    ))
                }
                if path == "/v1/kdeconnect/pair" && method == "POST" {
                    return .success(.init(
                        status: 200,
                        body: Data(#"{"ok":true,"peer":{"device_id":"p1","name":"Pixel","type":"phone","address":"192.168.1.44","tcp_port":1716,"state":"paired","verification_key":"0011 2233 4455 6677 8899 aabb ccdd eeff","trusted":true}}"#.utf8)
                    ))
                }
                XCTFail("unexpected \(method) \(path)")
                return .failure(.requestFailed("unexpected"))
            }
        )
        let s4 = Slice4Client(continuityClient: client)

        let cmds = try s4.fetchCommands().get()
        XCTAssertTrue(cmds.allowlistOnly)
        XCTAssertEqual(cmds.commands.first?.id, "lock")
        let run = try s4.runCommand(id: "lock").get()
        XCTAssertEqual(run.exitCode, 0)

        let roots = try s4.fetchPhoneFileRoots().get()
        XCTAssertEqual(roots.roots.first?.rootId, "saf_abc123")
        let listed = try s4.listPhoneFiles(rootId: "saf_abc123").get()
        XCTAssertEqual(listed.entries.first?.name, "notes.txt")
        let downloaded = try s4.downloadPhoneFile(rootId: "saf_abc123", path: "notes.txt").get()
        XCTAssertEqual(String(decoding: downloaded, as: UTF8.self), "hello-phone")
        try s4.uploadPhoneFile(rootId: "saf_abc123", dirPath: "/docs/", filename: "up.txt", data: Data("upload-bytes".utf8)).get()
        try s4.deletePhoneFile(rootId: "saf_abc123", path: "notes.txt").get()

        let peers = try s4.fetchKdePeers().get()
        XCTAssertTrue(peers.enabled)
        XCTAssertEqual(peers.peers.first?.state, "requested_by_peer")
        let paired = try s4.pairKdePeer(deviceId: "p1", action: "accept").get()
        XCTAssertEqual(paired?.trusted, true)
    }

    func testPhoneFilesAndIslandPagesFitProtocolLimits() throws {
        let profile = RemoteProfile.extension(
            dataFolder: FileManager.default.temporaryDirectory.appendingPathComponent("s4-p-data"),
            toolFolder: FileManager.default.temporaryDirectory.appendingPathComponent("s4-p-tool")
        )
        var settings = RemoteSettings()
        settings.kdeconnectLanEnabled = true
        let state = RemotePages.State(
            profile: profile,
            role: .activeAlone,
            settings: settings,
            snapshot: StatusSnapshot(
                state: .running(version: "1.26"),
                health: AgentHealth(ok: true, agentVersion: "1.26", paired: true, notify: .init(configured: true, enabled: true)),
                phone: PhoneLink(connected: true, device: .init(model: "Pixel 9", android: "16"), tools: ["files.roots"])
            ),
            macCommands: MacCommandsState(commands: [MacCommandItem(id: "c1", name: "Ping Test")]),
            phoneCommands: PhoneCommandsState(commands: [PhoneShortcutItem(id: "flashlight_toggle", name: "Flashlight")]),
            phoneSafRoots: [PhoneSafRoot(rootId: "saf_1", displayName: "Downloads", writable: true)],
            selectedSafRootId: "saf_1",
            phoneSafEntries: [
                PhoneSafEntry(name: "Docs", isDir: true),
                PhoneSafEntry(name: "readme.md", isDir: false, size: 420, mime: "text/markdown"),
            ],
            kdePeers: KdeConnectPeersState(
                enabled: true,
                peers: [
                    KdeConnectPeerItem(
                        deviceId: "peer1",
                        name: "ThinkPad",
                        address: "192.168.1.90",
                        state: "requested_by_peer",
                        verificationKey: "0011 2233 4455 6677 8899 aabb ccdd eeff"
                    )
                ]
            )
        )
        let encoder = JSONEncoder()
        let island = RemotePages.islandPage(state)
        let islandBytes = try encoder.encode(island).count
        XCTAssertLessThanOrEqual(island.blocks.count, UILimits.maxBlocks)
        XCTAssertLessThanOrEqual(islandBytes, UILimits.maxTreeBytes)

        let files = RemotePages.phoneFilesPage(state)
        let filesBytes = try encoder.encode(files).count
        XCTAssertLessThanOrEqual(files.blocks.count, UILimits.maxBlocks)
        XCTAssertLessThanOrEqual(filesBytes, UILimits.maxTreeBytes)
    }

    func testSaveDownloadedFileSanitizesNamesAndAvoidsOverwriting() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("s4-dl-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        XCTAssertNil(RemoteToolController.sanitizeDownloadFilename("."))
        XCTAssertNil(RemoteToolController.sanitizeDownloadFilename(".."))
        XCTAssertNil(RemoteToolController.sanitizeDownloadFilename("../../.ssh/authorized_keys"))
        XCTAssertNil(RemoteToolController.sanitizeDownloadFilename("bad\\path.txt"))
        XCTAssertNil(RemoteToolController.sanitizeDownloadFilename("bad\u{0000}name.txt"))
        XCTAssertNil(RemoteToolController.saveDownloadedFile("../escape.txt", data: Data("x".utf8), into: dir))

        let first = try XCTUnwrap(
            RemoteToolController.saveDownloadedFile("report.txt", data: Data("v1".utf8), into: dir)
        )
        XCTAssertEqual(first.lastPathComponent, "report.txt")
        XCTAssertEqual(try Data(contentsOf: first), Data("v1".utf8))

        let second = try XCTUnwrap(
            RemoteToolController.saveDownloadedFile("report.txt", data: Data("v2".utf8), into: dir)
        )
        XCTAssertEqual(second.lastPathComponent, "report (1).txt")
        XCTAssertEqual(try Data(contentsOf: first), Data("v1".utf8))
        XCTAssertEqual(try Data(contentsOf: second), Data("v2".utf8))
    }

    func testSlice4ClientOutboundKdeShareAndActionsAndPairedPeerBlocks() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("s4-kde-out-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }
        let tokURL = tmp.appendingPathComponent("token")
        try "secret-tok".write(to: tokURL, atomically: true, encoding: .utf8)

        let recordedActions = SendableArray<String>()
        let client = ContinuityClient(
            baseURL: URL(string: "http://127.0.0.1:8765")!,
            tokenURL: tokURL,
            headerTransport: { method, url, token, headers, body in
                XCTAssertEqual(token, "secret-tok")
                let path = url.path
                if path == "/v1/kdeconnect/share" && method == "POST" {
                    if headers["X-File-Name"] != nil {
                        XCTAssertEqual(headers["X-Device-Id"], "fedora_1")
                        XCTAssertEqual(headers["X-File-Name"], "report.pdf")
                        XCTAssertEqual(headers["Content-Type"], "application/octet-stream")
                        XCTAssertEqual(body, Data("pdf-bytes".utf8))
                        recordedActions.append("share_file")
                        return .success(.init(status: 200, body: Data(#"{"ok":true,"kind":"file"}"#.utf8)))
                    }
                    let obj = (try? JSONSerialization.jsonObject(with: body ?? Data())) as? [String: Any]
                    XCTAssertEqual(obj?["device_id"] as? String, "fedora_1")
                    XCTAssertEqual(obj?["url"] as? String, "https://vitruviansoftware.dev")
                    recordedActions.append("share_url")
                    return .success(.init(status: 200, body: Data(#"{"ok":true,"kind":"url"}"#.utf8)))
                }
                if path == "/v1/kdeconnect/action" && method == "POST" {
                    let obj = (try? JSONSerialization.jsonObject(with: body ?? Data())) as? [String: Any]
                    let act = obj?["action"] as? String ?? ""
                    recordedActions.append("action:\(act)")
                    return .success(.init(status: 200, body: Data(#"{"ok":true}"#.utf8)))
                }
                XCTFail("unexpected \(method) \(path)")
                return .failure(.requestFailed("unexpected"))
            }
        )
        let s4 = Slice4Client(continuityClient: client)

        _ = try s4.shareUrlToKdePeer(deviceId: "fedora_1", url: "https://vitruviansoftware.dev").get()
        _ = try s4.shareFileToKdePeer(deviceId: "fedora_1", filename: "/tmp/report.pdf", data: Data("pdf-bytes".utf8)).get()
        _ = try s4.sendKdeAction(deviceId: "fedora_1", action: "ping").get()
        _ = try s4.sendKdeAction(deviceId: "fedora_1", action: "ring").get()
        _ = try s4.sendKdeAction(deviceId: "fedora_1", action: "clipboard", params: ["content": "hello"]).get()

        XCTAssertEqual(
            recordedActions.snapshot(),
            ["share_url", "share_file", "action:ping", "action:ring", "action:clipboard"]
        )

        let profile = RemoteProfile.extension(
            dataFolder: tmp.appendingPathComponent("data"),
            toolFolder: tmp.appendingPathComponent("tool")
        )
        var settings = RemoteSettings()
        settings.kdeconnectLanEnabled = true
        let state = RemotePages.State(
            profile: profile,
            role: .activeAlone,
            settings: settings,
            snapshot: StatusSnapshot(
                state: .running(version: "1.30"),
                health: AgentHealth(ok: true, agentVersion: "1.30", paired: true),
                phone: PhoneLink(connected: true, device: .init(model: "Pixel 11 Pro Fold", android: "16"))
            ),
            kdePeers: KdeConnectPeersState(
                enabled: true,
                peers: [
                    KdeConnectPeerItem(
                        deviceId: "fedora_1",
                        name: "Fedora Desktop",
                        type: "desktop",
                        address: "192.168.1.25",
                        state: "paired",
                        trusted: true,
                        batteryPercent: 88,
                        connectivityType: "WiFi"
                    )
                ]
            )
        )
        let island = RemotePages.islandPage(state)
        let ids = Set(island.blocks.compactMap(\.id))
        XCTAssertTrue(ids.contains("\(RemotePages.Block.islandKdePingPrefix)fedora_1"))
        XCTAssertTrue(ids.contains("\(RemotePages.Block.islandKdeRingPrefix)fedora_1"))
        XCTAssertTrue(ids.contains("\(RemotePages.Block.islandKdeShareFilePrefix)fedora_1"))
        XCTAssertTrue(ids.contains("\(RemotePages.Block.islandKdePushClipboardPrefix)fedora_1"))
        XCTAssertTrue(ids.contains("\(RemotePages.Block.islandKdeUnpairPrefix)fedora_1"))
        let encoded = try JSONEncoder().encode(island)
        XCTAssertLessThanOrEqual(island.blocks.count, UILimits.maxBlocks)
        XCTAssertLessThanOrEqual(encoded.count, UILimits.maxTreeBytes)
    }
}

private final class SendableArray<T>: @unchecked Sendable {
    private let lock = NSLock()
    private var items: [T] = []

    func append(_ item: T) {
        lock.lock()
        items.append(item)
        lock.unlock()
    }

    func snapshot() -> [T] {
        lock.lock()
        let copy = items
        lock.unlock()
        return copy
    }
}
