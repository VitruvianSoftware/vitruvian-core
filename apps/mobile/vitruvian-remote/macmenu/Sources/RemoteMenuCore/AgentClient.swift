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
import MacPermissions

/// Reads the agent's two read-tier endpoints. Read-only on purpose: it never
/// touches the bearer token, so this app holds no credential of its own.
public struct AgentClient: Sendable {
    public var baseURL: URL
    public var paths: AgentPaths
    public var binaryURL: URL
    /// Where the newest phone app version comes from (the signed update feed).
    public var feed: PhoneAppFeedCache

    public init(
        baseURL: URL = AgentPaths.baseURL,
        paths: AgentPaths = AgentPaths(),
        feed: PhoneAppFeedCache = .shared
    ) {
        self.baseURL = baseURL
        self.paths = paths
        self.binaryURL = paths.binary
        self.feed = feed
    }

    public init(baseURL: URL = AgentPaths.baseURL, binaryURL: URL, feed: PhoneAppFeedCache = .shared) {
        self.baseURL = baseURL
        self.paths = AgentPaths()
        self.binaryURL = binaryURL
        self.feed = feed
    }

    public func snapshot(checkTailnet: Bool = true, fallbackTailnet: Bool? = nil) async -> StatusSnapshot {
        let (state, health, phone, tailnet, findMac, pauseMusic, inhibit) = await withCheckedContinuation {
            (cont: CheckedContinuation<(AgentState, AgentHealth?, PhoneLink?, Bool?, FindMacStatus?, PauseMusicStatus?, InhibitStatus?), Never>) in
            DispatchQueue.global(qos: .userInitiated).async {
                cont.resume(returning: self.readAgentComponentsSync(
                    checkTailnet: checkTailnet,
                    fallbackTailnet: fallbackTailnet
                ))
            }
        }
        // Only worth knowing while a phone is linked; never waits on the network.
        let latest = phone?.connected == true ? await feed.latest() : nil
        return StatusSnapshot(
            state: state,
            health: health,
            phone: phone,
            tailnetReachable: tailnet,
            latestPhoneApp: latest,
            findMac: findMac,
            pauseMusic: pauseMusic,
            inhibit: inhibit
        )
    }

    /// Synchronous snapshot for the single-threaded Vitruvian tool loop.
    public func snapshotSync(checkTailnet: Bool = true, fallbackTailnet: Bool? = nil) -> StatusSnapshot {
        let (state, health, phone, tailnet, findMac, pauseMusic, inhibit) = readAgentComponentsSync(
            checkTailnet: checkTailnet,
            fallbackTailnet: fallbackTailnet
        )
        let latest: String?
        if phone?.connected == true {
            let box = SendableStringBox()
            let sem = DispatchSemaphore(value: 0)
            let feed = self.feed
            Task.detached {
                box.value = await feed.latest()
                sem.signal()
            }
            _ = sem.wait(timeout: .now() + 1.0)
            latest = box.value
        } else {
            latest = nil
        }
        return StatusSnapshot(
            state: state,
            health: health,
            phone: phone,
            tailnetReachable: tailnet,
            latestPhoneApp: latest,
            findMac: findMac,
            pauseMusic: pauseMusic,
            inhibit: inhibit
        )
    }

    private func readAgentComponentsSync(
        checkTailnet: Bool,
        fallbackTailnet: Bool?
    ) -> (AgentState, AgentHealth?, PhoneLink?, Bool?, FindMacStatus?, PauseMusicStatus?, InhibitStatus?) {
        let installed = FileManager.default.isExecutableFile(atPath: binaryURL.path)
        let (status, health): (Int?, AgentHealth?) = fetchSync("/healthz")
        let state = StatusSnapshot.classify(installed: installed, status: status, health: health)
        var phone: PhoneLink?
        var tailnet: Bool? = fallbackTailnet
        var findMac: FindMacStatus?
        var pauseMusic: PauseMusicStatus?
        var inhibit: InhibitStatus?
        if status != nil {
            let (_, p): (Int?, PhoneLink?) = fetchSync("/v1/phone")
            phone = p
            let (_, fm): (Int?, FindMacStatus?) = fetchSync("/v1/find-mac")
            findMac = fm
            let (_, pm): (Int?, PauseMusicStatus?) = fetchSync("/v1/pausemusic")
            pauseMusic = pm
            let (_, inh): (Int?, InhibitStatus?) = fetchSync("/v1/inhibit")
            inhibit = inh
            if checkTailnet {
                if let address = QRPairing.tailscaleAddress() {
                    tailnet = answersSync(on: address)
                } else {
                    tailnet = nil
                }
            }
        } else {
            tailnet = nil
        }
        return (state, health, phone, tailnet, findMac, pauseMusic, inhibit)
    }

