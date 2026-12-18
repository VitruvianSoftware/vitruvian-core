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

/// Authenticated HTTP client for `macagent` Slice 1 Continuity act endpoints.
public struct ContinuityClient: Sendable {
    public struct HTTPResponse: Sendable {
        public var status: Int
        public var body: Data

        public init(status: Int, body: Data) {
            self.status = status
            self.body = body
        }
    }

    public typealias Transport = @Sendable (
        _ method: String,
        _ url: URL,
        _ token: String,
        _ body: Data?
    ) -> Result<HTTPResponse, ContinuityError>

    public typealias HeaderTransport = @Sendable (
        _ method: String,
        _ url: URL,
        _ token: String,
        _ headers: [String: String],
        _ body: Data?
    ) -> Result<HTTPResponse, ContinuityError>

    public enum ContinuityError: Error, Equatable, Sendable {
        case missingToken
        case requestFailed(String)
        case serverError(status: Int, message: String)

        public var userMessage: String {
            switch self {
            case .missingToken:
                return "Mac helper token missing — pair or restart the Mac helper first."
            case .requestFailed(let msg):
                return msg
            case .serverError(_, let msg):
                return msg
            }
        }
    }

    public let baseURL: URL
    public let tokenURL: URL
    private let transport: Transport?
    private let headerTransport: HeaderTransport?

    public init(
        baseURL: URL = AgentPaths.baseURL,
        tokenURL: URL,
        transport: Transport? = nil,
        headerTransport: HeaderTransport? = nil
    ) {
        self.baseURL = baseURL
        self.tokenURL = tokenURL
        self.transport = transport
        self.headerTransport = headerTransport
    }

    public func pingPhone(message: String? = nil) -> Result<Void, ContinuityError> {
        var payload: [String: Any] = [:]
        if let message, !message.isEmpty {
            payload["message"] = message
        }
        return postJSON("/v1/phone/ping", object: payload).map { _ in () }
    }

    public func ringPhone(action: String = "start") -> Result<Bool, ContinuityError> {
        postJSON("/v1/phone/ring", object: ["action": action]).map { json in
            (json["ringing"] as? Bool) ?? (action == "start")
        }
    }

    public func shareFileToPhone(path: String) -> Result<String, ContinuityError> {
        postJSON("/v1/phone/share", object: ["kind": "file", "path": path]).map { json in
            (json["name"] as? String) ?? URL(fileURLWithPath: path).lastPathComponent
        }
    }

    public func shareURLToPhone(url: String) -> Result<Void, ContinuityError> {
        postJSON("/v1/phone/share", object: ["kind": "url", "url": url]).map { _ in () }
    }

