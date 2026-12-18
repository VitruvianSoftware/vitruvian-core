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

/// A blocking TCP connection to an `adb forward` port on this Mac. Each
/// stream gets its own reader thread, so blocking reads keep the code plain.
final class TunnelSocket: @unchecked Sendable {
    private let fd: Int32
    private let writeLock = NSLock()

    private init(fd: Int32) {
        self.fd = fd
    }

    static func connect(port: UInt16) -> TunnelSocket? {
        let fd = socket(AF_INET, SOCK_STREAM, 0)
        guard fd >= 0 else { return nil }
        var on: Int32 = 1
        setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
        setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &on, socklen_t(MemoryLayout<Int32>.size))
        var addr = sockaddr_in()
        addr.sin_family = sa_family_t(AF_INET)
        addr.sin_port = port.bigEndian
        addr.sin_addr.s_addr = inet_addr("127.0.0.1")
        let ok = withUnsafePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.connect(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        if ok != 0 {
            close(fd)
            return nil
        }
        return TunnelSocket(fd: fd)
    }

    /// Exactly `count` bytes, or nil at the end of the stream.
    func read(_ count: Int) -> Data? {
        guard count > 0 else { return Data() }
        var out = Data(count: count)
        var got = 0
        let ok = out.withUnsafeMutableBytes { raw -> Bool in
            guard let base = raw.baseAddress else { return false }
            while got < count {
                let n = recv(fd, base + got, count - got, 0)
                if n <= 0 {
                    if n < 0, errno == EINTR { continue }
                    return false
                }
                got += n
            }
            return true
        }
        return ok ? out : nil
    }

    /// Whatever is available, up to `max` bytes, or nil at the end.
    func readSome(max: Int = 64 * 1024) -> Data? {
        var out = Data(count: max)
        let n = out.withUnsafeMutableBytes { raw -> Int in
            while true {
                let n = recv(fd, raw.baseAddress!, max, 0)
                if n < 0, errno == EINTR { continue }
                return n
            }
        }
        guard n > 0 else { return nil }
        return out.prefix(n)
    }

    @discardableResult
    func write(_ data: Data) -> Bool {
        writeLock.lock(); defer { writeLock.unlock() }
        return data.withUnsafeBytes { raw -> Bool in
            guard let base = raw.baseAddress else { return true }
            var sent = 0
            while sent < data.count {
                let n = send(fd, base + sent, data.count - sent, 0)
                if n <= 0 {
                    if n < 0, errno == EINTR { continue }
                    return false
                }
                sent += n
            }
            return true
        }
    }

    func shutdown() {
        Darwin.shutdown(fd, SHUT_RDWR)
    }

    deinit {
        close(fd)
    }
}
