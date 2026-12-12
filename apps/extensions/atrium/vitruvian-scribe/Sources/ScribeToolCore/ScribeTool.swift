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

import ColabGPU
import Foundation
import VitruvianToolKit
import VitruvianToolProtocol

/// Preferences persisted through Atrium's `storage/get` and `storage/set`.
public struct ScribePreferences: Equatable, Sendable {
    public var selectedModel: String = ModelCatalog.defaultModelID
    public var outputMode: String = "paste"
    public var language: String = "auto"
    public var inputDevice: String = ""
    public var useVad: Bool = true
    public var streamingPreview: Bool = true
    public var removeFillerWords: Bool = true
    public var saveHistory: Bool = true
    public var showIslandStatus: Bool = true
    public var colabGpuTier: String = "L4"
    public var colabModel: String = "large-v3-turbo"
    public var colabDiarize: Bool = false

    public init() {}
}

/// Closed-island status payload pushed to `ui/status`.
public struct ScribeIslandStatus: Equatable, Sendable {
    public let state: StatusState
    public let text: UIText?
    public let icon: String?
    public let activity: UIText?
    public let since: Date?

    public init(state: StatusState, text: UIText? = nil, icon: String? = nil,
                activity: UIText? = nil, since: Date? = nil) {
        self.state = state
        self.text = text
        self.icon = icon
        self.activity = activity
        self.since = since
    }
}

/// Outcome of calling Atrium's `keystrokes/paste`.
public enum PasteOutcome: Equatable, Sendable {
    case pasted
    case permissionDenied
    case failed(String)
}

/// State machine for Vitruvian Scribe.
public enum ScribeState: Equatable, Sendable {
    case idle
    case provisioningRuntime(progress: Double)
    case downloadingModel(modelID: String, modelName: String, progress: Double, detail: String)
    case recording(startedAt: Date, preview: String, deviceName: String)
    case transcribing(preview: String)
    case offloadingToColab(fileName: String, stage: String, progress: Double?)
    case error(String)
}

/// Host abstraction around `VitruvianToolKit.App`, `Panel`, and `ToolWaker`
/// so `ScribeTool` is 100% unit-testable without spawning a process.
public protocol ScribeHost: AnyObject, Sendable {
    var language: String { get }
    func value(_ key: String) -> JSONValue?
    func setValue(_ value: JSONValue, for key: String)
    func showMessage(_ message: String, icon: String)
    func open(_ url: String) -> Bool
    func paste(_ text: String) -> PasteOutcome
    func copyText(_ text: String) -> Bool
    func status(_ status: ScribeIslandStatus)
    func render(panel: String, _ tree: UITree)
    func setRunnable(_ commands: [String])
    func supports(_ feature: ProtocolFeature) -> Bool
    func log(_ message: String)
    func scheduleOnToolThread(_ work: @escaping @Sendable () -> Void)
}

/// Main controller for Vitruvian Scribe (`dev.vitruvian.scribe`).
/// Runs single-threaded on the `VitruvianToolKit.Tool` event loop thread;
/// background audio/download/inference callbacks hop back via `host.scheduleOnToolThread`.
public final class ScribeTool: @unchecked Sendable {
    public static let islandPanel = "scribe"
    public static let settingsPanel = "settings"
    public static let tickSeconds: TimeInterval = 1.0
    public static let minRenderInterval: TimeInterval = 0.30
    /// Shut down the `--transcribe-worker` subprocess after 5 minutes without dictation so
    /// loaded ASR/VAD models (~150 MB+) are returned to macOS when idle.
    public static let defaultIdleUnloadSeconds: TimeInterval = 5 * 60

    public static let micPrivacyURL =
        "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
    public static let accessibilityPrivacyURL =
        "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"

    public let host: ScribeHost
    public let catalog: ModelCatalog
    public let resolver: ModelResolver
    public let audio: AudioCapturing
    public let engine: TranscriptionEngine
    public let downloader: ModelDownloading
    public let history: TranscriptStoring
    public let colabTranscriber: any ColabBatchTranscribing
    public let clock: @Sendable () -> Date
    public let idleUnloadSeconds: TimeInterval

