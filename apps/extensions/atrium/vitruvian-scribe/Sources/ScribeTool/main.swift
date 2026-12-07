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

// Vitruvian Scribe executable (`bin/tool`):
//   bin/tool                                       -> Atrium Protocol 2 extension loop
//   bin/tool --transcribe-worker                   -> Process-isolated libtranscribe.dylib worker
//   bin/tool --transcribe-wav <path> [--model ...] -> Offline Metal/CPU WAV transcription smoke CLI

import Foundation
import ScribeToolCore
import VitruvianToolKit
import VitruvianToolProtocol

// MARK: - Protocol 2 Host Adapter

final class KitScribeHost: ScribeHost, @unchecked Sendable {
    var app: App?
    var panels: [String: Panel] = [:]
    let waker: ToolWaker

    init(waker: ToolWaker) {
        self.waker = waker
    }

    var language: String { app?.language ?? "en" }

    func value(_ key: String) -> JSONValue? {
        try? app?.value(key)
    }

    func setValue(_ value: JSONValue, for key: String) {
        try? app?.setValue(value, for: key)
    }

    func showMessage(_ message: String, icon: String) {
        try? app?.showMessage(message, icon: icon)
    }

    func open(_ url: String) -> Bool {
        (try? app?.open(url)) ?? false
    }

    func paste(_ text: String) -> PasteOutcome {
        do {
            try app?.paste(text)
            return .pasted
        } catch let error as RPCErrorObject {
            if RefusalCode(error) == .permissionMissing {
                return .permissionDenied
            }
            app?.log("keystrokes/paste failed: \(error.message)")
            return .failed(error.message)
        } catch {
            app?.log("keystrokes/paste failed: \(error)")
            return .failed(error.localizedDescription)
        }
    }

    func copyText(_ text: String) -> Bool {
        do {
            return try app?.setClipboardText(text) ?? false
        } catch {
            app?.log("clipboard/writeText failed: \(error)")
            return false
        }
    }

    func status(_ status: ScribeIslandStatus) {
        do {
            try app?.status(status.state, text: status.text, icon: status.icon,
                            activity: status.activity, since: status.since)
        } catch {
            app?.log("ui/status failed: \(error)")
        }
    }

    func render(panel: String, _ tree: UITree) {
        panels[panel]?.render(tree)
    }

    func setRunnable(_ commands: [String]) {
        app?.setRunnable(commands)
    }

    func supports(_ feature: ProtocolFeature) -> Bool {
        app?.supports(feature) ?? false
    }

    func log(_ message: String) {
        app?.log(message)
    }

    func scheduleOnToolThread(_ work: @escaping @Sendable () -> Void) {
        waker.later { app in
            self.app = app
            work()
        }
    }
}

// MARK: - Dry-Run Harness (used by SDK conformance suite in sandboxed CI)

private final class DryRunAudioCapture: AudioCapturing, @unchecked Sendable {
    func microphonePermission() -> MicrophonePermissionStatus { .authorized }
    func availableInputDevices() -> [AudioInputDevice] {
        [AudioInputDevice(deviceID: 1, uid: "dryrun-mic", name: "Built-in Microphone", isDefault: true)]
    }
    func startCapture(deviceUID: String?, onSamples: @escaping @Sendable ([Float]) -> Void) throws -> String {
        "Built-in Microphone"
    }
    func stopCapture() -> [Float] { [Float](repeating: 0.01, count: 1600) }
    func cancelCapture() {}
}

private final class DryRunEngine: TranscriptionEngine, @unchecked Sendable {
    func ensureRuntime(onProgress: @escaping @Sendable (Double) -> Void) throws -> URL {
        URL(fileURLWithPath: "/dev/null")
    }
    func loadModel(modelPath: String) throws -> LoadedModelInfo {
        LoadedModelInfo(path: modelPath, architecture: "parakeet", variant: "dryrun",
                        backend: "Metal", supportsStreaming: true, supportsLanguageDetect: false,
                        languages: ["en"])
    }
    func transcribeBatch(modelPath: String, pcm: [Float], language: String?, useVad: Bool,
                         vadModelPath: String?) throws -> String {
        "Dry run transcript."
    }
    func streamBegin(modelPath: String, language: String?) throws -> LoadedModelInfo {
        try loadModel(modelPath: modelPath)
    }
    func streamFeed(pcm: [Float]) throws -> String { "Dry run" }
    func streamFinalize() throws -> String { "Dry run transcript." }
    func streamReset() {}
    func shutdown() {}
}

private final class DryRunDownloader: ModelDownloading, @unchecked Sendable {
    func startDownload(model: CatalogModel, onProgress: @escaping @Sendable (Double, String) -> Void,
                       onComplete: @escaping @Sendable (Result<URL, Error>) -> Void) {
        onProgress(1.0, "Dry run complete")
        onComplete(.success(URL(fileURLWithPath: "/dev/null")))
    }
    func cancel() {}
}

