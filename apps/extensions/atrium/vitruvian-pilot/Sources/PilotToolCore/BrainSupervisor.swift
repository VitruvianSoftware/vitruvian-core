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
import FreefallCore
import VitruvianToolProtocol

/// Preferences that control how Pilot connects to and runs its brain.
public struct PilotSettings: Equatable, Sendable {
    public static let validCoordinates = ["auto", "pixels", "norm1000"]

    public var provider: String
    public var coordinates: String
    public var mode: InputMode
    public var brainURL: String

    public init(
        provider: String = "",
        coordinates: String = "auto",
        mode: InputMode = .dryRun,
        brainURL: String = ""
    ) {
        self.provider = provider.trimmingCharacters(in: .whitespacesAndNewlines)
        let coords = coordinates.trimmingCharacters(in: .whitespacesAndNewlines)
        self.coordinates = Self.validCoordinates.contains(coords) ? coords : "auto"
        self.mode = mode
        self.brainURL = brainURL.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    public static func from(preferences: [String: VitruvianToolProtocol.JSONValue]) -> PilotSettings {
        let provider = preferences["provider"]?.stringValue ?? ""
        let coordinates = preferences["coordinates"]?.stringValue ?? "auto"
        let modeRaw = preferences["mode"]?.stringValue ?? InputMode.dryRun.rawValue
        let mode = InputMode(rawValue: modeRaw) ?? .dryRun
        let brainURL = preferences["brainURL"]?.stringValue ?? ""
        return PilotSettings(provider: provider, coordinates: coordinates, mode: mode, brainURL: brainURL)
    }

    /// CLI arguments passed to the bundled `pilot-brain` binary.
    public func brainArguments() -> [String] {
        var args = ["--port", "0"]
        if !provider.isEmpty {
            args.append(contentsOf: ["--provider", provider])
        }
        if coordinates != "auto" && Self.validCoordinates.contains(coordinates) {
            args.append(contentsOf: ["--coordinates", coordinates])
        }
        return args
    }

    public func requiresBrainRestart(comparedTo other: PilotSettings) -> Bool {
        provider != other.provider || coordinates != other.coordinates || brainURL != other.brainURL
    }

    public func requiresSessionRestart(comparedTo other: PilotSettings) -> Bool {
        requiresBrainRestart(comparedTo: other) || mode != other.mode
    }
}

/// Parses the startup stdout line emitted by `pilot-brain`.
public enum BrainLogParser {
    /// Extracts `ws://127.0.0.1:<port>/v1/session` from a `pilot-brain: listening on ...` line.
    /// Non-loopback hosts or unexpected paths are rejected.
    public static func parseListeningURL(from line: String) -> URL? {
        let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let marker = trimmed.range(of: "listening on ") else { return nil }
        let after = trimmed[marker.upperBound...]
        let rawToken = after.split(whereSeparator: \.isWhitespace).first.map(String.init) ?? ""
        guard !rawToken.isEmpty,
              let components = URLComponents(string: rawToken),
              components.scheme == "ws",
              components.host == "127.0.0.1",
              let port = components.port,
              (1...65_535).contains(port),
              components.path == "/v1/session",
              components.user == nil,
              components.password == nil,
              components.query == nil,
              components.fragment == nil,
              let url = components.url
        else {
            return nil
        }
        return url
    }
}

/// Errors produced while starting the bundled `pilot-brain` child process.
public enum BrainStartError: Error, Equatable, Sendable {
    case missingBinary(String)
    case exited(Int32, String)
    case timedOut(String)

    public var plainMessage: String {
        switch self {
        case .missingBinary(let path):
            return "The bundled brain binary was not found at \(path)."
        case .exited(let code, let detail):
            let suffix = detail.isEmpty ? "" : " (\(detail))"
            return "Pilot's brain exited with status \(code)\(suffix)."
        case .timedOut(let detail):
            let suffix = detail.isEmpty ? "" : " (\(detail))"
            return "Pilot's brain did not become ready in time\(suffix)."
        }
    }
}

/// Supervises the bundled `bin/pilot-brain` child process on loopback.
public final class PilotBrainProcess: @unchecked Sendable {
    private let queue = DispatchQueue(label: "dev.vitruvian.pilot.brain")
    private let customBinaryURL: URL?
    private var process: Process?
    private var stdoutPipe: Pipe?
    private var stderrPipe: Pipe?
    private var generation: UInt64 = 0

    public init(binaryURL: URL? = nil) {
        self.customBinaryURL = binaryURL
    }

    deinit {
        stop()
    }

    public static func defaultBinaryURL(executablePath: String = CommandLine.arguments.first ?? "") -> URL {
        URL(fileURLWithPath: executablePath)
            .resolvingSymlinksInPath()
            .deletingLastPathComponent()
            .appendingPathComponent("pilot-brain")
    }