    public internal(set) var prefs = ScribePreferences()
    public internal(set) var state: ScribeState = .idle
    public internal(set) var lastTranscript: String?
    public internal(set) var recentHistory: [TranscriptEntry] = []
    public internal(set) var accessibilityNeedsPermission = false
    public internal(set) var activeBackendName: String?
    public internal(set) var colabFilePath: String = ""
    public internal(set) var colabAvailability: ColabCLIAvailability?
    /// Meeting recording, when this Mac's tool has it (nil in tests that do not need it).
    public private(set) var meetings: MeetingController?

    private var lastRenderAt: [String: Date] = [:]
    private var pendingPanels: Set<String> = []
    private var streamingActive = false
    private var activeSessionToken: UUID?
    private var activeColabTask: Task<Void, Never>?
    private var workerActive = false
    private var lastWorkerActivityAt: Date?
    private let streamQueue = DispatchQueue(label: "dev.vitruvian.scribe.stream", qos: .userInitiated)
    private let streamLock = NSLock()
    private var pendingStreamPCM: [Float] = []
    private var streamFeedInFlight = false

    public init(
        host: ScribeHost,
        catalog: ModelCatalog,
        resolver: ModelResolver,
        audio: AudioCapturing,
        engine: TranscriptionEngine,
        downloader: ModelDownloading,
        history: TranscriptStoring,
        clock: @escaping @Sendable () -> Date = { Date() },
        idleUnloadSeconds: TimeInterval = ScribeTool.defaultIdleUnloadSeconds,
        colabTranscriber: any ColabBatchTranscribing = ColabBatchTranscriber()
    ) {
        self.host = host
        self.catalog = catalog
        self.resolver = resolver
        self.audio = audio
        self.engine = engine
        self.downloader = downloader
        self.history = history
        self.clock = clock
        self.idleUnloadSeconds = max(1, idleUnloadSeconds)
        self.colabTranscriber = colabTranscriber
    }

    // MARK: - Lifecycle

    /// Adds meetings to the tool: their island and Settings sections, status and command.
    public func attachMeetings(_ controller: MeetingController) {
        meetings = controller
        controller.scribePrefs = prefs
        controller.onChange = { [weak self] in
            self?.meetingsChanged()
        }
    }

    private func meetingsChanged() {
        publishStatusAndCommands()
        renderThrottled(panel: Self.islandPanel)
        renderThrottled(panel: Self.settingsPanel)
    }

    public func start() {
        reloadPreferences()
        reloadHistory()
        meetings?.start()
        publishStatusAndCommands()
        refreshColabAvailability(renderSettings: false)
    }

    public func preferencesChanged(_ keys: [String]) {
        let previousModel = prefs.selectedModel
        reloadPreferences()
        if keys.contains("selectedModel"), prefs.selectedModel != previousModel,
           case .idle = state, workerActive {
            shutdownWorkerNow(reason: "speech model changed")
        }
        publishStatusAndCommands()
        renderBothPanels(force: true)
    }

    public func tick() {
        meetings?.tick()
        flushPendingRenders()
        unloadIdleWorkerIfNeeded()
    }

    public func reloadPreferences() {
        if case .string(let v) = host.value("selectedModel"), !v.isEmpty { prefs.selectedModel = v }
        if case .string(let v) = host.value("outputMode"), !v.isEmpty { prefs.outputMode = v }
        if case .string(let v) = host.value("language"), !v.isEmpty { prefs.language = v }
        if case .string(let v) = host.value("inputDevice") { prefs.inputDevice = v }
        if case .bool(let v) = host.value("useVad") { prefs.useVad = v }
        if case .bool(let v) = host.value("streamingPreview") { prefs.streamingPreview = v }
        if case .bool(let v) = host.value("removeFillerWords") { prefs.removeFillerWords = v }
        if case .bool(let v) = host.value("saveHistory") { prefs.saveHistory = v }
        if case .bool(let v) = host.value("showIslandStatus") { prefs.showIslandStatus = v }
        if case .string(let v) = host.value("colabGpuTier"), !v.isEmpty { prefs.colabGpuTier = v }
        if case .string(let v) = host.value("colabModel"), !v.isEmpty { prefs.colabModel = v }
        if case .bool(let v) = host.value("colabDiarize") { prefs.colabDiarize = v }
        meetings?.scribePrefs = prefs
    }

    public func reloadHistory() {
        if let entries = try? history.recent(limit: 12) {
            recentHistory = entries
            if lastTranscript == nil {
                lastTranscript = entries.first?.text
            }
        }
    }

