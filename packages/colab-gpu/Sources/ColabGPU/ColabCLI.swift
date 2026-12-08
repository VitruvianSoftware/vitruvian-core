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

/// Authentication mode passed via `--auth` to `google-colab-cli`.
public enum ColabAuthProvider: String, Codable, Equatable, Sendable {
    case oauth2
    case adc
}

/// Account-level compute unit metrics parsed from `colab usage`.
public struct ColabUsageInfo: Equatable, Codable, Sendable {
    public let currentBalance: Double
    public let usageRateHourly: Double
    public let activeAssignments: Int

    public init(currentBalance: Double, usageRateHourly: Double, activeAssignments: Int) {
        self.currentBalance = currentBalance
        self.usageRateHourly = usageRateHourly
        self.activeAssignments = activeAssignments
    }
}

/// Availability snapshot returned by `ColabCLI.status()`.
public struct ColabAvailabilityStatus: Equatable, Codable, Sendable {
    public let executablePath: String
    public let version: String
    public let usage: ColabUsageInfo?
    public let isAuthenticated: Bool

    public init(
        executablePath: String,
        version: String,
        usage: ColabUsageInfo?,
        isAuthenticated: Bool
    ) {
        self.executablePath = executablePath
        self.version = version
        self.usage = usage
        self.isAuthenticated = isAuthenticated
    }
}

/// Metadata for a Colab runtime session parsed from `colab sessions` or `colab status`.
public struct ColabSessionInfo: Equatable, Codable, Sendable {
    public let name: String
    public let endpoint: String
    public let hardware: String
    public let machineShape: String
    public let variant: String
    public let status: String?

    public init(
        name: String,
        endpoint: String,
        hardware: String,
        machineShape: String,
        variant: String,
        status: String? = nil
    ) {
        self.name = name
        self.endpoint = endpoint
        self.hardware = hardware
        self.machineShape = machineShape
        self.variant = variant
        self.status = status
    }
}

/// Typed Swift wrapper over Google's official `google-colab-cli` (`colab`).
public struct ColabCLI: Sendable {
    public let runner: any ColabCommandRunning
    public let executableOverride: String?
    public let environment: [String: String]
    public let configPath: String?
    public let authProvider: ColabAuthProvider?
    public let homeDirectoryPath: String
    private let isExecutableFile: @Sendable (String) -> Bool

    public init(
        runner: any ColabCommandRunning = ProcessColabRunner(),
        executablePath: String? = nil,
        environment: [String: String] = ProcessInfo.processInfo.environment,
        configPath: String? = nil,
        authProvider: ColabAuthProvider? = nil,
        homeDirectoryPath: String = NSHomeDirectory(),
        isExecutableFile: @escaping @Sendable (String) -> Bool = { FileManager.default.isExecutableFile(atPath: $0) }
    ) {
        self.runner = runner
        self.executableOverride = executablePath
        self.environment = environment
        self.configPath = configPath
        self.authProvider = authProvider
        self.homeDirectoryPath = homeDirectoryPath
        self.isExecutableFile = isExecutableFile
    }

    /// Resolves the `colab` binary path by checking:
    /// 1. Explicit `executablePath` override
    /// 2. `VITRUVIAN_COLAB_BIN` environment variable
    /// 3. `PATH` directories
    /// 4. `~/.local/bin/colab`
    /// 5. `/opt/homebrew/bin/colab`
    /// 6. `/usr/local/bin/colab`
    public func resolveExecutablePath() throws -> String {
        var searched: [String] = []

        if let explicit = executableOverride?.trimmingCharacters(in: .whitespacesAndNewlines), !explicit.isEmpty {
            searched.append(explicit)
            if isExecutableFile(explicit) {
                return explicit
            }
            throw ColabError.cliNotInstalled(searchedPaths: searched)
        }

        if let envBin = environment["VITRUVIAN_COLAB_BIN"]?.trimmingCharacters(in: .whitespacesAndNewlines),
           !envBin.isEmpty {
            searched.append(envBin)
            if isExecutableFile(envBin) {
                return envBin
            }
        }

        var pathCandidates: [String] = []
        if let pathEnv = environment["PATH"], !pathEnv.isEmpty {
            for dir in pathEnv.split(separator: ":") {
                let candidate = URL(fileURLWithPath: String(dir)).appendingPathComponent("colab").path
                pathCandidates.append(candidate)
            }
        }

        let fallbackCandidates = [
            URL(fileURLWithPath: homeDirectoryPath).appendingPathComponent(".local/bin/colab").path,
            "/opt/homebrew/bin/colab",
            "/usr/local/bin/colab",
        ]

        var seen = Set(searched)
        for candidate in pathCandidates + fallbackCandidates {
            if seen.insert(candidate).inserted {
                searched.append(candidate)
                if isExecutableFile(candidate) {
                    return candidate
                }
            }
        }

        throw ColabError.cliNotInstalled(searchedPaths: searched)
    }

