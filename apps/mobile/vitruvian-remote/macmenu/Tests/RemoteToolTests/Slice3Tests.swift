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

private final class RecordedSlice3Requests: @unchecked Sendable {
    private let lock = NSLock()
    var items: [(method: String, path: String, body: [String: Any])] = []

    func append(method: String, path: String, body: [String: Any]) {
        lock.lock()
        items.append((method, path, body))
        lock.unlock()
    }

    func all() -> [(method: String, path: String, body: [String: Any])] {
        lock.lock()
        defer { lock.unlock() }
        return items
    }
}

final class Slice3Tests: XCTestCase {
    func testPresenterOverlayModelCoordinatesAndInactivityTimeout() {
        var model = PresenterOverlayModel(inactivityTimeout: 2.0)
        let t0 = Date(timeIntervalSince1970: 1_700_000_000)

        let moveData = Data("{\"action\":\"pointer_move\",\"x\":1.5,\"y\":-0.2}".utf8)
        let act = model.apply(eventJSON: moveData, now: t0)
        XCTAssertEqual(act, .show(x: 1.0, y: 0.0))
        XCTAssertTrue(model.visible)

        // Normalized (x=0.25, y=0.25) -> AppKit bottom-left Y = 0.75 * height.
        let move2 = Data("{\"action\":\"pointer_move\",\"x\":0.25,\"y\":0.25}".utf8)
        _ = model.apply(eventJSON: move2, now: t0)
        let pt = model.screenPoint(in: CGRect(x: 0, y: 0, width: 1000, height: 800))
        XCTAssertEqual(pt.x, 250, accuracy: 0.001)
        XCTAssertEqual(pt.y, 600, accuracy: 0.001)

        // Before 2.0s: stays visible; at 2.0s: fades out.
        XCTAssertFalse(model.expireIfInactive(now: t0.addingTimeInterval(1.5)))
        XCTAssertTrue(model.visible)
        XCTAssertTrue(model.expireIfInactive(now: t0.addingTimeInterval(2.0)))
        XCTAssertFalse(model.visible)

        _ = model.apply(eventJSON: move2, now: t0)
        XCTAssertEqual(model.apply(eventJSON: Data("{\"action\":\"pointer_hide\"}".utf8)), .hide)
        XCTAssertFalse(model.visible)
    }

    func testPhoneLinkDecodesPerDeviceTelemetry() throws {
        let json = """
        {
          "connected": true,
          "devices": [
            {
              "id": "fold-1",
              "name": "Pixel Fold",
              "model": "Pixel Fold",
              "android": "16",
              "connected": true,
              "tools": ["phone.media.state", "phone.volume.get", "phone.lock"],
              "capabilities": [],
              "hub_active": false,
              "battery": {"percent": 82, "charging": true},
              "connectivity": {"type": "wifi", "name": "Studio", "signal_level": 4, "metered": false},
              "call_state": {"state": "idle"}
            }
          ]
        }
        """
        let link = try JSONDecoder().decode(PhoneLink.self, from: Data(json.utf8))
        XCTAssertEqual(link.devices?.first?.battery?.percent, 82)
        XCTAssertEqual(link.devices?.first?.battery?.charging, true)
        XCTAssertEqual(link.devices?.first?.connectivity?.type, "wifi")
        XCTAssertEqual(link.devices?.first?.callState?.state, "idle")
    }

