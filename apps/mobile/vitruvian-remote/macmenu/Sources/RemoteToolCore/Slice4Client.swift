// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

import Foundation
import RemoteMenuCore

public struct MacCommandItem: Decodable, Equatable, Sendable {
    public var id: String
    public var name: String
    public var description: String
    public var kind: String

    public init(id: String = "", name: String = "", description: String = "", kind: String = "shell") {
        self.id = id
        self.name = name
        self.description = description
        self.kind = kind
    }
}

public struct MacCommandsState: Decodable, Equatable, Sendable {
    public var allowlistOnly: Bool
    public var configPath: String
    public var commands: [MacCommandItem]

    public init(allowlistOnly: Bool = false, configPath: String = "", commands: [MacCommandItem] = []) {
        self.allowlistOnly = allowlistOnly
        self.configPath = configPath
        self.commands = commands
    }

    enum CodingKeys: String, CodingKey {
        case commands
        case allowlistOnly = "allowlist_only"
        case configPath = "config_path"
    }
}

public struct MacCommandRunResult: Decodable, Equatable, Sendable {
    public var id: String
    public var name: String
    public var exitCode: Int
    public var stdout: String
    public var stderr: String

    enum CodingKeys: String, CodingKey {
        case id, name, stdout, stderr
        case exitCode = "exit_code"
    }
}

public struct PhoneShortcutItem: Decodable, Equatable, Sendable {
    public var id: String
    public var name: String
    public var description: String

    public init(id: String = "", name: String = "", description: String = "") {
        self.id = id
        self.name = name
        self.description = description
    }
}

public struct PhoneCommandsState: Decodable, Equatable, Sendable {
    public var commands: [PhoneShortcutItem]

    public init(commands: [PhoneShortcutItem] = []) {
        self.commands = commands
    }
}

public struct PhoneSafRoot: Decodable, Equatable, Sendable {
    public var rootId: String
    public var displayName: String
    public var treeUriHash: String
    public var writable: Bool

    public init(
        rootId: String = "",
        displayName: String = "",
        treeUriHash: String = "",
        writable: Bool = false
    ) {
        self.rootId = rootId
        self.displayName = displayName
        self.treeUriHash = treeUriHash
        self.writable = writable
    }

    enum CodingKeys: String, CodingKey {
        case writable
        case rootId = "root_id"
        case displayName = "display_name"
        case treeUriHash = "tree_uri_hash"
    }
}

public struct PhoneSafRootsState: Decodable, Equatable, Sendable {
    public var roots: [PhoneSafRoot]

    public init(roots: [PhoneSafRoot] = []) {
        self.roots = roots
    }
}

public struct PhoneSafEntry: Decodable, Equatable, Sendable {
    public var name: String
    public var isDir: Bool
    public var size: Int64
    public var mime: String
    public var modifiedMs: Int64

    public init(
        name: String = "",
        isDir: Bool = false,
        size: Int64 = 0,
        mime: String = "application/octet-stream",
        modifiedMs: Int64 = 0
    ) {
        self.name = name
        self.isDir = isDir
        self.size = size
        self.mime = mime
        self.modifiedMs = modifiedMs
    }

    enum CodingKeys: String, CodingKey {
        case name, size, mime
        case isDir = "is_dir"
        case modifiedMs = "modified_ms"
    }
}

public struct PhoneSafListState: Decodable, Equatable, Sendable {
    public var rootId: String
    public var path: String
    public var entries: [PhoneSafEntry]

    public init(rootId: String = "", path: String = "", entries: [PhoneSafEntry] = []) {
        self.rootId = rootId
        self.path = path
        self.entries = entries
    }

    enum CodingKeys: String, CodingKey {
        case path, entries
        case rootId = "root_id"
    }
}

public struct KdeConnectPeerItem: Decodable, Equatable, Sendable {
    public var deviceId: String
    public var name: String
    public var type: String
    public var address: String
    public var tcpPort: Int
    public var state: String
    public var verificationKey: String
    public var trusted: Bool
    public var batteryPercent: Int?
    public var batteryCharging: Bool?
    public var connectivityType: String?
    public var connectivitySignal: Int?
    public var volumePercent: Int?
    public var volumeMuted: Bool?

