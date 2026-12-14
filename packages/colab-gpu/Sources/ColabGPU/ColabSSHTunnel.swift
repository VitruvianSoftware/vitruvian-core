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
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// Persisted metadata for an active opt-in Colab SSH port-forwarded work session.
/// Stored on disk with owner-only `0600` POSIX permissions.
public struct ColabTunnelSessionInfo: Codable, Equatable, Sendable {
    public let sessionName: String
    public let accelerator: ColabAccelerator
    public let localPort: UInt16
    public let remotePort: UInt16
    public let sshPID: Int32?
    public let createdAt: Date
    public let healthURLString: String

    public init(
        sessionName: String,
        accelerator: ColabAccelerator,
        localPort: UInt16,
        remotePort: UInt16,
        sshPID: Int32?,
        createdAt: Date = Date(),
        healthURLString: String
    ) {
        self.sessionName = sessionName
        self.accelerator = accelerator
        self.localPort = localPort
        self.remotePort = remotePort
        self.sshPID = sshPID
        self.createdAt = createdAt
        self.healthURLString = healthURLString
    }
}

/// Configuration for establishing an opt-in loopback SSH tunnel to a Colab runtime.
public struct ColabSSHTunnelConfig: Equatable, Sendable {
    public var sessionNamePrefix: String
    public var accelerator: ColabAccelerator
    public var highMem: Bool
    public var localPort: UInt16
    public var remotePort: UInt16
    public var healthPath: String
    public var healthTimeout: TimeInterval
    public var healthPollInterval: TimeInterval
    public var uploads: [ColabFileTransfer]
    public var pipPackages: [String]
    public var requirementsFile: String?
    public var bootstrapScriptPath: String?
    public var bootstrapInlinePython: String?
    public var bootstrapEnvironment: [String: String]
    public var identityFilePath: String?
    public var sshExecutablePath: String
    public var sessionFileURL: URL?

    public init(
        sessionNamePrefix: String = "vitruvian-tunnel",
        accelerator: ColabAccelerator = .t4,
        highMem: Bool = false,
        localPort: UInt16,
        remotePort: UInt16,
        healthPath: String = "/health",
        healthTimeout: TimeInterval = 120,
        healthPollInterval: TimeInterval = 0.5,
        uploads: [ColabFileTransfer] = [],
        pipPackages: [String] = [],
        requirementsFile: String? = nil,
        bootstrapScriptPath: String? = nil,
        bootstrapInlinePython: String? = nil,
        bootstrapEnvironment: [String: String] = [:],
        identityFilePath: String? = nil,
        sshExecutablePath: String = "/usr/bin/ssh",
        sessionFileURL: URL? = nil
    ) {
        self.sessionNamePrefix = sessionNamePrefix
        self.accelerator = accelerator
        self.highMem = highMem
        self.localPort = localPort
        self.remotePort = remotePort
        self.healthPath = healthPath
        self.healthTimeout = healthTimeout
        self.healthPollInterval = healthPollInterval
        self.uploads = uploads
        self.pipPackages = pipPackages
        self.requirementsFile = requirementsFile
        self.bootstrapScriptPath = bootstrapScriptPath
        self.bootstrapInlinePython = bootstrapInlinePython
        self.bootstrapEnvironment = bootstrapEnvironment
        self.identityFilePath = identityFilePath
        self.sshExecutablePath = sshExecutablePath
        self.sessionFileURL = sessionFileURL
    }
}

/// Active SSH tunnel handle returned by `ColabSSHTunnel.start(_:)`.
public final class ColabSSHTunnelSession: @unchecked Sendable {
    public let info: ColabTunnelSessionInfo
    private let cli: ColabCLI
    private let sshProcess: any ColabLongRunningProcess
    private let sessionFileURL: URL?
    private let lock = NSLock()
    private var stopped = false

