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

// scrcpy's socket protocol, as scrcpy-server 5.1 speaks it (docs/phone-mirror.md).
// Read from the 5.1 tag of github.com/Genymobile/scrcpy: the server's
// ControlMessageReader, DeviceMessageWriter, Streamer and DesktopConnection, and
// the client's control_msg.c. The protocol is internal to scrcpy and changes
// between versions, so this client only ever runs against the server version
// in `MirrorServer.version`.

/// Which Android display the mirror window streams.
public enum MirrorDisplayMode: String, Codable, Equatable, Sendable {
    case phoneScreen = "phone_screen"
    case hiddenScreen = "hidden_screen"

    public static func parse(_ raw: String?) -> MirrorDisplayMode {
        switch raw?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "hidden", "hidden_screen", "virtual":
            return .hiddenScreen
        default:
            return .phoneScreen
        }
    }
}

/// Persistent preferences for the phone mirror window.
public enum MirrorWindowPreferences {
    public static let pinnedKey = "VitruvianPhoneMirrorPinned"
    public static let displayModeKey = "VitruvianPhoneMirrorDisplayMode"

    public static func loadPinned(defaults: UserDefaults = .standard) -> Bool {
        defaults.bool(forKey: pinnedKey)
    }

    public static func savePinned(_ pinned: Bool, defaults: UserDefaults = .standard) {
        defaults.set(pinned, forKey: pinnedKey)
    }

    public static func loadDisplayMode(defaults: UserDefaults = .standard) -> MirrorDisplayMode {
        MirrorDisplayMode.parse(defaults.string(forKey: displayModeKey))
    }

    public static func saveDisplayMode(_ mode: MirrorDisplayMode, defaults: UserDefaults = .standard) {
        defaults.set(mode.rawValue, forKey: displayModeKey)
    }

    public static func resolveDisplayMode(argument: String?, env: [String: String], defaults: UserDefaults = .standard) -> MirrorDisplayMode {
        if let argument, !argument.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return MirrorDisplayMode.parse(argument)
        }
        if let configured = env["VITRUVIAN_MIRROR_MODE"], !configured.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return MirrorDisplayMode.parse(configured)
        }
        return loadDisplayMode(defaults: defaults)
    }
}

/// The pinned server and how it is started on the phone.
public enum MirrorServer {
    /// Must equal the version of the `scrcpy_server` jar pinned in MODULE.bazel:
    /// the server refuses a client that says any other version.
    public static let version = "5.1"

    /// The SHA-256 of `scrcpy-server-v5.1` from scrcpy's GitHub release, as
    /// MODULE.bazel pins it (Homebrew's scrcpy 5.1 ships the same bytes).
    public static let jarSHA256 = "7adb82c9634e015df3b34d7eef44a2a0fde4cd2a5d302a886e438e47f15c1739"

    /// Not scrcpy's own path, so a scrcpy of another version running at the
    /// same time keeps its jar.
    public static let devicePath = "/data/local/tmp/vitruvian-scrcpy-server.jar"

    public static func socketName(scid: UInt32) -> String {
        "scrcpy_" + hex8(scid)
    }

    /// A 31-bit id, so two sessions started at once get different sockets.
    public static func randomSCID() -> UInt32 {
        UInt32.random(in: 0..<0x8000_0000)
    }

    static func hex8(_ v: UInt32) -> String {
        let s = String(v, radix: 16)
        return String(repeating: "0", count: max(0, 8 - s.count)) + s
    }

