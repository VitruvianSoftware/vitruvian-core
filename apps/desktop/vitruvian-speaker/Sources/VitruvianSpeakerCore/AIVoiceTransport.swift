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

/// A response body as it arrives. Unlike the `AsyncThrowingStream` it
/// wraps, whose loop simply ends when the task reading it is cancelled,
/// its loop throws `CancellationError` then: a cancelled request is never
/// taken for one that finished.
///
/// `cancel()` closes it from the reading side, whether or not anything is
/// waiting on it: for the server's stream that hangs up the socket, so the
/// server stops making audio. Dropping a reader that is not waiting does
/// not; the stream lives on with its producer.
public struct AIVoiceAudioStream: AsyncSequence, Sendable {
    public typealias Element = Data

    let base: AsyncThrowingStream<Data, Error>
    private let onCancel: @Sendable () -> Void

    /// `onCancel` is what `cancel()` does; by default, nothing.
    public init(_ base: AsyncThrowingStream<Data, Error>, onCancel: @escaping @Sendable () -> Void = {}) {
        self.base = base
        self.onCancel = onCancel
    }

    /// A stream fed through `build`'s continuation, whose `cancel()`
    /// finishes it, so its `onTermination` runs.
    public static func make(
        _ build: (AsyncThrowingStream<Data, Error>.Continuation) -> Void
    ) -> AIVoiceAudioStream {
        let (stream, continuation) = AsyncThrowingStream<Data, Error>.makeStream()
        build(continuation)
        return AIVoiceAudioStream(stream, onCancel: { continuation.finish() })
    }

    /// Stops it: no more is made or read.
    public func cancel() { onCancel() }

    public struct AsyncIterator: AsyncIteratorProtocol {
        var base: AsyncThrowingStream<Data, Error>.AsyncIterator

        public mutating func next() async throws -> Data? {
            let piece = try await base.next()
            if piece == nil { try Task.checkCancellation() }
            return piece
        }
    }

    public func makeAsyncIterator() -> AsyncIterator { AsyncIterator(base: base.makeAsyncIterator()) }
}

/// HTTP over the server's Unix socket, for small requests and for the
/// streamed audio alike.
public struct UnixSocketHTTP: AIVoiceHTTP, AIVoiceStreaming {
    /// The folder the socket is in.
    public let folder: URL
    public let name: String
    /// How long a read or write may wait, in place of the request's
    /// `timeoutInterval`; `.infinity` waits for as long as it takes. Nil, as
    /// the app has it, uses the request's. For tests about something other
    /// than the wait, which a busy machine would otherwise time out.
    let idleLimit: TimeInterval?

    public init(folder: URL, name: String = AIVoiceLayout.socketName) {
        self.init(folder: folder, name: name, idleLimit: nil)
    }

    init(folder: URL, name: String, idleLimit: TimeInterval?) {
        self.folder = folder
        self.name = name
        self.idleLimit = idleLimit
    }

    public init(layout: AIVoiceLayout) {
        self.init(folder: layout.socketFolder)
    }

    /// The whole answer. A cancellation throws `CancellationError`; it
    /// never returns what had arrived by then as if that were all of it.
    public func send(_ request: URLRequest) async throws -> (Data, Int) {
        var body = Data()
        let status = StatusBox()
        for try await part in run(request, failOnError: false, status: { status.set($0) }) {
            body.append(part)
        }
        return (body, status.value)
    }

    /// The answer as it arrives. A cancellation throws `CancellationError`
    /// from the loop reading it, so a cancelled announcement is never taken
    /// for one that finished.
    public func stream(_ request: URLRequest) -> AIVoiceAudioStream {
        run(request, failOnError: true, status: { _ in })
    }

