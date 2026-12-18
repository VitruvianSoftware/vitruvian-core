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

import CryptoKit
import Foundation
import MacTestSupport
import MirrorKit
import XCTest

/// Pins the phone mirror's wire formats byte for byte. The control-message
/// vectors are scrcpy 5.1's own (app/tests/test_control_msg_serialize.c), so
/// a drift from the server's reader shows here, not as a dead window.
final class ScrcpyWireTests: XCTestCase {
    func bytes(_ m: ControlMessage) -> [UInt8] { [UInt8](m.encoded()) }

    func testInjectKeycodeMatchesScrcpy() {
        XCTAssertEqual(bytes(.injectKeycode(action: Android.keyUp, keycode: 66, repeatCount: 5, metaState: 0x41)), [
            0x00, 0x01, 0x00, 0x00, 0x00, 0x42, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x41,
        ])
    }

    func testInjectTouchMatchesScrcpy() {
        let m = ControlMessage.injectTouch(action: Android.motionDown, pointerID: 0x1234_5678_8765_4321,
                                           point: VideoPoint(x: 100, y: 200, width: 1080, height: 1920),
                                           pressure: 1, actionButton: Android.buttonPrimary, buttons: Android.buttonPrimary)
        XCTAssertEqual(bytes(m), [
            0x02, 0x00,
            0x12, 0x34, 0x56, 0x78, 0x87, 0x65, 0x43, 0x21,
            0x00, 0x00, 0x00, 0x64, 0x00, 0x00, 0x00, 0xC8,
            0x04, 0x38, 0x07, 0x80,
            0xFF, 0xFF,
            0x00, 0x00, 0x00, 0x01,
            0x00, 0x00, 0x00, 0x01,
        ])
    }

    func testTheMouseIsPointerMinusOne() {
        let m = ControlMessage.injectTouch(action: Android.motionUp, pointerID: Android.pointerMouse,
                                           point: VideoPoint(x: 0, y: 0, width: 1, height: 1),
                                           pressure: 0, actionButton: 0, buttons: 0)
        XCTAssertEqual(Array(bytes(m)[2..<10]), [UInt8](repeating: 0xFF, count: 8))
        XCTAssertEqual(Array(bytes(m)[22..<24]), [0, 0], "pressure 0")
    }

    func testInjectScrollMatchesScrcpy() {
        let m = ControlMessage.injectScroll(point: VideoPoint(x: 260, y: 1026, width: 1080, height: 1920),
                                            horizontal: 16, vertical: -16, buttons: 1)
        XCTAssertEqual(bytes(m), [
            0x03,
            0x00, 0x00, 0x01, 0x04, 0x00, 0x00, 0x04, 0x02,
            0x04, 0x38, 0x07, 0x80,
            0x7F, 0xFF,
            0x80, 0x00,
            0x00, 0x00, 0x00, 0x01,
        ])
    }

    func testSetClipboardMatchesScrcpy() {
        XCTAssertEqual(bytes(.setClipboard(sequence: 0x0102_0304_0506_0708, paste: true, text: "hello, world!")),
                       [0x09, 1, 2, 3, 4, 5, 6, 7, 8, 1, 0, 0, 0, 0x0D] + Array("hello, world!".utf8))
    }

    func testTextIsCutAtScrcpysLimitWithoutSplittingACharacter() {
        XCTAssertEqual(bytes(.injectText("hello")), [0x01, 0, 0, 0, 5] + Array("hello".utf8))
        // 299 ASCII bytes then a 2-byte "é": 301 bytes, over the 300 limit,
        // and the cut must not leave half of the "é".
        let text = String(repeating: "a", count: 299) + "é"
        let encoded = bytes(.injectText(text))
        XCTAssertEqual(Array(encoded[1..<5]), [0, 0, 0x01, 0x2B], "299 bytes")
        XCTAssertEqual(encoded.count, 1 + 4 + 299)
    }