    init(
        info: ColabTunnelSessionInfo,
        cli: ColabCLI,
        sshProcess: any ColabLongRunningProcess,
        sessionFileURL: URL?
    ) {
        self.info = info
        self.cli = cli
        self.sshProcess = sshProcess
        self.sessionFileURL = sessionFileURL
    }

    public var isTunnelRunning: Bool {
        sshProcess.isRunning
    }

    private func markStopped() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        let alreadyStopped = stopped
        stopped = true
        return alreadyStopped
    }

    /// Terminates the SSH tunnel process, stops the Colab VM via `colab stop`,
    /// and removes the persisted session metadata file if present.
    public func stop() async {
        if markStopped() { return }

        sshProcess.terminate()
        let stopCLI = cli
        let name = info.sessionName
        let cleanupTask = Task.detached(priority: .utility) {
            try? await stopCLI.stop(session: name)
        }
        await cleanupTask.value

        if let sessionFileURL {
            ColabSSHTunnel.removeSessionInfo(at: sessionFileURL)
        }
    }
}

/// Manages opt-in, loopback-only (`127.0.0.1`) port-forwarded Colab sessions using
/// OpenSSH `ProxyCommand` (`colab ssh -s <name> --proxy-mode`) and owner-only `0600` metadata persistence.
public struct ColabSSHTunnel: Sendable {
    public typealias HealthCheckHandler = @Sendable (URL) async -> Bool
    public typealias SignalProcessHandler = @Sendable (Int32, Int32) -> Int32

    public let cli: ColabCLI
    private let healthCheck: HealthCheckHandler

    public init(
        cli: ColabCLI = ColabCLI(),
        healthCheck: HealthCheckHandler? = nil
    ) {
        self.cli = cli
        self.healthCheck = healthCheck ?? Self.defaultHTTPHealthCheck
    }

    /// Starts a Colab runtime, runs optional uploads/installs/bootstrap script, opens
    /// `ssh -N -L 127.0.0.1:<localPort>:127.0.0.1:<remotePort>` over `colab ssh --proxy-mode`,
    /// waits for loopback `/health`, and persists `0600` session metadata.
    public func start(_ config: ColabSSHTunnelConfig) async throws -> ColabSSHTunnelSession {
        let colabExecutable = try cli.resolveExecutablePath()
        let sessionName = "\(config.sessionNamePrefix)-\(UUID().uuidString.prefix(8).lowercased())"

        _ = try await cli.new(
            session: sessionName,
            accelerator: config.accelerator,
            highMem: config.highMem
        )

        var sshProcess: (any ColabLongRunningProcess)?
        do {
            for transfer in config.uploads {
                try Task.checkCancellation()
                try await cli.upload(
                    localPath: transfer.localPath,
                    remotePath: transfer.remotePath,
                    session: sessionName
                )
            }

            if !config.pipPackages.isEmpty || config.requirementsFile != nil {
                try Task.checkCancellation()
                _ = try await cli.install(
                    packages: config.pipPackages,
                    requirementsFile: config.requirementsFile,
                    session: sessionName
                )
            }

            if config.bootstrapScriptPath != nil || config.bootstrapInlinePython != nil {
                try Task.checkCancellation()
                _ = try await cli.exec(
                    session: sessionName,
                    file: config.bootstrapScriptPath,
                    code: config.bootstrapInlinePython,
                    environment: config.bootstrapEnvironment
                )
            }

            try Task.checkCancellation()
            let sshArgs = buildSSHArguments(
                colabExecutable: colabExecutable,
                sessionName: sessionName,
                localPort: config.localPort,
                remotePort: config.remotePort,
                identityFilePath: config.identityFilePath
            )
            let spawned = try cli.runner.spawnLongRunning(
                executable: config.sshExecutablePath,
                arguments: sshArgs,
                environment: cli.environment,
                workingDirectory: nil
            )
            sshProcess = spawned

            let normalizedPath = config.healthPath.hasPrefix("/") ? config.healthPath : "/\(config.healthPath)"
            guard let healthURL = URL(string: "http://127.0.0.1:\(config.localPort)\(normalizedPath)") else {
                throw ColabError.tunnelFailed(detail: "Invalid loopback health URL for port \(config.localPort).")
            }

            try await waitForHealth(
                url: healthURL,
                process: spawned,
                timeout: config.healthTimeout,
                pollInterval: config.healthPollInterval
            )

            let info = ColabTunnelSessionInfo(
                sessionName: sessionName,
                accelerator: config.accelerator,
                localPort: config.localPort,
                remotePort: config.remotePort,
                sshPID: spawned.processIdentifier,
                createdAt: Date(),
                healthURLString: healthURL.absoluteString
            )

            if let sessionFileURL = config.sessionFileURL {
                try Self.saveSessionInfo(info, to: sessionFileURL)
            }

            return ColabSSHTunnelSession(
                info: info,
                cli: cli,
                sshProcess: spawned,
                sessionFileURL: config.sessionFileURL
            )
        } catch {
            sshProcess?.terminate()
            let stopCLI = cli
            let cleanupTask = Task.detached(priority: .utility) {
                try? await stopCLI.stop(session: sessionName)
            }
            await cleanupTask.value

            if let sessionFileURL = config.sessionFileURL {
                Self.removeSessionInfo(at: sessionFileURL)
            }
            if error is CancellationError {
                throw ColabError.cancelled
            }
            throw error
        }
    }

