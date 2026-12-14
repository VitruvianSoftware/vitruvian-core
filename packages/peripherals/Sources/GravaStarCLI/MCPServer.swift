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

import CompXProtocol
import Foundation
import MCPServerKit
import StatusSignals

/// `gravastar-mouse mcp`: the same commands as the command line, offered to an
/// AI agent as Model Context Protocol tools over stdio. The protocol itself
/// (newline-delimited JSON-RPC 2.0: `initialize`, `ping`, `tools/list` and
/// `tools/call`) is `MCPToolServer` from //packages/mcp-server; this type
/// brings the tools and what a call does.
///
/// Each tool call becomes a command line, parsed by `CLI.parse` (so the tools
/// and the CLI accept exactly the same values) and run by `CLIRunner` with its
/// output captured. Nothing but protocol messages reaches stdout.
public struct MCPServer {
    public static let name = "gravastar-mouse"

    public var runner: CLIRunner
    /// The global `--baseline` the server was started with, if any.
    public var baselinePath: String?

    public init(runner: CLIRunner, baselinePath: String? = nil) {
        self.runner = runner
        self.baselinePath = baselinePath
    }

    /// The protocol side: the shared tools-only server, answering with these
    /// tools. Built on demand, so it always calls the current `runner`.
    var protocolServer: MCPToolServer {
        MCPToolServer(name: Self.name, version: CLI.version, instructions: Self.instructions,
                      tools: Self.tools, call: call)
    }

    /// Reads messages until `readLine` returns nil (stdin closed), answering
    /// each request on `write`. Notifications get no answer.
    public func serve(readLine: () -> String?, write: (String) -> Void) {
        protocolServer.serve(readLine: readLine, write: write)
    }

    /// Answers one JSON-RPC message, or nil when it needs no answer.
    public func handle(_ line: String) -> String? {
        protocolServer.handle(line)
    }

    // MARK: - Tools

    /// Runs one tool. A bad argument or a missing mouse is a tool error the
    /// agent can read and act on, not a protocol error.
    func call(_ name: String, _ arguments: [String: Any]) -> [String: Any] {
        let line: [String]
        do {
            line = try Self.commandLine(for: name, arguments)
        } catch {
            return MCPToolServer.toolResult("\(error)", isError: true)
        }
        let invocation: Invocation
        do {
            invocation = try CLI.parse(line)
        } catch {
            return MCPToolServer.toolResult("\(error)", isError: true)
        }
        let captured = Captured()
        var quiet = runner
        quiet.out = { captured.out.append($0) }
        quiet.err = { captured.err.append($0) }
        let code = quiet.run(Invocation(command: invocation.command, trace: false,
                                        baselinePath: baselinePath ?? invocation.baselinePath))
        let text = (code == 0 ? captured.out : captured.err + captured.out).joined(separator: "\n")
        return MCPToolServer.toolResult(text.isEmpty ? (code == 0 ? "ok" : "failed") : text, isError: code != 0)
    }

    /// The command line a tool call stands for. Values are passed through as
    /// text, so `CLI.parse` is what validates them.
    static func commandLine(for name: String, _ arguments: [String: Any]) throws -> [String] {
        func text(_ key: String) -> String? {
            switch arguments[key] {
            case let value as String: return value
            case let value as NSNumber: return value.stringValue
            default: return nil
            }
        }
        func required(_ key: String) throws -> String {
            guard let value = text(key) else { throw UsageError("\(name) needs '\(key)'") }
            return value
        }
        func options(_ keys: String...) -> [String] {
            keys.flatMap { key in text(key).map { ["--\(key)", $0] } ?? [] }
        }
        switch name {
        case "mouse_status": return ["status", "--json"]
        case "mouse_signal": return ["signal", try required("signal")]
        case "mouse_restore": return ["restore"]
        case "mouse_color": return ["color", try required("color")] + options("brightness")
        case "mouse_breathe": return ["breathe", try required("color")] + options("speed", "brightness")
        case "mouse_rainbow": return ["rainbow"] + options("speed", "brightness")
        case "mouse_off": return ["off"]
        default: throw UsageError("unknown tool '\(name)'")
        }
    }

    static let instructions = """
    Controls the RGB light of a GravaStar mouse attached to this Mac. Use mouse_signal to show \
    status (working while you run something, then success or failure), and mouse_restore to put \
    back the person's own lighting afterwards. A missing mouse is normal (the laptop may be \
    undocked): the tool reports it and nothing else happens.
    """

    static var tools: [[String: Any]] {
        let level: [String: Any] = ["type": "integer", "minimum": 0, "maximum": 9]
        let color: [String: Any] = [
            "type": "string",
            "description": "A name (\(RGBNames.list)) or hex such as #00ffcc.",
        ]
        let signal: [String: Any] = ["type": "string", "enum": StatusSignal.allCases.map(\.rawValue)]
        return [
            MCPToolServer.tool("mouse_status", title: "Read mouse lighting",
                               description: "The mouse's current lighting as JSON: mode, color, speed and brightness.",
                               properties: [:], readOnly: true),
            MCPToolServer.tool("mouse_signal", title: "Show a status signal",
                               description: "Shows a status: working (blue, breathing), success (green), "
                                   + "failure (red, breathing), warning (amber), attention (magenta, breathing) "
                                   + "or off. The person's own lighting is saved first, so mouse_restore can "
                                   + "put it back.",
                               properties: ["signal": signal], required: ["signal"], readOnly: false),
            MCPToolServer.tool("mouse_restore", title: "Restore the person's lighting",
                               description: "Puts back the lighting saved before the last signal. "
                                   + "Harmless when nothing was saved.",
                               properties: [:], readOnly: false),
            MCPToolServer.tool("mouse_color", title: "Set a solid color",
                               description: "A solid color, keeping the mouse's speed.",
                               properties: ["color": color, "brightness": level], required: ["color"],
                               readOnly: false),
            MCPToolServer.tool("mouse_breathe", title: "Set a breathing color",
                               description: "One color fading in and out.",
                               properties: ["color": color, "speed": level, "brightness": level],
                               required: ["color"], readOnly: false),
            MCPToolServer.tool("mouse_rainbow", title: "Set rainbow", description: "A rainbow cycle.",
                               properties: ["speed": level, "brightness": level], readOnly: false),
            MCPToolServer.tool("mouse_off", title: "Turn the light off",
                               description: "Turns the mouse's light off.", properties: [:], readOnly: false),
        ]
    }
}

/// What a tool call printed, collected instead of reaching stdout.
private final class Captured {
    var out: [String] = []
    var err: [String] = []
}

private enum RGBNames {
    static var list: String { RGB.named.keys.sorted().joined(separator: ", ") }
}