    func testSmallMessages() {
        XCTAssertEqual(bytes(.backOrScreenOn(action: Android.keyDown)), [0x04, 0x00])
        XCTAssertEqual(bytes(.getClipboard(copyKey: 1)), [0x08, 0x01])
        XCTAssertEqual(bytes(.resetVideo), [0x11])
        XCTAssertEqual(bytes(.startApp("firefox")), [0x10, 0x07] + Array("firefox".utf8))
        XCTAssertEqual(bytes(.scanFile("/sdcard/Download/a.jpg")), [0x16, 0, 0, 0, 22] + Array("/sdcard/Download/a.jpg".utf8))
    }

    func testReadsDeviceMessagesWhateverTheSplit() throws {
        var parser = DeviceMessageParser()
        let clip: [UInt8] = [0x00, 0, 0, 0, 5] + Array("hello".utf8)
        let ack: [UInt8] = [0x01, 1, 2, 3, 4, 5, 6, 7, 8]
        let all = clip + ack
        var got: [DeviceMessage] = []
        for byte in all { got += try parser.feed(Data([byte])) }
        XCTAssertEqual(got, [.clipboard("hello"), .ackClipboard(sequence: 0x0102_0304_0506_0708)])
        XCTAssertEqual(try parser.feed(Data([0x02, 0x00, 0x07, 0x00, 0x02, 0xAB, 0xCD])), [.uhidOutput(id: 7, data: Data([0xAB, 0xCD]))])
        var unknown = DeviceMessageParser()
        XCTAssertThrowsError(try unknown.feed(Data([0x09])))
    }

    func testReadsPacketHeaders() {
        // A session packet: the flag bit, then 1080×2424.
        XCTAssertEqual(PacketHeader.parse(Data([0x80, 0, 0, 0, 0, 0, 0x04, 0x38, 0, 0, 0x09, 0x78])),
                       .session(width: 1080, height: 2424, clientResized: false))
        XCTAssertEqual(PacketHeader.parse(Data([0x80, 0, 0, 1, 0, 0, 0x04, 0x38, 0, 0, 0x09, 0x78])),
                       .session(width: 1080, height: 2424, clientResized: true))
        // A config packet of 30 bytes.
        XCTAssertEqual(PacketHeader.parse(Data([0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 30])), .media(pts: nil, keyFrame: false, size: 30))
        // A key frame at pts 0x1234.
        XCTAssertEqual(PacketHeader.parse(Data([0x20, 0, 0, 0, 0, 0, 0x12, 0x34, 0, 0, 0x01, 0x00])),
                       .media(pts: 0x1234, keyFrame: true, size: 256))
        XCTAssertEqual(PacketHeader.parse(Data([0, 0, 0, 0, 0, 0, 0x12, 0x35, 0, 0, 0, 9])), .media(pts: 0x1235, keyFrame: false, size: 9))
        XCTAssertNil(PacketHeader.parse(Data([0, 0, 0])))
    }

    func testStreamStarts() {
        XCTAssertEqual(StreamStart.parse(MirrorCodec.h264), .codec(MirrorCodec.h264))
        XCTAssertEqual(StreamStart.parse(0), .disabled)
        XCTAssertEqual(StreamStart.parse(1), .configurationError)
        XCTAssertEqual(DeviceMeta.name(Data("Pixel 11 Pro Fold".utf8) + Data(count: 47)), "Pixel 11 Pro Fold")
    }