    /// Builds the OpenSSH arguments for loopback-only forwarding over `colab ssh --proxy-mode`.
    public func buildSSHArguments(
        colabExecutable: String,
        sessionName: String,
        localPort: UInt16,
        remotePort: UInt16,
        identityFilePath: String? = nil
    ) -> [String] {
        var proxyParts = [shellQuoteIfNeeded(colabExecutable)]
        proxyParts.append(contentsOf: cli.globalArguments().map(shellQuoteIfNeeded))
        proxyParts.append(contentsOf: ["ssh", "-s", shellQuoteIfNeeded(sessionName), "--proxy-mode"])
        if let identityFilePath, !identityFilePath.isEmpty {
            proxyParts.append(contentsOf: ["-i", shellQuoteIfNeeded(identityFilePath)])
        }
        let proxyCommand = proxyParts.joined(separator: " ")

        var args = [
            "-N",
            "-o", "ExitOnForwardFailure=yes",
            "-o", "ServerAliveInterval=30",
            "-o", "StrictHostKeyChecking=no",
            "-o", "UserKnownHostsFile=/dev/null",
            "-o", "ControlMaster=no",
            "-o", "ControlPath=none",
            "-o", "LogLevel=ERROR",
            "-o", "ProxyCommand=\(proxyCommand)",
        ]
        if let identityFilePath, !identityFilePath.isEmpty {
            let privateKeyPath = identityFilePath.hasSuffix(".pub")
                ? String(identityFilePath.dropLast(4))
                : identityFilePath
            args.append(contentsOf: ["-i", privateKeyPath])
        }
        args.append(contentsOf: [
            "-L", "127.0.0.1:\(localPort):127.0.0.1:\(remotePort)",
            "root@colab-runtime",
        ])
        return args
    }

    /// Stops a previously persisted tunnel session (from another process or CLI command):
    /// kills the SSH PID if present, calls `colab stop -s <name>`, and deletes the file.
    @discardableResult
    public static func stopPersistedSession(
        at sessionFileURL: URL,
        cli: ColabCLI = ColabCLI(),
        signalProcess: SignalProcessHandler = { pid, sig in kill(pid, sig) }
    ) async throws -> ColabTunnelSessionInfo? {
        guard let info = try loadSessionInfo(from: sessionFileURL) else {
            return nil
        }

        if let pid = info.sshPID, pid > 0 {
            _ = signalProcess(pid, SIGTERM)
        }

        try await cli.stop(session: info.sessionName)
        removeSessionInfo(at: sessionFileURL)
        return info
    }