    /// The response body, piece by piece. With `failOnError`, an answer
    /// other than 200 throws with what the server said. Its `cancel()`
    /// hangs up the socket.
    private func run(_ request: URLRequest, failOnError: Bool,
                     status: @escaping @Sendable (Int) -> Void) -> AIVoiceAudioStream {
        let folder = self.folder
        let name = self.name
        let timeout = idleLimit ?? request.timeoutInterval
        let connection = Connection()
        let body = AsyncThrowingStream<Data, Error> { continuation in
            let thread = Thread {
                do {
                    let fd = try Self.connect(folder: folder, name: name, timeout: timeout)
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
                    // A cancel shuts the socket, which reads as the end of a
                    // body that runs to the close: it is not the end.
                    if connection.isCancelled { throw CancellationError() }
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
        return AIVoiceAudioStream(body, onCancel: { connection.cancel() })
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
        let digest = linkName(for: folder)
        for links in AIVoiceSocketLinks(temporary: temporary, shared: shared).folders {
            let path = links.appendingPathComponent(digest).appendingPathComponent(name).path
            guard path.utf8.count < 104 else { continue }
            try link(folder, as: links.appendingPathComponent(digest), in: links)
            return path
        }
        throw AIVoiceError.server("the socket path is too long")
    }

    /// The name of the link to `folder`: a digest of its path.
    static func linkName(for folder: URL) -> String {
        String(AIVoiceUV.sha256Hex(Data(folder.standardizedFileURL.path.utf8)).prefix(16))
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

    /// Connects to `folder/name`, with `timeout` on each read and write
    /// (none when it is infinite).
    static func connect(folder: URL, name: String, timeout: TimeInterval) throws -> Int32 {
        let path = try socketPath(folder: folder, name: name)
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { throw AIVoiceError.server("no socket") }
        var on: Int32 = 1
        setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
        if timeout.isFinite {
            var tv = timeval(tv_sec: Int(max(1, timeout.rounded(.up))), tv_usec: 0)
            setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
            setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
        }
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

/// HTTP/1.1 streaming PCM and non-streaming request transport restricted strictly
/// to loopback (`127.0.0.1` / `localhost`) URLs, used for opt-in Colab SSH
/// port-forwarded TTS sessions.
public struct LoopbackHTTPStreamer: AIVoiceHTTP, AIVoiceStreaming, Sendable {
    private let configurationFactory: @Sendable () -> URLSessionConfiguration

    public init(configuration: (@Sendable () -> URLSessionConfiguration)? = nil) {
        self.configurationFactory = configuration ?? { Self.defaultConfiguration() }
    }

    public init(configuration: URLSessionConfiguration) {
        let copied = (configuration.copy() as? URLSessionConfiguration) ?? configuration
        self.configurationFactory = { copied }
    }

    public static func defaultConfiguration() -> URLSessionConfiguration {
        let config = URLSessionConfiguration.ephemeral
        config.connectionProxyDictionary = [:]
        config.httpCookieStorage = nil
        config.urlCache = nil
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        return config
    }

    /// Returns true only when `url` uses plain `http` on `127.0.0.1`, `localhost`,
    /// or `::1` with no embedded credentials.
    public static func isLoopbackURL(_ url: URL?) -> Bool {
        guard let url,
              let scheme = url.scheme?.lowercased(),
              scheme == "http",
              url.user == nil,
              url.password == nil,
              let host = url.host?.lowercased() else {
            return false
        }
        return host == "127.0.0.1" || host == "localhost" || host == "::1" || host == "[::1]"
    }

    public func send(_ request: URLRequest) async throws -> (Data, Int) {
        guard Self.isLoopbackURL(request.url) else {
            throw AIVoiceError.server("LoopbackHTTPStreamer refuses non-loopback URL: \(request.url?.absoluteString ?? "nil")")
        }
        let session = URLSession(configuration: configurationFactory())
        defer { session.finishTasksAndInvalidate() }
        do {
            let (data, response) = try await session.data(for: request)
            guard let http = response as? HTTPURLResponse else {
                throw AIVoiceError.server("Expected HTTP response from loopback TTS server.")
            }
            return (data, http.statusCode)
        } catch let urlError as URLError where urlError.code == .cancelled {
            throw CancellationError()
        } catch let urlError as URLError where urlError.code == .timedOut {
            throw AIVoiceError.timedOut
        }
    }

    public func stream(_ request: URLRequest) -> AIVoiceAudioStream {
        guard Self.isLoopbackURL(request.url) else {
            return AIVoiceAudioStream(AsyncThrowingStream { continuation in
                continuation.finish(
                    throwing: AIVoiceError.server(
                        "LoopbackHTTPStreamer refuses non-loopback URL: \(request.url?.absoluteString ?? "nil")"
                    )
                )
            })
        }

        let config = configurationFactory()
        let controller = LoopbackStreamController()
        let stream = AsyncThrowingStream<Data, Error> { continuation in
            let delegate = LoopbackStreamDelegate(continuation: continuation, controller: controller)
            let session = URLSession(configuration: config, delegate: delegate, delegateQueue: nil)
            let task = session.dataTask(with: request)
            controller.attach(task: task, session: session)
            continuation.onTermination = { _ in
                controller.cancel()
            }
            task.resume()
        }
        return AIVoiceAudioStream(stream, onCancel: { controller.cancel() })
    }

    private final class LoopbackStreamController: @unchecked Sendable {
        private let lock = NSLock()
        private var task: URLSessionDataTask?
        private var session: URLSession?
        private var cancelled = false

        var isCancelled: Bool { lock.withLock { cancelled } }

        func attach(task: URLSessionDataTask, session: URLSession) {
            let shouldCancel: Bool = lock.withLock {
                if cancelled { return true }
                self.task = task
                self.session = session
                return false
            }
            if shouldCancel {
                task.cancel()
                session.invalidateAndCancel()
            }
        }

        func cancel() {
            let pair: (URLSessionDataTask?, URLSession?) = lock.withLock {
                cancelled = true
                let t = task
                let s = session
                task = nil
                session = nil
                return (t, s)
            }
            pair.0?.cancel()
            pair.1?.invalidateAndCancel()
        }

        func finishSession() {
            let s: URLSession? = lock.withLock {
                let current = session
                task = nil
                session = nil
                return current
            }
            s?.finishTasksAndInvalidate()
        }
    }

    private final class LoopbackStreamDelegate: NSObject, URLSessionDataDelegate, @unchecked Sendable {
        private let continuation: AsyncThrowingStream<Data, Error>.Continuation
        private let controller: LoopbackStreamController
        private let lock = NSLock()
        private var statusCode: Int = 0
        private var errorBody = Data()

        init(continuation: AsyncThrowingStream<Data, Error>.Continuation, controller: LoopbackStreamController) {
            self.continuation = continuation
            self.controller = controller
        }

        func urlSession(
            _ session: URLSession,
            dataTask: URLSessionDataTask,
            didReceive response: URLResponse,
            completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
        ) {
            if let http = response as? HTTPURLResponse {
                lock.withLock { statusCode = http.statusCode }
            }
            completionHandler(.allow)
        }

        func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
            let code = lock.withLock { statusCode }
            if code == 200 {
                continuation.yield(data)
            } else {
                lock.withLock {
                    if errorBody.count < 512 {
                        errorBody.append(data.prefix(512 - errorBody.count))
                    }
                }
            }
        }

        func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
            defer { controller.finishSession() }
            if controller.isCancelled {
                continuation.finish(throwing: CancellationError())
                return
            }
            if let error {
                if let urlError = error as? URLError {
                    switch urlError.code {
                    case .cancelled:
                        continuation.finish(throwing: CancellationError())
                    case .timedOut:
                        continuation.finish(throwing: AIVoiceError.timedOut)
                    default:
                        continuation.finish(throwing: AIVoiceError.server(urlError.localizedDescription))
                    }
                } else {
                    continuation.finish(throwing: AIVoiceError.server(error.localizedDescription))
                }
                return
            }
            let (code, body) = lock.withLock { (statusCode, errorBody) }
            if code != 200 {
                let detail = String(decoding: body, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
                continuation.finish(throwing: AIVoiceError.server("HTTP \(code): \(detail)"))
            } else {
                continuation.finish()
            }
        }
    }
}

/// The folders `UnixSocketHTTP.socketPath` makes its short links in, and
/// their cleanup: the supervisor removes its runtime's link when it stops,
/// and at start sweeps links whose socket folder is gone (a data folder
/// deleted). Only this account's own links are touched: in a link folder
/// it owns and only it can enter, a symbolic link it owns, named as
/// `socketPath` names them.
public struct AIVoiceSocketLinks: Sendable, Equatable {
    /// The parent of `vitruvian-ai-voice`: the private temporary folder.
    public var temporary: URL
    /// `/tmp/vitruvian-ai-voice-<uid>`, for when the first is too deep.
    public var shared: URL

    public init(temporary: URL = URL(fileURLWithPath: NSTemporaryDirectory(), isDirectory: true),
                shared: URL = URL(fileURLWithPath: "/tmp/vitruvian-ai-voice-\(getuid())", isDirectory: true)) {
        self.temporary = temporary
        self.shared = shared
    }

    public static var standard: AIVoiceSocketLinks { AIVoiceSocketLinks() }

    public var folders: [URL] { [temporary.appendingPathComponent("vitruvian-ai-voice", isDirectory: true), shared] }

    /// Removes the link to `socketFolder`, where it points there.
    public func remove(linkTo socketFolder: URL) {
        let name = UnixSocketHTTP.linkName(for: socketFolder)
        for folder in folders where Self.isPrivate(folder) {
            let link = folder.appendingPathComponent(name)
            guard Self.isOurLink(link),
                  (try? FileManager.default.destinationOfSymbolicLink(atPath: link.path)) == socketFolder.path else { continue }
            unlink(link.path)
        }
    }

    /// Removes this account's links (and leftover staging links) whose
    /// folder is gone. Returns the paths removed.
    @discardableResult
    public func sweepDangling() -> [String] {
        let fm = FileManager.default
        var removed: [String] = []
        for folder in folders where Self.isPrivate(folder) {
            for name in (try? fm.contentsOfDirectory(atPath: folder.path)) ?? [] where Self.isLinkName(name) {
                let link = folder.appendingPathComponent(name)
                guard Self.isOurLink(link), !fm.fileExists(atPath: link.path) else { continue }
                if unlink(link.path) == 0 { removed.append(link.path) }
            }
        }
        return removed
    }

    /// `socketPath`'s names: 16 hex digits, or a staging name made from one.
    static func isLinkName(_ name: String) -> Bool {
        name.range(of: #"^([0-9a-f]{16}|\.[0-9a-f]{16}-[0-9A-F]{8})$"#, options: .regularExpression) != nil
    }

    /// A folder this account owns that nobody else can enter.
    static func isPrivate(_ folder: URL) -> Bool {
        var info = stat()
        guard lstat(folder.path, &info) == 0 else { return false }
        return info.st_mode & S_IFMT == S_IFDIR && info.st_uid == getuid() && info.st_mode & 0o077 == 0
    }

    /// A symbolic link this account owns (not followed).
    static func isOurLink(_ link: URL) -> Bool {
        var info = stat()
        guard lstat(link.path, &info) == 0 else { return false }
        return info.st_mode & S_IFMT == S_IFLNK && info.st_uid == getuid()
    }
}