    /// A fake server's video stream, end to end through the reader the window uses.
    func testReadsAVideoStreamAsTheServerWritesIt() {
        var stream = Data()
        stream += Data([0x68, 0x32, 0x36, 0x34]) // "h264"
        stream += Data([0x80, 0, 0, 0, 0, 0, 0x04, 0x38, 0, 0, 0x09, 0x78]) // session 1080×2424
        let config = Data([0, 0, 0, 1, 0x67, 0x42, 0, 0, 0, 1, 0x68, 0xCE])
        stream += Data([0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, UInt8(config.count)]) + config
        let frame = Data([0, 0, 0, 1, 0x65, 0x88, 0x84])
        stream += Data([0x20, 0, 0, 0, 0, 0, 0, 0x10, 0, 0, 0, UInt8(frame.count)]) + frame
        var offset = 0
        let reader = MediaStreamReader { n in
            guard offset + n <= stream.count else { return nil }
            defer { offset += n }
            return stream.subdata(in: offset..<(offset + n))
        }
        XCTAssertEqual(reader.start(), .codec(MirrorCodec.h264))
        XCTAssertEqual(reader.next(), .session(width: 1080, height: 2424))
        XCTAssertEqual(reader.next(), .config(config))
        XCTAssertEqual(reader.next(), .packet(frame, keyFrame: true))
        XCTAssertNil(reader.next(), "the end of the stream")
    }
}

final class MirrorServerTests: XCTestCase {
    func testDefaultsToMirroringTheActualPhoneScreen() {
        XCTAssertEqual(MirrorServer.startArguments(serial: "100.64.0.1:34963", scid: 0x1A2B), [
            "-s", "100.64.0.1:34963", "shell",
            "CLASSPATH=/data/local/tmp/vitruvian-scrcpy-server.jar", "app_process", "/",
            "com.genymobile.scrcpy.Server", "5.1",
            "scid=00001a2b", "log_level=info", "tunnel_forward=true",
            "video_codec=h264", "audio_codec=opus",
        ])
    }

    /// The options that keep the phone locked while it mirrors
    /// (docs/phone-mirror.md); the same as scrcpy's flags before.
    func testStartsTheServerSoThePhoneStaysLocked() {
        XCTAssertEqual(MirrorServer.startArguments(serial: "100.64.0.1:34963", scid: 0x1A2B, mode: .hiddenScreen), [
            "-s", "100.64.0.1:34963", "shell",
            "CLASSPATH=/data/local/tmp/vitruvian-scrcpy-server.jar", "app_process", "/",
            "com.genymobile.scrcpy.Server", "5.1",
            "scid=00001a2b", "log_level=info", "tunnel_forward=true",
            "video_codec=h264", "audio_codec=opus",
            "new_display=", "vd_system_decorations=false", "power_on=false", "vd_destroy_content=false",
            "keep_active=true",
        ])
        XCTAssertEqual(MirrorServer.socketName(scid: 0x1A2B), "scrcpy_00001a2b")
        XCTAssertLessThan(MirrorServer.randomSCID(), 0x8000_0000)
        XCTAssertEqual(MirrorServer.forwardArguments(serial: "s", socket: "scrcpy_00001a2b"),
                       ["-s", "s", "forward", "tcp:0", "localabstract:scrcpy_00001a2b"])
        XCTAssertEqual(MirrorServer.parseForwardPort("37123\n"), 37123)
        XCTAssertNil(MirrorServer.parseForwardPort("error: device offline\n"))
    }

    /// The jar the build ships is the one this client was written against:
    /// bumping MODULE.bazel's pin without the client fails here.
    func testTheShippedServerIsTheVersionTheClientSpeaks() throws {
        let jar = try XCTUnwrap(Self.runfile(named: "scrcpy-server"), "the scrcpy_server jar is not in the test's data")
        let digest = SHA256.hash(data: try Data(contentsOf: jar)).map { String(format: "%02x", $0) }.joined()
        XCTAssertEqual(digest, MirrorServer.jarSHA256)
    }

    func testFindsTheJarBesideTheWindow() {
        XCTAssertEqual(MirrorServer.jarCandidates(executableDirectory: URL(fileURLWithPath: "/ext/bin")).map(\.path), [
            "/ext/bin/scrcpy-server", "/ext/share/scrcpy-server", "/ext/Resources/scrcpy-server",
        ])
    }