    // MARK: - Selected model helpers

    public var selectedCatalogModel: CatalogModel? {
        catalog.model(id: prefs.selectedModel) ?? catalog.model(id: ModelCatalog.defaultModelID) ?? catalog.featuredModels.first
    }

    public func resolvedSelectedModel() -> ResolvedModelFile? {
        guard let model = selectedCatalogModel else { return nil }
        return resolver.resolve(model)
    }

    // MARK: - Commands

    public func toggleDictation() throws {
        switch state {
        case .recording:
            stopDictation()
        case .idle, .error:
            try startDictation()
        case .transcribing:
            throw CommandRefused("Still transcribing previous dictation")
        case .provisioningRuntime, .downloadingModel:
            throw CommandRefused("Download in progress — wait for it to finish or cancel")
        case .offloadingToColab:
            throw CommandRefused("Colab transcription in progress — wait for it to finish or cancel")
        }
    }

    public func cancelDictation() {
        activeSessionToken = nil
        if workerActive {
            lastWorkerActivityAt = clock()
        }
        switch state {
        case .recording:
            audio.cancelCapture()
            if streamingActive {
                streamingActive = false
                let eng = engine
                streamQueue.async { eng.streamReset() }
            }
            streamLock.withLock { pendingStreamPCM.removeAll() }
            state = .idle
            host.showMessage("Dictation cancelled", icon: "xmark.circle")
            publishStatusAndCommands()
            renderBothPanels(force: true)
        case .transcribing:
            state = .idle
            host.showMessage("Transcription cancelled", icon: "xmark.circle")
            publishStatusAndCommands()
            renderBothPanels(force: true)
        case .downloadingModel:
            downloader.cancel()
            state = .idle
            host.showMessage("Download cancelled", icon: "xmark.circle")
            publishStatusAndCommands()
            renderBothPanels(force: true)
        case .provisioningRuntime:
            state = .idle
            publishStatusAndCommands()
            renderBothPanels(force: true)
        case .offloadingToColab:
            activeColabTask?.cancel()
            activeColabTask = nil
            state = .idle
            host.showMessage("Colab transcription cancelled", icon: "xmark.circle")
            publishStatusAndCommands()
            renderBothPanels(force: true)
        case .idle, .error:
            state = .idle
            publishStatusAndCommands()
            renderBothPanels(force: true)
        }
    }

    public func pasteLastTranscript() throws {
        guard let text = lastTranscript ?? recentHistory.first?.text, !text.isEmpty else {
            throw CommandRefused("No transcript yet")
        }
        deliverTranscript(text, modeOverride: "paste")
    }

    public func copyLastTranscript() throws {
        guard let text = lastTranscript ?? recentHistory.first?.text, !text.isEmpty else {
            throw CommandRefused("No transcript yet")
        }
        deliverTranscript(text, modeOverride: "copy")
    }

    // MARK: - Colab GPU Batch Offload

    public func refreshColabAvailability(renderSettings: Bool = false) {
        let transcriber = colabTranscriber
        let hostRef = host
        Task { [weak self] in
            let availability = await transcriber.checkAvailability()
            guard let tool = self else { return }
            hostRef.scheduleOnToolThread {
                tool.colabAvailability = availability
                if renderSettings {
                    tool.renderThrottled(panel: Self.settingsPanel)
                }
            }
        }
    }