    /// What follows `adb shell` to start the server. `.phoneScreen` mirrors
    /// the phone's real display (`display_id = 0`). `.hiddenScreen` creates a
    /// hidden virtual display (`new_display=`, the phone's own size), full
    /// screen (`vd_system_decorations=false`), keeps the real screen dark
    /// (`power_on=false`), and hands apps back to the phone's screen on close
    /// (`vd_destroy_content=false`). `keep_active` signals user activity on
    /// the hidden screen alone so its power group does not fall asleep.
    public static func serverCommand(scid: UInt32, display: String = "", mode: MirrorDisplayMode = .phoneScreen) -> [String] {
        var args = [
            "CLASSPATH=\(devicePath)", "app_process", "/", "com.genymobile.scrcpy.Server", version,
            "scid=\(hex8(scid))",
            "log_level=info",
            "tunnel_forward=true",
            "video_codec=h264",
            "audio_codec=opus",
        ]
        if mode == .hiddenScreen {
            args += [
                "new_display=\(display)",
                "vd_system_decorations=false",
                "power_on=false",
                "vd_destroy_content=false",
                "keep_active=true",
            ]
        }
        return args
    }

    public static func pushArguments(serial: String, jar: String) -> [String] {
        ["-s", serial, "push", jar, devicePath]
    }

    public static func forwardArguments(serial: String, socket: String) -> [String] {
        ["-s", serial, "forward", "tcp:0", "localabstract:\(socket)"]
    }

    public static func removeForwardArguments(serial: String, port: UInt16) -> [String] {
        ["-s", serial, "forward", "--remove", "tcp:\(port)"]
    }

    /// `display` is empty for the phone's own size and density, or
    /// `<width>x<height>/<dpi>`.
    public static func startArguments(serial: String, scid: UInt32, display: String = "", mode: MirrorDisplayMode = .phoneScreen) -> [String] {
        ["-s", serial, "shell"] + serverCommand(scid: scid, display: display, mode: mode)
    }

    /// `adb forward tcp:0 …` prints the port it picked.
    public static func parseForwardPort(_ output: String) -> UInt16? {
        output.split(whereSeparator: \.isNewline)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .compactMap { UInt16($0) }
            .first
    }
}

/// Codec ids as the server writes them at the start of a stream.
public enum MirrorCodec {
    public static let h264: UInt32 = 0x6832_3634
    public static let h265: UInt32 = 0x6832_3635
    public static let av1: UInt32 = 0x0061_7631
    public static let opus: UInt32 = 0x6F70_7573
    public static let aac: UInt32 = 0x0061_6163
    public static let flac: UInt32 = 0x666C_6163
    public static let raw: UInt32 = 0x0072_6177
}

/// The first four bytes of a video or audio stream.
public enum StreamStart: Equatable {
    case codec(UInt32)
    /// The phone could not capture this stream (audio before Android 11, say);
    /// carry on without it.
    case disabled
    /// A configuration error on the phone: the session must stop.
    case configurationError

    public static func parse(_ raw: UInt32) -> StreamStart {
        switch raw {
        case 0: return .disabled
        case 1: return .configurationError
        default: return .codec(raw)
        }
    }
}

/// The 12-byte header before each packet of a stream.
public enum PacketHeader: Equatable {
    /// A new capture session (rotation, fold, resize): the frame size.
    case session(width: Int, height: Int, clientResized: Bool)
    /// A media packet: `size` bytes follow. `pts` is nil for a config packet
    /// (codec parameters, such as H.264's SPS and PPS).
    case media(pts: UInt64?, keyFrame: Bool, size: Int)

    public static let length = 12

    public static func parse(_ bytes: Data) -> PacketHeader? {
        guard bytes.count >= length else { return nil }
        let b = [UInt8](bytes.prefix(length))
        let first = readU64(b, 0)
        let sessionFlag: UInt64 = 1 << 63
        let configFlag: UInt64 = 1 << 62
        let keyFlag: UInt64 = 1 << 61
        if first & sessionFlag != 0 {
            let flags = readU32(b, 0)
            let resized = flags & 1 != 0
            return .session(width: Int(readU32(b, 4)), height: Int(readU32(b, 8)), clientResized: resized)
        }
        let size = Int(readU32(b, 8))
        if first & configFlag != 0 {
            return .media(pts: nil, keyFrame: false, size: size)
        }
        let keyFrame = first & keyFlag != 0
        let pts: UInt64 = first & (keyFlag - 1)
        return .media(pts: pts, keyFrame: keyFrame, size: size)
    }
}

