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
import MirrorKit

/// The Mac end of Remote's mirror bridge on the phone (docs/phone-mirror.md):
/// starts it for the session's hidden screen, then reads drag events and
/// dropped items from it.
final class BridgeClient: @unchecked Sendable {
    let adb: Adb
    let package: String
    var onMessage: (BridgeMessage, Data?) -> Void = { _, _ in }
    var onLog: (String) -> Void = { _ in }

    private var socket: TunnelSocket?
    private var port: UInt16?
    private let lock = NSLock()

    init(adb: Adb, package: String) {
        self.adb = adb
        self.package = package
    }

    /// Best effort: without the bridge (an older Remote on the phone) the
    /// mirror works and only dragging out is missing.
    func start(displayID: Int) {
        for command in MirrorBridgeWire.startCommands(package: package, displayID: displayID) {
            let res = adb.shell(command)
            if !res.ok || res.output.contains("Error") {
                onLog("[bridge] \(command.prefix(2).joined(separator: " ")) failed: \(res.output.trimmingCharacters(in: .whitespacesAndNewlines))")
                return
            }
        }
        for stale in MirrorBridgeWire.staleForwards(serial: adb.serial, list: adb.run(["forward", "--list"]).output) {
            adb.run(MirrorServer.removeForwardArguments(serial: adb.serial, port: stale), timeout: 5)
        }
        let forward = adb.run(MirrorServer.forwardArguments(serial: adb.serial, socket: MirrorBridgeWire.socketName))
        guard forward.ok, let port = MirrorServer.parseForwardPort(forward.output) else {
            onLog("[bridge] no tunnel: \(forward.output)")
            return
        }
        lock.lock(); self.port = port; lock.unlock()
        // The service opens its socket a moment after it starts; the hello
        // is how we know we reached it and not just adb.
        for _ in 0..<50 {
            if let s = TunnelSocket.connect(port: port) {
                s.write(MirrorBridgeWire.frame(BridgeMessage(type: "hello", version: MirrorBridgeWire.version)))
                var parser = BridgeParser()
                if let first = s.readSome(), let messages = try? parser.feed(first), let hello = messages.first,
                   hello.0.type == "hello" {
                    lock.lock(); socket = s; lock.unlock()
                    onLog("[bridge] connected (phone bridge v\(hello.0.version ?? 0))")
                    messages.dropFirst().forEach { onMessage($0.0, $0.1) }
                    thread("mirror.bridge") { [weak self] in self?.read(s, parser: parser) }
                    return
                }
            }
            usleep(100_000)
        }
        onLog("[bridge] the phone's bridge didn't answer; dragging out is off")
    }

    private func read(_ s: TunnelSocket, parser start: BridgeParser) {
        var parser = start
        while let data = s.readSome() {
            do {
                for (message, payload) in try parser.feed(data) { onMessage(message, payload) }
            } catch {
                onLog("[bridge] \(error)")
                return
            }
        }
        onLog("[bridge] closed")
    }

    func stop() {
        lock.lock()
        let s = socket, port = self.port
        socket = nil
        lock.unlock()
        s?.shutdown()
        if let port { adb.run(MirrorServer.removeForwardArguments(serial: adb.serial, port: port), timeout: 5) }
    }
}
