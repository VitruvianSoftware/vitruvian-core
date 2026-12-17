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
import XCTest

/// Pins phone mirroring's parsing and arguments against real tool output
/// (captured from adb 37 and scrcpy 5.1 with a Pixel 11 Pro Fold on 2026-12-16).
final class PhoneMirrorTests: XCTestCase {
    let devices = """
    List of devices attached
    100.64.0.1:34963       device product:yogi model:Pixel_11_Pro_Fold device:yogi transport_id:12371

    """

    func testParsesDevices() {
        XCTAssertEqual(
            PhoneMirrorPlan.parseDevices(devices),
            [AdbDevice(serial: "100.64.0.1:34963", state: "device", model: "Pixel_11_Pro_Fold")]
        )
        XCTAssertEqual(PhoneMirrorPlan.parseDevices("List of devices attached\n\n"), [])
        XCTAssertEqual(
            PhoneMirrorPlan.parseDevices("* daemon started successfully\nList of devices attached\nemulator-5554\toffline\n"),
            [AdbDevice(serial: "emulator-5554", state: "offline", model: nil)]
        )
    }

    func testPicksThePairedPhoneByModel() {
        let fold = AdbDevice(serial: "a", state: "device", model: "Pixel_11_Pro_Fold")
        let watch = AdbDevice(serial: "b", state: "device", model: "Pixel_Watch_4")
        XCTAssertEqual(PhoneMirrorPlan.pick([watch, fold], pairedModel: "Pixel 11 Pro Fold"), .device(fold))
    }

    func testOnlyReadyDevicesCount() {
        let offline = AdbDevice(serial: "a", state: "offline", model: "Pixel_11_Pro_Fold")
        let unauthorized = AdbDevice(serial: "b", state: "unauthorized", model: nil)
        XCTAssertEqual(PhoneMirrorPlan.pick([offline, unauthorized], pairedModel: "Pixel 11 Pro Fold"), .none)
    }

    func testOneUnmatchedDeviceIsUsedButSeveralAreNotGuessed() {
        let tv = AdbDevice(serial: "a", state: "device", model: "BRAVIA_4K")
        let pixel4 = AdbDevice(serial: "b", state: "device", model: "Pixel_4_XL")
        XCTAssertEqual(PhoneMirrorPlan.pick([tv], pairedModel: nil), .device(tv))
        XCTAssertEqual(PhoneMirrorPlan.pick([tv, pixel4], pairedModel: "Pixel 11 Pro Fold"), .ambiguous(["BRAVIA 4K", "Pixel 4 XL"]))
    }

    func testParsesConnectTargets() {
        let out = """
        List of discovered mdns services
        adb-66211FDDJ000XR-DYsKrZ\t_adb-tls-connect._tcp\t192.168.86.40:34963
        adb-66211FDDJ000XR-pair\t_adb-tls-pairing._tcp\t192.168.86.40:41001
        """
        XCTAssertEqual(PhoneMirrorPlan.parseConnectTargets(out), ["192.168.86.40:34963"])
    }

    func testStartsRemotesOwnWindowForThePhone() {
        XCTAssertEqual(
            PhoneMirrorPlan.windowArguments(adb: "/opt/homebrew/bin/adb", serial: "100.64.0.1:34963",
                                            title: "Pixel 11 Pro Fold", package: "dev.vitruvian.remote"),
            ["--adb", "/opt/homebrew/bin/adb", "--serial", "100.64.0.1:34963", "--title", "Pixel 11 Pro Fold",
             "--package", "dev.vitruvian.remote"]
        )
    }

    func testFindsTheWindowBesideTheProgramOrInTheAppBundle() {
        let found = PhoneMirrorPlan.windowCandidates(
            executableDirectory: URL(fileURLWithPath: "/ext/bin"),
            bundleURL: URL(fileURLWithPath: "/Applications/VitruvianRemote.app"),
            env: ["VITRUVIAN_PHONE_MIRROR": "/dev/build/vitruvian-phone-mirror"]
        ).map(\.path)
        XCTAssertEqual(found, [
            "/dev/build/vitruvian-phone-mirror",
            "/ext/bin/vitruvian-phone-mirror",
            "/Applications/VitruvianRemote.app/Contents/Helpers/vitruvian-phone-mirror",
        ])
    }

