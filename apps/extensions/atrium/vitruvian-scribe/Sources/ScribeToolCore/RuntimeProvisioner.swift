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

/// Architecture-pinned `transcribe.cpp` native release artifact.
public struct RuntimeArtifactSpec: Equatable, Sendable {
    public let version: String
    public let archSlug: String
    public let archiveFolderName: String
    public let downloadURL: URL
    public let sha256: String

    public init(version: String, archSlug: String, archiveFolderName: String, downloadURL: URL, sha256: String) {
        self.version = version
        self.archSlug = archSlug
        self.archiveFolderName = archiveFolderName
        self.downloadURL = downloadURL
        self.sha256 = sha256
    }

    public static let transcribeVersion = "0.6.0"

    public static let macOSArm64Metal = RuntimeArtifactSpec(
        version: transcribeVersion,
        archSlug: "arm64-metal",
        archiveFolderName: "transcribe-native-macos-arm64-metal",
        downloadURL: URL(
            string: "https://github.com/handy-computer/transcribe.cpp/releases/download/v0.6.0/transcribe-native-0.6.0-macos-arm64-metal.tar.gz"
        )!,
        sha256: "fd0449374270bf29e38669dbb503d9ab646b0ee6f04a6fff208f2e76c41bde2a"
    )

    public static let macOSX86_64CPU = RuntimeArtifactSpec(
        version: transcribeVersion,
        archSlug: "x86_64-cpu",
        archiveFolderName: "transcribe-native-macos-x86_64-cpu",
        downloadURL: URL(
            string: "https://github.com/handy-computer/transcribe.cpp/releases/download/v0.6.0/transcribe-native-0.6.0-macos-x86_64-cpu.tar.gz"
        )!,
        sha256: "0b5382a82b973c6d2bed58a6fb309af0eb863fc3296a220d5f548dc2c7c3967f"
    )

    public static var currentMacOS: RuntimeArtifactSpec {
        #if arch(arm64)
        return .macOSArm64Metal
        #else
        return .macOSX86_64CPU
        #endif
    }
}

public enum RuntimeProvisionError: Error, LocalizedError, Equatable, Sendable {
    case overrideNotFound(String)
    case downloadFailed(String)
    case checksumMismatch(expected: String, actual: String)
    case extractionFailed(String)
    case libraryMissingAfterExtract(String)

    public var errorDescription: String? {
        switch self {
        case .overrideNotFound(let path):
            return "VITRUVIAN_SCRIBE_LIB_PATH does not exist: \(path)"
        case .downloadFailed(let reason):
            return "Failed to download transcribe runtime: \(reason)"
        case .checksumMismatch(let expected, let actual):
            return "Runtime archive SHA-256 mismatch (expected \(expected), got \(actual))"
        case .extractionFailed(let reason):
            return "Failed to extract transcribe runtime archive: \(reason)"
        case .libraryMissingAfterExtract(let path):
            return "libtranscribe.dylib missing after extraction at \(path)"
        }
    }
}

/// Provisions and verifies `libtranscribe.dylib` (plus sibling `libggml*.dylib` modules)
/// in `<dataFolder>/runtime/v0.6.0/<archSlug>/`.
public final class RuntimeProvisioner: Sendable {
    public let dataFolder: URL
    public let spec: RuntimeArtifactSpec
    public let envOverridePath: String?

    public init(dataFolder: URL, spec: RuntimeArtifactSpec = .currentMacOS,
                envOverridePath: String? = ProcessInfo.processInfo.environment["VITRUVIAN_SCRIBE_LIB_PATH"]) {
        self.dataFolder = dataFolder
        self.spec = spec
        self.envOverridePath = envOverridePath
    }

    /// Directory containing `libtranscribe.dylib` and `libggml*.dylib` once provisioned.
    public var runtimeDirectory: URL {
        dataFolder
            .appendingPathComponent("runtime", isDirectory: true)
            .appendingPathComponent("v\(spec.version)", isDirectory: true)
            .appendingPathComponent(spec.archSlug, isDirectory: true)
    }

    public var libraryURL: URL {
        runtimeDirectory.appendingPathComponent("libtranscribe.dylib")
    }

    /// Returns the already-provisioned (or env-overridden) `libtranscribe.dylib` URL if available.
    public func existingLibraryURL() throws -> URL? {
        let fm = FileManager.default
        if let overridePath = envOverridePath, !overridePath.isEmpty {
            let url = URL(fileURLWithPath: overridePath)
            guard fm.fileExists(atPath: url.path) else {
                throw RuntimeProvisionError.overrideNotFound(overridePath)
            }
            return url
        }
        if fm.fileExists(atPath: libraryURL.path) {
            return libraryURL
        }
        return nil
    }

    /// Ensures `libtranscribe.dylib` is provisioned locally, downloading & SHA-256-verifying on first run.
    public func ensureLibrary(onProgress: (@Sendable (Double) -> Void)? = nil) throws -> URL {
        if let existing = try existingLibraryURL() {
            return existing
        }

        let fm = FileManager.default
        let stagingDir = dataFolder
            .appendingPathComponent("runtime", isDirectory: true)
            .appendingPathComponent(".staging-\(UUID().uuidString)", isDirectory: true)
        try fm.createDirectory(at: stagingDir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: stagingDir) }

