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
import RemoteMenuCore

public struct PhoneMediaSessionItem: Decodable, Equatable, Sendable {
    public var sessionId: String
    public var package: String
    public var app: String
    public var playing: Bool
    public var title: String
    public var artist: String
    public var album: String
    public var durationMs: Int64
    public var positionMs: Int64
    public var canSeek: Bool
    public var artworkBase64: String?
    public var artworkMime: String?

    public init(
        sessionId: String = "",
        package: String = "",
        app: String = "",
        playing: Bool = false,
        title: String = "",
        artist: String = "",
        album: String = "",
        durationMs: Int64 = 0,
        positionMs: Int64 = 0,
        canSeek: Bool = false,
        artworkBase64: String? = nil,
        artworkMime: String? = nil
    ) {
        self.sessionId = sessionId
        self.package = package
        self.app = app
        self.playing = playing
        self.title = title
        self.artist = artist
        self.album = album
        self.durationMs = durationMs
        self.positionMs = positionMs
        self.canSeek = canSeek
        self.artworkBase64 = artworkBase64
        self.artworkMime = artworkMime
    }

    enum CodingKeys: String, CodingKey {
        case package, app, playing, title, artist, album
        case sessionId = "session_id"
        case durationMs = "duration_ms"
        case positionMs = "position_ms"
        case canSeek = "can_seek"
        case artworkBase64 = "artwork_base64"
        case artworkMime = "artwork_mime"
    }
}

public struct PhoneMediaState: Decodable, Equatable, Sendable {
    public var available: Bool
    public var reason: String
    public var activeSessionId: String
    public var sessions: [PhoneMediaSessionItem]

    public init(
        available: Bool = false,
        reason: String = "",
        activeSessionId: String = "",
        sessions: [PhoneMediaSessionItem] = []
    ) {
        self.available = available
        self.reason = reason
        self.activeSessionId = activeSessionId
        self.sessions = sessions
    }

    public var primarySession: PhoneMediaSessionItem? {
        sessions.first(where: { $0.sessionId == activeSessionId })
            ?? sessions.first(where: \.playing)
            ?? sessions.first
    }

    enum CodingKeys: String, CodingKey {
        case available, reason, sessions
        case activeSessionId = "active_session_id"
    }
}

public struct PhoneVolumeStreamItem: Decodable, Equatable, Sendable {
    public var stream: String
    public var label: String
    public var percent: Int
    public var raw: Int
    public var max: Int
    public var muted: Bool

    public init(
        stream: String,
        label: String = "",
        percent: Int = 0,
        raw: Int = 0,
        max: Int = 100,
        muted: Bool = false
    ) {
        self.stream = stream
        self.label = label
        self.percent = percent
        self.raw = raw
        self.max = max
        self.muted = muted
    }

    public var displayLabel: String {
        if !label.isEmpty { return label }
        switch stream {
        case "music": return "Media"
        case "ring": return "Ring"
        case "notification": return "Notifications"
        case "alarm": return "Alarm"
        case "voice_call": return "Call"
        default: return stream.capitalized
        }
    }
}

public struct PhoneVolumeState: Decodable, Equatable, Sendable {
    public var streams: [PhoneVolumeStreamItem]

    public init(streams: [PhoneVolumeStreamItem] = []) {
        self.streams = streams
    }
}

/// Authenticated HTTP client for `macagent` Slice 3 endpoints (`/v1/phone/media`,
/// `/v1/phone/volume`, `/v1/phone/lock`, and `/v1/inhibit`).
public struct Slice3Client: Sendable {
    private let http: ContinuityClient

    public init(
        baseURL: URL = AgentPaths.baseURL,
        tokenURL: URL,
        transport: ContinuityClient.Transport? = nil
    ) {
        self.http = ContinuityClient(baseURL: baseURL, tokenURL: tokenURL, transport: transport)
    }

    public init(continuityClient: ContinuityClient) {
        self.http = continuityClient
    }

    public func fetchPhoneMedia(deviceId: String? = nil) -> Result<PhoneMediaState, ContinuityClient.ContinuityError> {
        let query = deviceId.flatMap { $0.isEmpty ? nil : [URLQueryItem(name: "device_id", value: $0)] } ?? []
        return decode(PhoneMediaState.self, method: "GET", path: "/v1/phone/media", queryItems: query)
    }

    public func controlPhoneMedia(
        action: String,
        sessionId: String? = nil,
        positionMs: Int64? = nil
    ) -> Result<PhoneMediaState, ContinuityClient.ContinuityError> {
        var obj: [String: Any] = ["action": action]
        if let sessionId, !sessionId.isEmpty { obj["session_id"] = sessionId }
        if let positionMs { obj["position_ms"] = positionMs }
        return decode(PhoneMediaState.self, method: "POST", path: "/v1/phone/media", object: obj)
    }

    public func fetchPhoneVolume(deviceId: String? = nil) -> Result<PhoneVolumeState, ContinuityClient.ContinuityError> {
        let query = deviceId.flatMap { $0.isEmpty ? nil : [URLQueryItem(name: "device_id", value: $0)] } ?? []
        return decode(PhoneVolumeState.self, method: "GET", path: "/v1/phone/volume", queryItems: query)
    }

    public func setPhoneVolume(
        stream: String,
        percent: Int? = nil,
        muted: Bool? = nil
    ) -> Result<PhoneVolumeState, ContinuityClient.ContinuityError> {
        var obj: [String: Any] = ["stream": stream]
        if let percent { obj["percent"] = max(0, min(100, percent)) }
        if let muted { obj["muted"] = muted }
        return decode(PhoneVolumeState.self, method: "POST", path: "/v1/phone/volume", object: obj)
    }

    public func lockPhone(deviceId: String? = nil) -> Result<Void, ContinuityClient.ContinuityError> {
        var obj: [String: Any] = [:]
        if let deviceId, !deviceId.isEmpty { obj["device_id"] = deviceId }
        return http.requestJSON(method: "POST", path: "/v1/phone/lock", object: obj).map { _ in () }
    }

    public func setInhibit(
        enabled: Bool,
        reason: String? = nil,
        ttlSeconds: Int? = nil
    ) -> Result<InhibitStatus, ContinuityClient.ContinuityError> {
        var obj: [String: Any] = ["enabled": enabled]
        if let reason, !reason.isEmpty { obj["reason"] = reason }
        if let ttlSeconds { obj["ttl_seconds"] = ttlSeconds }
        return decode(InhibitStatus.self, method: "POST", path: "/v1/inhibit", object: obj)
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
