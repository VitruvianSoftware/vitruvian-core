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

import CryptoKit
import Foundation

/// Capabilities advertised for an ASR model in Handy's `catalog.json`.
public struct ModelCapabilities: Codable, Equatable, Sendable {
    public let streaming: Bool
    public let translate: Bool
    public let languageDetection: Bool
    public let timestamps: Bool

    public init(streaming: Bool = false, translate: Bool = false, languageDetection: Bool = false,
                timestamps: Bool = false) {
        self.streaming = streaming
        self.translate = translate
        self.languageDetection = languageDetection
        self.timestamps = timestamps
    }
}

/// A quantized GGUF artifact entry inside a catalog model.
public struct ModelFileVariant: Codable, Equatable, Sendable {
    public let filename: String
    public let size: Int64
    public let sha256: String

    public init(filename: String, size: Int64, sha256: String) {
        self.filename = filename
        self.size = size
        self.sha256 = sha256
    }
}

/// A single model entry parsed from Handy's `catalog.json`.
public struct CatalogModel: Codable, Equatable, Sendable {
    public let id: String
    public let name: String
    public let description: String
    public let repository: String
    public let revision: String
    public let previousRevisions: [String]
    public let license: String
    public let family: String
    public let parameters: String
    public let languages: [String]
    public let capabilities: ModelCapabilities
    public let quant: String
    public let role: String
    public let curated: Bool
    public let files: [String: ModelFileVariant]

    public init(id: String, name: String, description: String, repository: String, revision: String,
                previousRevisions: [String] = [], license: String = "", family: String = "",
                parameters: String = "", languages: [String] = [], capabilities: ModelCapabilities = .init(),
                quant: String = "Q8_0", role: String = "asr", curated: Bool = false,
                files: [String: ModelFileVariant] = [:]) {
        self.id = id
        self.name = name
        self.description = description
        self.repository = repository
        self.revision = revision
        self.previousRevisions = previousRevisions
        self.license = license
        self.family = family
        self.parameters = parameters
        self.languages = languages
        self.capabilities = capabilities
        self.quant = quant
        self.role = role
        self.curated = curated
        self.files = files
    }

    private enum CodingKeys: String, CodingKey {
        case id, name, description, repository, revision, previousRevisions, license, family
        case parameters, languages, capabilities, quant, role, curated, files
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        description = try c.decodeIfPresent(String.self, forKey: .description) ?? ""
        repository = try c.decode(String.self, forKey: .repository)
        revision = try c.decode(String.self, forKey: .revision)
        previousRevisions = try c.decodeIfPresent([String].self, forKey: .previousRevisions) ?? []
        license = try c.decodeIfPresent(String.self, forKey: .license) ?? ""
        family = try c.decodeIfPresent(String.self, forKey: .family) ?? ""
        parameters = try c.decodeIfPresent(String.self, forKey: .parameters) ?? ""
        languages = try c.decodeIfPresent([String].self, forKey: .languages) ?? []
        capabilities = try c.decodeIfPresent(ModelCapabilities.self, forKey: .capabilities) ?? .init()
        quant = try c.decodeIfPresent(String.self, forKey: .quant) ?? "Q8_0"
        role = try c.decodeIfPresent(String.self, forKey: .role) ?? "asr"
        curated = try c.decodeIfPresent(Bool.self, forKey: .curated) ?? false
        files = try c.decodeIfPresent([String: ModelFileVariant].self, forKey: .files) ?? [:]
    }

    /// Preferred quantized file variant (defaults to `quant`, falling back to `Q8_0` or first available).
    public var defaultFile: ModelFileVariant? {
        if let preferred = files[quant] { return preferred }
        if let q8 = files["Q8_0"] { return q8 }
        return files.values.first
    }

    /// Human-readable size label, e.g. `"697 MB"`.
    public var sizeLabel: String {
        guard let bytes = defaultFile?.size, bytes > 0 else { return "Unknown" }
        let mb = Double(bytes) / 1_048_576.0
        if mb >= 1024.0 {
            return String(format: "%.1f GB", mb / 1024.0)
        }
        return "\(Int(mb.rounded())) MB"
    }

    /// Primary HuggingFace Hub download URL.
    public var huggingFaceURL: URL? {
        guard let file = defaultFile else { return nil }
        return URL(string: "https://huggingface.co/\(repository)/resolve/\(revision)/\(file.filename)")
    }