        let archiveURL = stagingDir.appendingPathComponent("transcribe-native.tar.gz")
        try downloadArchive(from: spec.downloadURL, to: archiveURL, onProgress: onProgress)

        let actualHash = try SHA256Verifier.hexDigest(ofFileAt: archiveURL)
        guard actualHash.lowercased() == spec.sha256.lowercased() else {
            throw RuntimeProvisionError.checksumMismatch(expected: spec.sha256, actual: actualHash)
        }

        try extractTarGz(archiveURL: archiveURL, into: stagingDir)

        let extractedFolder = stagingDir.appendingPathComponent(spec.archiveFolderName, isDirectory: true)
        let extractedLib = extractedFolder.appendingPathComponent("libtranscribe.dylib")
        guard fm.fileExists(atPath: extractedLib.path) else {
            throw RuntimeProvisionError.libraryMissingAfterExtract(extractedLib.path)
        }

        let parentDir = runtimeDirectory.deletingLastPathComponent()
        try fm.createDirectory(at: parentDir, withIntermediateDirectories: true)
        if fm.fileExists(atPath: runtimeDirectory.path) {
            try fm.removeItem(at: runtimeDirectory)
        }
        try fm.moveItem(at: extractedFolder, to: runtimeDirectory)
        return libraryURL
    }

    private func downloadArchive(from url: URL, to destination: URL,
                                 onProgress: (@Sendable (Double) -> Void)?) throws {
        let resultBox = LockedBox<Result<Void, Error>>(.failure(RuntimeProvisionError.downloadFailed("cancelled")))
        let semaphore = DispatchSemaphore(value: 0)

        let delegate = ProgressDownloadDelegate(destination: destination, onProgress: onProgress) { result in
            resultBox.set(result)
            semaphore.signal()
        }
        let session = URLSession(configuration: .ephemeral, delegate: delegate, delegateQueue: nil)
        defer { session.finishTasksAndInvalidate() }
        let task = session.downloadTask(with: url)
        task.resume()
        semaphore.wait()

        switch resultBox.get() {
        case .success:
            return
        case .failure(let error):
            throw RuntimeProvisionError.downloadFailed(error.localizedDescription)
        }
    }

    private func extractTarGz(archiveURL: URL, into directory: URL) throws {
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/usr/bin/tar")
        proc.arguments = ["-xzf", archiveURL.path, "-C", directory.path]
        let stderrPipe = Pipe()
        proc.standardError = stderrPipe
        proc.standardOutput = Pipe()
        try proc.run()
        proc.waitUntilExit()
        if proc.terminationStatus != 0 {
            let errData = stderrPipe.fileHandleForReading.readDataToEndOfFile()
            let errText = String(data: errData, encoding: .utf8) ?? "exit \(proc.terminationStatus)"
            throw RuntimeProvisionError.extractionFailed(errText.trimmingCharacters(in: .whitespacesAndNewlines))
        }
    }
}

/// Thread-safe value container for synchronous semaphore handoffs under Swift 6.
final class LockedBox<T>: @unchecked Sendable {
    private let lock = NSLock()
    private var value: T

    init(_ value: T) {
        self.value = value
    }

    func get() -> T {
        lock.withLock { value }
    }

    func set(_ newValue: T) {
        lock.withLock { value = newValue }
    }
}

final class ProgressDownloadDelegate: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
    private let destination: URL
    private let onProgress: (@Sendable (Double) -> Void)?
    private let onFinish: @Sendable (Result<Void, Error>) -> Void
    private let lock = NSLock()
    private var finished = false

    init(destination: URL, onProgress: (@Sendable (Double) -> Void)?,
         onFinish: @escaping @Sendable (Result<Void, Error>) -> Void) {
        self.destination = destination
        self.onProgress = onProgress
        self.onFinish = onFinish
    }

    private func completeOnce(_ result: Result<Void, Error>) {
        let shouldFire = lock.withLock { () -> Bool in
            guard !finished else { return false }
            finished = true
            return true
        }
        if shouldFire {
            onFinish(result)
        }
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask,
                    didWriteData bytesWritten: Int64, totalBytesWritten: Int64,
                    totalBytesExpectedToWrite: Int64) {
        guard totalBytesExpectedToWrite > 0 else { return }
        let fraction = min(1.0, max(0.0, Double(totalBytesWritten) / Double(totalBytesExpectedToWrite)))
        onProgress?(fraction)
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask,
                    didFinishDownloadingTo location: URL) {
        if let http = downloadTask.response as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
            completeOnce(.failure(NSError(domain: "VitruvianScribe.Download", code: http.statusCode,
                                          userInfo: [NSLocalizedDescriptionKey: "HTTP \(http.statusCode)"])))
            return
        }
        do {
            let fm = FileManager.default
            try fm.createDirectory(at: destination.deletingLastPathComponent(), withIntermediateDirectories: true)
            if fm.fileExists(atPath: destination.path) {
                try fm.removeItem(at: destination)
            }
            try fm.moveItem(at: location, to: destination)
            completeOnce(.success(()))
        } catch {
            completeOnce(.failure(error))
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: (any Error)?) {
        if let error {
            completeOnce(.failure(error))
        }
    }
}