    public func shareTextToPhone(text: String) -> Result<Void, ContinuityError> {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return .failure(.requestFailed("Copy or enter text to send to your phone first."))
        }
        return postJSON("/v1/phone/share", object: ["kind": "text", "text": text]).map { _ in () }
    }

    @discardableResult
    public func sendPhonePointerKey(_ key: String, deviceId: String? = nil) -> Result<Void, ContinuityError> {
        let trimmed = key.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return .failure(.requestFailed("Choose a phone navigation key first."))
        }
        return sendPhonePointer(["key": trimmed], deviceId: deviceId)
    }

    @discardableResult
    public func sendPhonePointerTap(
        x: Int,
        y: Int,
        longPress: Bool = false,
        deviceId: String? = nil
    ) -> Result<Void, ContinuityError> {
        var payload: [String: Any] = ["x": x, "y": y]
        if longPress {
            payload["long_press"] = true
        }
        return sendPhonePointer(payload, deviceId: deviceId)
    }

    @discardableResult
    public func sendPhonePointerSwipe(
        x1: Int,
        y1: Int,
        x2: Int,
        y2: Int,
        ms: Int? = nil,
        deviceId: String? = nil
    ) -> Result<Void, ContinuityError> {
        var payload: [String: Any] = ["x1": x1, "y1": y1, "x2": x2, "y2": y2]
        if let ms {
            payload["ms"] = ms
        }
        return sendPhonePointer(payload, deviceId: deviceId)
    }

    private func sendPhonePointer(_ payload: [String: Any], deviceId: String?) -> Result<Void, ContinuityError> {
        var body = payload
        if let deviceId {
            let trimmedId = deviceId.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmedId.isEmpty {
                body["device_id"] = trimmedId
            }
        }
        return postJSON("/v1/phone/pointer", object: body).map { _ in () }
    }

    public static func extractHTTPURL(from raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty,
              let url = URL(string: trimmed),
              let scheme = url.scheme?.lowercased(),
              (scheme == "http" || scheme == "https"),
              let host = url.host,
              !host.isEmpty
        else {
            return nil
        }
        return url.absoluteString
    }

    public func setPrimaryPhone(deviceId: String) -> Result<PhoneLink, ContinuityError> {
        let clean = deviceId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else {
            return .failure(.requestFailed("Select a connected phone first."))
        }
        return requestData(method: "POST", path: "/v1/phone/primary", object: ["device_id": clean]).flatMap { data in
            do {
                let decoded = try JSONDecoder().decode(PhoneLink.self, from: data)
                return .success(decoded)
            } catch {
                return .failure(.requestFailed("Mac helper returned an unreadable phone status response."))
            }
        }
    }

    @discardableResult
    public func sendPhoneKeyboard(
        text: String? = nil,
        key: String? = nil,
        clear: Bool = false,
        deviceId: String? = nil
    ) -> Result<String, ContinuityError> {
        var payload: [String: Any] = [:]
        if let text, !text.isEmpty {
            payload["text"] = text
        }
        if let key {
            let trimmedKey = key.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmedKey.isEmpty {
                payload["key"] = trimmedKey
            }
        }
        if clear {
            payload["clear"] = true
        }
        if let deviceId {
            let trimmedId = deviceId.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmedId.isEmpty {
                payload["device_id"] = trimmedId
            }
        }
        guard !payload.isEmpty else {
            return .failure(.requestFailed("Type text, choose a key, or select Clear first."))
        }
        return postJSON("/v1/phone/keyboard", object: payload).map { json in
            (json["mode"] as? String) ?? "sent"
        }
    }

    @discardableResult
    public func pushClipboardToPhone(text: String, sha256: String) -> Result<Bool, ContinuityError> {
        postJSON("/v1/phone/clipboard", object: ["text": text, "sha256": sha256]).map { json in
            (json["suppressed"] as? Bool) ?? false
        }
    }

    @discardableResult
    public func pushClipboardImageToPhone(
        data: Data,
        mime: String = "image/png",
        sha256: String
    ) -> Result<Bool, ContinuityError> {
        postJSON(
            "/v1/phone/clipboard/image",
            object: [
                "mime": mime,
                "base64": data.base64EncodedString(),
                "sha256": sha256,
            ]
        ).map { json in
            (json["suppressed"] as? Bool) ?? false
        }
    }

    @discardableResult
    public func setMacClipboardSync(enabled: Bool) -> Result<Void, ContinuityError> {
        postJSON("/v1/clipboard/sync", object: ["enabled": enabled]).map { _ in () }
    }

    public func dismissFindMac() -> Result<Void, ContinuityError> {
        postJSON("/v1/find-mac", object: ["action": "stop"]).map { _ in () }
    }

    private func readToken() -> String? {
        guard let data = try? Data(contentsOf: tokenURL) else { return nil }
        let tok = String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        return tok.isEmpty ? nil : tok
    }

    private func postJSON(_ path: String, object: [String: Any]) -> Result<[String: Any], ContinuityError> {
        requestJSON(method: "POST", path: path, object: object)
    }

    public func requestJSON(
        method: String,
        path: String,
        queryItems: [URLQueryItem] = [],
        object: [String: Any]? = nil
    ) -> Result<[String: Any], ContinuityError> {
        requestData(method: method, path: path, queryItems: queryItems, object: object).flatMap { data in
            let parsed = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
            return .success(parsed ?? [:])
        }
    }

    public func requestData(
        method: String,
        path: String,
        queryItems: [URLQueryItem] = [],
        object: [String: Any]? = nil
    ) -> Result<Data, ContinuityError> {
        let body: Data?
        if let object {
            guard let encoded = try? JSONSerialization.data(withJSONObject: object) else {
                return .failure(.requestFailed("Could not encode request."))
            }
            body = encoded
        } else {
            body = nil
        }
        return requestRawData(method: method, path: path, queryItems: queryItems, rawBody: body)
    }

    public func requestRawData(
        method: String,
        path: String,
        queryItems: [URLQueryItem] = [],
        rawBody: Data? = nil
    ) -> Result<Data, ContinuityError> {
        let headers = rawBody == nil ? [:] : ["Content-Type": "application/json"]
        return requestRawDataWithHeaders(
            method: method,
            path: path,
            queryItems: queryItems,
            headers: headers,
            rawBody: rawBody
        )
    }

    public func requestRawDataWithHeaders(
        method: String,
        path: String,
        queryItems: [URLQueryItem] = [],
        headers: [String: String] = [:],
        rawBody: Data? = nil
    ) -> Result<Data, ContinuityError> {
        guard let token = readToken() else {
            return .failure(.missingToken)
        }
        let clean = path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        var components = URLComponents(url: baseURL.appendingPathComponent(clean), resolvingAgainstBaseURL: false)
        if !queryItems.isEmpty {
            components?.queryItems = queryItems
        }
        guard let url = components?.url else {
            return .failure(.requestFailed("Invalid request URL."))
        }
        let responseResult: Result<HTTPResponse, ContinuityError>
        if let headerTransport {
            responseResult = headerTransport(method, url, token, headers, rawBody)
        } else if let transport {
            responseResult = transport(method, url, token, rawBody)
        } else {
            responseResult = Self.defaultRawTransport(method, url, token, headers, rawBody)
        }
        switch responseResult {
        case .failure(let err):
            return .failure(err)
        case .success(let resp):
            if (200..<300).contains(resp.status) {
                return .success(resp.body)
            }
            let parsed = (try? JSONSerialization.jsonObject(with: resp.body)) as? [String: Any]
            let msg = (parsed?["error"] as? String)
                ?? "Mac helper returned HTTP \(resp.status)."
            return .failure(.serverError(status: resp.status, message: msg))
        }
    }

    public static let defaultTransport: Transport = { method, url, token, body in
        let headers = body == nil ? [:] : ["Content-Type": "application/json"]
        return defaultRawTransport(method, url, token, headers, body)
    }

    public static let defaultRawTransport: HeaderTransport = { method, url, token, headers, body in
        var req = URLRequest(url: url)
        req.httpMethod = method
        req.timeoutInterval = 10
        req.cachePolicy = .reloadIgnoringLocalCacheData
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        for (k, v) in headers {
            req.setValue(v, forHTTPHeaderField: k)
        }
        if let body {
            req.httpBody = body
            if req.value(forHTTPHeaderField: "Content-Type") == nil {
                req.setValue("application/json", forHTTPHeaderField: "Content-Type")
            }
        }

        let box = SendableResultBox()
        let sem = DispatchSemaphore(value: 0)
        URLSession.shared.dataTask(with: req) { data, response, error in
            if let error {
                box.result = .failure(.requestFailed(error.localizedDescription))
            } else if let http = response as? HTTPURLResponse {
                box.result = .success(HTTPResponse(status: http.statusCode, body: data ?? Data()))
            } else {
                box.result = .failure(.requestFailed("No HTTP response from Mac helper."))
            }
            sem.signal()
        }.resume()
        if sem.wait(timeout: .now() + 12) == .timedOut {
            return .failure(.requestFailed("Timed out waiting for Mac helper."))
        }
        return box.result
    }
}

private final class SendableResultBox: @unchecked Sendable {
    var result: Result<ContinuityClient.HTTPResponse, ContinuityClient.ContinuityError> =
        .failure(.requestFailed("No response"))
}
