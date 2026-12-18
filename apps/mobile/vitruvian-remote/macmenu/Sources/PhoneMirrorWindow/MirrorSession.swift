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
import RemoteMenuCore

/// Runs `adb` and waits, bounded.
struct Adb: Sendable {
    let url: URL
    let serial: String

    @discardableResult
    func run(_ args: [String], timeout: TimeInterval = 30) -> (ok: Bool, output: String) {
        let p = Process()
        p.executableURL = url
        p.arguments = args
        let pipe = Pipe()
        p.standardOutput = pipe
        p.standardError = pipe
        let done = DispatchSemaphore(value: 0)
        p.terminationHandler = { _ in done.signal() }
        do { try p.run() } catch { return (false, error.localizedDescription) }
        // Drain while it runs so a chatty command cannot fill the pipe and stall.
        var output = Data()
        let reader = DispatchQueue(label: "adb.read")
        let drained = DispatchSemaphore(value: 0)
        reader.async {
            output = pipe.fileHandleForReading.readDataToEndOfFile()
            drained.signal()
        }
        if done.wait(timeout: .now() + timeout) == .timedOut {
            p.terminate()
            _ = done.wait(timeout: .now() + 2)
        }
        _ = drained.wait(timeout: .now() + 2)
        return (p.terminationStatus == 0, String(decoding: output, as: UTF8.self))
    }

    func shell(_ command: [String], timeout: TimeInterval = 15) -> (ok: Bool, output: String) {
        run(["-s", serial, "shell"] + command, timeout: timeout)
    }
}

/// One scrcpy session: the server on the phone and the three sockets to it.
final class MirrorSession: @unchecked Sendable {
    let adb: Adb
    let jar: URL
    var mode: MirrorDisplayMode = .phoneScreen
    var display = ""

    var onLog: (String) -> Void = { _ in }
    var onDisplayID: (Int) -> Void = { _ in }
    var onVideo: (MediaEvent) -> Void = { _ in }
    var onAudioCodec: (UInt32) -> Void = { _ in }
    var onAudio: (MediaEvent) -> Void = { _ in }
    var onDeviceMessage: (DeviceMessage) -> Void = { _ in }
    var onEnded: (String) -> Void = { _ in }

    private(set) var deviceName = ""
    private var server: Process?
    private var video: TunnelSocket?
    private var audio: TunnelSocket?
    private var control: TunnelSocket?
    private var port: UInt16?
    private let sendQueue = DispatchQueue(label: "mirror.control")
    private let lock = NSLock()
    private var ended = false
    private var displaySeen = false

    init(adb: Adb, jar: URL, mode: MirrorDisplayMode = .phoneScreen) {
        self.adb = adb
        self.jar = jar
        self.mode = mode
    }

    struct StartError: Error {
        var message: String
    }

    /// Blocks until the video is flowing or it fails.
    func start() throws {
        let push = adb.run(MirrorServer.pushArguments(serial: adb.serial, jar: jar.path), timeout: 60)
        guard push.ok else { throw StartError(message: "Couldn't copy the mirror server to the phone: \(lastLine(push.output))") }

        let scid = MirrorServer.randomSCID()
        let forward = adb.run(MirrorServer.forwardArguments(serial: adb.serial, socket: MirrorServer.socketName(scid: scid)))
        guard forward.ok, let port = MirrorServer.parseForwardPort(forward.output) else {
            throw StartError(message: "Couldn't open a tunnel to the phone: \(lastLine(forward.output))")
        }
        self.port = port

        let p = Process()
        p.executableURL = adb.url
        p.arguments = MirrorServer.startArguments(serial: adb.serial, scid: scid, display: display, mode: mode)
        let pipe = Pipe()
        p.standardOutput = pipe
        p.standardError = pipe
        pipe.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let data = handle.availableData
            guard !data.isEmpty else { handle.readabilityHandler = nil; return }
            self?.serverOutput(data)
        }
        p.terminationHandler = { [weak self] _ in self?.end("The mirror server on the phone stopped.") }
        try p.run()
        server = p

