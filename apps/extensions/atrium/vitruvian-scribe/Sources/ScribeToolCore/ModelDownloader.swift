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

public enum ModelDownloadError: Error, LocalizedError, Equatable, Sendable {
    case missingFileVariant(String)
    case alreadyDownloading(String)
    case cancelled
    case downloadFailed(String)
    case checksumMismatch(expected: String, actual: String)

    public var errorDescription: String? {
        switch self {
        case .missingFileVariant(let id):
            return "Model \(id) has no downloadable file entry in catalog.json"
        case .alreadyDownloading(let id):
            return "Already downloading \(id)"
        case .cancelled:
            return "Download cancelled"
        case .downloadFailed(let reason):
            return "Model download failed: \(reason)"
        case .checksumMismatch(let expected, let actual):
            return "Model SHA-256 mismatch (expected \(expected.prefix(12))…, got \(actual.prefix(12))…)"
        }
    }
}

/// Protocol abstracting model downloads so unit tests can drive progress/errors without hitting the network.
public protocol ModelDownloading: Sendable {
    func startDownload(
        model: CatalogModel,
        onProgress: @escaping @Sendable (Double, String) -> Void,
        onComplete: @escaping @Sendable (Result<URL, Error>) -> Void
    )
    func cancel()
}

/// Resumable model downloader that tries HuggingFace Hub first, falls back to
/// `blob.handy.computer`, verifies SHA-256 with `CryptoKit`, and moves the file
/// atomically into `ToolData/dev.vitruvian.scribe/models/<id>/<filename>`.
public final class ModelDownloader: ModelDownloading, @unchecked Sendable {
    private let resolver: ModelResolver
    private let lock = NSLock()
    private var activeTask: URLSessionDownloadTask?
    private var activeModelID: String?
    private var cancelled = false

    public init(resolver: ModelResolver) {
        self.resolver = resolver
    }

    public func startDownload(
        model: CatalogModel,
        onProgress: @escaping @Sendable (Double, String) -> Void,
        onComplete: @escaping @Sendable (Result<URL, Error>) -> Void
    ) {
        guard let variant = model.defaultFile, let destination = resolver.toolDataDestination(for: model) else {
            onComplete(.failure(ModelDownloadError.missingFileVariant(model.id)))
            return
        }

        let alreadyRunning: String? = lock.withLock {
            if let active = activeModelID { return active }
            activeModelID = model.id
            cancelled = false
            return nil
        }
        if let alreadyRunning {
            onComplete(.failure(ModelDownloadError.alreadyDownloading(alreadyRunning)))
            return
        }

        let urls = [model.huggingFaceURL, model.mirrorURL].compactMap { $0 }
        let partialDir = destination.deletingLastPathComponent()
        let partialFile = partialDir.appendingPathComponent(variant.filename + ".partial")
        let resumeDataFile = partialDir.appendingPathComponent(variant.filename + ".resume")

        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            guard let self else { return }
            defer {
                self.lock.withLock {
                    self.activeTask = nil
                    self.activeModelID = nil
                }
            }

            var lastError: Error = ModelDownloadError.downloadFailed("No download URLs available")
            var downloaded = false

            for (idx, url) in urls.enumerated() {
                if self.isCancelled {
                    onComplete(.failure(ModelDownloadError.cancelled))
                    return
                }
                let sourceLabel = idx == 0 ? "HuggingFace" : "mirror"
                onProgress(0.0, "Downloading \(model.name) (\(sourceLabel))…")
                do {
                    try self.downloadSingle(
                        url: url,
                        partialFile: partialFile,
                        resumeDataFile: resumeDataFile,
                        expectedBytes: variant.size,
                        onProgress: { frac in
                            let pct = Int((frac * 100.0).rounded())
                            onProgress(frac, "Downloading \(model.name) (\(pct)%)…")
                        }
                    )
                    downloaded = true
                    break
                } catch {
                    if self.isCancelled {
                        onComplete(.failure(ModelDownloadError.cancelled))
                        return
                    }
                    lastError = error
                }
            }

            guard downloaded else {
                onComplete(.failure(ModelDownloadError.downloadFailed(lastError.localizedDescription)))
                return
            }

            onProgress(1.0, "Verifying SHA-256…")
            do {
                let actualHash = try SHA256Verifier.hexDigest(ofFileAt: partialFile)
                guard actualHash.lowercased() == variant.sha256.lowercased() else {
                    try? FileManager.default.removeItem(at: partialFile)
                    try? FileManager.default.removeItem(at: resumeDataFile)
                    onComplete(.failure(ModelDownloadError.checksumMismatch(expected: variant.sha256,
                                                                            actual: actualHash)))
                    return
                }
                let fm = FileManager.default
                if fm.fileExists(atPath: destination.path) {
                    try fm.removeItem(at: destination)
                }
                try fm.moveItem(at: partialFile, to: destination)
                try? fm.removeItem(at: resumeDataFile)
                onComplete(.success(destination))
            } catch {
                onComplete(.failure(error))
            }
        }
    }

    public func cancel() {
        let taskToCancel: URLSessionDownloadTask? = lock.withLock {
            cancelled = true
            return activeTask
        }
        taskToCancel?.cancel()
    }

    private var isCancelled: Bool {
        lock.withLock { cancelled }
    }

    private func downloadSingle(url: URL, partialFile: URL, resumeDataFile: URL, expectedBytes: Int64,
                                onProgress: @escaping @Sendable (Double) -> Void) throws {
        try FileManager.default.createDirectory(at: partialFile.deletingLastPathComponent(),
                                                withIntermediateDirectories: true)

        let resultBox = LockedBox<Result<Void, Error>>(.failure(ModelDownloadError.cancelled))
        let semaphore = DispatchSemaphore(value: 0)
        let delegate = ResumableDownloadDelegate(
            destination: partialFile,
            resumeDataFile: resumeDataFile,
            expectedBytes: expectedBytes,
            onProgress: onProgress
        ) { result in
            resultBox.set(result)
            semaphore.signal()
        }
        let session = URLSession(configuration: .default, delegate: delegate, delegateQueue: nil)
        defer { session.finishTasksAndInvalidate() }

        let task: URLSessionDownloadTask
        if let resumeData = try? Data(contentsOf: resumeDataFile), !resumeData.isEmpty {
            task = session.downloadTask(withResumeData: resumeData)
        } else {
            task = session.downloadTask(with: url)
        }
        lock.withLock { activeTask = task }
        task.resume()
        semaphore.wait()

        switch resultBox.get() {
        case .success:
            return
        case .failure(let error):
            throw error
        }
    }
}

