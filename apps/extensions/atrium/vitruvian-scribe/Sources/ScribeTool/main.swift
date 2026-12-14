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
//   bin/tool --transcribe-colab <path> [...]       -> Batch transcription/diarization via Google Colab GPU
//   bin/tool --meetings list|show|search|export|notes -> Read recorded meetings
//   bin/tool --mcp                                 -> Read-only MCP server over stdio for AI agents

import ColabGPU
import Foundation
#if canImport(Glibc)
import Glibc

// Linux compiles this file only to check it (//tools/swift-linux). Glibc declares stdout and
// stderr as optional mutable globals, which Swift 6 will not read from concurrent code;
// Darwin's are annotated. These stand in for them, opened on the same descriptors.
nonisolated(unsafe) let stdout: UnsafeMutablePointer<FILE> = fdopen(1, "w")!
nonisolated(unsafe) let stderr: UnsafeMutablePointer<FILE> = fdopen(2, "w")!
#endif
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

private struct DryRunColabTranscriber: ColabBatchTranscribing, Sendable {
    func checkAvailability() async -> ColabCLIAvailability {
        .available(
            executablePath: "/usr/local/bin/colab",
            version: "0.8.1",
            balance: 100.0,
            isAuthenticated: true
        )
    }

    func transcribe(
        options: ColabBatchOptions,
        onProgress: (@Sendable (String, Double?) -> Void)?
    ) async throws -> ColabBatchTranscriptResult {
        onProgress?("Dry run Colab transcription complete", 1.0)
        if options.diarize {
            let seg1 = ColabBatchSegment(speaker: "Speaker 1", start: 0.0, end: 2.5, text: "Dry run speaker one.")
            let seg2 = ColabBatchSegment(speaker: "Speaker 2", start: 2.5, end: 5.0, text: "Dry run speaker two.")
            let formatted = ColabBatchTranscriber.formatTranscript(
                segments: [seg1, seg2],
                rawText: "Dry run speaker one. Dry run speaker two.",
                diarized: true
            )
            return ColabBatchTranscriptResult(
                segments: [seg1, seg2],
                formattedText: formatted,
                rawText: "Dry run speaker one. Dry run speaker two.",
                durationMs: 5000,
                detectedLanguage: options.language ?? "en",
                modelID: options.historyModelID,
                diarized: true
            )
        }
        return ColabBatchTranscriptResult(
            segments: [ColabBatchSegment(speaker: nil, start: 0.0, end: 2.5, text: "Dry run Colab transcript.")],
            formattedText: "Dry run Colab transcript.",
            rawText: "Dry run Colab transcript.",
            durationMs: 2500,
            detectedLanguage: options.language ?? "en",
            modelID: options.historyModelID,
            diarized: false
        )
    }
}

private final class DryRunSystemAudio: SystemAudioCapturing, @unchecked Sendable {
    var isSupported: Bool { true }
    var heardSound: Bool { true }
    func start(onSamples: @escaping @Sendable ([Float]) -> Void) throws {}
    func stop() {}
}

private struct DryRunActivity: AudioActivityProbing {
    func activity() -> [AudioProcessActivity] { [] }
}

// MARK: - Meetings CLI (--meetings) and MCP server (--mcp)

private func openMeetingStore(_ dataFolder: URL) -> MeetingStoring? {
    do {
        return try SQLiteMeetingStore(folder: SQLiteMeetingStore.folder(inDataFolder: dataFolder))
    } catch {
        fputs("error: cannot open meetings: \(error.localizedDescription)\n", stderr)
        return nil
    }
}

private func runMeetingsCLI(args: [String]) -> Int32 {
    let dataFolder = ColabTranscribeCLIOptions.defaultDataFolderURL()
    guard let store = openMeetingStore(dataFolder) else { return 1 }
    let resolver = ModelResolver(dataFolder: dataFolder)
    let catalog = (try? ModelCatalog.load(from: resolver.catalogURL)) ?? ModelCatalog(models: [])
    let settings = MeetingSettingsStore(dataFolder: dataFolder).load()
    let secrets = SecretStore(dataFolder: dataFolder)
    let provisioner = RuntimeProvisioner(dataFolder: dataFolder)
    let cli = MeetingCLI(store: store, makeProcessor: {
        MeetingProcessor(store: store, catalog: catalog, resolver: resolver, settings: settings, secrets: secrets,
                         makeEngine: { WorkerClient(provisioner: provisioner) })
    })
    return cli.run(args)
}