    public func transcribeFileOnColab(fileURL: URL? = nil) throws {
        switch state {
        case .idle, .error:
            break
        case .recording, .transcribing:
            throw CommandRefused("Dictation is already in progress")
        case .provisioningRuntime, .downloadingModel:
            throw CommandRefused("Download in progress — wait for it to finish or cancel")
        case .offloadingToColab:
            throw CommandRefused("Colab transcription is already in progress")
        }

        let resolvedURL: URL
        if let fileURL {
            resolvedURL = fileURL
            colabFilePath = fileURL.path
        } else {
            let trimmed = colabFilePath.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else {
                throw CommandRefused("Enter an audio or video file path in the Scribe panel first")
            }
            resolvedURL = URL(fileURLWithPath: trimmed)
        }

        let fileName = resolvedURL.lastPathComponent.isEmpty ? resolvedURL.path : resolvedURL.lastPathComponent
        let accelerator = ColabAccelerator(cliString: prefs.colabGpuTier) ?? .l4
        let model = ColabBatchOptions.supportedModels.contains(prefs.colabModel) ? prefs.colabModel : "large-v3-turbo"
        let options = ColabBatchOptions(
            audioPath: resolvedURL,
            accelerator: accelerator,
            model: model,
            diarize: prefs.colabDiarize,
            language: prefs.language == "auto" ? nil : prefs.language
        )

        let token = UUID()
        activeSessionToken = token
        state = .offloadingToColab(
            fileName: fileName,
            stage: "Starting Colab \(accelerator.shortLabel) job…",
            progress: 0.0
        )
        publishStatusAndCommands()
        renderBothPanels(force: true)

        let transcriber = colabTranscriber
        let hostRef = host
        activeColabTask?.cancel()
        activeColabTask = Task { [weak self] in
            guard let tool = self else { return }
            do {
                let result = try await transcriber.transcribe(options: options) { stage, progress in
                    hostRef.scheduleOnToolThread {
                        guard tool.activeSessionToken == token,
                              case .offloadingToColab(let activeFile, _, _) = tool.state else { return }
                        tool.state = .offloadingToColab(fileName: activeFile, stage: stage, progress: progress)
                        tool.publishStatusAndCommands()
                        tool.renderThrottled(panel: Self.islandPanel)
                        tool.renderThrottled(panel: Self.settingsPanel)
                    }
                }
                hostRef.scheduleOnToolThread {
                    guard tool.activeSessionToken == token else { return }
                    tool.activeColabTask = nil
                    tool.finishTranscription(
                        text: result.formattedText,
                        modelID: result.modelID,
                        durationMs: result.durationMs
                    )
                }
            } catch is CancellationError {
                hostRef.scheduleOnToolThread {
                    guard tool.activeSessionToken == token else { return }
                    tool.activeSessionToken = nil
                    tool.activeColabTask = nil
                    tool.state = .idle
                    tool.publishStatusAndCommands()
                    tool.renderBothPanels(force: true)
                }
            } catch ColabError.cancelled {
                hostRef.scheduleOnToolThread {
                    guard tool.activeSessionToken == token else { return }
                    tool.activeSessionToken = nil
                    tool.activeColabTask = nil
                    tool.state = .idle
                    tool.publishStatusAndCommands()
                    tool.renderBothPanels(force: true)
                }
            } catch {
                hostRef.scheduleOnToolThread {
                    guard tool.activeSessionToken == token else { return }
                    tool.activeSessionToken = nil
                    tool.activeColabTask = nil
                    tool.state = .error(error.localizedDescription)
                    tool.host.log("Colab transcription error: \(error.localizedDescription)")
                    tool.host.showMessage("Colab transcription failed", icon: "exclamationmark.triangle")
                    tool.publishStatusAndCommands()
                    tool.renderBothPanels(force: true)
                }
            }
        }
    }

    // MARK: - Dictation flow