    public init(
        deviceId: String = "",
        name: String = "",
        type: String = "phone",
        address: String = "",
        tcpPort: Int = 1716,
        state: String = "unpaired",
        verificationKey: String = "",
        trusted: Bool = false,
        batteryPercent: Int? = nil,
        batteryCharging: Bool? = nil,
        connectivityType: String? = nil,
        connectivitySignal: Int? = nil,
        volumePercent: Int? = nil,
        volumeMuted: Bool? = nil
    ) {
        self.deviceId = deviceId
        self.name = name
        self.type = type
        self.address = address
        self.tcpPort = tcpPort
        self.state = state
        self.verificationKey = verificationKey
        self.trusted = trusted
        self.batteryPercent = batteryPercent
        self.batteryCharging = batteryCharging
        self.connectivityType = connectivityType
        self.connectivitySignal = connectivitySignal
        self.volumePercent = volumePercent
        self.volumeMuted = volumeMuted
    }

    enum CodingKeys: String, CodingKey {
        case name, type, address, state, trusted
        case deviceId = "device_id"
        case tcpPort = "tcp_port"
        case verificationKey = "verification_key"
        case batteryPercent = "battery_percent"
        case batteryCharging = "battery_charging"
        case connectivityType = "connectivity_type"
        case connectivitySignal = "connectivity_signal"
        case volumePercent = "volume_percent"
        case volumeMuted = "volume_muted"
    }
}

public struct KdeConnectPeersState: Decodable, Equatable, Sendable {
    public var enabled: Bool
    public var reason: String
    public var localDeviceId: String
    public var localDeviceName: String
    public var tcpPort: Int
    public var peers: [KdeConnectPeerItem]

    public init(
        enabled: Bool = false,
        reason: String = "",
        localDeviceId: String = "",
        localDeviceName: String = "",
        tcpPort: Int = 1716,
        peers: [KdeConnectPeerItem] = []
    ) {
        self.enabled = enabled
        self.reason = reason
        self.localDeviceId = localDeviceId
        self.localDeviceName = localDeviceName
        self.tcpPort = tcpPort
        self.peers = peers
    }

    enum CodingKeys: String, CodingKey {
        case enabled, reason, peers
        case localDeviceId = "local_device_id"
        case localDeviceName = "local_device_name"
        case tcpPort = "tcp_port"
    }
}

/// Authenticated Mac-helper client for Slice 4 endpoints: allow-listed commands,
/// SAF-scoped phone file browser, and opt-in KDE Connect LAN interop.
public final class Slice4Client: Sendable {
    private let http: ContinuityClient

    public init(continuityClient: ContinuityClient) {
        self.http = continuityClient
    }

    public func fetchCommands() -> Result<MacCommandsState, ContinuityClient.ContinuityError> {
        decode(MacCommandsState.self, method: "GET", path: "/v1/commands")
    }

    public func runCommand(id: String) -> Result<MacCommandRunResult, ContinuityClient.ContinuityError> {
        decode(MacCommandRunResult.self, method: "POST", path: "/v1/commands/run", object: ["id": id])
    }

    public func fetchPhoneCommands() -> Result<PhoneCommandsState, ContinuityClient.ContinuityError> {
        decode(PhoneCommandsState.self, method: "GET", path: "/v1/phone/commands")
    }

    public func runPhoneCommand(id: String) -> Result<[String: Any], ContinuityClient.ContinuityError> {
        http.requestJSON(method: "POST", path: "/v1/phone/commands/run", object: ["id": id])
    }

    public func fetchPhoneFileRoots() -> Result<PhoneSafRootsState, ContinuityClient.ContinuityError> {
        decode(PhoneSafRootsState.self, method: "GET", path: "/v1/phone/files/roots")
    }

    public func listPhoneFiles(
        rootId: String,
        path: String = ""
    ) -> Result<PhoneSafListState, ContinuityClient.ContinuityError> {
        var q = [URLQueryItem(name: "root_id", value: rootId)]
        if !path.isEmpty {
            q.append(URLQueryItem(name: "path", value: path))
        }
        return decode(PhoneSafListState.self, method: "GET", path: "/v1/phone/files/list", queryItems: q)
    }

