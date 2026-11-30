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

// How Vitruvian Speaker talks to the AI voice server: plain HTTP/1.1 over a
// Unix domain socket in a folder only this account can enter
// (`<data>/ai-voice-runtime/sock`, mode 0700). There is no TCP port, so
// no web page, no other account and no DNS-rebinding trick can reach the
// server, which has no login of its own. URLSession cannot use a Unix
// socket, hence this small client: one request per connection.

/// Parses one HTTP/1.1 response as it arrives: the status and headers,
/// then the body, unchunked, piece by piece.
public struct AIVoiceHTTPParser: Sendable {
    public enum ParseError: Error, Equatable {
        case badResponse(String)
        case truncated
    }

    private enum Framing: Sendable {
        case chunked
        case length(Int)
        case untilClose
    }

    private enum ChunkState: Sendable {
        case size
        case data(Int)
        case dataEnd
        case trailers
    }

    public private(set) var status: Int?
    public private(set) var headers: [String: String] = [:]
    public private(set) var isComplete = false
    private var buffer = Data()
    private var framing: Framing?
    private var chunk = ChunkState.size

    public init() {}

    /// The body bytes `data` completes, in order.
    public mutating func feed(_ data: Data) throws -> [Data] {
        buffer.append(data)
        var out: [Data] = []
        if framing == nil {
            guard let end = buffer.range(of: Data("\r\n\r\n".utf8)) else {
                if buffer.count > 64 * 1024 { throw ParseError.badResponse("headers too long") }
                return []
            }
            try readHead(buffer[buffer.startIndex..<end.lowerBound])
            buffer = Data(buffer[end.upperBound...])
        }
        guard let framing else { return [] }
        switch framing {
        case .untilClose:
            if !buffer.isEmpty { out.append(buffer); buffer = Data() }
        case .length(let remaining):
            let take = min(remaining, buffer.count)
            if take > 0 { out.append(Data(buffer.prefix(take))); buffer = Data(buffer.dropFirst(take)) }
            self.framing = .length(remaining - take)
            if remaining - take == 0 { isComplete = true }
        case .chunked:
            out += try readChunks()
        }
        return out
    }

    /// The end of the connection: what is left of a body that runs to the
    /// close, or an error when the body was cut short.
    public mutating func finish() throws -> [Data] {
        guard framing != nil else { throw ParseError.truncated }
        if case .untilClose = framing! {
            isComplete = true
            let rest = buffer
            buffer = Data()
            return rest.isEmpty ? [] : [rest]
        }
        guard isComplete else { throw ParseError.truncated }
        return []
    }

    private mutating func readHead(_ head: Data) throws {
        let lines = String(decoding: head, as: UTF8.self).components(separatedBy: "\r\n")
        let statusLine = lines.first?.split(separator: " ", maxSplits: 2) ?? []
        guard statusLine.count >= 2, statusLine[0].hasPrefix("HTTP/1."), let code = Int(statusLine[1]) else {
            throw ParseError.badResponse(lines.first ?? "")
        }
        status = code
        for line in lines.dropFirst() {
            guard let colon = line.firstIndex(of: ":") else { continue }
            headers[line[..<colon].trimmingCharacters(in: .whitespaces).lowercased()] =
                line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
        }
        if headers["transfer-encoding"]?.lowercased().contains("chunked") == true {
            framing = .chunked
        } else if let length = headers["content-length"].flatMap({ Int($0) }), length >= 0 {
            framing = .length(length)
            if length == 0 { isComplete = true }
        } else {
            framing = .untilClose
        }
    }

    private mutating func readChunks() throws -> [Data] {
        var out: [Data] = []
        let crlf = Data("\r\n".utf8)
        while !isComplete {
            switch chunk {
            case .size:
                guard let end = buffer.range(of: crlf) else { return out }
                let line = String(decoding: buffer[buffer.startIndex..<end.lowerBound], as: UTF8.self)
                buffer = Data(buffer[end.upperBound...])
                let hex = line.split(separator: ";").first.map { $0.trimmingCharacters(in: .whitespaces) } ?? ""
                guard let size = Int(hex, radix: 16), size >= 0 else { throw ParseError.badResponse("chunk size \(line)") }
                chunk = size == 0 ? .trailers : .data(size)
            case .data(let remaining):
                guard !buffer.isEmpty else { return out }
                let take = min(remaining, buffer.count)
                out.append(Data(buffer.prefix(take)))
                buffer = Data(buffer.dropFirst(take))
                chunk = remaining - take == 0 ? .dataEnd : .data(remaining - take)
            case .dataEnd:
                guard buffer.count >= 2 else { return out }
                guard buffer.prefix(2) == crlf else { throw ParseError.badResponse("chunk without its end") }
                buffer = Data(buffer.dropFirst(2))
                chunk = .size
            case .trailers:
                guard let end = buffer.range(of: crlf) else { return out }
                let empty = end.lowerBound == buffer.startIndex
                buffer = Data(buffer[end.upperBound...])
                if empty { isComplete = true }
            }
        }
        return out
    }