    static func runfile(named name: String) -> URL? {
        guard let root = ProcessInfo.processInfo.environment["TEST_SRCDIR"] else { return nil }
        let walker = FileManager.default.enumerator(at: URL(fileURLWithPath: root), includingPropertiesForKeys: nil)
        while let url = walker?.nextObject() as? URL {
            if url.lastPathComponent == name { return url.resolvingSymlinksInPath() }
        }
        return nil
    }
}

final class MirrorWindowPreferencesTests: XCTestCase {
    func testDefaultsAndPersistenceRoundTrip() throws {
        let suite = "dev.vitruvian.remote.mirror.tests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(ScratchDefaults.suite(named: suite))
        defer { defaults.removePersistentDomain(forName: suite) }

        XCTAssertFalse(MirrorWindowPreferences.loadPinned(defaults: defaults))
        XCTAssertEqual(MirrorWindowPreferences.loadDisplayMode(defaults: defaults), .phoneScreen)

        MirrorWindowPreferences.savePinned(true, defaults: defaults)
        MirrorWindowPreferences.saveDisplayMode(.hiddenScreen, defaults: defaults)
        XCTAssertTrue(MirrorWindowPreferences.loadPinned(defaults: defaults))
        XCTAssertEqual(MirrorWindowPreferences.loadDisplayMode(defaults: defaults), .hiddenScreen)
    }

    func testDisplayModeResolutionPrecedenceAndParsing() throws {
        let suite = "dev.vitruvian.remote.mirror.tests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(ScratchDefaults.suite(named: suite))
        defer { defaults.removePersistentDomain(forName: suite) }

        XCTAssertEqual(MirrorDisplayMode.parse("hidden"), .hiddenScreen)
        XCTAssertEqual(MirrorDisplayMode.parse("HIDDEN_SCREEN"), .hiddenScreen)
        XCTAssertEqual(MirrorDisplayMode.parse("virtual"), .hiddenScreen)
        XCTAssertEqual(MirrorDisplayMode.parse("phone_screen"), .phoneScreen)
        XCTAssertEqual(MirrorDisplayMode.parse("unknown"), .phoneScreen)
        XCTAssertEqual(MirrorDisplayMode.parse(nil), .phoneScreen)

        XCTAssertEqual(
            MirrorWindowPreferences.resolveDisplayMode(argument: nil, env: [:], defaults: defaults),
            .phoneScreen
        )
        MirrorWindowPreferences.saveDisplayMode(.hiddenScreen, defaults: defaults)
        XCTAssertEqual(
            MirrorWindowPreferences.resolveDisplayMode(argument: nil, env: [:], defaults: defaults),
            .hiddenScreen
        )
        XCTAssertEqual(
            MirrorWindowPreferences.resolveDisplayMode(argument: nil, env: ["VITRUVIAN_MIRROR_MODE": "phone_screen"], defaults: defaults),
            .phoneScreen
        )
        XCTAssertEqual(
            MirrorWindowPreferences.resolveDisplayMode(argument: "hidden_screen", env: ["VITRUVIAN_MIRROR_MODE": "phone_screen"], defaults: defaults),
            .hiddenScreen
        )
    }
}

final class AnnexBTests: XCTestCase {
    let config = Data([0, 0, 0, 1, 0x67, 0x42, 0xC0, 0x1F, 0, 0, 0, 1, 0x68, 0xCE, 0x3C, 0x80])

    func testSplitsOnBothStartCodes() {
        let data = Data([0, 0, 0, 1, 0x67, 0xAA, 0, 0, 1, 0x68, 0xBB, 0, 0, 0, 1, 0x65, 0xCC, 0xDD])
        XCTAssertEqual(AnnexB.units(data), [Data([0x67, 0xAA]), Data([0x68, 0xBB]), Data([0x65, 0xCC, 0xDD])])
    }

    func testFindsTheParameterSets() {
        let sets = AnnexB.parameterSets(config)
        XCTAssertEqual(sets.sps, [Data([0x67, 0x42, 0xC0, 0x1F])])
        XCTAssertEqual(sets.pps, [Data([0x68, 0xCE, 0x3C, 0x80])])
    }