    func testADevelopmentPhoneAppIsReachedByItsOwnID() {
        XCTAssertEqual(PhoneMirrorPlan.phonePackage(env: [:]), "dev.vitruvian.remote")
        XCTAssertEqual(PhoneMirrorPlan.phonePackage(env: ["VITRUVIAN_REMOTE_PHONE_PACKAGE": "dev.vitruvian.remote.dev"]),
                       "dev.vitruvian.remote.dev")
        XCTAssertEqual(PhoneMirrorPlan.gridComponent(package: "dev.vitruvian.remote"), PhoneMirrorPlan.gridComponent)
        XCTAssertEqual(PhoneMirrorPlan.gridComponent(package: "dev.vitruvian.remote.dev"),
                       "dev.vitruvian.remote.dev/dev.vitruvian.remote.mirror.MirrorHomeActivity")
    }

    func testReadsTheHiddenDisplayID() {
        XCTAssertEqual(PhoneMirrorPlan.displayID(inLog: "[server] INFO: New display: 1080x2342/390 (id=12)"), 12)
        XCTAssertEqual(PhoneMirrorPlan.displayID(inLog: "[server] INFO: New display: 1080x2092/420 (id=9)"), 9)
        XCTAssertNil(PhoneMirrorPlan.displayID(inLog: "INFO: Recording started"))
    }

    func testShowAppsTargetsTheGridOnTheHiddenDisplay() {
        XCTAssertEqual(
            PhoneMirrorPlan.showAppsArguments(serial: "s", displayID: 12),
            ["-s", "s", "shell", "am", "start", "--display", "12", "-n", "dev.vitruvian.remote/.mirror.MirrorHomeActivity"]
        )
        XCTAssertTrue(PhoneMirrorPlan.showAppsSucceeded("Starting: Intent { cmp=dev.vitruvian.remote/.mirror.MirrorHomeActivity }"))
        XCTAssertFalse(PhoneMirrorPlan.showAppsSucceeded("Starting: Intent { cmp=dev.vitruvian.remote/.mirror.MirrorHomeActivity }\nError type 3\nError: Activity class {dev.vitruvian.remote/dev.vitruvian.remote.mirror.MirrorHomeActivity} does not exist."))
    }

    /// The Android activity and the Mac must name the same component.
    func testGridComponentMatchesTheAndroidApp() throws {
        let kotlin = try String(contentsOf: Self.repoFile("apps/mobile/vitruvian-remote/src/main/kotlin/dev/vitruvian/remote/mirror/MirrorHomeActivity.kt"), encoding: .utf8)
        XCTAssertTrue(kotlin.contains("COMPONENT: String = \"\(PhoneMirrorPlan.gridComponent)\""))
    }

    func testParsesThePairingScreen() {
        let p = PhoneMirrorPlan.parsePairing("192.168.86.40:41001 482913")
        XCTAssertEqual(p?.hostPort, "192.168.86.40:41001")
        XCTAssertEqual(p?.code, "482913")
        XCTAssertEqual(PhoneMirrorPlan.parsePairing("482913, 192.168.86.40:41001")?.code, "482913")
        XCTAssertNil(PhoneMirrorPlan.parsePairing("192.168.86.40:41001"))
        XCTAssertNil(PhoneMirrorPlan.parsePairing("48291 192.168.86.40:41001"))
    }

    func testFindsToolsInTheKnownPlaces() {
        let env = ["ANDROID_HOME": "/sdk"]
        XCTAssertEqual(
            PhoneMirrorPlan.candidates(tool: "adb", home: "/Users/x", env: env),
            ["/opt/homebrew/bin/adb", "/usr/local/bin/adb", "/Users/x/.local/bin/adb", "/sdk/platform-tools/adb", "/Users/x/Library/Android/sdk/platform-tools/adb"]
        )
        let found = PhoneMirrorPlan.locate(tool: "adb", home: "/Users/x", env: env) { $0 == "/sdk/platform-tools/adb" }
        XCTAssertEqual(found?.path, "/sdk/platform-tools/adb")
        XCTAssertNil(PhoneMirrorPlan.locate(tool: "adb", home: "/Users/x", env: env) { _ in false })
    }