    public func start(
        settings: PilotSettings,
        timeout: TimeInterval = 10,
        completion: @escaping @Sendable (Result<URL, BrainStartError>) -> Void
    ) {
        queue.async { [weak self] in
            guard let self else { return }
            self.terminateCurrentLocked()
            self.generation &+= 1
            let gen = self.generation

            let binURL = self.customBinaryURL ?? Self.defaultBinaryURL()
            guard FileManager.default.isExecutableFile(atPath: binURL.path) else {
                completion(.failure(.missingBinary(binURL.path)))
                return
            }

            let proc = Process()
            proc.executableURL = binURL
            proc.arguments = settings.brainArguments()
            proc.environment = ProcessInfo.processInfo.environment

            let outPipe = Pipe()
            let errPipe = Pipe()
            proc.standardOutput = outPipe
            proc.standardError = errPipe

            var stdoutBuffer = ""
            var stderrBuffer = ""
            let stderrLimit = 2048
            var finished = false

            let finish: (Result<URL, BrainStartError>) -> Void = { result in
                guard !finished, self.generation == gen else { return }
                finished = true
                outPipe.fileHandleForReading.readabilityHandler = nil
                errPipe.fileHandleForReading.readabilityHandler = nil
                if case .failure = result {
                    self.terminateProcess(proc)
                    if self.process === proc {
                        self.process = nil
                        self.stdoutPipe = nil
                        self.stderrPipe = nil
                    }
                }
                completion(result)
            }

            outPipe.fileHandleForReading.readabilityHandler = { [weak self] handle in
                let chunk = handle.availableData
                guard !chunk.isEmpty else {
                    handle.readabilityHandler = nil
                    return
                }
                let text = String(decoding: chunk, as: UTF8.self)
                self?.queue.async {
                    guard !finished, self?.generation == gen else { return }
                    stdoutBuffer.append(text)
                    while let nl = stdoutBuffer.firstIndex(of: "\n") {
                        let line = String(stdoutBuffer[..<nl])
                        stdoutBuffer.removeSubrange(...nl)
                        if let url = BrainLogParser.parseListeningURL(from: line) {
                            finish(.success(url))
                            return
                        }
                    }
                    if let url = BrainLogParser.parseListeningURL(from: stdoutBuffer) {
                        finish(.success(url))
                    }
                }
            }

            errPipe.fileHandleForReading.readabilityHandler = { [weak self] handle in
                let chunk = handle.availableData
                guard !chunk.isEmpty else {
                    handle.readabilityHandler = nil
                    return
                }
                let text = String(decoding: chunk, as: UTF8.self)
                self?.queue.async {
                    guard self?.generation == gen else { return }
                    if stderrBuffer.count < stderrLimit {
                        let remaining = stderrLimit - stderrBuffer.count
                        stderrBuffer.append(String(text.prefix(remaining)))
                    }
                }
            }

            proc.terminationHandler = { [weak self] terminated in
                self?.queue.async {
                    guard !finished, self?.generation == gen else { return }
                    let detail = stderrBuffer.trimmingCharacters(in: .whitespacesAndNewlines)
                    finish(.failure(.exited(terminated.terminationStatus, detail)))
                }
            }

            let timeoutWork = DispatchWorkItem { [weak self] in
                guard let self, !finished, self.generation == gen else { return }
                let detail = stderrBuffer.trimmingCharacters(in: .whitespacesAndNewlines)
                finish(.failure(.timedOut(detail)))
            }
            self.queue.asyncAfter(deadline: .now() + max(0.2, timeout), execute: timeoutWork)

            do {
                try proc.run()
                self.process = proc
                self.stdoutPipe = outPipe
                self.stderrPipe = errPipe
            } catch {
                timeoutWork.cancel()
                finish(.failure(.exited(-1, error.localizedDescription)))
            }
        }
    }

    public func stop() {
        queue.sync {
            generation &+= 1
            terminateCurrentLocked()
        }
    }

    private func terminateCurrentLocked() {
        stdoutPipe?.fileHandleForReading.readabilityHandler = nil
        stderrPipe?.fileHandleForReading.readabilityHandler = nil
        if let proc = process {
            terminateProcess(proc)
        }
        process = nil
        stdoutPipe = nil
        stderrPipe = nil
    }

    private func terminateProcess(_ proc: Process) {
        guard proc.isRunning else { return }
        proc.terminate()
        let deadline = Date().addingTimeInterval(0.5)
        while proc.isRunning && Date() < deadline {
            Thread.sleep(forTimeInterval: 0.02)
        }
        if proc.isRunning {
            kill(proc.processIdentifier, SIGKILL)
        }
    }
}