    func testFramesBecomeLengthPrefixed() {
        let frame = Data([0, 0, 0, 1, 0x06, 0x05, 0, 0, 0, 1, 0x65, 0x88, 0x84, 0x00])
        XCTAssertEqual(AnnexB.avcc(frame), Data([0, 0, 0, 2, 0x06, 0x05, 0, 0, 0, 4, 0x65, 0x88, 0x84, 0x00]))
        XCTAssertEqual(AnnexB.avcc(config), Data(), "parameter sets travel in the format description")
    }
}

final class MirrorInputTests: XCTestCase {
    func testThePictureIsFittedAndCentred() {
        let g = MirrorGeometry(viewSize: CGSize(width: 600, height: 1000), videoWidth: 1080, videoHeight: 2160)
        XCTAssertEqual(g.contentRect, CGRect(x: 50, y: 0, width: 500, height: 1000))
    }

    func testAPointOnTheMacIsAPixelOnThePhone() {
        let g = MirrorGeometry(viewSize: CGSize(width: 540, height: 1080), videoWidth: 1080, videoHeight: 2160)
        // AppKit's origin is bottom left; the phone's top left.
        XCTAssertEqual(g.videoPoint(CGPoint(x: 0, y: 1080)), VideoPoint(x: 0, y: 0, width: 1080, height: 2160))
        XCTAssertEqual(g.videoPoint(CGPoint(x: 270, y: 540)), VideoPoint(x: 540, y: 1080, width: 1080, height: 2160))
        XCTAssertEqual(g.videoPoint(CGPoint(x: 540, y: 0)), VideoPoint(x: 1079, y: 2159, width: 1080, height: 2160))
        // Off the window: clamped to the edge, as a drag running off it is.
        XCTAssertEqual(g.videoPoint(CGPoint(x: 900, y: 540)), VideoPoint(x: 1079, y: 1080, width: 1080, height: 2160))
        XCTAssertFalse(g.contains(CGPoint(x: 900, y: 540)))
        XCTAssertTrue(g.contains(CGPoint(x: 10, y: 10)))
    }

    func testTheHandoffDropsOnTheNearestEdgeStrip() {
        let g = MirrorGeometry(viewSize: CGSize(width: 540, height: 1080), videoWidth: 1080, videoHeight: 2160)
        let p = { (x: Int32, y: Int32) in VideoPoint(x: x, y: y, width: 1080, height: 2160) }
        XCTAssertEqual(g.edgePoint(nearest: p(1079, 900), inset: 4), p(1075, 900), "right")
        XCTAssertEqual(g.edgePoint(nearest: p(0, 900), inset: 4), p(4, 900), "left")
        XCTAssertEqual(g.edgePoint(nearest: p(500, 2), inset: 4), p(500, 4), "top")
        XCTAssertEqual(g.edgePoint(nearest: p(500, 2159), inset: 4), p(500, 2155), "bottom")
    }

    func testWindowSizeKeepsTheShape() {
        XCTAssertEqual(MirrorGeometry.windowSize(videoWidth: 1080, videoHeight: 2424, maxWidth: 1000, maxHeight: 800),
                       CGSize(width: 356, height: 800))
    }

    func testScrolling() {
        let wheel = ScrollMapping.axes(deltaX: 0, deltaY: 1, precise: false)
        XCTAssertEqual(wheel.vertical, 1)
        let pad = ScrollMapping.axes(deltaX: 40, deltaY: -20, precise: true)
        XCTAssertEqual(pad.horizontal, -2)
        XCTAssertEqual(pad.vertical, -1)
        XCTAssertEqual(ScrollMapping.axes(deltaX: 0, deltaY: 10_000, precise: true).vertical, 16, "clamped to scrcpy's range")
    }