    /// Handy mirror fallback URL (`blob.handy.computer`).
    public var mirrorURL: URL? {
        guard let file = defaultFile else { return nil }
        return URL(string: "https://blob.handy.computer/\(repository)/\(revision)/\(file.filename)")
    }

    /// HuggingFace shared cache directory name (`models--org--repo`).
    public var hfCacheDirectoryName: String {
        "models--" + repository.replacingOccurrences(of: "/", with: "--")
    }
}

/// Top-level `catalog.json` document.
public struct ModelCatalog: Equatable, Sendable {
    public let schema: Int
    public let models: [CatalogModel]

    private struct RawCatalog: Decodable {
        let schema: Int
        let models: [CatalogModel]
    }

    public init(schema: Int = 2, models: [CatalogModel]) {
        self.schema = schema
        self.models = models
    }

    public static func load(from url: URL) throws -> ModelCatalog {
        let data = try Data(contentsOf: url)
        return try load(data: data)
    }

    public static func load(data: Data) throws -> ModelCatalog {
        let raw = try JSONDecoder().decode(RawCatalog.self, from: data)
        return ModelCatalog(schema: raw.schema, models: raw.models)
    }

    public static let defaultModelID = "parakeet-unified-en-0.6b"

    /// Curated ASR models shown in the Scribe settings & island picker.
    public static let featuredIDs: [String] = [
        "parakeet-unified-en-0.6b",
        "nemotron-3.5-asr-streaming-0.6b",
        "canary-180m-flash",
        "whisper-small",
        "whisper-medium",
        "whisper-large-v3-turbo",
        "parakeet-tdt-0.6b-v3",
        "parakeet-tdt_ctc-110m",
    ]

    public func model(id: String) -> CatalogModel? {
        models.first { $0.id == id }
    }

    public var asrModels: [CatalogModel] {
        models.filter { $0.role == "asr" }
    }

    public var featuredModels: [CatalogModel] {
        let byID = Dictionary(uniqueKeysWithValues: asrModels.map { ($0.id, $0) })
        let ordered = Self.featuredIDs.compactMap { byID[$0] }
        if !ordered.isEmpty { return ordered }
        return Array(asrModels.filter(\.curated).prefix(8))
    }
}

/// Where a resolved model file was found on disk.
public enum ModelLocationSource: String, Equatable, Sendable {
    case huggingFaceCache
    case toolData
}

public struct ResolvedModelFile: Equatable, Sendable {
    public let url: URL
    public let source: ModelLocationSource

    public init(url: URL, source: ModelLocationSource) {
        self.url = url
        self.source = source
    }
}

/// Locates downloaded ASR models and bundled Silero VAD weights on disk.
///
/// Priority for ASR models:
/// 1. Shared HuggingFace cache (`~/.cache/huggingface/hub/models--<org>--<repo>/snapshots/<rev>/<file>`)
///    so models already downloaded by Handy or HuggingFace CLI work immediately.
/// 2. Extension-owned storage (`<dataFolder>/models/<model-id>/<file>`).
public struct ModelResolver: Sendable {
    public let dataFolder: URL
    public let huggingFaceHubDir: URL
    public let bundleRoot: URL

    public init(dataFolder: URL, huggingFaceHubDir: URL? = nil, bundleRoot: URL? = nil) {
        self.dataFolder = dataFolder
        if let huggingFaceHubDir {
            self.huggingFaceHubDir = huggingFaceHubDir
        } else if let envHub = ProcessInfo.processInfo.environment["HF_HUB_CACHE"], !envHub.isEmpty {
            self.huggingFaceHubDir = URL(fileURLWithPath: envHub, isDirectory: true)
        } else if let envHome = ProcessInfo.processInfo.environment["HF_HOME"], !envHome.isEmpty {
            self.huggingFaceHubDir = URL(fileURLWithPath: envHome, isDirectory: true)
                .appendingPathComponent("hub", isDirectory: true)
        } else {
            self.huggingFaceHubDir = FileManager.default.homeDirectoryForCurrentUser
                .appendingPathComponent(".cache/huggingface/hub", isDirectory: true)
        }
        if let bundleRoot {
            self.bundleRoot = bundleRoot
        } else {
            self.bundleRoot = Self.discoverBundleRoot()
        }
    }