    public func downloadPhoneFile(
        rootId: String,
        path: String
    ) -> Result<Data, ContinuityClient.ContinuityError> {
        http.requestData(
            method: "GET",
            path: "/v1/phone/files/download",
            queryItems: [
                URLQueryItem(name: "root_id", value: rootId),
                URLQueryItem(name: "path", value: path),
            ]
        )
    }

    public func uploadPhoneFile(
        rootId: String,
        dirPath: String,
        filename: String,
        data: Data
    ) -> Result<Void, ContinuityClient.ContinuityError> {
        let cleanDir = dirPath.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        let cleanName = filename.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        let relPath = cleanDir.isEmpty ? cleanName : "\(cleanDir)/\(cleanName)"
        return http.requestRawData(
            method: "POST",
            path: "/v1/phone/files/upload",
            queryItems: [
                URLQueryItem(name: "root_id", value: rootId),
                URLQueryItem(name: "path", value: relPath),
            ],
            rawBody: data
        ).map { _ in () }
    }

    public func deletePhoneFile(
        rootId: String,
        path: String
    ) -> Result<Void, ContinuityClient.ContinuityError> {
        http.requestData(
            method: "DELETE",
            path: "/v1/phone/files",
            queryItems: [
                URLQueryItem(name: "root_id", value: rootId),
                URLQueryItem(name: "path", value: path),
            ]
        ).map { _ in () }
    }

    public func fetchKdePeers() -> Result<KdeConnectPeersState, ContinuityClient.ContinuityError> {
        decode(KdeConnectPeersState.self, method: "GET", path: "/v1/kdeconnect/peers")
    }

    public func pairKdePeer(
        deviceId: String,
        action: String
    ) -> Result<KdeConnectPeerItem?, ContinuityClient.ContinuityError> {
        http.requestData(
            method: "POST",
            path: "/v1/kdeconnect/pair",
            object: ["device_id": deviceId, "action": action]
        ).flatMap { data in
            struct Resp: Decodable { let peer: KdeConnectPeerItem? }
            do {
                let decoded = try JSONDecoder().decode(Resp.self, from: data)
                return .success(decoded.peer)
            } catch {
                return .failure(.requestFailed("Could not decode pairing response from Mac helper."))
            }
        }
    }

    public func sendKdeAction(
        deviceId: String,
        action: String,
        params: [String: Any] = [:]
    ) -> Result<[String: Any], ContinuityClient.ContinuityError> {
        var payload = params
        payload["device_id"] = deviceId
        payload["action"] = action
        return http.requestJSON(method: "POST", path: "/v1/kdeconnect/action", object: payload)
    }

    public func shareUrlToKdePeer(
        deviceId: String,
        url: String
    ) -> Result<[String: Any], ContinuityClient.ContinuityError> {
        http.requestJSON(
            method: "POST",
            path: "/v1/kdeconnect/share",
            object: ["device_id": deviceId, "url": url]
        )
    }

    public func shareFileToKdePeer(
        deviceId: String,
        filename: String,
        data: Data
    ) -> Result<[String: Any], ContinuityClient.ContinuityError> {
        let cleanName = (filename as NSString).lastPathComponent
        return http.requestRawDataWithHeaders(
            method: "POST",
            path: "/v1/kdeconnect/share",
            headers: [
                "X-Device-Id": deviceId,
                "X-File-Name": cleanName,
                "Content-Type": "application/octet-stream",
            ],
            rawBody: data
        ).flatMap { bodyData in
            let parsed = (try? JSONSerialization.jsonObject(with: bodyData)) as? [String: Any]
            return .success(parsed ?? [:])
        }
    }

    private func decode<T: Decodable>(
        _ type: T.Type,
        method: String,
        path: String,
        queryItems: [URLQueryItem] = [],
        object: [String: Any]? = nil
    ) -> Result<T, ContinuityClient.ContinuityError> {
        http.requestData(method: method, path: path, queryItems: queryItems, object: object).flatMap { data in
            do {
                return .success(try JSONDecoder().decode(T.self, from: data))
            } catch {
                return .failure(.requestFailed("Could not decode response from Mac helper."))
            }
        }
    }
}
