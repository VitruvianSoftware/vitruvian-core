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
//
// Shared by the standalone Vitruvian Code app and the Code feature of the
// Vitruvian desktop app. Written for Vitruvian and released under MIT by its
// copyright holder on 2026-10-09 (apps/desktop/vitruvian-atrium/UPSTREAM.md).

import Foundation

/// An embedded MCP App UI resource (`ui://...` with `text/html;profile=mcp-app`)
/// returned alongside a tool result.
public struct VitruvianMCPAppResource: Identifiable, Equatable, Sendable, Codable {
    public static let mimeType = "text/html;profile=mcp-app"
    public static let maxHTMLBytes = 512 * 1024

    public let id: String
    public let uri: String
    public let mimeType: String
    public let title: String?
    public let html: String
    public let toolName: String?
    public let toolOutputJSON: String?

    public init(
        id: String? = nil,
        uri: String,
        mimeType: String = VitruvianMCPAppResource.mimeType,
        title: String? = nil,
        html: String,
        toolName: String? = nil,
        toolOutputJSON: String? = nil
    ) {
        self.id = id ?? uri
        self.uri = uri
        self.mimeType = mimeType
        self.title = title
        self.html = html
        self.toolName = toolName
        self.toolOutputJSON = toolOutputJSON
    }

    /// True when `uri` is a `ui://` resource and `mimeType` is `text/html` carrying `profile=mcp-app`.
    public static func isMCPApp(uri: String, mimeType: String?) -> Bool {
        guard uri.trimmingCharacters(in: .whitespacesAndNewlines).lowercased().hasPrefix("ui://"),
              let mimeType else {
            return false
        }
        let parts = mimeType
            .split(separator: ";")
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() }
        guard parts.first == "text/html" else { return false }
        return parts.dropFirst().contains { part in
            part == "profile=mcp-app" || part == "profile=\"mcp-app\""
        }
    }

    /// Strict external-link allowlist: only `https://` URLs with a non-empty host may be opened.
    public static func isAllowedExternalLink(_ urlString: String) -> Bool {
        let trimmed = urlString.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let url = URL(string: trimmed),
              let scheme = url.scheme?.lowercased(),
              scheme == "https",
              let host = url.host,
              !host.isEmpty else {
            return false
        }
        return true
    }
}

/// Pure JSON-RPC bridge message router for the MCP Apps (`postMessage`) protocol between
/// a sandboxed `WKWebView` iframe and the Vitruvian Code host.
public enum VitruvianMCPAppBridge {
    public static let minHeight: Double = 180
    public static let defaultHeight: Double = 300
    public static let maxHeight: Double = 520

    public enum Action: Equatable, Sendable {
        /// Sends a serialized JSON-RPC reply or notification object back into the WebView.
        case postToApp(String)
        /// Resizes the inline WebView height cleanly within `[minHeight, maxHeight]`.
        case resize(Double)
        /// Opens a validated `https://` URL in the default browser.
        case openExternalURL(URL)
        /// App-initiated chat message / follow-up prompt notification.
        case sendUserMessage(String)
        /// App-initiated tool call request `{ name, arguments }` + optional JSON-RPC request ID.
        case toolCallRequested(id: ACPJSONValue?, name: String, arguments: [String: ACPJSONValue])
    }

    public static func clampedHeight(_ raw: Double) -> Double {
        guard raw.isFinite else { return defaultHeight }
        return min(max(raw, minHeight), maxHeight)
    }