    /// Returns global CLI flags (`--config`, `--auth`) prepended before the subcommand.
    public func globalArguments() -> [String] {
        var args: [String] = []
        if let configPath, !configPath.isEmpty {
            args.append(contentsOf: ["--config", configPath])
        }
        if let authProvider {
            args.append(contentsOf: ["--auth", authProvider.rawValue])
        }
        return args
    }

    /// Checks whether `colab` is installed, reads its version, and attempts to read compute-unit balance.
    public func status() async throws -> ColabAvailabilityStatus {
        let executable = try resolveExecutablePath()
        let ver = try await version()
        do {
            let usageInfo = try await usage()
            return ColabAvailabilityStatus(
                executablePath: executable,
                version: ver,
                usage: usageInfo,
                isAuthenticated: true
            )
        } catch ColabError.notAuthenticated {
            return ColabAvailabilityStatus(
                executablePath: executable,
                version: ver,
                usage: nil,
                isAuthenticated: false
            )
        }
    }

    /// Runs `colab version` and parses the installed CLI version string.
    public func version(timeout: TimeInterval? = 15) async throws -> String {
        let result = try await runSubcommand(["version"], timeout: timeout)
        return try Self.parseVersionOutput(result.stdout)
    }

    /// Runs `colab usage` and parses account compute-unit balance, hourly rate, and active assignments.
    public func usage(timeout: TimeInterval? = 30) async throws -> ColabUsageInfo {
        let result = try await runSubcommand(["usage"], timeout: timeout)
        return try Self.parseUsageOutput(result.stdout)
    }

    /// Runs `colab new [-s NAME] [--gpu/--tpu ...] [--high-mem]` and returns the session name.
    @discardableResult
    public func new(
        session: String? = nil,
        accelerator: ColabAccelerator = .cpu,
        highMem: Bool = false,
        timeout: TimeInterval? = 180
    ) async throws -> String {
        let resolvedName = session ?? "colab-\(UUID().uuidString.prefix(8).lowercased())"
        var args = ["new", "-s", resolvedName]
        args.append(contentsOf: accelerator.cliArguments(highMem: highMem))
        do {
            _ = try await runSubcommand(args, timeout: timeout)
            return resolvedName
        } catch let error as ColabError {
            switch error {
            case .notAuthenticated, .insufficientComputeUnits, .timedOut, .cancelled, .cliNotInstalled:
                throw error
            case .commandFailed(_, _, let stderr):
                throw ColabError.sessionCreationFailed(detail: stderr.isEmpty ? "exit failure from colab new" : stderr)
            default:
                throw error
            }
        }
    }

    /// Runs `colab sessions` and parses active server assignments.
    public func sessions(timeout: TimeInterval? = 30) async throws -> [ColabSessionInfo] {
        let result = try await runSubcommand(["sessions"], timeout: timeout)
        return Self.parseSessionLines(result.stdout)
    }

    /// Runs `colab status [-s NAME]` and parses local/synced session statuses.
    public func sessionStatus(session: String? = nil, timeout: TimeInterval? = 30) async throws -> [ColabSessionInfo] {
        var args = ["status"]
        if let session {
            args.append(contentsOf: ["-s", session])
        }
        let result = try await runSubcommand(args, timeout: timeout)
        return Self.parseSessionLines(result.stdout)
    }

    /// Uploads a local file to a Colab VM via `colab upload [-s NAME] LOCAL REMOTE`.
    public func upload(
        localPath: String,
        remotePath: String,
        session: String? = nil,
        timeout: TimeInterval? = 300
    ) async throws {
        var args = ["upload"]
        if let session {
            args.append(contentsOf: ["-s", session])
        }
        args.append(contentsOf: [localPath, remotePath])
        _ = try await runSubcommand(args, timeout: timeout)
    }

    /// Downloads a remote file from a Colab VM via `colab download [-s NAME] REMOTE LOCAL`.
    public func download(
        remotePath: String,
        localPath: String,
        session: String? = nil,
        timeout: TimeInterval? = 300
    ) async throws {
        var args = ["download"]
        if let session {
            args.append(contentsOf: ["-s", session])
        }
        args.append(contentsOf: [remotePath, localPath])
        _ = try await runSubcommand(args, timeout: timeout)
    }