private final class InMemoryHistoryStore: TranscriptStoring, @unchecked Sendable {
    private let lock = NSLock()
    private var items: [TranscriptEntry] = []
    private var nextID: Int64 = 0

    func append(text: String, modelID: String, durationMs: Int, at date: Date) throws -> TranscriptEntry {
        lock.withLock {
            nextID += 1
            let entry = TranscriptEntry(id: nextID, createdAt: date, modelID: modelID,
                                        durationMs: durationMs, text: text)
            items.insert(entry, at: 0)
            return entry
        }
    }
    func recent(limit: Int) throws -> [TranscriptEntry] {
        lock.withLock { Array(items.prefix(limit)) }
    }
    func latest() throws -> TranscriptEntry? {
        lock.withLock { items.first }
    }
    func delete(id: Int64) throws {
        lock.withLock { items.removeAll { $0.id == id } }
    }
    func clear() throws {
        lock.withLock { items.removeAll() }
    }
}

// MARK: - Offline WAV Smoke CLI (--transcribe-wav)

private func runTranscribeWAVCLI(args: [String]) -> Int32 {
    var wavPath: String?
    var modelArg: String?
    var useVad = true
    var jsonOutput = false
    var removeFillers = true
    var dataDirOverride: String?

    var i = 0
    while i < args.count {
        switch args[i] {
        case "--transcribe-wav":
            i += 1
            if i < args.count { wavPath = args[i] }
        case "--model":
            i += 1
            if i < args.count { modelArg = args[i] }
        case "--data-dir":
            i += 1
            if i < args.count { dataDirOverride = args[i] }
        case "--no-vad":
            useVad = false
        case "--keep-fillers":
            removeFillers = false
        case "--json":
            jsonOutput = true
        default:
            if wavPath == nil && !args[i].hasPrefix("-") {
                wavPath = args[i]
            }
        }
        i += 1
    }

    guard let wavPath, !wavPath.isEmpty else {
        fputs("usage: tool --transcribe-wav <path.wav> [--model <id-or-gguf>] [--data-dir <dir>] [--no-vad] [--json]\n", stderr)
        return 2
    }

    do {
        let dataFolder: URL
        if let dataDirOverride {
            dataFolder = URL(fileURLWithPath: dataDirOverride, isDirectory: true)
        } else {
            dataFolder = FileManager.default.homeDirectoryForCurrentUser
                .appendingPathComponent("Library/Application Support/com.vitruviansoftware.vitruvian/ToolData/dev.vitruvian.scribe",
                                        isDirectory: true)
        }
        try FileManager.default.createDirectory(at: dataFolder, withIntermediateDirectories: true)

        let resolver = ModelResolver(dataFolder: dataFolder)
        let catalog = (try? ModelCatalog.load(from: resolver.catalogURL)) ?? ModelCatalog(models: [])

        let modelPath: String
        if let modelArg, FileManager.default.fileExists(atPath: modelArg) {
            modelPath = modelArg
        } else {
            let wantedID = modelArg ?? ModelCatalog.defaultModelID
            guard let model = catalog.model(id: wantedID) else {
                fputs("error: unknown model '\(wantedID)' in \(resolver.catalogURL.path)\n", stderr)
                return 1
            }
            guard let resolved = resolver.resolve(model) else {
                fputs("error: model '\(wantedID)' is not downloaded (checked HF cache and \(dataFolder.path))\n", stderr)
                return 1
            }
            modelPath = resolved.url.path
        }

        let provisioner = RuntimeProvisioner(dataFolder: dataFolder)
        let libURL = try provisioner.ensureLibrary { frac in
            let pct = Int((frac * 100.0).rounded())
            fputs("\rProvisioning transcribe.cpp v\(RuntimeArtifactSpec.transcribeVersion): \(pct)%", stderr)
        }
        if !jsonOutput {
            fputs("\n", stderr)
        }

        let started = Date()
        let pcm = try WAVAudioLoader.load16kMonoFloat32(from: URL(fileURLWithPath: wavPath))
        let bridge = try TranscribeBridge(libraryURL: libURL)
        let info = try bridge.loadModel(at: modelPath)

        let audioToTranscribe: [Float]
        if useVad && FileManager.default.fileExists(atPath: resolver.vadModelURL.path) {
            audioToTranscribe = bridge.filterWithVAD(pcm: pcm, vadModelPath: resolver.vadModelURL.path)
        } else {
            audioToTranscribe = pcm
        }

        let raw = try bridge.transcribeBatch(pcm: audioToTranscribe, language: "auto")
        let text = TextPostProcessor.clean(raw, removeFillerWords: removeFillers)
        let elapsedMs = Int(Date().timeIntervalSince(started) * 1000.0)

        if jsonOutput {
            struct CLIOutput: Encodable {
                let text: String
                let rawText: String
                let backend: String
                let architecture: String
                let variant: String
                let libraryVersion: String
                let modelPath: String
                let samplesIn: Int
                let samplesAfterVad: Int
                let elapsedMs: Int
            }
            let payload = CLIOutput(
                text: text,
                rawText: raw,
                backend: info.backend,
                architecture: info.architecture,
                variant: info.variant,
                libraryVersion: bridge.libraryVersion,
                modelPath: modelPath,
                samplesIn: pcm.count,
                samplesAfterVad: audioToTranscribe.count,
                elapsedMs: elapsedMs
            )
            let enc = JSONEncoder()
            enc.outputFormatting = [.prettyPrinted, .sortedKeys]
            let data = try enc.encode(payload)
            if let s = String(data: data, encoding: .utf8) {
                print(s)
            }
        } else {
            fputs("library: transcribe.cpp \(bridge.libraryVersion)\n", stderr)
            fputs("model:   \(info.architecture) (\(info.variant)) on \(info.backend)\n", stderr)
            fputs("audio:   \(pcm.count) -> \(audioToTranscribe.count) samples (VAD=\(useVad)), \(elapsedMs) ms\n", stderr)
            print(text)
        }
        return 0
    } catch {
        fputs("error: \(error.localizedDescription)\n", stderr)
        return 1
    }
}

