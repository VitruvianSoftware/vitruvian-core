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

/// Local-to-remote or remote-to-local file transfer specification for `ColabEphemeralJob`.
public struct ColabFileTransfer: Equatable, Sendable {
    public let localPath: String
    public let remotePath: String

    public init(localPath: String, remotePath: String) {
        self.localPath = localPath
        self.remotePath = remotePath
    }
}

/// Lifecycle phase emitted during a `ColabEphemeralJob` execution.
public enum ColabJobPhase: String, Equatable, Sendable {
    case provisioning
    case uploading
    case installing
    case executing
    case downloading
    case stopping
    case completed
}

/// Configuration for running an ephemeral batch GPU/TPU job on Google Colab.
public struct ColabEphemeralJobConfig: Equatable, Sendable {
    public var sessionNamePrefix: String
    public var accelerator: ColabAccelerator
    public var highMem: Bool
    public var uploads: [ColabFileTransfer]
    public var pipPackages: [String]
    public var requirementsFile: String?
    public var scriptPath: String?
    public var inlinePython: String?
    public var environment: [String: String]
    public var downloads: [ColabFileTransfer]
    public var execIdleTimeoutSeconds: TimeInterval?
    public var executionTimeout: TimeInterval?

    public init(
        sessionNamePrefix: String = "vitruvian-job",
        accelerator: ColabAccelerator = .t4,
        highMem: Bool = false,
        uploads: [ColabFileTransfer] = [],
        pipPackages: [String] = [],
        requirementsFile: String? = nil,
        scriptPath: String? = nil,
        inlinePython: String? = nil,
        environment: [String: String] = [:],
        downloads: [ColabFileTransfer] = [],
        execIdleTimeoutSeconds: TimeInterval? = 0,
        executionTimeout: TimeInterval? = nil
    ) {
        self.sessionNamePrefix = sessionNamePrefix
        self.accelerator = accelerator
        self.highMem = highMem
        self.uploads = uploads
        self.pipPackages = pipPackages
        self.requirementsFile = requirementsFile
        self.scriptPath = scriptPath
        self.inlinePython = inlinePython
        self.environment = environment
        self.downloads = downloads
        self.execIdleTimeoutSeconds = execIdleTimeoutSeconds
        self.executionTimeout = executionTimeout
    }
}

/// Result returned when an ephemeral Colab job completes and tears down cleanly.
public struct ColabEphemeralJobResult: Equatable, Sendable {
    public let sessionName: String
    public let accelerator: ColabAccelerator
    public let stdout: String
    public let stderr: String
    public let downloadedFiles: [String]

    public init(
        sessionName: String,
        accelerator: ColabAccelerator,
        stdout: String,
        stderr: String,
        downloadedFiles: [String]
    ) {
        self.sessionName = sessionName
        self.accelerator = accelerator
        self.stdout = stdout
        self.stderr = stderr
        self.downloadedFiles = downloadedFiles
    }
}

/// Orchestrates ephemeral batch jobs on Google Colab:
/// `new` -> `upload` -> optional `install` -> `exec` -> `download` -> `stop`.
/// Always runs `colab stop` in a detached cleanup task on failure or `Task` cancellation.
public struct ColabEphemeralJob: Sendable {
    public let cli: ColabCLI

    public init(cli: ColabCLI = ColabCLI()) {
        self.cli = cli
    }

    public func run(
        _ config: ColabEphemeralJobConfig,
        onPhase: (@Sendable (ColabJobPhase) -> Void)? = nil,
        onOutputLine: (@Sendable (String) -> Void)? = nil
    ) async throws -> ColabEphemeralJobResult {
        guard config.scriptPath != nil || config.inlinePython != nil else {
            throw ColabError.invalidOutput(
                command: "ColabEphemeralJob",
                detail: "Either scriptPath or inlinePython must be provided."
            )
        }

        let sessionName = "\(config.sessionNamePrefix)-\(UUID().uuidString.prefix(8).lowercased())"
        onPhase?(.provisioning)
        _ = try await cli.new(
            session: sessionName,
            accelerator: config.accelerator,
            highMem: config.highMem
        )

        var execResult = ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
        var downloadedFiles: [String] = []
        var capturedError: Error?

        do {
            if !config.uploads.isEmpty {
                try Task.checkCancellation()
                onPhase?(.uploading)
                for transfer in config.uploads {
                    try Task.checkCancellation()
                    try await cli.upload(
                        localPath: transfer.localPath,
                        remotePath: transfer.remotePath,
                        session: sessionName
                    )
                }
            }

            if !config.pipPackages.isEmpty || config.requirementsFile != nil {
                try Task.checkCancellation()
                onPhase?(.installing)
                _ = try await cli.install(
                    packages: config.pipPackages,
                    requirementsFile: config.requirementsFile,
                    session: sessionName
                )
            }

            try Task.checkCancellation()
            onPhase?(.executing)
            execResult = try await cli.exec(
                session: sessionName,
                file: config.scriptPath,
                code: config.inlinePython,
                environment: config.environment,
                idleTimeoutSeconds: config.execIdleTimeoutSeconds,
                timeout: config.executionTimeout,
                onOutputLine: onOutputLine
            )

            if !config.downloads.isEmpty {
                try Task.checkCancellation()
                onPhase?(.downloading)
                for transfer in config.downloads {
                    try Task.checkCancellation()
                    try await cli.download(
                        remotePath: transfer.remotePath,
                        localPath: transfer.localPath,
                        session: sessionName
                    )
                    downloadedFiles.append(transfer.localPath)
                }
            }
        } catch {
            capturedError = error
        }

        // Run `colab stop` in a detached task so caller Task cancellation cannot abort cleanup.
        onPhase?(.stopping)
        let stopCLI = cli
        let cleanupTask = Task.detached(priority: .utility) {
            try? await stopCLI.stop(session: sessionName)
        }
        await cleanupTask.value

        if let capturedError {
            if capturedError is CancellationError {
                throw ColabError.cancelled
            }
            throw capturedError
        }

        onPhase?(.completed)
        return ColabEphemeralJobResult(
            sessionName: sessionName,
            accelerator: config.accelerator,
            stdout: execResult.stdout,
            stderr: execResult.stderr,
            downloadedFiles: downloadedFiles
        )
    }
}
