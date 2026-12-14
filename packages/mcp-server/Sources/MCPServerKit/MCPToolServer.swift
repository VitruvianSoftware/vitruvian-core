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

/// A tools-only Model Context Protocol server over stdio: newline-delimited JSON-RPC 2.0,
/// answering `initialize`, `ping`, `tools/list` and `tools/call`, and nothing for
/// notifications. The Swift counterpart of the `vitruvian_mcp_server` crate in this package.
///
/// The server owns the protocol; the caller owns its tools: their descriptions (`tools`,
/// built with `tool(...)`) and what a call does (`call`, answering with `toolResult(...)`).
/// A bad argument is a tool result with `isError`, which the agent can read and act on; a
/// protocol error is a JSON-RPC error.
public struct MCPToolServer {
    /// Newest first: `initialize` answers with the client's version when it is one of these,
    /// and the first otherwise.
    public static let protocolVersions = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"]

    public static let parseError = -32700
    public static let invalidRequest = -32600
    public static let methodNotFound = -32601
    public static let invalidParams = -32602

    public var name: String
    public var title: String?
    public var version: String
    public var instructions: String?
    public var protocolVersions: [String]
    /// What `tools/list` answers.
    public var tools: [[String: Any]]
    /// Runs a tool by name with its arguments and answers its result.
    public var call: (_ name: String, _ arguments: [String: Any]) -> [String: Any]

    public init(name: String, title: String? = nil, version: String, instructions: String? = nil,
                protocolVersions: [String] = MCPToolServer.protocolVersions, tools: [[String: Any]],
                call: @escaping (_ name: String, _ arguments: [String: Any]) -> [String: Any]) {
        self.name = name
        self.title = title
        self.version = version
        self.instructions = instructions
        self.protocolVersions = protocolVersions
        self.tools = tools
        self.call = call
    }

    /// Answers each line from `readLine` until it returns nil (stdin closed). Nothing but
    /// protocol messages is written.
    public func serve(readLine: () -> String?, write: (String) -> Void) {
        while let line = readLine() {
            guard !line.trimmingCharacters(in: .whitespaces).isEmpty else { continue }
            if let reply = handle(line) { write(reply) }
        }
    }

    /// The answer to one JSON-RPC message, or nil when it needs none (a notification).
    public func handle(_ line: String) -> String? {
        guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)),
              let message = object as? [String: Any] else {
            return Self.errorReply(id: NSNull(), code: Self.parseError, message: "parse error")
        }
        guard let id = message["id"] else { return nil }
        guard let method = message["method"] as? String else {
            return Self.errorReply(id: id, code: Self.invalidRequest, message: "a request needs a method")
        }
        let params = message["params"] as? [String: Any] ?? [:]
        var result: [String: Any]
        switch method {
        case "initialize":
            var serverInfo: [String: Any] = ["name": name, "version": version]
            if let title { serverInfo["title"] = title }
            result = [
                "protocolVersion": Self.negotiateVersion(params["protocolVersion"] as? String,
                                                         supported: protocolVersions),
                "capabilities": ["tools": [String: Any]()],
                "serverInfo": serverInfo,
            ]
            if let instructions { result["instructions"] = instructions }
        case "ping":
            result = [:]
        case "tools/list":
            result = ["tools": tools]
        case "tools/call":
            guard let toolName = params["name"] as? String else {
                return Self.errorReply(id: id, code: Self.invalidParams, message: "tools/call needs a tool name")
            }
            guard tools.contains(where: { $0["name"] as? String == toolName }) else {
                return Self.errorReply(id: id, code: Self.invalidParams, message: "unknown tool '\(toolName)'")
            }
            result = call(toolName, params["arguments"] as? [String: Any] ?? [:])
        default:
            return Self.errorReply(id: id, code: Self.methodNotFound, message: "method '\(method)' not found")
        }
        return Self.encode(["jsonrpc": "2.0", "id": id, "result": result])
    }

    /// The client's version when the server speaks it, otherwise the server's newest.
    public static func negotiateVersion(_ asked: String?, supported: [String]) -> String {
        if let asked, supported.contains(asked) { return asked }
        return supported.first ?? protocolVersions[0]
    }

    /// A tool's description for `tools/list`.
    public static func tool(_ name: String, title: String, description: String, properties: [String: Any],
                            required: [String] = [], readOnly: Bool) -> [String: Any] {
        var schema: [String: Any] = ["type": "object", "properties": properties, "additionalProperties": false]
        if !required.isEmpty { schema["required"] = required }
        let annotations: [String: Any] = ["readOnlyHint": readOnly, "destructiveHint": false,
                                          "idempotentHint": true, "openWorldHint": false]
        return ["name": name, "title": title, "description": description, "inputSchema": schema,
                "annotations": annotations]
    }

    /// A tool's answer: one text block, flagged when it is an error the agent should read.
    public static func toolResult(_ text: String, isError: Bool = false) -> [String: Any] {
        ["content": [["type": "text", "text": text]], "isError": isError]
    }

    public static func errorReply(id: Any, code: Int, message: String) -> String? {
        let error: [String: Any] = ["code": code, "message": message]
        return encode(["jsonrpc": "2.0", "id": id, "error": error])
    }

    /// One line of JSON, keys sorted so replies are stable, and `/` left as it is (as the Rust
    /// crate's serde_json writes it) rather than escaped as `\/`.
    public static func encode(_ object: [String: Any]) -> String? {
        guard let data = try? JSONSerialization.data(withJSONObject: object,
                                                     options: [.sortedKeys, .withoutEscapingSlashes]) else { return nil }
        return String(decoding: data, as: UTF8.self)
    }
}