    /// Executes Python code or a `.py`/`.ipynb` file on an existing session via `colab exec`.
    @discardableResult
    public func exec(
        session: String? = nil,
        file: String? = nil,
        code: String? = nil,
        environment: [String: String] = [:],
        idleTimeoutSeconds: TimeInterval? = nil,
        timeout: TimeInterval? = nil,
        onOutputLine: (@Sendable (String) -> Void)? = nil
    ) async throws -> ColabCommandResult {
        guard file != nil || code != nil else {
            throw ColabError.invalidOutput(command: "colab exec", detail: "Either file or code must be provided.")
        }

        var args = ["exec"]
        if let session {
            args.append(contentsOf: ["-s", session])
        }
        if let file {
            args.append(contentsOf: ["-f", file])
        }
        if let idleTimeoutSeconds {
            args.append(contentsOf: ["--timeout", Self.formatTimeoutSeconds(idleTimeoutSeconds)])
        }
        for key in environment.keys.sorted() {
            if let value = environment[key] {
                args.append(contentsOf: ["--env", "\(key)=\(value)"])
            }
        }

        let stdinData = (file == nil) ? code?.data(using: .utf8) : nil
        return try await runSubcommand(
            args,
            stdinData: stdinData,
            timeout: timeout,
            onOutputLine: onOutputLine
        )
    }

    /// Executes a local script on a fresh ephemeral VM via `colab run`.
    @discardableResult
    public func run(
        script: String,
        scriptArguments: [String] = [],
        session: String? = nil,
        accelerator: ColabAccelerator = .cpu,
        highMem: Bool = false,
        keep: Bool = false,
        environment: [String: String] = [:],
        idleTimeoutSeconds: TimeInterval? = nil,
        timeout: TimeInterval? = nil,
        onOutputLine: (@Sendable (String) -> Void)? = nil
    ) async throws -> ColabCommandResult {
        var args = ["run"]
        if let session {
            args.append(contentsOf: ["-s", session])
        }
        args.append(contentsOf: accelerator.cliArguments(highMem: highMem))
        if keep {
            args.append("--keep")
        }
        if let idleTimeoutSeconds {
            args.append(contentsOf: ["--timeout", Self.formatTimeoutSeconds(idleTimeoutSeconds)])
        }
        for key in environment.keys.sorted() {
            if let value = environment[key] {
                args.append(contentsOf: ["--env", "\(key)=\(value)"])
            }
        }
        args.append(script)
        args.append(contentsOf: scriptArguments)

        return try await runSubcommand(args, timeout: timeout, onOutputLine: onOutputLine)
    }

    /// Installs Python packages on an active Colab VM via `colab install`.
    @discardableResult
    public func install(
        packages: [String] = [],
        requirementsFile: String? = nil,
        session: String? = nil,
        timeout: TimeInterval? = 600
    ) async throws -> ColabCommandResult {
        guard !packages.isEmpty || requirementsFile != nil else {
            throw ColabError.invalidOutput(command: "colab install", detail: "At least one package or requirementsFile is required.")
        }
        var args = ["install"]
        if let session {
            args.append(contentsOf: ["-s", session])
        }
        if let requirementsFile {
            args.append(contentsOf: ["-r", requirementsFile])
        }
        args.append(contentsOf: packages)
        return try await runSubcommand(args, timeout: timeout)
    }

    /// Terminates a session (or all sessions) via `colab stop`.
    public func stop(session: String? = nil, all: Bool = false, timeout: TimeInterval? = 60) async throws {
        var args = ["stop"]
        if all {
            args.append("--all")
        } else if let session {
            args.append(contentsOf: ["-s", session])
        }
        _ = try await runSubcommand(args, timeout: timeout)
    }

    // MARK: - Internal helpers

    private func runSubcommand(
        _ subcommandArgs: [String],
        stdinData: Data? = nil,
        timeout: TimeInterval? = nil,
        onOutputLine: (@Sendable (String) -> Void)? = nil
    ) async throws -> ColabCommandResult {
        let executable = try resolveExecutablePath()
        let fullArgs = globalArguments() + subcommandArgs
        let commandLabel = (["colab"] + subcommandArgs).joined(separator: " ")

        let result = try await runner.run(
            executable: executable,
            arguments: fullArgs,
            environment: environment,
            workingDirectory: nil,
            stdinData: stdinData,
            timeout: timeout,
            onOutputLine: onOutputLine
        )

        if result.exitCode != 0 {
            throw Self.classifyFailure(command: commandLabel, result: result)
        }
        return result
    }

    private static func formatTimeoutSeconds(_ value: TimeInterval) -> String {
        if value == value.rounded() {
            return String(Int(value))
        }
        return String(value)
    }