private func runMeetingsMCP() -> Int32 {
    guard let store = openMeetingStore(ColabTranscribeCLIOptions.defaultDataFolderURL()) else { return 1 }
    let server = MeetingMCPServer(store: store, version: ToolVersion.current)
    server.serve(readLine: { Swift.readLine(strippingNewline: true) }, write: { line in
        print(line)
        fflush(stdout)
    })
    return 0
}

// MARK: - Colab Batch CLI (--transcribe-colab)

private final class ColabSyncResultBox: @unchecked Sendable {
    let lock = NSLock()
    var outcome: Result<ColabBatchTranscriptResult, Error>?
}

private func runTranscribeColabCLI(args: [String]) -> Int32 {
    let cliOptions: ColabTranscribeCLIOptions
    do {
        cliOptions = try ColabTranscribeCLIOptions.parse(args)
    } catch {
        fputs("error: \(error.localizedDescription)\n", stderr)
        return 2
    }

    let dryRun = ProcessInfo.processInfo.environment["VITRUVIAN_SCRIBE_DRY_RUN"] == "1"
    let transcriber: any ColabBatchTranscribing = dryRun
        ? DryRunColabTranscriber()
        : ColabBatchTranscriber()

    let box = ColabSyncResultBox()
    let semaphore = DispatchSemaphore(value: 0)
    let batchOptions = cliOptions.toBatchOptions()
    let jsonOutput = cliOptions.jsonOutput

    Task {
        do {
            let result = try await transcriber.transcribe(options: batchOptions) { stage, progress in
                if !jsonOutput {
                    if let progress {
                        let pct = Int((max(0.0, min(1.0, progress)) * 100.0).rounded())
                        fputs("\r[colab \(pct)%] \(stage)\u{1B}[K", stderr)
                    } else {
                        fputs("\r[colab] \(stage)\u{1B}[K", stderr)
                    }
                }
            }
            box.lock.withLock { box.outcome = .success(result) }
        } catch {
            box.lock.withLock { box.outcome = .failure(error) }
        }
        semaphore.signal()
    }
    semaphore.wait()

    if !jsonOutput {
        fputs("\n", stderr)
    }

    do {
        guard let outcome = box.lock.withLock({ box.outcome }) else {
            fputs("error: Colab batch job terminated without a result\n", stderr)
            return 1
        }
        let result = try outcome.get()

        if cliOptions.saveHistory {
            let dbURL = ColabTranscribeCLIOptions.historyDatabaseURL()
            let store = try SQLiteHistoryStore(databaseURL: dbURL)
            _ = try ColabBatchTranscriber.appendToHistory(result, into: store)
        }

        if jsonOutput {
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            let data = try encoder.encode(result)
            if let encoded = String(data: data, encoding: .utf8) {
                print(encoded)
            }
        } else {
            let lang = result.detectedLanguage ?? "auto"
            fputs("model:   \(result.modelID) on Colab \(batchOptions.accelerator.shortLabel)\n", stderr)
            fputs("audio:   \(result.durationMs) ms, language=\(lang), diarized=\(result.diarized)\n", stderr)
            print(result.formattedText)
        }
        return 0
    } catch {
        fputs("error: \(error.localizedDescription)\n", stderr)
        return 1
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
if args.contains("--transcribe-colab") {
    exit(runTranscribeColabCLI(args: args))
}
if args.first == "--meetings" {
    exit(runMeetingsCLI(args: Array(args.dropFirst())))
}
if args.first == "--mcp" {
    exit(runMeetingsMCP())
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
let colabTranscriber: any ColabBatchTranscribing

if dryRun {
    audioCapture = DryRunAudioCapture()
    engine = DryRunEngine()
    downloader = DryRunDownloader()
    historyStore = InMemoryHistoryStore()
    colabTranscriber = DryRunColabTranscriber()
} else {
    #if canImport(AVFoundation)
    audioCapture = AVAudioEngineAudioCapture()
    #else
    // Linux compiles this file only to check it (//tools/swift-linux): it has no audio here.
    audioCapture = DryRunAudioCapture()
    #endif
    let provisioner = RuntimeProvisioner(dataFolder: initialDataFolder)
    engine = WorkerClient(provisioner: provisioner)
    downloader = ModelDownloader(resolver: resolver)
    historyStore = (try? SQLiteHistoryStore(databaseURL: initialDataFolder.appendingPathComponent("history.sqlite")))
        ?? InMemoryHistoryStore()
    colabTranscriber = ColabBatchTranscriber()
}

let scribe = ScribeTool(
    host: host,
    catalog: catalog,
    resolver: resolver,
    audio: audioCapture,
    engine: engine,
    downloader: downloader,
    history: historyStore,
    colabTranscriber: colabTranscriber
)

// Meetings: their own worker, microphone capture that streams to disk, the system tap.
let meetingsDataFolder = dryRun
    ? FileManager.default.temporaryDirectory.appendingPathComponent("vitruvian-scribe-dryrun-\(getpid())", isDirectory: true)
    : initialDataFolder
let makeMeetingMicrophone: @Sendable () -> AudioCapturing
let makeMeetingSystemAudio: @Sendable () -> SystemAudioCapturing
let makeMeetingEngine: @Sendable () -> TranscriptionEngine
let meetingActivity: AudioActivityProbing
let meetingDownloader: ModelDownloading
let meetingPermission: @Sendable () -> SystemAudioPermission
if dryRun {
    makeMeetingMicrophone = { DryRunAudioCapture() }
    makeMeetingSystemAudio = { DryRunSystemAudio() }
    makeMeetingEngine = { DryRunEngine() }
    meetingActivity = DryRunActivity()
    meetingDownloader = DryRunDownloader()
    meetingPermission = { .unknown }
} else {
    let meetingProvisioner = RuntimeProvisioner(dataFolder: initialDataFolder)
    #if canImport(CoreAudio)
    makeMeetingMicrophone = { AVAudioEngineAudioCapture(retainSamples: false, followDeviceChanges: true) }
    makeMeetingSystemAudio = { ProcessTapAudioCapture() }
    meetingActivity = CoreAudioActivityProbe()
    #else
    makeMeetingMicrophone = { DryRunAudioCapture() }
    makeMeetingSystemAudio = { DryRunSystemAudio() }
    meetingActivity = DryRunActivity()
    #endif
    makeMeetingEngine = { WorkerClient(provisioner: meetingProvisioner) }
    meetingDownloader = ModelDownloader(resolver: resolver)
    meetingPermission = { SystemAudioPermission.current() }
}

let meetings: MeetingController? = {
    guard let meetingStore = try? SQLiteMeetingStore(folder: SQLiteMeetingStore.folder(inDataFolder: meetingsDataFolder))
    else { return nil }
    let environment = MeetingEnvironment(
        store: meetingStore,
        settingsStore: MeetingSettingsStore(dataFolder: meetingsDataFolder),
        secrets: SecretStore(dataFolder: meetingsDataFolder),
        makeMicrophone: makeMeetingMicrophone,
        makeSystemAudio: makeMeetingSystemAudio,
        makeEngine: makeMeetingEngine,
        activity: meetingActivity,
        downloader: meetingDownloader,
        colab: colabTranscriber,
        systemAudioPermission: meetingPermission,
        // A dry run reads no calendar; its activity probe reports no browsers to ask.
        calendar: dryRun ? NoCalendar() : MeetingEnvironment.systemCalendar()
    )
    let controller = MeetingController(host: host, env: environment, catalog: catalog, resolver: resolver)
    scribe.attachMeetings(controller)
    return controller
}()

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

let meetingsPanel = tool.panel(MeetingController.windowPanel, onOpen: { app, _ in
    host.app = app
    guard let meetings else {
        return UITree { text("Meetings are unavailable: Scribe could not open its meetings database.") }
    }
    meetings.windowOpened()
    return meetings.windowPage()
}, onEvent: { app, _, event in
    host.app = app
    return meetings?.windowEvent(event) ?? .keep
})
meetingsPanel.onClose = { app in
    host.app = app
    meetings?.windowClosed()
}
host.panels[MeetingController.windowPanel] = meetingsPanel

tool.command("toggleMeeting") { app in
    host.app = app
    guard let meetings else { throw CommandRefused("Meetings are unavailable") }
    try meetings.toggleMeeting()
}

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

tool.command("transcribeFileOnColab") { app in
    host.app = app
    try scribe.transcribeFileOnColab()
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