    /// Saves `ColabTunnelSessionInfo` as JSON with strict owner-only `0600` permissions.
    public static func saveSessionInfo(_ info: ColabTunnelSessionInfo, to fileURL: URL) throws {
        let fm = FileManager.default
        let dirURL = fileURL.deletingLastPathComponent()
        if !fm.fileExists(atPath: dirURL.path) {
            try fm.createDirectory(
                at: dirURL,
                withIntermediateDirectories: true,
                attributes: [.posixPermissions: 0o700]
            )
        }

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        encoder.dateEncodingStrategy = .iso8601
        let data = try encoder.encode(info)

        let tempURL = dirURL.appendingPathComponent(".\(fileURL.lastPathComponent).tmp-\(UUID().uuidString)")
        guard fm.createFile(
            atPath: tempURL.path,
            contents: data,
            attributes: [.posixPermissions: NSNumber(value: Int16(0o600))]
        ) else {
            throw ColabError.tunnelFailed(detail: "Unable to create session file at \(fileURL.path).")
        }

        if fm.fileExists(atPath: fileURL.path) {
            try fm.removeItem(at: fileURL)
        }
        try fm.moveItem(at: tempURL, to: fileURL)
        try fm.setAttributes([.posixPermissions: NSNumber(value: Int16(0o600))], ofItemAtPath: fileURL.path)
    }

    /// Loads persisted `ColabTunnelSessionInfo` from disk, returning `nil` if the file does not exist.
    public static func loadSessionInfo(from fileURL: URL) throws -> ColabTunnelSessionInfo? {
        guard FileManager.default.fileExists(atPath: fileURL.path) else {
            return nil
        }
        let data = try Data(contentsOf: fileURL)
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return try decoder.decode(ColabTunnelSessionInfo.self, from: data)
    }

    /// Removes the persisted session metadata file if it exists.
    public static func removeSessionInfo(at fileURL: URL) {
        try? FileManager.default.removeItem(at: fileURL)
    }

    private func waitForHealth(
        url: URL,
        process: any ColabLongRunningProcess,
        timeout: TimeInterval,
        pollInterval: TimeInterval
    ) async throws {
        let deadline = Date().addingTimeInterval(max(timeout, 0))
        let sleepNanoseconds = UInt64(max(pollInterval, 0.01) * 1_000_000_000)

        while true {
            try Task.checkCancellation()

            if !process.isRunning {
                let stderr = process.recentStderr.trimmingCharacters(in: .whitespacesAndNewlines)
                let detail = stderr.isEmpty ? "SSH tunnel process exited before loopback health check succeeded." : stderr
                throw ColabError.tunnelFailed(detail: detail)
            }

            if await healthCheck(url) {
                return
            }

            if Date() >= deadline {
                throw ColabError.timedOut(operation: "SSH tunnel health check (\(url.absoluteString))", seconds: timeout)
            }

            try await Task.sleep(nanoseconds: sleepNanoseconds)
        }
    }

    private func shellQuoteIfNeeded(_ token: String) -> String {
        let safeSet = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "/._-:@"))
        if !token.isEmpty && token.unicodeScalars.allSatisfy({ safeSet.contains($0) }) {
            return token
        }
        let escaped = token.replacingOccurrences(of: "'", with: "'\"'\"'")
        return "'\(escaped)'"
    }

    private static let defaultHTTPHealthCheck: HealthCheckHandler = { url in
        var request = URLRequest(url: url)
        request.httpMethod = "GET"
        request.timeoutInterval = 2.0
        do {
            let (_, response) = try await URLSession.shared.data(for: request)
            if let http = response as? HTTPURLResponse {
                return (200..<300).contains(http.statusCode)
            }
            return false
        } catch {
            return false
        }
    }
}