/// Android's values, for the control messages below.
public enum Android {
    public static let keyDown: UInt8 = 0
    public static let keyUp: UInt8 = 1

    public static let motionDown: UInt8 = 0
    public static let motionUp: UInt8 = 1
    public static let motionMove: UInt8 = 2
    public static let motionHoverMove: UInt8 = 7

    public static let buttonPrimary: Int32 = 1 << 0
    public static let buttonSecondary: Int32 = 1 << 1
    public static let buttonTertiary: Int32 = 1 << 2

    /// scrcpy's pointer ids: the mouse, and a finger with no id of its own.
    public static let pointerMouse = UInt64.max
    public static let pointerGenericFinger = UInt64.max - 1

    public static let metaShift: Int32 = 0x1 | 0x40
    public static let metaAlt: Int32 = 0x2 | 0x10
    public static let metaCtrl: Int32 = 0x1000 | 0x2000
    public static let metaMeta: Int32 = 0x10000 | 0x20000
    public static let metaCapsLock: Int32 = 0x100000
}

/// A message from the Mac to the phone on the control socket.
public enum ControlMessage: Equatable {
    case injectKeycode(action: UInt8, keycode: Int32, repeatCount: Int32, metaState: Int32)
    case injectText(String)
    case injectTouch(action: UInt8, pointerID: UInt64, point: VideoPoint, pressure: Float, actionButton: Int32, buttons: Int32)
    case injectScroll(point: VideoPoint, horizontal: Float, vertical: Float, buttons: Int32)
    case backOrScreenOn(action: UInt8)
    case getClipboard(copyKey: UInt8)
    case setClipboard(sequence: UInt64, paste: Bool, text: String)
    case resetVideo
    case startApp(String)
    case scanFile(String)

    /// `getClipboard`'s key: press nothing, Copy or Cut first.
    public static let copyKeyNone: UInt8 = 0
    public static let copyKeyCopy: UInt8 = 1
    public static let copyKeyCut: UInt8 = 2

    static let messageMaxSize = 1 << 18
    public static let injectTextMaxLength = 300
    public static let clipboardTextMaxLength = messageMaxSize - 14
    static let scanFilePathMaxLength = 1024

    public func encoded() -> Data {
        var w = ByteWriter()
        switch self {
        case let .injectKeycode(action, keycode, repeatCount, metaState):
            w.u8(0); w.u8(action); w.i32(keycode); w.i32(repeatCount); w.i32(metaState)
        case let .injectText(text):
            w.u8(1); w.string(text, max: Self.injectTextMaxLength)
        case let .injectTouch(action, pointerID, point, pressure, actionButton, buttons):
            w.u8(2); w.u8(action); w.u64(pointerID); w.position(point)
            w.u16(Self.u16FixedPoint(pressure)); w.i32(actionButton); w.i32(buttons)
        case let .injectScroll(point, horizontal, vertical, buttons):
            w.u8(3); w.position(point)
            w.u16(UInt16(bitPattern: Self.i16FixedPoint(horizontal / 16)))
            w.u16(UInt16(bitPattern: Self.i16FixedPoint(vertical / 16)))
            w.i32(buttons)
        case let .backOrScreenOn(action):
            w.u8(4); w.u8(action)
        case let .getClipboard(copyKey):
            w.u8(8); w.u8(copyKey)
        case let .setClipboard(sequence, paste, text):
            w.u8(9); w.u64(sequence); w.u8(paste ? 1 : 0); w.string(text, max: Self.clipboardTextMaxLength)
        case .resetVideo:
            w.u8(17)
        case let .startApp(name):
            w.u8(16); w.tinyString(name, max: 255)
        case let .scanFile(path):
            w.u8(22); w.string(path, max: Self.scanFilePathMaxLength)
        }
        return w.data
    }

