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

    public func snapshot() async -> StatusSnapshot {
        let installed = FileManager.default.isExecutableFile(atPath: binaryURL.path)
        let (status, health): (Int?, AgentHealth?) = await fetch("/healthz")
        let state = StatusSnapshot.classify(installed: installed, status: status, health: health)
        var phone: PhoneLink?
        var tailnet: Bool?
        var findMac: FindMacStatus?
        var pauseMusic: PauseMusicStatus?
        var inhibit: InhibitStatus?
        if status != nil {
            let (_, p): (Int?, PhoneLink?) = await fetch("/v1/phone")
            phone = p
            let (_, fm): (Int?, FindMacStatus?) = await fetch("/v1/find-mac")
            findMac = fm
            let (_, pm): (Int?, PauseMusicStatus?) = await fetch("/v1/pausemusic")
            pauseMusic = pm
            let (_, inh): (Int?, InhibitStatus?) = await fetch("/v1/inhibit")
            inhibit = inh
            if let address = QRPairing.tailscaleAddress() {
                tailnet = await answers(on: address)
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
    public func snapshotSync() -> StatusSnapshot {
        let box = SendableBox<StatusSnapshot>()
        let sem = DispatchSemaphore(value: 0)
        Task.detached {
            box.value = await self.snapshot()
            sem.signal()
        }
        _ = sem.wait(timeout: .now() + 4.5)
        if let value = box.value {
            return value
        }
        let installed = FileManager.default.isExecutableFile(atPath: binaryURL.path)
        return StatusSnapshot(state: installed ? .down : .notInstalled)
    }

    /// The agent's own macOS permissions, from `GET /v1/permissions` (loopback
    /// only). Throws when the agent doesn't answer, refuses, or is too old to
    /// have the route, so the rows read "can't check".
    public func permissionReport() async throws -> HelperPermissionReport {
        var req = URLRequest(url: baseURL.appendingPathComponent("/v1/permissions"))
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
        guard let url = URL(string: "http://\(address):\(baseURL.port ?? 7411)/healthz") else { return false }
        var req = URLRequest(url: url)
        req.timeoutInterval = 2
        do {
            let (_, resp) = try await URLSession.shared.data(for: req)
            return (resp as? HTTPURLResponse) != nil
        } catch {
            return false
        }
    }

    private func fetch<T: Decodable>(_ path: String) async -> (Int?, T?) {
        var req = URLRequest(url: baseURL.appendingPathComponent(path))
        req.timeoutInterval = 2
        req.cachePolicy = .reloadIgnoringLocalCacheData
        do {
            let (data, resp) = try await URLSession.shared.data(for: req)
            let code = (resp as? HTTPURLResponse)?.statusCode
            return (code, try? JSONDecoder().decode(T.self, from: data))
        } catch {
            return (nil, nil)
        }
    }
}

private final class SendableBox<Value>: @unchecked Sendable {
    var value: Value?
}
