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

private final class RecordedCommsRequests: @unchecked Sendable {
    private let lock = NSLock()
    var items: [(method: String, path: String, query: String, body: [String: Any])] = []

    func append(method: String, path: String, query: String, body: [String: Any]) {
        lock.lock()
        items.append((method, path, query, body))
        lock.unlock()
    }

    func all() -> [(method: String, path: String, query: String, body: [String: Any])] {
        lock.lock()
        defer { lock.unlock() }
        return items
    }
}

final class CommsTests: XCTestCase {
    func testPauseOnCallSettingsAndArgumentsRoundTrip() throws {
        let tmp = FileManager.default.temporaryDirectory
        let profile = RemoteProfile.extension(dataFolder: tmp, toolFolder: tmp, home: tmp)
        var settings = RemoteSettings()
        XCTAssertFalse(settings.pauseOnCall)
        XCTAssertFalse(settings.agentArguments(for: profile, home: tmp).contains("--pause-on-call"))

        settings.pauseOnCall = true
        XCTAssertTrue(settings.agentArguments(for: profile, home: tmp).contains("--pause-on-call"))

        let data = try JSONEncoder().encode(settings)
        let decoded = try JSONDecoder().decode(RemoteSettings.self, from: data)
        XCTAssertTrue(decoded.pauseOnCall)
    }

    func testPhoneLinkDecodesCallStateAndStatusMarkSurfacesActiveCall() throws {
        let json = """
        {
          "connected": true,
          "device": {"model": "Pixel 9 Pro", "android": "16"},
          "tools": ["phone.telephony.action", "sms.threads", "sms.thread", "sms.send", "contacts.list"],
          "call_state": {"state": "ringing", "number": "+15551234567", "name": "Alice"}
        }
        """
        let link = try JSONDecoder().decode(PhoneLink.self, from: Data(json.utf8))
        XCTAssertEqual(link.callState?.isActive, true)
        XCTAssertEqual(link.callState?.displayCaller, "Alice")

        let offhookOnlyNumber = PhoneCallState(state: "offhook", number: "+15559876543", name: "")
        XCTAssertEqual(offhookOnlyNumber.displayCaller, "+15559876543")
    }