// MARK: - Entrypoint Dispatch

let args = Array(CommandLine.arguments.dropFirst())
if args.first == "--transcribe-worker" {
    let worker = TranscribeWorker()
    exit(worker.run())
}
if args.contains("--transcribe-wav") {
    exit(runTranscribeWAVCLI(args: args))
}

// Protocol 2 Atrium Extension mode
let tool = Tool(version: ToolVersion.current)
let host = KitScribeHost(waker: tool.waker)
let dryRun = ProcessInfo.processInfo.environment["VITRUVIAN_SCRIBE_DRY_RUN"] == "1"

let initialDataFolder = URL(fileURLWithPath: FileManager.default.currentDirectoryPath, isDirectory: true)
let resolver = ModelResolver(dataFolder: initialDataFolder)
let catalog = (try? ModelCatalog.load(from: resolver.catalogURL)) ?? ModelCatalog(models: [])

let audioCapture: AudioCapturing
let engine: TranscriptionEngine
let downloader: ModelDownloading
let historyStore: TranscriptStoring

if dryRun {
    audioCapture = DryRunAudioCapture()
    engine = DryRunEngine()
    downloader = DryRunDownloader()
    historyStore = InMemoryHistoryStore()
} else {
    audioCapture = AVAudioEngineAudioCapture()
    let provisioner = RuntimeProvisioner(dataFolder: initialDataFolder)
    engine = WorkerClient(provisioner: provisioner)
    downloader = ModelDownloader(resolver: resolver)
    historyStore = (try? SQLiteHistoryStore(databaseURL: initialDataFolder.appendingPathComponent("history.sqlite")))
        ?? InMemoryHistoryStore()
}

let scribe = ScribeTool(
    host: host,
    catalog: catalog,
    resolver: resolver,
    audio: audioCapture,
    engine: engine,
    downloader: downloader,
    history: historyStore
)

host.panels[ScribeTool.islandPanel] = tool.panel(ScribeTool.islandPanel, onOpen: { app, _ in
    host.app = app
    return scribe.islandPage()
}, onEvent: { app, _, event in
    host.app = app
    return scribe.islandEvent(event)
})

host.panels[ScribeTool.settingsPanel] = tool.panel(ScribeTool.settingsPanel, onOpen: { app, _ in
    host.app = app
    return scribe.settingsPage()
}, onEvent: { app, _, event in
    host.app = app
    return scribe.settingsEvent(event)
})

tool.command("toggleDictation") { app in
    host.app = app
    try scribe.toggleDictation()
}

tool.command("cancelDictation") { app in
    host.app = app
    scribe.cancelDictation()
}

tool.command("pasteLastTranscript") { app in
    host.app = app
    try scribe.pasteLastTranscript()
}

tool.command("copyLastTranscript") { app in
    host.app = app
    try scribe.copyLastTranscript()
}

tool.onStart = { app in
    host.app = app
    scribe.start()
}

tool.onPreferencesChanged = { app, values in
    host.app = app
    scribe.preferencesChanged(Array(values.keys))
}

tool.every(seconds: ScribeTool.tickSeconds) { app in
    host.app = app
    scribe.tick()
}

let exitCode = tool.serve()
engine.shutdown()
exit(exitCode)