    /// The request as it goes on the wire: one request, then the server
    /// closes the connection.
    public static func requestBytes(_ request: URLRequest) -> Data {
        let url = request.url
        var target = url?.path.isEmpty == false ? url!.path : "/"
        if let query = url?.query, !query.isEmpty { target += "?\(query)" }
        let body = request.httpBody ?? Data()
        var head = "\(request.httpMethod ?? "GET") \(target) HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n"
        for (name, value) in (request.allHTTPHeaderFields ?? [:]).sorted(by: { $0.key < $1.key })
        where !["host", "connection", "content-length"].contains(name.lowercased()) {
            head += "\(name): \(value)\r\n"
        }
        if !body.isEmpty || ["POST", "PUT", "DELETE"].contains(request.httpMethod ?? "GET") {
            head += "Content-Length: \(body.count)\r\n"
        }
        head += "\r\n"
        return Data(head.utf8) + body
    }
}

/// HTTP over the server's Unix socket, for small requests and for the
/// streamed audio alike.
public struct UnixSocketHTTP: AIVoiceHTTP, AIVoiceStreaming {
    /// The folder the socket is in.
    public let folder: URL
    public let name: String

    public init(folder: URL, name: String = AIVoiceLayout.socketName) {
        self.folder = folder
        self.name = name
    }

    public init(layout: AIVoiceLayout) {
        self.init(folder: layout.socketFolder)
    }

    public func send(_ request: URLRequest) async throws -> (Data, Int) {
        var body = Data()
        let status = StatusBox()
        for try await part in run(request, failOnError: false, status: { status.set($0) }) { body.append(part) }
        return (body, status.value)
    }

    public func stream(_ request: URLRequest) -> AsyncThrowingStream<Data, Error> {
        run(request, failOnError: true, status: { _ in })
    }

    /// The response body, piece by piece. With `failOnError`, an answer
    /// other than 200 throws with what the server said.
    private func run(_ request: URLRequest, failOnError: Bool,
                     status: @escaping @Sendable (Int) -> Void) -> AsyncThrowingStream<Data, Error> {
        let folder = self.folder
        let name = self.name
        return AsyncThrowingStream { continuation in
            let connection = Connection()
            let thread = Thread {
                do {
                    let fd = try Self.connect(folder: folder, name: name, timeout: request.timeoutInterval)
                    guard connection.adopt(fd) else { close(fd); throw CancellationError() }
                    defer { connection.close() }
                    try Self.writeAll(fd, AIVoiceHTTPParser.requestBytes(request))
                    var parser = AIVoiceHTTPParser()
                    var errorBody = Data()
                    var reported = false
                    var buffer = [UInt8](repeating: 0, count: 16 * 1024)
                    while !parser.isComplete {
                        let n = read(fd, &buffer, buffer.count)
                        if n < 0 {
                            if errno == EINTR { continue }
                            if connection.isCancelled { throw CancellationError() }
                            throw errno == EAGAIN ? AIVoiceError.timedOut : AIVoiceError.server(String(cString: strerror(errno)))
                        }
                        let pieces = n == 0 ? try parser.finish() : try parser.feed(Data(buffer[0..<n]))
                        if let code = parser.status, !reported {
                            reported = true
                            status(code)
                        }
                        for piece in pieces {
                            if failOnError, parser.status != 200 { errorBody.append(piece) } else { continuation.yield(piece) }
                        }
                        if n == 0 { break }
                    }
                    if failOnError, let code = parser.status, code != 200 {
                        throw AIVoiceError.server("HTTP \(code): \(String(decoding: errorBody.prefix(500), as: UTF8.self))")
                    }
                    continuation.finish()
                } catch {
                    continuation.finish(throwing: connection.isCancelled ? CancellationError() : error)
                }
            }
            thread.name = "AI voice socket"
            continuation.onTermination = { _ in connection.cancel() }
            thread.start()
        }
    }