        // The server listens once it is up; until then adb accepts and drops
        // the connection, so read the first socket's dummy byte to know.
        var first: TunnelSocket?
        for _ in 0..<150 {
            if !p.isRunning { break }
            if let s = TunnelSocket.connect(port: port), s.read(1) != nil {
                first = s
                break
            }
            usleep(100_000)
        }
        guard let video = first else {
            stop()
            throw StartError(message: "The mirror server on the phone didn't answer.")
        }
        // The server sends the device name once all three sockets are open.
        guard let audio = TunnelSocket.connect(port: port), let control = TunnelSocket.connect(port: port) else {
            stop()
            throw StartError(message: "Couldn't open the mirror's sound and control channels.")
        }
        guard let meta = video.read(DeviceMeta.length) else {
            stop()
            throw StartError(message: "The phone closed the mirror connection.")
        }
        deviceName = DeviceMeta.name(meta)
        lock.lock()
        self.video = video
        self.audio = audio
        self.control = control
        let shouldReportPhoneDisplay = (mode == .phoneScreen && !displaySeen)
        if shouldReportPhoneDisplay { displaySeen = true }
        lock.unlock()

        if shouldReportPhoneDisplay {
            onLog("[mirror] display: \(PhoneMirrorPlan.phoneDisplay)")
            onDisplayID(PhoneMirrorPlan.phoneDisplay)
        }

        thread("mirror.video") { [weak self] in self?.readVideo(video) }
        thread("mirror.audio") { [weak self] in self?.readAudio(audio) }
        thread("mirror.control-in") { [weak self] in self?.readControl(control) }
    }

    private var pendingOutput = ""

    /// The server's log, a chunk at a time, on the pipe's queue.
    private func serverOutput(_ data: Data) {
        pendingOutput += String(decoding: data, as: UTF8.self)
        while let nl = pendingOutput.firstIndex(of: "\n") {
            let line = String(pendingOutput[..<nl])
            pendingOutput = String(pendingOutput[pendingOutput.index(after: nl)...])
            serverLine(line)
        }
    }

    private func serverLine(_ line: String) {
        onLog(line)
        if !displaySeen, let id = PhoneMirrorPlan.displayID(inLog: line) {
            displaySeen = true
            onLog("[mirror] display: \(id)")
            onDisplayID(id)
        }
    }

    private func readVideo(_ s: TunnelSocket) {
        let reader = MediaStreamReader(read: s.read)
        switch reader.start() {
        case .codec(MirrorCodec.h264)?: break
        case .codec(let other)?: return end("The phone sent video this window can't show (codec \(String(other, radix: 16))).")
        case nil: return end("The phone sent no video.")
        case .disabled?, .configurationError?: return end("The phone couldn't start the video.")
        }
        while let event = reader.next() { onVideo(event) }
        end("The phone disconnected.")
    }

    private func readAudio(_ s: TunnelSocket) {
        let reader = MediaStreamReader(read: s.read)
        guard case .codec(let codec)? = reader.start() else {
            onLog("[mirror] no sound: the phone didn't send audio")
            return
        }
        onAudioCodec(codec)
        while let event = reader.next() { onAudio(event) }
    }

    private func readControl(_ s: TunnelSocket) {
        var parser = DeviceMessageParser()
        while let data = s.readSome() {
            guard let messages = try? parser.feed(data) else {
                onLog("[mirror] unreadable message from the phone; ignoring the control channel")
                return
            }
            messages.forEach(onDeviceMessage)
        }
    }

    func send(_ message: ControlMessage) {
        let data = message.encoded()
        sendQueue.async { [weak self] in
            self?.lock.lock()
            let control = self?.control
            self?.lock.unlock()
            control?.write(data)
        }
    }

    /// Runs `body` on the control queue after everything sent before it.
    func afterSent(_ body: @escaping @Sendable () -> Void) {
        sendQueue.async(execute: body)
    }

    private func end(_ why: String) {
        lock.lock()
        let first = !ended
        ended = true
        lock.unlock()
        if first { onEnded(why) }
    }

    func stop() {
        lock.lock()
        ended = true
        let sockets = [video, audio, control]
        video = nil; audio = nil; control = nil
        let server = self.server
        let port = self.port
        lock.unlock()
        sockets.forEach { $0?.shutdown() }
        if let server, server.isRunning { server.terminate() }
        if let port { adb.run(MirrorServer.removeForwardArguments(serial: adb.serial, port: port), timeout: 5) }
    }

    private func lastLine(_ s: String) -> String {
        s.split(whereSeparator: \.isNewline).last.map(String.init) ?? "no answer"
    }
}

func thread(_ name: String, _ body: @escaping () -> Void) {
    let t = Thread(block: body)
    t.name = name
    t.start()
}