    public func startDictation() throws {
        guard let model = selectedCatalogModel else {
            state = .error("No speech model found in catalog")
            publishStatusAndCommands()
            renderBothPanels(force: true)
            throw CommandRefused("No speech model found in catalog")
        }

        let micPerm = audio.microphonePermission()
        if micPerm == .denied || micPerm == .restricted {
            state = .error("Microphone permission denied. Open Privacy Settings to allow Vitruvian Atrium.")
            publishStatusAndCommands()
            renderBothPanels(force: true)
            host.showMessage("Grant Microphone access to Atrium", icon: "mic.slash")
            throw CommandRefused("Microphone permission denied")
        }

        guard let resolved = resolver.resolve(model) else {
            state = .error("Model \"\(model.name)\" is not downloaded yet. Download it from the Scribe panel.")
            publishStatusAndCommands()
            renderBothPanels(force: true)
            host.showMessage("Download \(model.name) first", icon: "arrow.down.circle")
            throw CommandRefused("Speech model not downloaded")
        }

        let token = UUID()
        activeSessionToken = token
        let startedAt = clock()
        let wantsStreaming = prefs.streamingPreview && model.capabilities.streaming
        let language = prefs.language

        streamLock.withLock {
            pendingStreamPCM.removeAll()
            streamFeedInFlight = false
        }

        let deviceName: String
        do {
            deviceName = try audio.startCapture(deviceUID: prefs.inputDevice.isEmpty ? nil : prefs.inputDevice) { [weak self] chunk in
                self?.handleIncomingAudio(chunk, sessionToken: token)
            }
        } catch {
            activeSessionToken = nil
            state = .error(error.localizedDescription)
            publishStatusAndCommands()
            renderBothPanels(force: true)
            throw CommandRefused(error.localizedDescription)
        }

        streamingActive = false
        state = .recording(startedAt: startedAt, preview: "", deviceName: deviceName)
        publishStatusAndCommands()
        renderBothPanels(force: true)

        // Provision runtime (if needed) and start streaming session in background so mic capture begins with zero latency.
        workerActive = true
        lastWorkerActivityAt = startedAt
        let eng = engine
        let modelPath = resolved.url.path
        let hostRef = host
        streamQueue.async { [weak self] in
            guard let tool = self else { return }
            do {
                _ = try eng.ensureRuntime { frac in
                    let pct = Int((frac * 100.0).rounded())
                    hostRef.log("Provisioning transcribe runtime (\(pct)%)")
                }
                if wantsStreaming {
                    let info = try eng.streamBegin(modelPath: modelPath, language: language)
                    hostRef.scheduleOnToolThread {
                        guard tool.activeSessionToken == token else { return }
                        tool.streamingActive = true
                        tool.activeBackendName = info.backend
                        tool.drainPendingStreamIfNeeded(sessionToken: token)
                    }
                } else {
                    let info = try eng.loadModel(modelPath: modelPath)
                    hostRef.scheduleOnToolThread {
                        guard tool.activeSessionToken == token else { return }
                        tool.activeBackendName = info.backend
                    }
                }
            } catch {
                hostRef.log("Runtime/stream warm-up note: \(error.localizedDescription)")
            }
        }
    }

    public func stopDictation() {
        guard case .recording(let startedAt, let preview, _) = state else { return }
        let token = activeSessionToken
        let samples = audio.stopCapture()
        let durationMs = max(0, Int(clock().timeIntervalSince(startedAt) * 1000.0))

        guard !samples.isEmpty else {
            activeSessionToken = nil
            streamingActive = false
            if workerActive {
                lastWorkerActivityAt = clock()
            }
            state = .idle
            host.showMessage("No audio captured", icon: "waveform.slash")
            publishStatusAndCommands()
            renderBothPanels(force: true)
            return
        }

        state = .transcribing(preview: preview)
        publishStatusAndCommands()
        renderBothPanels(force: true)

        guard let model = selectedCatalogModel, let resolved = resolver.resolve(model) else {
            activeSessionToken = nil
            state = .error("Selected model is no longer available")
            publishStatusAndCommands()
            renderBothPanels(force: true)
            return
        }

        let useStreaming = streamingActive
        streamingActive = false
        let useVad = prefs.useVad
        let removeFillers = prefs.removeFillerWords
        let language = prefs.language
        let modelID = model.id
        let modelPath = resolved.url.path
        let vadPath = resolver.vadModelURL.path
        let eng = engine
        let hostRef = host
        if workerActive {
            lastWorkerActivityAt = clock()
        }

        let trailingChunk: [Float] = streamLock.withLock {
            let rem = pendingStreamPCM
            pendingStreamPCM.removeAll()
            return rem
        }

        streamQueue.async { [weak self] in
            guard let tool = self else { return }
            do {
                _ = try eng.ensureRuntime { _ in }
                let rawText: String
                if useStreaming {
                    if !trailingChunk.isEmpty {
                        _ = try eng.streamFeed(pcm: trailingChunk)
                    }
                    rawText = try eng.streamFinalize()
                } else {
                    rawText = try eng.transcribeBatch(
                        modelPath: modelPath,
                        pcm: samples,
                        language: language,
                        useVad: useVad,
                        vadModelPath: vadPath
                    )
                }
                let cleaned = TextPostProcessor.clean(rawText, removeFillerWords: removeFillers)
                hostRef.scheduleOnToolThread {
                    guard tool.activeSessionToken == token else { return }
                    tool.finishTranscription(text: cleaned, modelID: modelID, durationMs: durationMs)
                }
            } catch {
                hostRef.scheduleOnToolThread {
                    guard tool.activeSessionToken == token else { return }
                    tool.activeSessionToken = nil
                    if tool.workerActive {
                        tool.lastWorkerActivityAt = tool.clock()
                    }
                    tool.state = .error(error.localizedDescription)
                    tool.host.log("Transcription error: \(error.localizedDescription)")
                    tool.host.showMessage("Transcription failed", icon: "exclamationmark.triangle")
                    tool.publishStatusAndCommands()
                    tool.renderBothPanels(force: true)
                }
            }
        }
    }