    /// `adb shell dumpsys activity activities` on the Fold with Settings on
    /// hidden display 16 (trimmed; 2026-12-16).
    let activities = """
    ACTIVITY MANAGER ACTIVITIES (dumpsys activity activities)
    Display #16 (activities from top to bottom):
      * Task{85931d3 #5319 name=Desk type=standard U=0 visible=true visibleRequested=true mode=freeform translucent=true sz=1}
        * Task{6fbe452 #5318 type=standard A=1000:com.android.settings.root U=0 rootTaskId=5319 visible=true mode=freeform sz=1}
          isSleeping=false
          topResumedActivity=ActivityRecord{61997277 u0 com.android.settings/.Settings t5318}
          * Hist  #0: ActivityRecord{61997277 u0 com.android.settings/.Settings t5318}
        Resumed: ActivityRecord{61997277 u0 com.android.settings/.Settings t5318}

    Display #0 (activities from top to bottom):
      * Task{e1a4985 #5277 type=standard A=10347:com.example.chat U=0 visible=true sz=1}
        topResumedActivity=ActivityRecord{97632515 u0 com.example.chat/.MainActivity t5277}
    Display #10 (activities from top to bottom):
    """

    func testReadsWhichAppIsOnTopOfTheHiddenDisplay() {
        XCTAssertEqual(PhoneMirrorPlan.topPackage(onDisplay: 16, inActivities: activities), "com.android.settings")
        XCTAssertEqual(PhoneMirrorPlan.topPackage(onDisplay: 0, inActivities: activities), "com.example.chat")
        XCTAssertNil(PhoneMirrorPlan.topPackage(onDisplay: 10, inActivities: activities), "a display showing nothing")
        XCTAssertNil(PhoneMirrorPlan.topPackage(onDisplay: 1, inActivities: activities), "nor a display that isn't there")
        XCTAssertNil(PhoneMirrorPlan.topPackage(onDisplay: 16, inActivities: ""))
    }

    func testReadsTheLauncherActivity() {
        let found = "priority=0 preferredOrder=0 match=0x108000 specificIndex=-1 isDefault=true\ncom.android.settings/.Settings\n"
        XCTAssertEqual(PhoneMirrorPlan.launcherComponent(fromResolve: found), "com.android.settings/.Settings")
        XCTAssertNil(PhoneMirrorPlan.launcherComponent(fromResolve: "No activity found\n"))
        XCTAssertNil(PhoneMirrorPlan.launcherComponent(fromResolve: ""))
        XCTAssertEqual(
            PhoneMirrorPlan.resolveLauncherArguments(serial: "s", package: "com.x"),
            ["-s", "s", "shell", "cmd", "package", "resolve-activity", "--brief",
             "-a", "android.intent.action.MAIN", "-c", "android.intent.category.LAUNCHER", "com.x"]
        )
        XCTAssertEqual(
            PhoneMirrorPlan.startOnDisplayArguments(serial: "s", displayID: 16, component: "com.x/.Main"),
            ["-s", "s", "shell", "am", "start", "--display", "16", "-n", "com.x/.Main"]
        )
    }

    func testPhoneBannersAreOnByDefaultAndRemembered() throws {
        XCTAssertTrue(RemoteSettings().phoneBanners)
        let old = try JSONDecoder().decode(RemoteSettings.self, from: Data(#"{"tailscale":true}"#.utf8))
        XCTAssertTrue(old.phoneBanners, "settings written before the switch existed keep banners on")
        var off = RemoteSettings()
        off.phoneBanners = false
        let back = try JSONDecoder().decode(RemoteSettings.self, from: JSONEncoder().encode(off))
        XCTAssertFalse(back.phoneBanners)
        XCTAssertTrue(String(decoding: try JSONEncoder().encode(off), as: UTF8.self).contains("\"phone_banners\":false"))
    }

    static func repoFile(_ path: String) -> URL {
        if let srcdir = ProcessInfo.processInfo.environment["TEST_SRCDIR"],
           let ws = ProcessInfo.processInfo.environment["TEST_WORKSPACE"] {
            return URL(fileURLWithPath: srcdir).appendingPathComponent(ws).appendingPathComponent(path)
        }
        var url = URL(fileURLWithPath: #filePath)
        while url.path != "/" && !FileManager.default.fileExists(atPath: url.appendingPathComponent("MODULE.bazel").path) {
            url.deleteLastPathComponent()
        }
        return url.appendingPathComponent(path)
    }
}