    func testKeysReachThePhone() {
        XCTAssertEqual(KeyMapping.route(keyCode: 0x00, modifiers: [], characters: "a"), .text("a"))
        XCTAssertEqual(KeyMapping.route(keyCode: 0x00, modifiers: [.shift], characters: "A"), .text("A"))
        XCTAssertEqual(KeyMapping.route(keyCode: 0x0E, modifiers: [.option], characters: "é"), .text("é"))
        XCTAssertEqual(KeyMapping.route(keyCode: 0x0E, modifiers: [.option], characters: ""), .none, "a dead key waits for its letter")
        XCTAssertEqual(KeyMapping.route(keyCode: 0x24, modifiers: [], characters: "\r"), .keycode(66, metaState: 0))
        XCTAssertEqual(KeyMapping.route(keyCode: 0x33, modifiers: [], characters: "\u{7F}"), .keycode(67, metaState: 0))
        XCTAssertEqual(KeyMapping.route(keyCode: 0x7B, modifiers: [.shift], characters: "\u{F702}"), .keycode(21, metaState: Android.metaShift))
        // ⌘ is the phone's Ctrl: ⌘A selects all, ⌘Z undoes.
        XCTAssertEqual(KeyMapping.route(keyCode: 0x00, modifiers: [.command], characters: "a"), .keycode(29, metaState: Android.metaCtrl))
        XCTAssertEqual(KeyMapping.route(keyCode: 0x06, modifiers: [.command, .shift], characters: "z"),
                       .keycode(54, metaState: Android.metaCtrl | Android.metaShift))
        XCTAssertEqual(KeyMapping.route(keyCode: 0x1D, modifiers: [.control], characters: "0"), .keycode(7, metaState: Android.metaCtrl))
    }

    func testEveryLetterAndDigitHasItsKeycode() {
        let letters = Set((29...54).map(Int32.init))
        let digits = Set((7...16).map(Int32.init))
        let mapped = Set(KeyMapping.androidKeycode.values)
        XCTAssertTrue(letters.isSubset(of: mapped))
        XCTAssertTrue(digits.isSubset(of: mapped))
    }
}

final class DragOutTests: XCTestCase {
    let g = MirrorGeometry(viewSize: CGSize(width: 540, height: 1080), videoWidth: 1080, videoHeight: 2160)
    func p(_ x: Int32, _ y: Int32) -> VideoPoint { VideoPoint(x: x, y: y, width: 1080, height: 2160) }

    func testASwipeOffTheWindowStaysASwipe() {
        var h = DragHandoff()
        XCTAssertEqual(h.mouseDown(at: p(500, 900)), [.touchDown(p(500, 900))])
        XCTAssertEqual(h.mouseDragged(to: p(1079, 900), inside: false, geometry: g), [.touchMove(p(1079, 900))])
        XCTAssertEqual(h.mouseUp(at: p(1079, 900)), [.touchUp(p(1079, 900))])
        XCTAssertEqual(h.state, .idle)
    }

    func testAPhoneDragLeavingTheWindowBecomesAMacDrag() {
        var h = DragHandoff()
        _ = h.mouseDown(at: p(500, 900))
        h.phoneDragStarted(mimeTypes: ["image/jpeg"], label: "IMG_1.jpg")
        XCTAssertEqual(h.mouseDragged(to: p(900, 900), inside: true, geometry: g), [.touchMove(p(900, 900))])
        XCTAssertEqual(h.mouseDragged(to: p(1079, 905), inside: false, geometry: g), [
            .beginMacDrag(mimeTypes: ["image/jpeg"], label: "IMG_1.jpg"),
            .touchMove(p(1075, 905)),
            .touchUp(p(1075, 905)),
        ])
        XCTAssertEqual(h.state, .handedOff)
        // The Mac drag owns the mouse now: nothing more reaches the phone.
        XCTAssertEqual(h.mouseDragged(to: p(1079, 600), inside: false, geometry: g), [])
        XCTAssertEqual(h.mouseUp(at: p(1079, 600)), [])
        h.macDragEnded()
        XCTAssertEqual(h.state, .idle)
    }