    private func handleIncomingAudio(_ chunk: [Float], sessionToken: UUID) {
        guard !chunk.isEmpty else { return }
        let shouldKick: Bool = streamLock.withLock {
            pendingStreamPCM.append(contentsOf: chunk)
            // Feed streaming worker in ~400 ms chunks (6400 samples at 16 kHz) to keep CPU/GPU smooth.
            guard !streamFeedInFlight, pendingStreamPCM.count >= 6_400 else { return false }
            return true
        }
        if shouldKick {
            host.scheduleOnToolThread { [weak self] in
                self?.drainPendingStreamIfNeeded(sessionToken: sessionToken)
            }
        }
    }

    private func drainPendingStreamIfNeeded(sessionToken: UUID) {
        guard activeSessionToken == sessionToken, streamingActive else { return }
        let batch: [Float]? = streamLock.withLock {
            guard !streamFeedInFlight, !pendingStreamPCM.isEmpty else { return nil }
            streamFeedInFlight = true
            let copy = pendingStreamPCM
            pendingStreamPCM.removeAll(keepingCapacity: true)
            return copy
        }
        guard let batch else { return }

        let eng = engine
        let hostRef = host
        if workerActive {
            lastWorkerActivityAt = clock()
        }
        let removeFillers = prefs.removeFillerWords
        streamQueue.async { [weak self] in
            guard let tool = self else { return }
            let partial = try? eng.streamFeed(pcm: batch)
            hostRef.scheduleOnToolThread {
                tool.streamLock.withLock { tool.streamFeedInFlight = false }
                guard tool.activeSessionToken == sessionToken,
                      case .recording(let startedAt, _, let deviceName) = tool.state else { return }
                if let partial, !partial.isEmpty {
                    let preview = TextPostProcessor.clean(partial, removeFillerWords: removeFillers)
                    tool.state = .recording(startedAt: startedAt, preview: preview, deviceName: deviceName)
                    tool.renderThrottled(panel: Self.islandPanel)
                }
            }
        }
    }

    private func finishTranscription(text: String, modelID: String, durationMs: Int) {
        activeSessionToken = nil
        if workerActive {
            lastWorkerActivityAt = clock()
        }
        state = .idle

        guard !text.isEmpty else {
            host.showMessage("No speech detected", icon: "waveform.slash")
            publishStatusAndCommands()
            renderBothPanels(force: true)
            return
        }

        lastTranscript = text
        if prefs.saveHistory {
            if let entry = try? history.append(text: text, modelID: modelID, durationMs: durationMs, at: clock()) {
                recentHistory.insert(entry, at: 0)
                if recentHistory.count > 12 {
                    recentHistory = Array(recentHistory.prefix(12))
                }
            }
        }

        deliverTranscript(text, modeOverride: nil)
        publishStatusAndCommands()
        renderBothPanels(force: true)
    }

    /// Delivers `text` according to `prefs.outputMode` (or `modeOverride`), handling
    /// `-32003` Accessibility permission denial with graceful clipboard fallback.
    public func deliverTranscript(_ text: String, modeOverride: String?) {
        let mode = modeOverride ?? prefs.outputMode
        switch mode {
        case "copy":
            if host.copyText(text) {
                host.showMessage("Copied transcript", icon: "doc.on.doc")
            } else {
                host.showMessage("Could not copy to clipboard", icon: "exclamationmark.triangle")
            }
        case "pasteAndCopy":
            switch host.paste(text) {
            case .pasted:
                accessibilityNeedsPermission = false
                _ = host.copyText(text)
            case .permissionDenied:
                accessibilityNeedsPermission = true
                _ = host.copyText(text)
                host.showMessage("Copied — grant Accessibility to auto-paste", icon: "exclamationmark.triangle")
            case .failed:
                _ = host.copyText(text)
                host.showMessage("Paste failed — copied to clipboard", icon: "doc.on.doc")
            }
        default: // "paste"
            switch host.paste(text) {
            case .pasted:
                accessibilityNeedsPermission = false
            case .permissionDenied:
                accessibilityNeedsPermission = true
                _ = host.copyText(text)
                host.showMessage("Copied — grant Accessibility to auto-paste", icon: "exclamationmark.triangle")
            case .failed:
                _ = host.copyText(text)
                host.showMessage("Paste failed — copied to clipboard", icon: "doc.on.doc")
            }
        }
    }