    /// The agent's own macOS permissions, from `GET /v1/permissions` (loopback
    /// only). Throws when the agent doesn't answer, refuses, or is too old to
    /// have the route, so the rows read "can't check".
    public func permissionReport() async throws -> HelperPermissionReport {
        let url = baseURL.appendingPathComponent("/v1/permissions")
        if url.scheme?.lowercased() == "http" {
            let (status, data) = try await Self.httpGetAsync(url: url, timeout: 2)
            return try Self.decodePermissionReport(data, status: status)
        }
        var req = URLRequest(url: url)
        req.timeoutInterval = 2
        req.cachePolicy = .reloadIgnoringLocalCacheData
        let (data, resp) = try await URLSession.shared.data(for: req)
        return try Self.decodePermissionReport(data, status: (resp as? HTTPURLResponse)?.statusCode ?? 0)
    }

    public struct PermissionReportError: Error, Equatable {
        public let status: Int

        public init(status: Int) {
            self.status = status
        }
    }

    /// One read of `/v1/permissions`, told apart enough for the menu: a
    /// report, an agent from before the route (it answers 404), or no answer.
    public enum PermissionFetch: Equatable, Sendable {
        case report(HelperPermissionReport)
        case tooOld
        case unreachable
    }

    public func fetchPermissions() async -> PermissionFetch {
        do {
            return .report(try await permissionReport())
        } catch {
            return Self.permissionFetch(for: error)
        }
    }

    /// What a failed read means: a 404 is an agent too old to have the route;
    /// anything else (refused, timed out, a garbled reply) is no answer.
    public static func permissionFetch(for error: Error) -> PermissionFetch {
        if let refused = error as? PermissionReportError, refused.status == 404 { return .tooOld }
        return .unreachable
    }

    /// The report in a `/v1/permissions` reply; an error for any status but 200.
    public static func decodePermissionReport(_ data: Data, status: Int) throws -> HelperPermissionReport {
        guard status == 200 else { throw PermissionReportError(status: status) }
        return try JSONDecoder().decode(HelperPermissionReport.self, from: data)
    }

    /// Whether the agent answers /healthz on `address` -- the phone's view of it.
    public func answers(on address: String) async -> Bool {
        await withCheckedContinuation { cont in
            DispatchQueue.global(qos: .userInitiated).async {
                cont.resume(returning: self.answersSync(on: address))
            }
        }
    }

    private func answersSync(on address: String) -> Bool {
        guard let url = URL(string: "http://\(address):\(baseURL.port ?? 7411)/healthz") else { return false }
        return (try? Self.httpGetSync(url: url, timeout: 2)) != nil
    }

    private func fetchSync<T: Decodable>(_ path: String) -> (Int?, T?) {
        let url = baseURL.appendingPathComponent(path)
        if url.scheme?.lowercased() == "http" {
            guard let (code, data) = try? Self.httpGetSync(url: url, timeout: 2) else {
                return (nil, nil)
            }
            return (code, try? JSONDecoder().decode(T.self, from: data))
        }
        var req = URLRequest(url: url)
        req.timeoutInterval = 2
        req.cachePolicy = .reloadIgnoringLocalCacheData
        let sem = DispatchSemaphore(value: 0)
        let box = SendableHTTPBox()
        URLSession.shared.dataTask(with: req) { data, resp, _ in
            box.status = (resp as? HTTPURLResponse)?.statusCode
            box.data = data
            sem.signal()
        }.resume()
        _ = sem.wait(timeout: .now() + 2.5)
        guard let code = box.status, let data = box.data else { return (nil, nil) }
        return (code, try? JSONDecoder().decode(T.self, from: data))
    }

