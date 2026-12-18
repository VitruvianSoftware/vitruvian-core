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

import Darwin
import Foundation

/// Helpers for bounding daemon and helper log files at 2 MiB with `.1` backup
/// and `O_APPEND` descriptors safe for in-process truncation.
public enum BoundedLogFile {
    public static let defaultMaxBytes: UInt64 = 2 * 1024 * 1024

    public static func rotateIfNeeded(at url: URL, maxBytes: UInt64 = defaultMaxBytes) {
        let fm = FileManager.default
        guard let attrs = try? fm.attributesOfItem(atPath: url.path),
              let size = attrs[.size] as? NSNumber,
              size.uint64Value > maxBytes
        else { return }
        rotateAndTruncateInPlace(url: url, openFD: nil)
    }

    /// Opens `url` with `O_WRONLY | O_CREAT | O_APPEND` (mode `0600`), rotating
    /// any pre-existing log that already exceeds `maxBytes`.
    public static func openAppend(at url: URL, maxBytes: UInt64 = defaultMaxBytes) -> FileHandle? {
        try? FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        rotateIfNeeded(at: url, maxBytes: maxBytes)
        let fd = Darwin.open(url.path, O_WRONLY | O_CREAT | O_APPEND, 0o600)
        guard fd >= 0 else { return nil }
        return FileHandle(fileDescriptor: fd, closeOnDealloc: true)
    }

    fileprivate static func rotateAndTruncateInPlace(url: URL, openFD: Int32?) {
        let fm = FileManager.default
        let backupURL = url.deletingLastPathComponent()
            .appendingPathComponent(url.lastPathComponent + ".1")
        try? fm.removeItem(at: backupURL)
        try? fm.copyItem(at: url, to: backupURL)
        if let openFD {
            _ = Darwin.ftruncate(openFD, 0)
            return
        }
        let fd = Darwin.open(url.path, O_WRONLY)
        if fd >= 0 {
            _ = Darwin.ftruncate(fd, 0)
            Darwin.close(fd)
        }
    }
}

/// Thread-safe `O_APPEND` log handle that rotates active writes to `<file>.1`
/// once total size exceeds `maxBytes`.
public final class RotatingLogHandle: @unchecked Sendable {
    private let url: URL
    private let maxBytes: UInt64
    private let lock = NSLock()
    private var handle: FileHandle?
    private var bytesWritten: UInt64

    public init?(url: URL, maxBytes: UInt64 = BoundedLogFile.defaultMaxBytes) {
        guard let opened = BoundedLogFile.openAppend(at: url, maxBytes: maxBytes) else {
            return nil
        }
        let attrs = try? FileManager.default.attributesOfItem(atPath: url.path)
        let initial = (attrs?[.size] as? NSNumber)?.uint64Value ?? 0
        self.url = url
        self.maxBytes = maxBytes
        self.handle = opened
        self.bytesWritten = initial
    }

    public func write(_ data: Data) {
        guard !data.isEmpty else { return }
        lock.lock()
        defer { lock.unlock() }
        guard let handle else { return }
        handle.write(data)
        bytesWritten += UInt64(data.count)
        if bytesWritten > maxBytes {
            try? handle.synchronize()
            BoundedLogFile.rotateAndTruncateInPlace(url: url, openFD: handle.fileDescriptor)
            bytesWritten = 0
        }
    }

    public func close() {
        lock.lock()
        let h = handle
        handle = nil
        lock.unlock()
        try? h?.close()
    }
}