    private func unloadIdleWorkerIfNeeded() {
        guard workerActive, let last = lastWorkerActivityAt else { return }
        switch state {
        case .idle, .error:
            break
        case .recording, .transcribing, .provisioningRuntime, .downloadingModel, .offloadingToColab:
            return
        }
        guard clock().timeIntervalSince(last) >= idleUnloadSeconds else { return }
        shutdownWorkerNow(reason: "idle for \(Int(idleUnloadSeconds))s")
    }

    private func shutdownWorkerNow(reason: String) {
        workerActive = false
        lastWorkerActivityAt = nil
        activeBackendName = nil
        let eng = engine
        let hostRef = host
        streamQueue.async {
            eng.shutdown()
            hostRef.scheduleOnToolThread {
                hostRef.log("Unloaded transcription worker (\(reason))")
            }
        }
    }

    // MARK: - Model download / delete

    public func downloadModel(id modelID: String) {
        guard let model = catalog.model(id: modelID) else { return }
        if case .downloadingModel = state {
            host.showMessage("Another download is already in progress", icon: "arrow.down.circle")
            return
        }
        state = .downloadingModel(modelID: model.id, modelName: model.name, progress: 0.0,
                                  detail: "Starting download…")
        publishStatusAndCommands()
        renderBothPanels(force: true)

        let hostRef = host
        downloader.startDownload(
            model: model,
            onProgress: { [weak self] frac, detail in
                guard let tool = self else { return }
                hostRef.scheduleOnToolThread {
                    guard case .downloadingModel(let activeID, let name, _, _) = tool.state,
                          activeID == model.id else { return }
                    tool.state = .downloadingModel(modelID: activeID, modelName: name,
                                                   progress: frac, detail: detail)
                    tool.publishStatusAndCommands()
                    tool.renderThrottled(panel: Self.islandPanel)
                    tool.renderThrottled(panel: Self.settingsPanel)
                }
            },
            onComplete: { [weak self] result in
                guard let tool = self else { return }
                hostRef.scheduleOnToolThread {
                    switch result {
                    case .success:
                        tool.state = .idle
                        tool.prefs.selectedModel = model.id
                        tool.host.setValue(.string(model.id), for: "selectedModel")
                        tool.host.showMessage("\(model.name) ready", icon: "checkmark.circle")
                    case .failure(let error):
                        if case ModelDownloadError.cancelled = error {
                            tool.state = .idle
                        } else {
                            tool.state = .error(error.localizedDescription)
                            tool.host.showMessage("Model download failed", icon: "exclamationmark.triangle")
                        }
                    }
                    tool.publishStatusAndCommands()
                    tool.renderBothPanels(force: true)
                }
            }
        )
    }

    public func deleteModel(id modelID: String) {
        guard let model = catalog.model(id: modelID) else { return }
        do {
            if try resolver.deleteToolDataModel(model) {
                host.showMessage("Removed \(model.name)", icon: "trash")
            } else {
                host.showMessage("Model is in shared HuggingFace cache", icon: "info.circle")
            }
        } catch {
            host.showMessage("Failed to remove model", icon: "exclamationmark.triangle")
            host.log("deleteModel error: \(error.localizedDescription)")
        }
        publishStatusAndCommands()
        renderBothPanels(force: true)
    }

    // MARK: - Status & Throttled Rendering

    private static func en(_ text: String) -> UIText {
        .languages(LocalizedText(["en": text]))
    }