    private static func httpGetAsync(url: URL, timeout: TimeInterval) async throws -> (Int, Data) {
        try await withCheckedThrowingContinuation { cont in
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    cont.resume(returning: try httpGetSync(url: url, timeout: timeout))
                } catch {
                    cont.resume(throwing: error)
                }
            }
        }
    }

    /// Plain HTTP/1.1 GET over BSD sockets for loopback/Tailscale polling so
    /// periodic polls never allocate `URLSession` / `Network.framework`
    /// connections (macOS 27.3 `TCPMetadata` retains an 816 B cycle per TCP flow).
    public static func httpGetSync(url: URL, timeout: TimeInterval = 2.0) throws -> (status: Int, body: Data) {
        guard url.scheme?.lowercased() == "http",
              let host = url.host,
              !host.isEmpty
        else {
            throw URLError(.unsupportedURL)
        }
        let port = url.port ?? 80
        let rawPath = url.path.isEmpty ? "/" : url.path
        let target = url.query.map { "\(rawPath)?\($0)" } ?? rawPath
        let hostHeader = host.contains(":") ? "[\(host)]:\(port)" : "\(host):\(port)"
        let requestText = "GET \(target) HTTP/1.1\r\nHost: \(hostHeader)\r\nConnection: close\r\nAccept: application/json\r\n\r\n"

        var hints = addrinfo()
        hints.ai_family = AF_UNSPEC
        hints.ai_socktype = SOCK_STREAM
        var resultList: UnsafeMutablePointer<addrinfo>?
        guard getaddrinfo(host, String(port), &hints, &resultList) == 0, let head = resultList else {
            throw URLError(.cannotFindHost)
        }
        defer { freeaddrinfo(head) }

        let deadline = Date().addingTimeInterval(max(0.1, timeout))
        var cursor: UnsafeMutablePointer<addrinfo>? = head
        while let entry = cursor {
            cursor = entry.pointee.ai_next
            let fd = Darwin.socket(entry.pointee.ai_family, entry.pointee.ai_socktype, entry.pointee.ai_protocol)
            guard fd >= 0 else { continue }
            defer { Darwin.close(fd) }

            var noSigPipe: Int32 = 1
            _ = Darwin.setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &noSigPipe, socklen_t(MemoryLayout<Int32>.size))

            let currentFlags = Darwin.fcntl(fd, F_GETFL, 0)
            guard currentFlags >= 0, Darwin.fcntl(fd, F_SETFL, currentFlags | O_NONBLOCK) == 0 else { continue }

            let connRC = Darwin.connect(fd, entry.pointee.ai_addr, entry.pointee.ai_addrlen)
            if connRC != 0 {
                if errno != EINPROGRESS { continue }
                guard waitPoll(fd: fd, events: Int16(POLLOUT), deadline: deadline) else { continue }
                var soErr: Int32 = 0
                var len = socklen_t(MemoryLayout<Int32>.size)
                guard Darwin.getsockopt(fd, SOL_SOCKET, SO_ERROR, &soErr, &len) == 0, soErr == 0 else { continue }
            }

            let requestBytes = Array(requestText.utf8)
            var sent = 0
            while sent < requestBytes.count {
                guard waitPoll(fd: fd, events: Int16(POLLOUT), deadline: deadline) else {
                    throw URLError(.timedOut)
                }
                let n = requestBytes.withUnsafeBytes { ptr -> Int in
                    guard let base = ptr.baseAddress else { return -1 }
                    return Darwin.send(fd, base.advanced(by: sent), requestBytes.count - sent, 0)
                }
                if n > 0 {
                    sent += n
                } else if n < 0 && (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) {
                    continue
                } else {
                    throw URLError(.networkConnectionLost)
                }
            }

            var rawResponse = Data()
            let maxBytes = 4 * 1024 * 1024
            var buf = [UInt8](repeating: 0, count: 16 * 1024)
            while rawResponse.count < maxBytes {
                guard waitPoll(fd: fd, events: Int16(POLLIN), deadline: deadline) else {
                    throw URLError(.timedOut)
                }
                let n = buf.withUnsafeMutableBytes { ptr -> Int in
                    guard let base = ptr.baseAddress else { return -1 }
                    return Darwin.recv(fd, base, ptr.count, 0)
                }
                if n > 0 {
                    rawResponse.append(buf, count: n)
                } else if n == 0 {
                    break
                } else if errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR {
                    continue
                } else {
                    break
                }
            }
            return try parseHTTPResponse(rawResponse)
        }
        throw URLError(.cannotConnectToHost)
    }

    private static func waitPoll(fd: Int32, events: Int16, deadline: Date) -> Bool {
        while true {
            let remainingMs = Int32(ceil(deadline.timeIntervalSinceNow * 1000))
            if remainingMs <= 0 { return false }
            var pfd = pollfd(fd: fd, events: events, revents: 0)
            let rc = Darwin.poll(&pfd, 1, remainingMs)
            if rc > 0 {
                return (pfd.revents & (events | Int16(POLLERR) | Int16(POLLHUP) | Int16(POLLNVAL))) != 0
            }
            if rc == 0 { return false }
            if errno != EINTR { return false }
        }
    }

    private static func parseHTTPResponse(_ raw: Data) throws -> (status: Int, body: Data) {
        let separator = Data("\r\n\r\n".utf8)
        let altSeparator = Data("\n\n".utf8)
        let headerRange: Range<Data.Index>
        let sepLen: Int
        if let range = raw.range(of: separator) {
            headerRange = raw.startIndex..<range.lowerBound
            sepLen = 4
        } else if let range = raw.range(of: altSeparator) {
            headerRange = raw.startIndex..<range.lowerBound
            sepLen = 2
        } else {
            throw URLError(.badServerResponse)
        }

        let headerText = String(decoding: raw[headerRange], as: UTF8.self)
        let lines = headerText.components(separatedBy: CharacterSet.newlines).filter { !$0.isEmpty }
        guard let statusLine = lines.first else { throw URLError(.badServerResponse) }
        let parts = statusLine.split(separator: " ", maxSplits: 2)
        guard parts.count >= 2, parts[0].hasPrefix("HTTP/"), let status = Int(parts[1]) else {
            throw URLError(.badServerResponse)
        }

        var contentLength: Int?
        var isChunked = false
        for line in lines.dropFirst() {
            guard let colon = line.firstIndex(of: ":") else { continue }
            let key = line[..<colon].trimmingCharacters(in: .whitespaces).lowercased()
            let value = line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
            if key == "content-length", let n = Int(value), n >= 0 {
                contentLength = n
            } else if key == "transfer-encoding", value.lowercased().contains("chunked") {
                isChunked = true
            }
        }

        let bodyStart = headerRange.upperBound + sepLen
        var body = bodyStart <= raw.endIndex ? Data(raw[bodyStart...]) : Data()
        if isChunked {
            body = decodeChunkedBody(body)
        } else if let contentLength, body.count > contentLength {
            body = body.prefix(contentLength)
        }
        return (status, body)
    }

    private static func decodeChunkedBody(_ data: Data) -> Data {
        var out = Data()
        var index = data.startIndex
        let crlf = Data("\r\n".utf8)
        while index < data.endIndex {
            guard let lineEnd = data.range(of: crlf, in: index..<data.endIndex) else { break }
            let sizeStr = String(decoding: data[index..<lineEnd.lowerBound], as: UTF8.self)
                .split(separator: ";").first.map(String.init) ?? ""
            guard let size = Int(sizeStr.trimmingCharacters(in: .whitespaces), radix: 16), size >= 0 else { break }
            if size == 0 { break }
            let chunkStart = lineEnd.upperBound
            let chunkEnd = min(data.endIndex, chunkStart + size)
            out.append(data[chunkStart..<chunkEnd])
            index = min(data.endIndex, chunkEnd + 2)
        }
        return out
    }
}

private final class SendableStringBox: @unchecked Sendable {
    var value: String?
}

private final class SendableHTTPBox: @unchecked Sendable {
    var status: Int?
    var data: Data?
}