    /// [0, 1] to scrcpy's unsigned 16-bit fixed point (1.0 saturates).
    static func u16FixedPoint(_ f: Float) -> UInt16 {
        let clamped: Float = Swift.min(Swift.max(f, 0), 1)
        let scaled = UInt32(clamped * 65536)
        return UInt16(Swift.min(scaled, 0xFFFF))
    }

    /// [-1, 1] to scrcpy's signed 16-bit fixed point (1.0 saturates).
    static func i16FixedPoint(_ f: Float) -> Int16 {
        let clamped: Float = Swift.min(Swift.max(f, -1), 1)
        let scaled = Int32(clamped * 32768)
        return Int16(Swift.min(scaled, 0x7FFF))
    }
}

/// A point in the video's own pixels, with the frame size it was measured
/// against: the phone ignores a touch whose frame size is not the current one
/// (the phone rotated since), as scrcpy's server does.
public struct VideoPoint: Equatable {
    public var x: Int32
    public var y: Int32
    public var width: UInt16
    public var height: UInt16

    public init(x: Int32, y: Int32, width: UInt16, height: UInt16) {
        self.x = x
        self.y = y
        self.width = width
        self.height = height
    }
}

/// A message from the phone to the Mac on the control socket.
public enum DeviceMessage: Equatable {
    case clipboard(String)
    case ackClipboard(sequence: UInt64)
    case uhidOutput(id: UInt16, data: Data)
}

public struct DeviceMessageError: Error, Equatable {
    public var type: UInt8
}

/// Reads device messages from a byte stream that may arrive in any split.
public struct DeviceMessageParser {
    private var buffer = Data()

    public init() {}

    public mutating func feed(_ data: Data) throws -> [DeviceMessage] {
        buffer.append(data)
        var out: [DeviceMessage] = []
        while let (message, used) = try parseOne() {
            out.append(message)
            buffer.removeFirst(used)
        }
        return out
    }

    private func parseOne() throws -> (DeviceMessage, Int)? {
        let b = [UInt8](buffer)
        guard let type = b.first else { return nil }
        switch type {
        case 0:
            guard b.count >= 5 else { return nil }
            let len = Int(readU32(b, 1))
            guard b.count >= 5 + len else { return nil }
            return (.clipboard(String(decoding: b[5..<(5 + len)], as: UTF8.self)), 5 + len)
        case 1:
            guard b.count >= 9 else { return nil }
            return (.ackClipboard(sequence: readU64(b, 1)), 9)
        case 2:
            guard b.count >= 5 else { return nil }
            let id = readU16(b, 1)
            let len = Int(readU16(b, 3))
            guard b.count >= 5 + len else { return nil }
            return (.uhidOutput(id: id, data: Data(b[5..<(5 + len)])), 5 + len)
        default:
            throw DeviceMessageError(type: type)
        }
    }
}

/// The device name the server sends once, NUL-padded to 64 bytes.
public enum DeviceMeta {
    public static let length = 64

    public static func name(_ bytes: Data) -> String {
        let raw = bytes.prefix(length).prefix { $0 != 0 }
        return String(decoding: raw, as: UTF8.self)
    }
}

/// The index just past the longest prefix of `utf8` no longer than `max`
/// bytes that does not split a character, as scrcpy truncates.
func utf8TruncationIndex(_ utf8: [UInt8], max: Int) -> Int {
    guard utf8.count > max else { return utf8.count }
    var len = max
    // Back off continuation bytes (10xxxxxx) so a sequence is never cut.
    while len > 0, utf8[len] & 0xC0 == 0x80 { len -= 1 }
    return len
}

struct ByteWriter {
    var data = Data()