    public func currentIslandStatus() -> ScribeIslandStatus {
        switch state {
        case .recording(let startedAt, _, _):
            return ScribeIslandStatus(
                state: .busy,
                text: Self.en("Recording dictation"),
                icon: "waveform",
                activity: nil,
                since: startedAt
            )
        case .transcribing:
            return ScribeIslandStatus(
                state: .busy,
                text: Self.en("Transcribing audio"),
                icon: "ellipsis.bubble",
                activity: Self.en("Transc"),
                since: nil
            )
        case .provisioningRuntime(let progress):
            let pct = Int((progress * 100.0).rounded())
            return ScribeIslandStatus(
                state: .busy,
                text: Self.en("Downloading runtime"),
                icon: "arrow.down.circle",
                activity: Self.en("\(pct)%"),
                since: nil
            )
        case .downloadingModel(_, let name, let progress, _):
            let pct = Int((progress * 100.0).rounded())
            return ScribeIslandStatus(
                state: .busy,
                text: Self.en("Downloading \(name)"),
                icon: "arrow.down.circle",
                activity: Self.en("\(pct)%"),
                since: nil
            )
        case .offloadingToColab(let fileName, _, let progress):
            let activityText: String
            if let progress {
                let pct = Int((max(0.0, min(1.0, progress)) * 100.0).rounded())
                activityText = "\(pct)%"
            } else {
                activityText = "Colab"
            }
            return ScribeIslandStatus(
                state: .busy,
                text: Self.en("Colab: \(fileName)"),
                icon: "cloud.bolt",
                activity: Self.en(activityText),
                since: nil
            )
        case .error(let msg):
            return ScribeIslandStatus(
                state: .attention,
                text: Self.en(msg),
                icon: "exclamationmark.triangle"
            )
        case .idle:
            if let meetingStatus = meetings?.islandStatus() {
                return meetingStatus
            }
            let mic = audio.microphonePermission()
            if mic == .denied || mic == .restricted {
                return ScribeIslandStatus(
                    state: .attention,
                    text: Self.en("Microphone permission required"),
                    icon: "exclamationmark.triangle"
                )
            }
            if resolvedSelectedModel() == nil {
                return ScribeIslandStatus(
                    state: .attention,
                    text: Self.en("Download a speech model to start"),
                    icon: "exclamationmark.triangle"
                )
            }
            guard prefs.showIslandStatus else {
                return ScribeIslandStatus(state: .none)
            }
            return ScribeIslandStatus(
                state: .ok,
                text: Self.en("Vitruvian Scribe ready"),
                icon: "waveform"
            )
        }
    }

    public func runnableCommands() -> [String] {
        var cmds: [String] = []
        switch state {
        case .idle, .error:
            cmds.append("toggleDictation")
            cmds.append("transcribeFileOnColab")
        case .recording:
            cmds.append("toggleDictation")
            cmds.append("cancelDictation")
        case .transcribing, .downloadingModel, .provisioningRuntime, .offloadingToColab:
            cmds.append("cancelDictation")
        }
        if let last = lastTranscript ?? recentHistory.first?.text, !last.isEmpty {
            cmds.append("pasteLastTranscript")
            cmds.append("copyLastTranscript")
        }
        if meetings != nil {
            cmds.append("toggleMeeting")
        }
        return cmds
    }

    public func publishStatusAndCommands() {
        host.status(currentIslandStatus())
        host.setRunnable(runnableCommands())
    }

    /// Renders `panel` immediately if >= `minRenderInterval` (0.30s, <= 3.3 Hz) has passed
    /// since the previous render; otherwise queues it for `flushPendingRenders()`.
    public func renderThrottled(panel: String) {
        let now = clock()
        if let prev = lastRenderAt[panel], now.timeIntervalSince(prev) < Self.minRenderInterval {
            pendingPanels.insert(panel)
            return
        }
        pendingPanels.remove(panel)
        lastRenderAt[panel] = now
        let tree = panel == Self.islandPanel ? islandPage() : settingsPage()
        host.render(panel: panel, tree)
    }

    public func flushPendingRenders() {
        guard !pendingPanels.isEmpty else { return }
        let now = clock()
        for panel in pendingPanels {
            if let prev = lastRenderAt[panel], now.timeIntervalSince(prev) < Self.minRenderInterval {
                continue
            }
            pendingPanels.remove(panel)
            lastRenderAt[panel] = now
            let tree = panel == Self.islandPanel ? islandPage() : settingsPage()
            host.render(panel: panel, tree)
        }
    }

    public func renderBothPanels(force: Bool) {
        let now = clock()
        if force {
            pendingPanels.removeAll()
            lastRenderAt[Self.islandPanel] = now
            lastRenderAt[Self.settingsPanel] = now
            host.render(panel: Self.islandPanel, islandPage())
            host.render(panel: Self.settingsPanel, settingsPage())
        } else {
            renderThrottled(panel: Self.islandPanel)
            renderThrottled(panel: Self.settingsPanel)
        }
    }
}