    func testADragThatEndedOnThePhoneIsNotHandedOff() {
        var h = DragHandoff()
        h.phoneDragStarted(mimeTypes: ["image/png"], label: nil)
        h.phoneDragEnded()
        _ = h.mouseDown(at: p(10, 10))
        XCTAssertEqual(h.mouseDragged(to: p(0, 10), inside: false, geometry: g), [.touchMove(p(0, 10))])
    }

    func testTextDragsLandAsText() {
        XCTAssertTrue(DragHandoff.isTextOnly(["text/plain"]))
        XCTAssertTrue(DragHandoff.isTextOnly(["text/plain", "text/uri-list"]))
        XCTAssertFalse(DragHandoff.isTextOnly(["image/jpeg", "text/plain"]))
        XCTAssertFalse(DragHandoff.isTextOnly([]))
    }

    func testBridgeFramesRoundTripWhateverTheSplit() throws {
        var wire = Data()
        wire += MirrorBridgeWire.frame(BridgeMessage(type: "drag-started", mimeTypes: ["image/jpeg"], label: "IMG"))
        wire += MirrorBridgeWire.frame(BridgeMessage(type: "drop", items: [BridgeItem(index: 0, kind: "file", name: "IMG.jpg", mime: "image/jpeg", size: 5)]))
        wire += MirrorBridgeWire.frame(BridgeMessage(type: "chunk", index: 0), payload: Data("hel\n".utf8))
        wire += MirrorBridgeWire.frame(BridgeMessage(type: "chunk", index: 0), payload: Data("o".utf8))
        wire += MirrorBridgeWire.frame(BridgeMessage(type: "end", index: 0))
        var parser = BridgeParser()
        var got: [(BridgeMessage, Data?)] = []
        for chunk in stride(from: 0, to: wire.count, by: 3) {
            got += try parser.feed(wire.subdata(in: chunk..<min(chunk + 3, wire.count)))
        }
        XCTAssertEqual(got.map(\.0.type), ["drag-started", "drop", "chunk", "chunk", "end"])
        XCTAssertEqual(got[0].0.mimeTypes, ["image/jpeg"])
        XCTAssertEqual(got[1].0.items?.first?.name, "IMG.jpg")
        XCTAssertEqual(got[2].1, Data("hel\n".utf8), "a newline inside a payload is data")
        XCTAssertEqual(got[3].1, Data("o".utf8))
        XCTAssertNil(got[4].1)
    }

    /// The exact line the Android side writes (MirrorBridgeWireTest pins the same).
    func testReadsTheAndroidSidesLines() throws {
        var parser = BridgeParser()
        let line = #"{"type":"drop","items":[{"index":0,"kind":"file","name":"a \"b\".jpg","mime":"image/jpeg","size":3},{"index":1,"kind":"text","text":"hi\nthere"}]}"# + "\n"
        let got = try parser.feed(Data(line.utf8))
        XCTAssertEqual(got.first?.0.items?[0].name, "a \"b\".jpg")
        XCTAssertEqual(got.first?.0.items?[1].text, "hi\nthere")
    }