    mutating func u8(_ v: UInt8) { data.append(v) }
    mutating func u16(_ v: UInt16) {
        data.append(UInt8(truncatingIfNeeded: v >> 8))
        data.append(UInt8(truncatingIfNeeded: v))
    }
    mutating func u32(_ v: UInt32) {
        data.append(UInt8(truncatingIfNeeded: v >> 24))
        data.append(UInt8(truncatingIfNeeded: v >> 16))
        data.append(UInt8(truncatingIfNeeded: v >> 8))
        data.append(UInt8(truncatingIfNeeded: v))
    }
    mutating func i32(_ v: Int32) { u32(UInt32(bitPattern: v)) }
    mutating func u64(_ v: UInt64) {
        u32(UInt32(truncatingIfNeeded: v >> 32))
        u32(UInt32(truncatingIfNeeded: v))
    }

    mutating func position(_ p: VideoPoint) {
        i32(p.x); i32(p.y); u16(p.width); u16(p.height)
    }

    mutating func string(_ s: String, max: Int) {
        let bytes = [UInt8](s.utf8)
        let len = utf8TruncationIndex(bytes, max: max)
        u32(UInt32(len))
        data.append(contentsOf: bytes[0..<len])
    }

    mutating func tinyString(_ s: String, max: Int) {
        let bytes = [UInt8](s.utf8)
        let len = utf8TruncationIndex(bytes, max: max)
        u8(UInt8(len))
        data.append(contentsOf: bytes[0..<len])
    }
}

func readU32(_ b: [UInt8], _ at: Int) -> UInt32 {
    var v: UInt32 = 0
    for i in 0..<4 {
        v = (v << 8) | UInt32(b[at + i])
    }
    return v
}

func readU64(_ b: [UInt8], _ at: Int) -> UInt64 {
    let high = UInt64(readU32(b, at))
    let low = UInt64(readU32(b, at + 4))
    return (high << 32) | low
}

func readU16(_ b: [UInt8], _ at: Int) -> UInt16 {
    let high = UInt16(b[at])
    let low = UInt16(b[at + 1])
    return (high << 8) | low
}

/// Big-endian u32 from the start of `data`.
public func bigEndianU32(_ data: Data) -> UInt32? {
    guard data.count >= 4 else { return nil }
    return readU32([UInt8](data.prefix(4)), 0)
}

extension MirrorServer {
    /// Where the pinned jar sits beside the window program: `share/` next to
    /// `bin/` in the extension, `Resources/` next to `Helpers/` in the app.
    public static func jarCandidates(executableDirectory dir: URL) -> [URL] {
        [
            dir.appendingPathComponent("scrcpy-server"),
            dir.deletingLastPathComponent().appendingPathComponent("share/scrcpy-server"),
            dir.deletingLastPathComponent().appendingPathComponent("Resources/scrcpy-server"),
        ]
    }
}

/// What a video or audio stream carries after its codec id.
public enum MediaEvent: Equatable {
    case session(width: Int, height: Int)
    case config(Data)
    case packet(Data, keyFrame: Bool)
}

/// Reads one video or audio stream, given a blocking `read` that returns
/// exactly the bytes asked for, or nil at the end.
public struct MediaStreamReader {
    private let read: (Int) -> Data?

    public init(read: @escaping (Int) -> Data?) {
        self.read = read
    }

    /// The codec id (or why there is no stream); nil if it ended at once.
    public func start() -> StreamStart? {
        read(4).flatMap(bigEndianU32).map(StreamStart.parse)
    }

    /// The next event, or nil at the end of the stream.
    public func next() -> MediaEvent? {
        guard let head = read(PacketHeader.length), let header = PacketHeader.parse(head) else { return nil }
        switch header {
        case let .session(width, height, _):
            return .session(width: width, height: height)
        case let .media(pts, keyFrame, size):
            guard let payload = read(size) else { return nil }
            return pts == nil ? .config(payload) : .packet(payload, keyFrame: keyFrame)
        }
    }
}
