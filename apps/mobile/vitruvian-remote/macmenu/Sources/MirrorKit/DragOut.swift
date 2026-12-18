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

/// The primary button's journey through the window, and when a drag on the
/// phone becomes a drag on the Mac (docs/phone-mirror.md, "Dragging files out").
public struct DragHandoff {
    public enum Step: Equatable {
        case touchDown(VideoPoint)
        case touchMove(VideoPoint)
        case touchUp(VideoPoint)
        /// Start the Mac drag from the current mouse event, with what the
        /// phone said it carries.
        case beginMacDrag(mimeTypes: [String], label: String?)
    }

    public enum State: Equatable {
        case idle
        case touching
        /// The phone's drag was dropped on its edge strip and the Mac drag
        /// owns the mouse until it ends.
        case handedOff
    }

    /// How far inside the frame the handoff drops: inside the phone's strips.
    public static let edgeInset: Int32 = 4

    public private(set) var state: State = .idle
    public private(set) var phoneDrag: (mimeTypes: [String], label: String?)?

    public init() {}

    public var phoneDragActive: Bool { phoneDrag != nil }

    public mutating func phoneDragStarted(mimeTypes: [String], label: String?) {
        phoneDrag = (mimeTypes, label)
    }

    public mutating func phoneDragEnded() {
        phoneDrag = nil
    }

    public mutating func mouseDown(at point: VideoPoint) -> [Step] {
        state = .touching
        return [.touchDown(point)]
    }

    /// `point` is clamped to the frame; `inside` says whether the cursor is
    /// still over the video.
    public mutating func mouseDragged(to point: VideoPoint, inside: Bool, geometry: MirrorGeometry) -> [Step] {
        guard state == .touching else { return [] }
        if inside { return [.touchMove(point)] }
        guard let drag = phoneDrag else {
            // A swipe that ran off the window: keep it on the edge, as scrcpy does.
            return [.touchMove(point)]
        }
        state = .handedOff
        let edge = geometry.edgePoint(nearest: point, inset: Self.edgeInset)
        return [
            .beginMacDrag(mimeTypes: drag.mimeTypes, label: drag.label),
            .touchMove(edge),
            .touchUp(edge),
        ]
    }

    public mutating func mouseUp(at point: VideoPoint) -> [Step] {
        defer { if state == .touching { state = .idle } }
        return state == .touching ? [.touchUp(point)] : []
    }

    /// The Mac drag ended (dropped or cancelled).
    public mutating func macDragEnded() {
        state = .idle
    }

    /// Whether a phone drag carries only text (a link, a selection), which
    /// lands on the Mac as text rather than as a file.
    public static func isTextOnly(_ mimeTypes: [String]) -> Bool {
        !mimeTypes.isEmpty && mimeTypes.allSatisfy { $0.hasPrefix("text/") }
    }
}

/// Collects what the phone streams after a drop, for the Mac's file promises
/// to write. Thread-safe: the bridge feeds it while AppKit's promise queue
/// waits on it.
public final class DropInbox: @unchecked Sendable {
    public struct Arrived: Equatable {
        public var item: BridgeItem
        /// The bytes so far, in a temporary file; nil for text.
        public var file: URL?
        public var complete: Bool
        public var failure: String?
    }

    private let directory: URL
    private let condition = NSCondition()
    private var drop: [BridgeItem]?
    private var arrived: [Int: Arrived] = [:]
    private var handles: [Int: FileHandle] = [:]
    private var dropFailure: String?

    public init(directory: URL) {
        self.directory = directory
    }

    /// Forget the last drop: a new phone drag began.
    public func reset() {
        condition.lock(); defer { condition.unlock() }
        for (_, h) in handles { try? h.close() }
        for (_, a) in arrived { if let f = a.file { try? FileManager.default.removeItem(at: f) } }
        handles = [:]
        arrived = [:]
        drop = nil
        dropFailure = nil
        condition.broadcast()
    }

    public func receive(_ message: BridgeMessage, payload: Data?) {
        condition.lock(); defer { condition.broadcast(); condition.unlock() }
        switch message.type {
        case "drop", "offer":
            let items = message.items ?? []
            drop = items
            try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            for item in items {
                if item.isText {
                    arrived[item.index] = Arrived(item: item, file: nil, complete: true, failure: nil)
                } else {
                    let url = directory.appendingPathComponent("item-\(item.index)-\(UUID().uuidString)")
                    FileManager.default.createFile(atPath: url.path, contents: nil)
                    handles[item.index] = try? FileHandle(forWritingTo: url)
                    arrived[item.index] = Arrived(item: item, file: url, complete: false, failure: nil)
                }
            }
        case "chunk":
            guard let i = message.index, let payload, let h = handles[i] else { return }
            h.write(payload)
        case "end":
            guard let i = message.index else { return }
            try? handles[i]?.close()
            handles[i] = nil
            arrived[i]?.complete = true
        case "error":
            if let i = message.index {
                try? handles[i]?.close()
                handles[i] = nil
                arrived[i]?.failure = message.message ?? "The phone could not read it."
                arrived[i]?.complete = true
            } else {
                dropFailure = message.message ?? "The phone could not read the dropped item."
            }
        default:
            break
        }
    }