    func testRefusesAHugePayload() {
        var parser = BridgeParser()
        XCTAssertThrowsError(try parser.feed(Data(#"{"type":"chunk","index":0,"bytes":99999999}"#.utf8 + [0x0A])))
    }

    func testStartsTheBridgeForTheHiddenScreen() {
        XCTAssertEqual(MirrorBridgeWire.startCommands(package: "dev.vitruvian.remote", displayID: 12), [
            ["appops", "set", "dev.vitruvian.remote", "SYSTEM_ALERT_WINDOW", "allow"],
            ["am", "start-foreground-service", "-n", "dev.vitruvian.remote/dev.vitruvian.remote.mirror.MirrorBridgeService",
             "--ei", "display_id", "12"],
        ])
    }

    func testFindsTheBridgesStaleTunnels() {
        let list = """
        100.64.0.1:34963 tcp:58231 localabstract:vitruvian_remote_mirror
        100.64.0.1:34963 tcp:59697 localabstract:scrcpy_06d1f3dd
        emulator-5554 tcp:6000 localabstract:vitruvian_remote_mirror
        """
        XCTAssertEqual(MirrorBridgeWire.staleForwards(serial: "100.64.0.1:34963", list: list), [58231])
    }

    func temporaryDirectory() -> URL {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("mirror-inbox-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    func testTheInboxAssemblesADroppedFile() throws {
        let inbox = DropInbox(directory: temporaryDirectory())
        let waiter = expectation(description: "item arrives")
        DispatchQueue.global().async {
            if case .success(let arrived) = inbox.waitForItem(0, stall: 5),
               let file = arrived.file, (try? Data(contentsOf: file)) == Data("hello".utf8) {
                waiter.fulfill()
            }
        }
        inbox.receive(BridgeMessage(type: "drop", items: [BridgeItem(index: 0, kind: "file", name: "a.txt", mime: "text/plain", size: 5)]), payload: nil)
        inbox.receive(BridgeMessage(type: "chunk", index: 0), payload: Data("hel".utf8))
        inbox.receive(BridgeMessage(type: "chunk", index: 0), payload: Data("lo".utf8))
        inbox.receive(BridgeMessage(type: "end", index: 0), payload: nil)
        wait(for: [waiter], timeout: 5)
        if case .success(let items) = inbox.waitForDrop(timeout: 1) {
            XCTAssertEqual(items.map(\.name), ["a.txt"])
        } else {
            XCTFail("the drop's items")
        }
    }

    func testTheInboxReportsThePhonesFailureAndGivesUpOnAStall() {
        let inbox = DropInbox(directory: temporaryDirectory())
        XCTAssertEqual(inbox.waitForDrop(timeout: 0.1).failureValue, .timedOut)
        inbox.receive(BridgeMessage(type: "drop", items: [BridgeItem(index: 0, kind: "file", name: "x"), BridgeItem(index: 1, kind: "file", name: "y")]), payload: nil)
        inbox.receive(BridgeMessage(type: "error", index: 0, message: "no permission"), payload: nil)
        XCTAssertEqual(inbox.waitForItem(0, stall: 1).failureValue, .phone("no permission"))
        XCTAssertEqual(inbox.waitForItem(1, stall: 0.2).failureValue, .timedOut)
        inbox.reset()
        XCTAssertEqual(inbox.waitForDrop(timeout: 0.1).failureValue, .timedOut, "a reset forgets the last drop")
    }

    func testNamesDroppedFilesSafely() {
        XCTAssertEqual(DropNaming.fileName(for: BridgeItem(index: 0, kind: "file", name: "../../etc/passwd")), "-..-etc-passwd")
        XCTAssertEqual(DropNaming.fileName(for: BridgeItem(index: 0, kind: "file", name: ".hidden")), "hidden")
        XCTAssertEqual(DropNaming.fileName(for: BridgeItem(index: 0, kind: "file", name: nil, mime: "image/jpeg")), "Phone item.jpg")
        let dir = URL(fileURLWithPath: "/d")
        let taken: Set<String> = ["/d/a.jpg", "/d/a 2.jpg"]
        XCTAssertEqual(DropNaming.unique("a.jpg", in: dir) { taken.contains($0.path) }.path, "/d/a 3.jpg")
        XCTAssertEqual(DropNaming.unique("b", in: dir) { taken.contains($0.path) }.path, "/d/b")
    }

    func testMacFilesGoToDownloadOrInstall() {
        XCTAssertEqual(FileSend.plan(["/x/app.APK", "/x/photo.jpg"]), [
            .install("/x/app.APK"),
            .push(local: "/x/photo.jpg", remote: "/sdcard/Download/photo.jpg"),
        ])
        XCTAssertEqual(FileSend.adbArguments(serial: "s", .install("/x/a.apk")), ["-s", "s", "install", "-r", "/x/a.apk"])
    }
}

extension Result {
    var failureValue: Failure? {
        if case .failure(let f) = self { return f }
        return nil
    }
}