    func testIslandPhoneMediaVolumeKeepAwakeAndLockActions() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("remote-slice3-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let dataDir = tmp.appendingPathComponent("data", isDirectory: true)
        let toolDir = tmp.appendingPathComponent("tool", isDirectory: true)
        try FileManager.default.createDirectory(at: dataDir.appendingPathComponent("config"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: toolDir.appendingPathComponent("bin"), withIntermediateDirectories: true)
        let profile = RemoteProfile.extension(dataFolder: dataDir, toolFolder: toolDir, home: tmp)
        try Data("test-bearer-token\n".utf8).write(to: profile.tokenURL)

        let recorded = RecordedSlice3Requests()
        let continuityClient = ContinuityClient(tokenURL: profile.tokenURL) { method, url, _, body in
            let obj = (body.flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any]) ?? [:]
            recorded.append(method: method, path: url.path, body: obj)
            switch url.path {
            case "/v1/phone/media":
                let payload = """
                {
                  "available": true,
                  "reason": "",
                  "active_session_id": "s1",
                  "sessions": [
                    {"session_id":"s1","package":"com.spotify.music","app":"Spotify","playing":true,"title":"Strobe","artist":"deadmau5","album":"For Lack of a Better Name","duration_ms":637000,"position_ms":12000,"can_seek":true,"artwork_base64":"AAAA","artwork_mime":"image/jpeg"}
                  ]
                }
                """
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(payload.utf8)))
            case "/v1/phone/volume":
                let payload = """
                {
                  "streams": [
                    {"stream":"music","label":"Media","percent":60,"raw":9,"max":15,"muted":false},
                    {"stream":"ring","label":"Ring","percent":80,"raw":4,"max":5,"muted":false}
                  ]
                }
                """
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(payload.utf8)))
            case "/v1/inhibit":
                let enabled = (obj["enabled"] as? Bool) ?? false
                let payload = enabled
                    ? "{\"active\":true,\"reasons\":[\"Vitruvian Atrium\"],\"expires_at\":\"2026-12-08T10:00:00Z\"}"
                    : "{\"active\":false,\"reasons\":[],\"expires_at\":null}"
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(payload.utf8)))
            default:
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data("{\"ok\":true}".utf8)))
            }
        }

        let snapshot = StatusSnapshot(
            state: .running(version: "0.1.70"),
            health: AgentHealth(ok: true, agentVersion: "0.1.70", paired: true),
            phone: PhoneLink(
                connected: true,
                device: .init(model: "Pixel Fold", android: "16"),
                tools: ["phone.media.state", "phone.media.control", "phone.volume.get", "phone.volume.set", "phone.lock"]
            ),
            tailnetReachable: true
        )

        let controller = RemoteToolController(
            profile: profile,
            home: tmp,
            supervisor: AgentSupervisor(profile: profile, home: tmp, allowChildSpawn: false),
            continuityClient: continuityClient,
            pollSnapshot: { snapshot },
            resolveTailscaleAddress: { "100.64.0.12" },
            checkStandaloneInstalled: { false }
        )
        defer { controller.stop() }

        _ = controller.reconcileProcessAndPoll()
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandRefreshPhoneMedia, kind: .tap))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandRefreshPhoneVolume, kind: .tap))

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.withoutEscapingSlashes]
        let islandJSON = String(data: try encoder.encode(controller.islandPage()), encoding: .utf8) ?? ""
        XCTAssertTrue(islandJSON.contains("Strobe"))
        XCTAssertTrue(islandJSON.contains("deadmau5"))
        XCTAssertTrue(islandJSON.contains("data:image/jpeg;base64,AAAA"))
        XCTAssertTrue(islandJSON.contains("Lock Phone"))
        XCTAssertTrue(islandJSON.contains("Keep Mac awake"))

        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandPhoneMediaPlayPause, kind: .tap))
        _ = controller.handleIslandEvent(PanelEvent(block: "\(RemotePages.Block.islandPhoneVolUpPrefix)music", kind: .tap))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandLockPhone, kind: .tap))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandToggleKeepAwake, kind: .toggle, value: .bool(true)))

        let paths = recorded.all().map(\.path)
        XCTAssertTrue(paths.contains("/v1/phone/media"))
        XCTAssertTrue(paths.contains("/v1/phone/volume"))
        XCTAssertTrue(paths.contains("/v1/phone/lock"))
        XCTAssertTrue(paths.contains("/v1/inhibit"))
        XCTAssertEqual(controller.lastSnapshot.inhibit?.active, true)
    }
}