    /// The dropped items, once the phone has said what they are.
    public func waitForDrop(timeout: TimeInterval) -> Result<[BridgeItem], DropError> {
        let deadline = Date().addingTimeInterval(timeout)
        condition.lock(); defer { condition.unlock() }
        while drop == nil, dropFailure == nil {
            if !condition.wait(until: deadline) { return .failure(.timedOut) }
        }
        if let dropFailure { return .failure(.phone(dropFailure)) }
        return .success(drop ?? [])
    }

    /// Waits for item `index` to finish arriving. `stall` bounds the wait
    /// between two pieces of it, not the whole transfer, so a big video takes
    /// as long as it takes while a dead link still gives up.
    public func waitForItem(_ index: Int, stall: TimeInterval) -> Result<Arrived, DropError> {
        condition.lock(); defer { condition.unlock() }
        var lastSize = -1
        var deadline = Date().addingTimeInterval(stall)
        while true {
            if let a = arrived[index], a.complete {
                if let failure = a.failure { return .failure(.phone(failure)) }
                return .success(a)
            }
            if let dropFailure { return .failure(.phone(dropFailure)) }
            if !condition.wait(until: deadline) {
                let size = arrived[index]?.file.flatMap { fileSize($0) } ?? -1
                if size == lastSize { return .failure(.timedOut) }
                lastSize = size
                deadline = Date().addingTimeInterval(stall)
            }
        }
    }

    private func fileSize(_ url: URL) -> Int? {
        (try? FileManager.default.attributesOfItem(atPath: url.path)[.size] as? NSNumber)?.intValue
    }
}

public enum DropError: Error, Equatable {
    case timedOut
    case phone(String)

    public var message: String {
        switch self {
        case .timedOut: return "The phone stopped sending the item."
        case .phone(let why): return why
        }
    }
}

/// Names for dropped files on the Mac.
public enum DropNaming {
    /// A safe file name: the phone's, without path separators or a leading
    /// dot, or one made from the type.
    public static func fileName(for item: BridgeItem) -> String {
        let raw = (item.name ?? "").replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        var name = raw
        while name.hasPrefix(".") { name.removeFirst() }
        if name.isEmpty {
            name = "Phone item"
            if let ext = fileExtension(mime: item.mime) { name += ".\(ext)" }
        }
        return name
    }

    /// `name` in `directory`, numbered like Finder does when it is taken.
    public static func unique(_ name: String, in directory: URL, exists: (URL) -> Bool) -> URL {
        let first = directory.appendingPathComponent(name)
        guard exists(first) else { return first }
        let base = (name as NSString).deletingPathExtension
        let ext = (name as NSString).pathExtension
        var n = 2
        while true {
            let candidate = directory.appendingPathComponent(ext.isEmpty ? "\(base) \(n)" : "\(base) \(n).\(ext)")
            if !exists(candidate) { return candidate }
            n += 1
        }
    }

    public static func fileExtension(mime: String?) -> String? {
        switch mime?.lowercased() {
        case "image/jpeg": return "jpg"
        case "image/png": return "png"
        case "image/gif": return "gif"
        case "image/webp": return "webp"
        case "image/heic", "image/heif": return "heic"
        case "video/mp4": return "mp4"
        case "video/quicktime": return "mov"
        case "audio/mpeg": return "mp3"
        case "audio/mp4", "audio/aac": return "m4a"
        case "application/pdf": return "pdf"
        case "text/plain": return "txt"
        case "application/zip": return "zip"
        case "application/vnd.android.package-archive": return "apk"
        default: return nil
        }
    }
}

/// What dragging Mac files onto the window does with each.
public enum FileSend {
    public enum Action: Equatable {
        case install(String)
        case push(local: String, remote: String)
    }

    public static let downloadDirectory = "/sdcard/Download/"

    public static func plan(_ paths: [String]) -> [Action] {
        paths.map { path in
            if (path as NSString).pathExtension.lowercased() == "apk" { return .install(path) }
            return .push(local: path, remote: downloadDirectory + (path as NSString).lastPathComponent)
        }
    }

    public static func adbArguments(serial: String, _ action: Action) -> [String] {
        switch action {
        case .install(let path): return ["-s", serial, "install", "-r", path]
        case .push(let local, let remote): return ["-s", serial, "push", local, remote]
        }
    }
}