    /// `sun_path` holds 104 bytes. A socket whose full path is longer
    /// (the extension's data folder is deep) is reached through a link that
    /// points at its folder, in a folder only this account owns: under the
    /// private temporary folder, or `/tmp/vitruvian-ai-voice-<uid>` when
    /// that is too long too. The socket itself stays in the data folder.
    public static func socketPath(folder: URL, name: String,
                                  temporary: URL = URL(fileURLWithPath: NSTemporaryDirectory(), isDirectory: true),
                                  shared: URL = URL(fileURLWithPath: "/tmp/vitruvian-ai-voice-\(getuid())", isDirectory: true)) throws -> String {
        let direct = folder.appendingPathComponent(name).path
        if direct.utf8.count < 104 { return direct }
        let digest = String(AIVoiceUV.sha256Hex(Data(folder.standardizedFileURL.path.utf8)).prefix(16))
        for links in [temporary.appendingPathComponent("vitruvian-ai-voice", isDirectory: true), shared] {
            let path = links.appendingPathComponent(digest).appendingPathComponent(name).path
            guard path.utf8.count < 104 else { continue }
            try link(folder, as: links.appendingPathComponent(digest), in: links)
            return path
        }
        throw AIVoiceError.server("the socket path is too long")
    }

    /// Points `link` at `folder`, in `links`, a 0700 folder this account owns.
    private static func link(_ folder: URL, as link: URL, in links: URL) throws {
        let fm = FileManager.default
        try fm.createDirectory(at: links, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        let attributes = try fm.attributesOfItem(atPath: links.path)
        guard (attributes[.ownerAccountID] as? NSNumber)?.uint32Value == getuid(),
              (attributes[.posixPermissions] as? Int).map({ $0 & 0o077 == 0 }) == true,
              attributes[.type] as? FileAttributeType == .typeDirectory else {
            throw AIVoiceError.server("\(links.path) is not this account's own private folder")
        }
        guard (try? fm.destinationOfSymbolicLink(atPath: link.path)) != folder.path else { return }
        let staging = links.appendingPathComponent(".\(link.lastPathComponent)-\(UUID().uuidString.prefix(8))")
        try fm.createSymbolicLink(atPath: staging.path, withDestinationPath: folder.path)
        guard rename(staging.path, link.path) == 0 else {
            try? fm.removeItem(at: staging)
            throw AIVoiceError.server("could not link to the speech server's folder")
        }
    }

    /// Connects to `folder/name`, with `timeout` on each read and write.
    static func connect(folder: URL, name: String, timeout: TimeInterval) throws -> Int32 {
        let path = try socketPath(folder: folder, name: name)
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { throw AIVoiceError.server("no socket") }
        var on: Int32 = 1
        setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
        var tv = timeval(tv_sec: Int(max(1, timeout.rounded(.up))), tv_usec: 0)
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
        setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        withUnsafeMutableBytes(of: &addr.sun_path) { raw in
            for (i, b) in path.utf8.enumerated() { raw[i] = b }
        }
        addr.sun_len = UInt8(MemoryLayout<sockaddr_un>.size)
        let result = withUnsafePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.connect(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        guard result == 0 else {
            let why = String(cString: strerror(errno))
            close(fd)
            throw AIVoiceError.server("cannot reach the speech server (\(why))")
        }
        return fd
    }

    static func writeAll(_ fd: Int32, _ data: Data) throws {
        try data.withUnsafeBytes { raw in
            var sent = 0
            while sent < raw.count {
                let n = write(fd, raw.baseAddress! + sent, raw.count - sent)
                if n < 0 {
                    if errno == EINTR { continue }
                    throw AIVoiceError.server("could not send the request (\(String(cString: strerror(errno))))")
                }
                sent += n
            }
        }
    }

    private final class StatusBox: @unchecked Sendable {
        private let lock = NSLock()
        private var code = 0
        var value: Int { lock.withLock { code } }
        func set(_ value: Int) { lock.withLock { code = value } }
    }

    /// The socket of one request, which a cancellation shuts.
    private final class Connection: @unchecked Sendable {
        private let lock = NSLock()
        private var fd: Int32 = -1
        private var cancelled = false

        var isCancelled: Bool { lock.withLock { cancelled } }

        func adopt(_ fd: Int32) -> Bool {
            lock.withLock {
                guard !cancelled else { return false }
                self.fd = fd
                return true
            }
        }

        func cancel() {
            lock.withLock {
                cancelled = true
                if fd >= 0 { shutdown(fd, SHUT_RDWR) }
            }
        }

        func close() {
            lock.withLock {
                if fd >= 0 { Darwin.close(fd) }
                fd = -1
            }
        }
    }
}