    /// Handles one parsed JSON message posted by an embedded MCP App iframe.
    public static func handleIncomingMessage(
        _ payload: Any,
        resource: VitruvianMCPAppResource,
        isDark: Bool
    ) -> [Action] {
        guard JSONSerialization.isValidJSONObject(payload),
              let data = try? JSONSerialization.data(withJSONObject: payload),
              let decoded = try? JSONDecoder().decode(ACPJSONValue.self, from: data),
              case .object(let message) = decoded,
              let method = message["method"]?.stringValue else {
            return []
        }

        let rpcID = message["id"]
        let params = message["params"]?.objectValue ?? [:]

        switch method {
        case "ui/initialize":
            var actions: [Action] = []
            if let rpcID {
                let initResult: ACPJSONValue = .object([
                    "protocolVersion": .string("2026-01-26"),
                    "hostInfo": .object([
                        "name": .string("VitruvianCode"),
                        "version": .string("1.0"),
                    ]),
                    "hostCapabilities": .object([
                        "openLinks": .object([:]),
                        "serverTools": .object([:]),
                    ]),
                    "hostContext": .object([
                        "theme": .string(isDark ? "dark" : "light"),
                        "displayMode": .string("inline"),
                    ]),
                ])
                if let serialized = serializeResponse(id: rpcID, result: initResult) {
                    actions.append(.postToApp(serialized))
                }
            }
            if let output = resource.toolOutputJSON,
               let notification = serializeToolResultNotification(toolOutputJSON: output) {
                actions.append(.postToApp(notification))
            }
            return actions

        case "ui/size-change", "ui/notifications/size-changed":
            if let h = params["height"]?.doubleValue {
                return [.resize(clampedHeight(h))]
            }
            return []

        case "ui/open-link":
            if let rawURL = params["url"]?.stringValue,
               VitruvianMCPAppResource.isAllowedExternalLink(rawURL),
               let url = URL(string: rawURL) {
                return [.openExternalURL(url)]
            }
            return []

        case "ui/message":
            let text = params["text"]?.stringValue
                ?? params["content"]?.arrayValue?.compactMap { item in
                    item.objectValue?["text"]?.stringValue
                }.joined(separator: "\n")
            if let text, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                return [.sendUserMessage(text)]
            }
            return []

        case "tools/call":
            guard let name = params["name"]?.stringValue, !name.isEmpty else {
                return []
            }
            let args = params["arguments"]?.objectValue ?? [:]
            return [.toolCallRequested(id: rpcID, name: name, arguments: args)]

        default:
            if let rpcID,
               let err = serializeError(id: rpcID, code: -32601, message: "Method not supported: \(method)") {
                return [.postToApp(err)]
            }
            return []
        }
    }

    public static func serializeToolResultNotification(toolOutputJSON: String) -> String? {
        var structured: ACPJSONValue?
        let trimmed = toolOutputJSON.trimmingCharacters(in: .whitespacesAndNewlines)
        if (trimmed.hasPrefix("{") || trimmed.hasPrefix("[")),
           let data = trimmed.data(using: .utf8),
           let parsed = try? JSONDecoder().decode(ACPJSONValue.self, from: data) {
            structured = parsed
        }
        var resultObj: [String: ACPJSONValue] = [
            "content": .array([
                .object([
                    "type": .string("text"),
                    "text": .string(toolOutputJSON),
                ])
            ])
        ]
        if let structured {
            resultObj["structuredContent"] = structured
        }
        return serializeNotification(method: "ui/notifications/tool-result", params: .object(resultObj))
    }

    public static func serializeResponse(id: ACPJSONValue, result: ACPJSONValue) -> String? {
        encodeJSON(.object([
            "jsonrpc": .string("2.0"),
            "id": id,
            "result": result,
        ]))
    }

    public static func serializeError(id: ACPJSONValue, code: Int, message: String) -> String? {
        encodeJSON(.object([
            "jsonrpc": .string("2.0"),
            "id": id,
            "error": .object([
                "code": .int(code),
                "message": .string(message),
            ]),
        ]))
    }

    public static func serializeNotification(method: String, params: ACPJSONValue) -> String? {
        encodeJSON(.object([
            "jsonrpc": .string("2.0"),
            "method": .string(method),
            "params": params,
        ]))
    }

    private static func encodeJSON(_ value: ACPJSONValue) -> String? {
        guard let data = try? JSONEncoder().encode(value) else { return nil }
        return String(data: data, encoding: .utf8)
    }
}