    func testIslandCallBannerNotificationsAndSmsComposerEndToEnd() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("remote-comms-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let dataDir = tmp.appendingPathComponent("data", isDirectory: true)
        let toolDir = tmp.appendingPathComponent("tool", isDirectory: true)
        try FileManager.default.createDirectory(at: dataDir.appendingPathComponent("config"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: toolDir.appendingPathComponent("bin"), withIntermediateDirectories: true)
        let profile = RemoteProfile.extension(dataFolder: dataDir, toolFolder: toolDir, home: tmp)
        try Data("test-bearer-token\n".utf8).write(to: profile.tokenURL)

        let recorded = RecordedCommsRequests()
        let continuityClient = ContinuityClient(tokenURL: profile.tokenURL) { method, url, _, body in
            let obj = (body.flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any]) ?? [:]
            recorded.append(method: method, path: url.path, query: url.query ?? "", body: obj)
            switch url.path {
            case "/v1/phone/notifications":
                let payload = """
                {
                  "notifications": [
                    {"key":"notif-1","app":"Signal","package":"org.thoughtcrime.securesms","title":"Bob","text":"Dinner at 7?","when":"19:00","can_reply":true,"ongoing":false}
                  ],
                  "count": 1,
                  "source": "live"
                }
                """
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(payload.utf8)))
            case "/v1/phone/sms/threads":
                let payload = """
                {
                  "threads": [
                    {"thread_id":"42","address":"+15551234567","contact_name":"Alice","snippet":"See you soon","date":"2026-12-08T01:00:00Z","unread_count":1}
                  ]
                }
                """
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(payload.utf8)))
            case "/v1/phone/sms/messages":
                let payload = """
                {
                  "thread_id":"42",
                  "messages": [
                    {"id":"m1","kind":"sms","address":"+15551234567","body":"Are you free?","date":"01:00","direction":"incoming","read":true},
                    {"id":"m2","kind":"sms","address":"+15551234567","body":"Yes!","date":"01:02","direction":"outgoing","read":true}
                  ]
                }
                """
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(payload.utf8)))
            case "/v1/phone/contacts":
                let payload = """
                {
                  "contacts": [
                    {"id":"c1","name":"Alice","numbers":["+15551234567"],"emails":["alice@example.com"]}
                  ]
                }
                """
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(payload.utf8)))
            default:
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data("{\"ok\":true}".utf8)))
            }
        }

        let snapshot = StatusSnapshot(
            state: .running(version: "0.1.67"),
            health: AgentHealth(ok: true, agentVersion: "0.1.67", paired: true),
            phone: PhoneLink(
                connected: true,
                device: .init(model: "Pixel 9", android: "16"),
                tools: ["phone.telephony.action", "notifications.list", "notifications.reply", "notifications.dismiss", "sms.threads", "sms.thread", "sms.send", "contacts.list", "contacts.search"],
                callState: PhoneCallState(state: "ringing", number: "+15551234567", name: "Alice")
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
        let mark = RemotePages.statusMark(for: controller.currentState())
        XCTAssertEqual(mark.state, .attention)
        XCTAssertEqual(mark.text, "Incoming call: Alice")

        // Island call banner actions + notifications refresh/reply/dismiss
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.withoutEscapingSlashes]
        let initialIsland = String(data: try encoder.encode(controller.islandPage()), encoding: .utf8) ?? ""
        XCTAssertTrue(initialIsland.contains(RemotePages.Block.islandCallBanner))
        XCTAssertTrue(initialIsland.contains("Silence Ringer"))

        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandCallMute, kind: .tap))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandCallReplyField, kind: .submit, value: .string("On my way")))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandCallDecline, kind: .tap))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandRefreshNotifications, kind: .tap))

        let notifIsland = String(data: try encoder.encode(controller.islandPage()), encoding: .utf8) ?? ""
        XCTAssertTrue(notifIsland.contains("Signal: Bob"))
        XCTAssertTrue(notifIsland.contains("Dinner at 7?"))

        _ = controller.handleIslandEvent(PanelEvent(block: "\(RemotePages.Block.islandNotifReplyPrefix)0", kind: .submit, value: .string("Got it")))
        _ = controller.handleIslandEvent(PanelEvent(block: "\(RemotePages.Block.islandNotifDismissPrefix)0", kind: .tap))
        _ = controller.handleIslandEvent(PanelEvent(block: RemotePages.Block.islandCallDismiss, kind: .tap))

        // SMS panel flow: refresh threads -> search contacts -> pick contact -> review -> confirm send
        _ = controller.handleSmsEvent(PanelEvent(block: RemotePages.Block.smsRefreshThreads, kind: .tap))
        _ = controller.handleSmsEvent(PanelEvent(block: RemotePages.Block.smsContactQuery, kind: .submit, value: .string("Alice")))
        _ = controller.handleSmsEvent(PanelEvent(block: "\(RemotePages.Block.smsPickContactPrefix)0", kind: .tap))
        _ = controller.handleSmsEvent(PanelEvent(block: RemotePages.Block.smsComposerBody, kind: .change, value: .string("Hello Alice")))
        _ = controller.handleSmsEvent(PanelEvent(block: RemotePages.Block.smsReviewSend, kind: .tap))

        // Confirm step should be rendered and no /v1/phone/sms/send sent before confirmation.
        XCTAssertFalse(recorded.all().contains { $0.path == "/v1/phone/sms/send" })
        let confirmSmsPage = String(data: try encoder.encode(controller.smsPage()), encoding: .utf8) ?? ""
        XCTAssertTrue(confirmSmsPage.contains(RemotePages.Block.smsConfirmSend))
        XCTAssertTrue(confirmSmsPage.contains("Are you free?"))

        _ = controller.handleSmsEvent(PanelEvent(block: RemotePages.Block.smsConfirmSend, kind: .tap))

        // Settings pause-on-call toggle
        _ = controller.handleSettingsEvent(
            PanelEvent(block: RemotePages.Block.pauseOnCallToggle, kind: .toggle, value: .bool(true))
        )
        XCTAssertTrue(controller.settingsStore.load().pauseOnCall)

        let requests = recorded.all()
        XCTAssertTrue(requests.contains { $0.path == "/v1/phone/call-action" && ($0.body["action"] as? String) == "mute_ringer" })
        XCTAssertTrue(requests.contains {
            $0.path == "/v1/phone/call-action" &&
            ($0.body["action"] as? String) == "reply_sms" &&
            ($0.body["text"] as? String) == "On my way"
        })
        XCTAssertTrue(requests.contains { $0.path == "/v1/phone/call-action" && ($0.body["action"] as? String) == "decline" })
        XCTAssertTrue(requests.contains { $0.path == "/v1/phone/call-action" && ($0.body["action"] as? String) == "dismiss" })
        XCTAssertTrue(requests.contains { $0.path == "/v1/phone/notifications" && $0.query.contains("refresh=1") })
        XCTAssertTrue(requests.contains {
            $0.path == "/v1/phone/notifications/action" &&
            ($0.body["action"] as? String) == "reply" &&
            ($0.body["text"] as? String) == "Got it"
        })
        XCTAssertTrue(requests.contains {
            $0.path == "/v1/phone/notifications/action" &&
            ($0.body["action"] as? String) == "dismiss"
        })
        XCTAssertTrue(requests.contains { $0.path == "/v1/phone/sms/threads" })
        XCTAssertTrue(requests.contains { $0.path == "/v1/phone/contacts" && $0.query.contains("q=Alice") })
        XCTAssertTrue(requests.contains { $0.path == "/v1/phone/sms/messages" && $0.query.contains("thread_id=42") })
        XCTAssertTrue(requests.contains {
            $0.path == "/v1/phone/sms/send" &&
            ($0.body["to"] as? String) == "+15551234567" &&
            ($0.body["text"] as? String) == "Hello Alice"
        })
        XCTAssertTrue(requests.contains {
            $0.path == "/v1/pausemusic" &&
            ($0.body["enabled"] as? Bool) == true
        })
    }

    func testBatteryAlertsAndPerAppAutoRulesSettingsFlow() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("remote-rules-alerts-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let dataDir = tmp.appendingPathComponent("data", isDirectory: true)
        let toolDir = tmp.appendingPathComponent("tool", isDirectory: true)
        try FileManager.default.createDirectory(at: dataDir.appendingPathComponent("config"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: toolDir.appendingPathComponent("bin"), withIntermediateDirectories: true)
        let profile = RemoteProfile.extension(dataFolder: dataDir, toolFolder: toolDir, home: tmp)
        try Data("test-bearer-token\n".utf8).write(to: profile.tokenURL)

        let recorded = RecordedCommsRequests()
        let continuityClient = ContinuityClient(tokenURL: profile.tokenURL) { method, url, _, body in
            let obj = (body.flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any]) ?? [:]
            recorded.append(method: method, path: url.path, query: url.query ?? "", body: obj)
            switch url.path {
            case "/v1/alerts/battery":
                if method == "POST" {
                    let enabled = (obj["enabled"] as? Bool) ?? true
                    let threshold = (obj["threshold_percent"] as? Int) ?? 15
                    let payload = #"{"enabled":\#(enabled),"threshold_percent":\#(threshold),"triggered":false}"#
                    return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(payload.utf8)))
                }
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(#"{"enabled":true,"threshold_percent":15,"triggered":false}"#.utf8)))
            case "/v1/rules":
                if method == "POST" {
                    if let del = obj["delete_package"] as? String {
                        let _ = del
                        return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(#"{"call_mute_mac":true,"rules":[]}"#.utf8)))
                    }
                    if let rule = obj["rule"] as? [String: Any],
                       let pkg = rule["package"] as? String
                    {
                        let mirror = (rule["mirror"] as? Bool) ?? true
                        let pause = (rule["pause_mac_media"] as? Bool) ?? false
                        let mute = (rule["mute_mac"] as? Bool) ?? false
                        let payload = #"{"call_mute_mac":true,"rules":[{"package":"\#(pkg)","mirror":\#(mirror),"pause_mac_media":\#(pause),"mute_mac":\#(mute)}]}"#
                        return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(payload.utf8)))
                    }
                    let callMute = (obj["call_mute_mac"] as? Bool) ?? false
                    return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(#"{"call_mute_mac":\#(callMute),"rules":[]}"#.utf8)))
                }
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(#"{"call_mute_mac":false,"rules":[]}"#.utf8)))
            default:
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data("{\"ok\":true}".utf8)))
            }
        }

        let snapshot = StatusSnapshot(
            state: .running(version: "0.1.74"),
            health: AgentHealth(ok: true, agentVersion: "0.1.74", paired: true),
            phone: PhoneLink(connected: true, device: .init(model: "Pixel 9", android: "16")),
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
        controller.offersSections = true

        let initialSettings = String(data: try JSONEncoder().encode(controller.settingsPage()), encoding: .utf8) ?? ""
        XCTAssertTrue(initialSettings.contains("Low battery threshold"))
        XCTAssertTrue(initialSettings.contains("Per-App Auto-Rules"))

        _ = controller.handleSettingsEvent(
            PanelEvent(block: RemotePages.Block.batteryAlertToggle, kind: .toggle, value: .bool(false))
        )
        _ = controller.handleSettingsEvent(
            PanelEvent(block: RemotePages.Block.batteryAlertThresholdField, kind: .change, value: .string("22"))
        )
        _ = controller.handleSettingsEvent(
            PanelEvent(block: RemotePages.Block.saveBatteryAlertThreshold, kind: .tap)
        )
        XCTAssertEqual(controller.batteryAlert.thresholdPercent, 22)

        _ = controller.handleSettingsEvent(
            PanelEvent(block: RemotePages.Block.callMuteMacToggle, kind: .toggle, value: .bool(true))
        )
        _ = controller.handleSettingsEvent(
            PanelEvent(block: RemotePages.Block.rulePackageField, kind: .change, value: .string("com.slack"))
        )
        _ = controller.handleSettingsEvent(
            PanelEvent(block: RemotePages.Block.ruleMirrorToggle, kind: .toggle, value: .bool(true))
        )
        _ = controller.handleSettingsEvent(
            PanelEvent(block: RemotePages.Block.rulePauseMediaToggle, kind: .toggle, value: .bool(true))
        )
        _ = controller.handleSettingsEvent(
            PanelEvent(block: RemotePages.Block.ruleMuteMacToggle, kind: .toggle, value: .bool(true))
        )
        _ = controller.handleSettingsEvent(
            PanelEvent(block: RemotePages.Block.saveAppRule, kind: .tap)
        )
        XCTAssertEqual(controller.appRules.rules.first?.package, "com.slack")
        XCTAssertEqual(controller.appRules.rules.first?.pauseMacMedia, true)
        XCTAssertEqual(controller.appRules.rules.first?.muteMac, true)

        _ = controller.handleSettingsEvent(
            PanelEvent(block: "\(RemotePages.Block.deleteRulePrefix)com.slack", kind: .tap)
        )
        XCTAssertTrue(controller.appRules.rules.isEmpty)
    }

    func testMmsInlineImageRenderingAndGroupMediaComposer() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("remote-mms-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let dataDir = tmp.appendingPathComponent("data", isDirectory: true)
        let toolDir = tmp.appendingPathComponent("tool", isDirectory: true)
        try FileManager.default.createDirectory(at: dataDir.appendingPathComponent("config"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: toolDir.appendingPathComponent("bin"), withIntermediateDirectories: true)
        let profile = RemoteProfile.extension(dataFolder: dataDir, toolFolder: toolDir, home: tmp)
        try Data("test-bearer-token\n".utf8).write(to: profile.tokenURL)

        let pngB64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
        let imgFile = tmp.appendingPathComponent("photo.png")
        try XCTUnwrap(Data(base64Encoded: pngB64)).write(to: imgFile)

        let recorded = RecordedCommsRequests()
        let continuityClient = ContinuityClient(tokenURL: profile.tokenURL) { method, url, _, body in
            let obj = (body.flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any]) ?? [:]
            recorded.append(method: method, path: url.path, query: url.query ?? "", body: obj)
            switch url.path {
            case "/v1/phone/sms/threads":
                let payload = """
                {
                  "threads": [
                    {"thread_id":"99","address":"+15551112222","addresses":["+15551112222","+15553334444"],"contact_name":"","snippet":"Photo","date":"2026-12-08T02:00:00Z","unread_count":0}
                  ]
                }
                """
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(payload.utf8)))
            case "/v1/phone/sms/messages":
                let payload = """
                {
                  "thread_id":"99",
                  "messages": [
                    {"id":"mms-1","kind":"mms","address":"+15551112222","addresses":["+15551112222","+15553334444"],"body":"Check this out","date":"02:00","direction":"incoming","read":true,"mms_parts":[{"part_id":"501","mime":"image/png","size":67}]}
                  ]
                }
                """
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(payload.utf8)))
            case "/v1/phone/sms/attachment":
                let payload = """
                {"part_id":"501","mime":"image/png","bytes":67,"base64":"\(pngB64)"}
                """
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data(payload.utf8)))
            default:
                return .success(ContinuityClient.HTTPResponse(status: 200, body: Data("{\"ok\":true}".utf8)))
            }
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
            pickShareFile: { imgFile },
            pollSnapshot: { snapshot },
            resolveTailscaleAddress: { "100.64.0.12" },
            checkStandaloneInstalled: { false }
        )
        defer { controller.stop() }
        _ = controller.reconcileProcessAndPoll()

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.withoutEscapingSlashes]

        // Load threads and select group MMS thread -> fetches attachment 501 and renders inline image.
        _ = controller.handleSmsEvent(PanelEvent(block: RemotePages.Block.smsRefreshThreads, kind: .tap))
        _ = controller.handleSmsEvent(PanelEvent(block: "\(RemotePages.Block.smsSelectThreadPrefix)0", kind: .tap))

        let threadTree = String(data: try encoder.encode(controller.smsPage()), encoding: .utf8) ?? ""
        XCTAssertTrue(threadTree.contains("Group MMS: 2 recipients"))
        XCTAssertTrue(threadTree.contains("data:image/png;base64,\(pngB64)"))

        // Attach image in composer -> review -> confirm sends addresses + media_base64 + media_mime.
        _ = controller.handleSmsEvent(PanelEvent(block: RemotePages.Block.smsAttachImage, kind: .tap))
        XCTAssertEqual(controller.smsAttachmentDraft?.filename, "photo.png")
        _ = controller.handleSmsEvent(PanelEvent(block: RemotePages.Block.smsComposerBody, kind: .change, value: .string("Group reply")))
        _ = controller.handleSmsEvent(PanelEvent(block: RemotePages.Block.smsReviewSend, kind: .tap))
        _ = controller.handleSmsEvent(PanelEvent(block: RemotePages.Block.smsConfirmSend, kind: .tap))

        let sendReq = try XCTUnwrap(recorded.all().first { $0.path == "/v1/phone/sms/send" })
        XCTAssertEqual(sendReq.body["to"] as? String, "+15551112222")
        XCTAssertEqual(sendReq.body["addresses"] as? [String], ["+15551112222", "+15553334444"])
        XCTAssertEqual(sendReq.body["media_mime"] as? String, "image/png")
        XCTAssertEqual(sendReq.body["media_base64"] as? String, pngB64)
        XCTAssertNil(controller.smsAttachmentDraft)
    }
}