    /// Discovers the extension's folder (`built/vitruvian-scribe` or installed `dev.vitruvian.scribe/`)
    /// relative to the running `bin/tool` executable.
    public static func discoverBundleRoot(executableURL: URL? = nil) -> URL {
        let exe = (executableURL ?? URL(fileURLWithPath: CommandLine.arguments[0])).resolvingSymlinksInPath()
        let binDir = exe.deletingLastPathComponent()
        if binDir.lastPathComponent == "bin" {
            return binDir.deletingLastPathComponent()
        }
        return binDir
    }

    public var catalogURL: URL {
        bundleRoot.appendingPathComponent("upstream/src-tauri/src/catalog/catalog.json")
    }

    public var vadModelURL: URL {
        bundleRoot.appendingPathComponent("upstream/src-tauri/resources/models/silero-vad-v6.2-F32.gguf")
    }

    public func toolDataDestination(for model: CatalogModel) -> URL? {
        guard let file = model.defaultFile else { return nil }
        return dataFolder
            .appendingPathComponent("models", isDirectory: true)
            .appendingPathComponent(model.id, isDirectory: true)
            .appendingPathComponent(file.filename)
    }

    /// Resolves an already-installed GGUF file for `model`, checking HuggingFace cache first.
    public func resolve(_ model: CatalogModel) -> ResolvedModelFile? {
        guard let file = model.defaultFile else { return nil }
        let fm = FileManager.default

        // 1. HuggingFace shared cache: exact revision first, then previous revisions, then any snapshot.
        let repoSnapshotsDir = huggingFaceHubDir
            .appendingPathComponent(model.hfCacheDirectoryName, isDirectory: true)
            .appendingPathComponent("snapshots", isDirectory: true)

        var candidateRevisions = [model.revision] + model.previousRevisions
        if let extraSnapshots = try? fm.contentsOfDirectory(atPath: repoSnapshotsDir.path) {
            for snap in extraSnapshots.sorted() where !candidateRevisions.contains(snap) {
                candidateRevisions.append(snap)
            }
        }
        for rev in candidateRevisions {
            let candidate = repoSnapshotsDir
                .appendingPathComponent(rev, isDirectory: true)
                .appendingPathComponent(file.filename)
            if isNonEmptyRegularFile(candidate) {
                return ResolvedModelFile(url: candidate.resolvingSymlinksInPath(), source: .huggingFaceCache)
            }
        }

        // 2. Extension ToolData storage.
        if let local = toolDataDestination(for: model), isNonEmptyRegularFile(local) {
            return ResolvedModelFile(url: local, source: .toolData)
        }

        return nil
    }

    /// Deletes a model stored inside `ToolData` (never deletes the user's shared HF cache).
    public func deleteToolDataModel(_ model: CatalogModel) throws -> Bool {
        let modelDir = dataFolder
            .appendingPathComponent("models", isDirectory: true)
            .appendingPathComponent(model.id, isDirectory: true)
        guard FileManager.default.fileExists(atPath: modelDir.path) else { return false }
        try FileManager.default.removeItem(at: modelDir)
        return true
    }

    private func isNonEmptyRegularFile(_ url: URL) -> Bool {
        let resolved = url.resolvingSymlinksInPath()
        guard let attrs = try? FileManager.default.attributesOfItem(atPath: resolved.path),
              let type = attrs[.type] as? FileAttributeType,
              type == .typeRegular,
              let size = attrs[.size] as? NSNumber else {
            return false
        }
        return size.int64Value > 0
    }
}

/// Streaming SHA-256 verification helper powered by `CryptoKit`.
public enum SHA256Verifier {
    public static func hexDigest(of data: Data) -> String {
        let digest = SHA256.hash(data: data)
        return digest.map { String(format: "%02x", $0) }.joined()
    }

    public static func hexDigest(ofFileAt url: URL, chunkSize: Int = 1_048_576) throws -> String {
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        var hasher = SHA256()
        while true {
            let chunk = try handle.read(upToCount: chunkSize) ?? Data()
            if chunk.isEmpty { break }
            hasher.update(data: chunk)
        }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }

    public static func verify(fileAt url: URL, expectedHex: String) throws -> Bool {
        let actual = try hexDigest(ofFileAt: url)
        return actual.lowercased() == expectedHex.lowercased()
    }
}