    static func classifyFailure(command: String, result: ColabCommandResult) -> ColabError {
        let combined = [result.stderr, result.stdout]
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
            .joined(separator: "\n")
        let lower = combined.lowercased()

        if lower.contains("not authenticated")
            || lower.contains("oauth")
            || lower.contains("defaultcredentialserror")
            || lower.contains("application-default login")
            || lower.contains("http 401")
            || lower.contains("unauthorized")
            || lower.contains("credentials") {
            return .notAuthenticated(detail: combined)
        }

        if lower.contains("compute unit")
            || lower.contains("insufficient")
            || lower.contains("precondition failed")
            || lower.contains("too many active sessions")
            || lower.contains("quota") {
            return .insufficientComputeUnits(detail: combined)
        }

        return .commandFailed(command: command, exitCode: result.exitCode, stderr: combined)
    }

    static func parseVersionOutput(_ stdout: String) throws -> String {
        let lines = stdout
            .components(separatedBy: .newlines)
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }

        for line in lines {
            if line.lowercased().hasPrefix("version:") {
                let value = line.dropFirst("version:".count).trimmingCharacters(in: .whitespacesAndNewlines)
                if !value.isEmpty {
                    return value
                }
            }
        }

        if let first = lines.first, !first.isEmpty {
            return first
        }
        throw ColabError.invalidOutput(command: "colab version", detail: "Empty version output.")
    }

    static func parseUsageOutput(_ stdout: String) throws -> ColabUsageInfo {
        var balance: Double?
        var rate: Double?
        var assignments: Int?

        for rawLine in stdout.components(separatedBy: .newlines) {
            let line = rawLine.trimmingCharacters(in: .whitespacesAndNewlines)
            if line.isEmpty { continue }

            let lower = line.lowercased()
            if lower.hasPrefix("current balance:") {
                let remainder = line.dropFirst("current balance:".count)
                balance = extractLeadingDouble(from: remainder)
            } else if lower.hasPrefix("usage rate:") {
                let remainder = line.dropFirst("usage rate:".count)
                rate = extractLeadingDouble(from: remainder)
            } else if lower.hasPrefix("active assignments:") {
                let remainder = line.dropFirst("active assignments:".count)
                if let parsed = extractLeadingDouble(from: remainder) {
                    assignments = Int(parsed)
                }
            }
        }

        guard let balance, let rate, let assignments else {
            throw ColabError.invalidOutput(
                command: "colab usage",
                detail: "Expected 'Current balance:', 'Usage rate:', and 'Active assignments:' lines; got: \(stdout.trimmingCharacters(in: .whitespacesAndNewlines))"
            )
        }

        return ColabUsageInfo(
            currentBalance: balance,
            usageRateHourly: rate,
            activeAssignments: assignments
        )
    }

    static func parseSessionLines(_ stdout: String) -> [ColabSessionInfo] {
        var parsed: [ColabSessionInfo] = []
        for rawLine in stdout.components(separatedBy: .newlines) {
            let line = rawLine.trimmingCharacters(in: .whitespacesAndNewlines)
            guard line.hasPrefix("["), let closeBracket = line.firstIndex(of: "]") else {
                continue
            }
            let name = String(line[line.index(after: line.startIndex)..<closeBracket])
            if name.caseInsensitiveCompare("colab") == .orderedSame {
                continue
            }

            let remainder = String(line[line.index(after: closeBracket)...])
                .trimmingCharacters(in: .whitespaces)
            let segments = remainder.components(separatedBy: " | ")
            guard let endpoint = segments.first?.trimmingCharacters(in: .whitespaces), !endpoint.isEmpty else {
                continue
            }

            var hardware = ""
            var shape = ""
            var variant = ""
            var status: String?

            for segment in segments.dropFirst() {
                let trimmed = segment.trimmingCharacters(in: .whitespaces)
                if trimmed.hasPrefix("Hardware:") {
                    hardware = trimmed.dropFirst("Hardware:".count).trimmingCharacters(in: .whitespaces)
                } else if trimmed.hasPrefix("Shape:") {
                    shape = trimmed.dropFirst("Shape:".count).trimmingCharacters(in: .whitespaces)
                } else if trimmed.hasPrefix("Variant:") {
                    variant = trimmed.dropFirst("Variant:".count).trimmingCharacters(in: .whitespaces)
                } else if trimmed.hasPrefix("Status:") {
                    status = trimmed.dropFirst("Status:".count).trimmingCharacters(in: .whitespaces)
                }
            }

            parsed.append(
                ColabSessionInfo(
                    name: name,
                    endpoint: endpoint,
                    hardware: hardware,
                    machineShape: shape,
                    variant: variant,
                    status: status
                )
            )
        }
        return parsed
    }

    private static func extractLeadingDouble<S: StringProtocol>(from text: S) -> Double? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        var numberChars = ""
        for ch in trimmed {
            if ch.isNumber || ch == "." || (numberChars.isEmpty && (ch == "-" || ch == "+")) {
                numberChars.append(ch)
            } else {
                break
            }
        }
        return Double(numberChars)
    }
}
