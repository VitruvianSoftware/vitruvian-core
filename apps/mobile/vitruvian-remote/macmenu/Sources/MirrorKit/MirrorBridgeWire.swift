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

/// The mirror bridge: Remote's socket on the phone that tells the Mac about
/// drags on the hidden screen and streams what is dropped (docs/phone-mirror.md).
///
/// One JSON object per line. A message with `bytes` is followed by exactly
/// that many raw bytes. Must match `MirrorBridgeWire.kt` in the Android app.
public enum MirrorBridgeWire {
    /// The phone's socket, in the abstract namespace, reached with `adb forward`.
    public static let socketName = "vitruvian_remote_mirror"
    public static let version = 1
    /// The largest payload the phone sends at once.
    public static let maxPayload = 1 << 20

    public static let bridgeService = "dev.vitruvian.remote.mirror.MirrorBridgeService"

    public static func frame(_ message: BridgeMessage, payload: Data? = nil) -> Data {
        var m = message
        m.bytes = payload.map(\.count)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        var data = (try? encoder.encode(m)) ?? Data("{}".utf8)
        data.append(0x0A)
        if let payload { data.append(payload) }
        return data
    }

    /// The local ports of earlier tunnels to the bridge on `serial`, from
    /// `adb forward --list` (a window that was killed leaves its tunnel behind).
    public static func staleForwards(serial: String, list: String) -> [UInt16] {
        list.split(whereSeparator: \.isNewline).compactMap { line in
            let f = line.split(separator: " ").map(String.init)
            guard f.count == 3, f[0] == serial, f[2] == "localabstract:\(socketName)", f[1].hasPrefix("tcp:") else { return nil }
            return UInt16(f[1].dropFirst(4))
        }
    }

    /// `adb shell` commands that start the bridge for a session on `displayID`.
    public static func startCommands(package: String, displayID: Int) -> [[String]] {
        [
            // The drop strips are overlay windows; ADB grants the overlay
            // permission to Remote alone, as a user could in Settings.
            ["appops", "set", package, "SYSTEM_ALERT_WINDOW", "allow"],
            ["am", "start-foreground-service", "-n", "\(package)/\(bridgeService)", "--ei", "display_id", String(displayID)],
        ]
    }
}

/// A bridge message. Phone → Mac: `hello`, `drag-started`, `drag-ended`,
/// `drop` (a handed-off drag), `offer` (a share made inside the mirror),
/// `chunk`, `end`, `error`. Mac → phone: `hello`.
public struct BridgeMessage: Codable, Equatable {
    public var type: String
    public var version: Int?
    public var mimeTypes: [String]?
    public var label: String?
    public var dropped: Bool?
    public var items: [BridgeItem]?
    public var index: Int?
    public var bytes: Int?
    public var message: String?
    /// Marks the pieces of a share made inside the mirror (`offer`), as
    /// against a drop handed to the Mac.
    public var offer: Bool?

    public init(type: String, version: Int? = nil, mimeTypes: [String]? = nil, label: String? = nil,
                dropped: Bool? = nil, items: [BridgeItem]? = nil, index: Int? = nil,
                bytes: Int? = nil, message: String? = nil, offer: Bool? = nil) {
        self.type = type
        self.version = version
        self.mimeTypes = mimeTypes
        self.label = label
        self.dropped = dropped
        self.items = items
        self.index = index
        self.bytes = bytes
        self.message = message
        self.offer = offer
    }
}

/// One dropped item: a file (its bytes follow in `chunk` messages) or text.
public struct BridgeItem: Codable, Equatable {
    public var index: Int
    public var kind: String
    public var name: String?
    public var mime: String?
    public var size: Int64?
    public var text: String?

    public init(index: Int, kind: String, name: String? = nil, mime: String? = nil, size: Int64? = nil, text: String? = nil) {
        self.index = index
        self.kind = kind
        self.name = name
        self.mime = mime
        self.size = size
        self.text = text
    }

    public var isText: Bool { kind == "text" }
}

public struct BridgeWireError: Error, Equatable {
    public var reason: String
}

/// Reads bridge messages from a byte stream that may arrive in any split.
public struct BridgeParser {
    private var buffer = Data()
    private let decoder = JSONDecoder()

    public init() {}

    public mutating func feed(_ data: Data) throws -> [(BridgeMessage, Data?)] {
        buffer.append(data)
        var out: [(BridgeMessage, Data?)] = []
        while true {
            guard let newline = buffer.firstIndex(of: 0x0A) else {
                if buffer.count > 1 << 16 { throw BridgeWireError(reason: "a line longer than 64 KiB") }
                break
            }
            let line = buffer[buffer.startIndex..<newline]
            let message: BridgeMessage
            do {
                message = try decoder.decode(BridgeMessage.self, from: Data(line))
            } catch {
                throw BridgeWireError(reason: "not a bridge message: \(String(decoding: line.prefix(80), as: UTF8.self))")
            }
            let need = message.bytes ?? 0
            guard need >= 0, need <= MirrorBridgeWire.maxPayload else {
                throw BridgeWireError(reason: "a payload of \(need) bytes")
            }
            let payloadStart = buffer.index(after: newline)
            guard buffer.distance(from: payloadStart, to: buffer.endIndex) >= need else { break }
            let payloadEnd = buffer.index(payloadStart, offsetBy: need)
            let payload = message.bytes == nil ? nil : Data(buffer[payloadStart..<payloadEnd])
            out.append((message, payload))
            buffer = Data(buffer[payloadEnd...])
        }
        return out
    }
}