private final class ResumableDownloadDelegate: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
    private let destination: URL
    private let resumeDataFile: URL
    private let expectedBytes: Int64
    private let onProgress: @Sendable (Double) -> Void
    private let onFinish: @Sendable (Result<Void, Error>) -> Void
    private let lock = NSLock()
    private var finished = false

    init(destination: URL, resumeDataFile: URL, expectedBytes: Int64,
         onProgress: @escaping @Sendable (Double) -> Void,
         onFinish: @escaping @Sendable (Result<Void, Error>) -> Void) {
        self.destination = destination
        self.resumeDataFile = resumeDataFile
        self.expectedBytes = expectedBytes
        self.onProgress = onProgress
        self.onFinish = onFinish
    }

    private func completeOnce(_ result: Result<Void, Error>) {
        let shouldFire = lock.withLock { () -> Bool in
            guard !finished else { return false }
            finished = true
            return true
        }
        if shouldFire { onFinish(result) }
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask,
                    didWriteData bytesWritten: Int64, totalBytesWritten: Int64,
                    totalBytesExpectedToWrite: Int64) {
        let total = totalBytesExpectedToWrite > 0 ? totalBytesExpectedToWrite : expectedBytes
        guard total > 0 else { return }
        let fraction = min(1.0, max(0.0, Double(totalBytesWritten) / Double(total)))
        onProgress(fraction)
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask,
                    didFinishDownloadingTo location: URL) {
        if let http = downloadTask.response as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
            completeOnce(.failure(NSError(domain: "VitruvianScribe.ModelDownload", code: http.statusCode,
                                          userInfo: [NSLocalizedDescriptionKey: "HTTP \(http.statusCode)"])))
            return
        }
        do {
            let fm = FileManager.default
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
            let nsErr = error as NSError
            #if canImport(Darwin)
            if let resumeData = nsErr.userInfo[NSURLSessionDownloadTaskResumeData] as? Data {
                try? resumeData.write(to: resumeDataFile, options: .atomic)
            }
            #endif
            completeOnce(.failure(error))
        }
    }
}
