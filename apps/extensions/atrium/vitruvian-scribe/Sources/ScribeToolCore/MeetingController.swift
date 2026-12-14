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

/// Everything the meeting controller is built from, so tests can pass fakes.
public struct MeetingEnvironment: Sendable {
    public var store: MeetingStoring
    public var settingsStore: MeetingSettingsStore
    public var secrets: SecretStore
    public var makeMicrophone: @Sendable () -> AudioCapturing
    public var makeSystemAudio: @Sendable () -> SystemAudioCapturing
    public var makeEngine: @Sendable () -> TranscriptionEngine
    public var activity: AudioActivityProbing
    public var downloader: ModelDownloading
    public var colab: any ColabBatchTranscribing
    public var makeGenerator: @Sendable (SummaryProviderKind, MeetingSettings, SecretStore) throws
        -> any MeetingTextGenerating
    public var appleIntelligenceAvailable: @Sendable () -> Bool
    public var systemAudioPermission: @Sendable () -> SystemAudioPermission
    public var runner: any ColabCommandRunning
    /// The person's calendar, to name a meeting after the event under way.
    public var calendar: CalendarProbing
    /// Reads a browser's tabs for a call in Google Meet, Teams, Zoom, …
    public var webCalls: WebCallProbing
    /// `bin/tool`, for the MCP command people add to their agents.
    public var toolExecutable: String
    public var home: URL

    public init(store: MeetingStoring, settingsStore: MeetingSettingsStore, secrets: SecretStore,
                makeMicrophone: @escaping @Sendable () -> AudioCapturing,
                makeSystemAudio: @escaping @Sendable () -> SystemAudioCapturing,
                makeEngine: @escaping @Sendable () -> TranscriptionEngine,
                activity: AudioActivityProbing, downloader: ModelDownloading,
                colab: any ColabBatchTranscribing,
                makeGenerator: @escaping @Sendable (SummaryProviderKind, MeetingSettings, SecretStore) throws
                    -> any MeetingTextGenerating = { kind, settings, secrets in
                        try MeetingNotesProviders.generator(for: kind, settings: settings, secrets: secrets)
                    },
                appleIntelligenceAvailable: @escaping @Sendable () -> Bool = { AppleIntelligence.isAvailable },
                systemAudioPermission: @escaping @Sendable () -> SystemAudioPermission = { SystemAudioPermission.current() },
                runner: any ColabCommandRunning = ProcessColabRunner(),
                calendar: CalendarProbing = MeetingEnvironment.systemCalendar(),
                webCalls: WebCallProbing? = nil,
                toolExecutable: String = URL(fileURLWithPath: CommandLine.arguments[0]).resolvingSymlinksInPath().path,
                home: URL = FileManager.default.homeDirectoryForCurrentUser) {
        self.store = store
        self.settingsStore = settingsStore
        self.secrets = secrets
        self.makeMicrophone = makeMicrophone
        self.makeSystemAudio = makeSystemAudio
        self.makeEngine = makeEngine
        self.activity = activity
        self.downloader = downloader
        self.colab = colab
        self.makeGenerator = makeGenerator
        self.appleIntelligenceAvailable = appleIntelligenceAvailable
        self.systemAudioPermission = systemAudioPermission
        self.runner = runner
        self.calendar = calendar
        self.webCalls = webCalls ?? AppleScriptWebCallProbe(runner: runner)
        self.toolExecutable = toolExecutable
        self.home = home
    }

    /// EventKit on macOS; no calendar where it is missing.
    public static func systemCalendar() -> CalendarProbing {
        #if canImport(EventKit)
        EventKitCalendar()
        #else
        NoCalendar()
        #endif
    }
}

/// A meeting being recorded.
public struct LiveMeeting {
    public let meetingID: String
    public let startedAt: Date
    /// The call app it was started for, if any (its bundle id).
    public let appBundleID: String?
    public let microphoneName: String
    public let recordingSystemAudio: Bool
    let session: MeetingLiveSession
    let engine: TranscriptionEngine
    /// The diarizer's worker, once live speakers are on.
    var speakerEngine: TranscriptionEngine?
    /// What the transcript shows so far (echoes left out), oldest first.
    public internal(set) var segments: [MeetingSegment] = []
    public internal(set) var stopping = false
    public internal(set) var stoppedAt: Date?
    public internal(set) var warning: String?
}

/// Meetings for Vitruvian Scribe: recording, processing, detection, retention and the
/// meetings window. Runs on the tool's thread, like `ScribeTool`; background work hops back
/// through `host.scheduleOnToolThread`.
public final class MeetingController: @unchecked Sendable {
    public static let windowPanel = "meetings"
    /// System audio silent this long while recording makes Scribe say why it might be.
    public static let silenceWarningAfter: TimeInterval = 20
    /// A meeting started for a call app stops this long after the app lets go of the audio.
    public static let autoStopAfter: TimeInterval = 30
    static let maxLiveSegments = 600

    public let host: ScribeHost
    public let env: MeetingEnvironment
    public let catalog: ModelCatalog
    public let resolver: ModelResolver
    public let clock: @Sendable () -> Date

    public internal(set) var settings = MeetingSettings()
    /// Dictation preferences the meeting shares (microphone, language, model, fillers, Colab).
    public var scribePrefs = ScribePreferences()
    /// Called after anything the island, status or commands show has changed.
    public var onChange: (() -> Void)?

    public internal(set) var live: LiveMeeting?
    /// Meetings being processed, by id, with the step under way.
    public internal(set) var processing: [String: String] = [:]
    var tasks: [String: Task<Void, Never>] = [:]
    public internal(set) var recent: [MeetingRecord] = []
    /// A detected call waiting for an answer (its app's bundle id).
    public internal(set) var offer: String?
    private var tracker = MeetingDetectionTracker()
    private var lastRetention: Date?
    /// Calendar events around now, read at most once a minute.
    var calendarMeetings: [CalendarMeeting] = []
    var calendarReadAt: Date?
    static let calendarRefresh: TimeInterval = 60
    /// Calls found in the tabs of browsers using the microphone, by browser.
    public internal(set) var webCalls: [String: WebCall] = [:]
    private var webCallsReadAt: [String: Date] = [:]
    private var webCallsReading: Set<String> = []
    /// Browsers macOS would not let Atrium ask, and when; asked again after a while, in case
    /// the person allowed it in System Settings meanwhile.
    var webCallsRefused: [String: Date] = [:]
    static let webCallRefresh: TimeInterval = 5
    static let webCallRetryRefused: TimeInterval = 300
    /// Progress of the speaker model's download, while it runs.
    public internal(set) var speakerModelProgress: Double?
    var speakerModelError: String?

    // Meetings window and settings state.
    var windowOpen = false
    var windowMeetingID: String?
    var windowQuery = ""
    var windowHits: [MeetingSearchHit] = []
    /// The transcript page shown, or nil for the default (the end while recording).
    var windowPageIndex: Int?
    var renamingSpeaker: String?
    var confirmingDelete = false
    var lastWindowRender: Date?
    var windowDirty = false
    var providerCheck: String?
    var mcpResult: String?

    public init(host: ScribeHost, env: MeetingEnvironment, catalog: ModelCatalog, resolver: ModelResolver,
                clock: @escaping @Sendable () -> Date = { Date() }) {
        self.host = host
        self.env = env
        self.catalog = catalog
        self.resolver = resolver
        self.clock = clock
    }

    public var isSupported: Bool { env.makeSystemAudio().isSupported }
    public var isRecording: Bool { live != nil }

    // MARK: Lifecycle

    public func start() {
        settings = env.settingsStore.load()
        // A meeting still "recording" from before means Scribe stopped under it.
        if let open = try? env.store.meetings(since: nil, limit: 50) {
            for var meeting in open where meeting.status == .recording || meeting.status == .processing {
                if meeting.status == .recording {
                    meeting.status = .interrupted
                    meeting.endedAt = meeting.endedAt ?? lastSegmentEnd(meeting)
                } else {
                    meeting.status = .ready
                }
                meeting.stage = nil
                try? env.store.save(meeting)
            }
        }
        reloadRecent()
        runRetentionIfDue(force: true)
    }

    public func reloadSettings() {
        settings = env.settingsStore.load()
        changed()
    }

    func updateSettings(_ change: (inout MeetingSettings) -> Void) {
        var next = settings
        change(&next)
        guard next != settings else { return }
        settings = next
        do {
            try env.settingsStore.save(next)
        } catch {
            host.log("Saving meeting settings failed: \(error.localizedDescription)")
        }
        if next.detection == .off { offer = nil }
        changed()
    }

    public func reloadRecent() {
        recent = (try? env.store.meetings(since: nil, limit: 30)) ?? []
    }

    func changed() {
        windowDirty = true
        onChange?()
        renderWindow(force: false)
    }

    public func tick() {
        let now = clock()
        detect(now: now)
        if var state = live, !state.stopping {
            let silent = state.recordingSystemAudio && !state.session.heardSystemAudio
                && now.timeIntervalSince(state.startedAt) >= Self.silenceWarningAfter
            let warning: String? = silent ? systemAudioWarning() : nil
            if warning != state.warning {
                state.warning = warning
                live = state
                changed()
            }
            enableLiveSpeakersIfReady()
            if settings.liveSpeakers { state.session.refreshSpeakers() }
        }
        runRetentionIfDue(force: false)
        if windowDirty { renderWindow(force: false) }
    }

    func systemAudioWarning() -> String {
        switch env.systemAudioPermission() {
        case .denied:
            return "Call audio is blocked. Allow Vitruvian Atrium in System Settings › Privacy & Security › "
                + "Screen & System Audio Recording › System Audio Recording Only."
        case .granted, .unknown:
            return "No call audio yet. If the call has started, check that Vitruvian Atrium is allowed under "
                + "System Settings › Privacy & Security › Screen & System Audio Recording."
        }
    }

    private func runRetentionIfDue(force: Bool) {
        let now = clock()
        if !force, let last = lastRetention, now.timeIntervalSince(last) < 3_600 { return }
        lastRetention = now
        guard settings.retention != .forever else { return }
        let processor = makeProcessor()
        let hostRef = host
        DispatchQueue.global(qos: .utility).async { [weak self] in
            guard let controller = self else { return }
            let removed = processor.applyRetention(now: now)
            guard removed > 0 else { return }
            hostRef.scheduleOnToolThread {
                controller.reloadRecent()
                controller.changed()
            }
        }
    }

    func makeProcessor() -> MeetingProcessor {
        MeetingProcessor(store: env.store, catalog: catalog, resolver: resolver, settings: settings,
                         secrets: env.secrets, makeEngine: env.makeEngine, makeGenerator: env.makeGenerator,
                         appleIntelligenceAvailable: env.appleIntelligenceAvailable, clock: clock, home: env.home)
    }

    private func lastSegmentEnd(_ meeting: MeetingRecord) -> Date {
        let lastMs = (try? env.store.segments(meetingID: meeting.id))?.map(\.endMs).max() ?? 0
        return meeting.startedAt.addingTimeInterval(Double(lastMs) / 1_000)
    }

    // MARK: Recording

    public func toggleMeeting() throws {
        if live != nil {
            stopMeeting()
        } else {
            try startMeeting(appBundleID: nil)
        }
    }

    /// The meeting speech model: the meetings setting, else the dictation model.
    public var meetingModel: CatalogModel? {
        let id = settings.speechModel.isEmpty ? scribePrefs.selectedModel : settings.speechModel
        return catalog.model(id: id) ?? catalog.model(id: scribePrefs.selectedModel)
            ?? catalog.model(id: ModelCatalog.defaultModelID)
    }

    public func startMeeting(appBundleID: String?) throws {
        guard live == nil else { throw CommandRefused("A meeting is already recording") }
        guard isSupported else { throw CommandRefused("Recording meetings needs macOS 14.4 or later") }
        let microphone = env.makeMicrophone()
        let permission = microphone.microphonePermission()
        if permission == .denied || permission == .restricted {
            throw CommandRefused("Allow Microphone access for Vitruvian Atrium to record meetings")
        }
        guard let model = meetingModel, let resolved = resolver.resolve(model) else {
            throw CommandRefused("Download a speech model in Scribe first")
        }

        let now = clock()
        let id = UUID().uuidString.lowercased()
        refreshCalendar(now: now)
        let event = currentCalendarMeeting(at: now)
        let eventTitle = event.map { $0.title.trimmingCharacters(in: .whitespacesAndNewlines) }.flatMap { $0.isEmpty ? nil : $0 }
        let appName = appBundleID.map(callName) ?? event?.service
        let micRelative = settings.keepAudio || !settings.diarizationModel.isEmpty ? "audio/\(id)/mic.wav" : nil
        let systemRelative = "audio/\(id)/system.wav"
        let record = MeetingRecord(
            id: id, title: eventTitle ?? MeetingRecord.defaultTitle(startedAt: now, app: appName),
            titleSource: eventTitle != nil ? "calendar" : (appName == nil ? "default" : "app"), startedAt: now,
            status: .recording, app: appName,
            modelID: model.id, language: scribePrefs.language == "auto" ? nil : scribePrefs.language,
            micAudio: micRelative, systemAudio: systemRelative,
            attendees: event?.attendees ?? [], calendarEvent: event?.id
        )
        do {
            try env.store.save(record)
        } catch {
            throw CommandRefused("Could not save the meeting: \(error.localizedDescription)")
        }

        let vad = resolver.vadModelURL.path
        let config = MeetingLiveConfig(
            meetingID: id, startedAt: now, modelPath: resolved.url.path,
            vadModelPath: FileManager.default.fileExists(atPath: vad) ? vad : nil,
            language: scribePrefs.language, removeFillerWords: scribePrefs.removeFillerWords,
            suppressEcho: settings.suppressEcho,
            micAudioURL: env.store.audioURL(micRelative), systemAudioURL: env.store.audioURL(systemRelative)
        )
        let engine = env.makeEngine()
        let hostRef = host
        let session: MeetingLiveSession
        let started: (microphone: String, systemAudio: Bool, systemError: String?)
        do {
            session = try MeetingLiveSession(
                config: config, store: env.store, engine: engine, microphone: microphone,
                system: env.makeSystemAudio(), clock: clock,
                onUpdate: { [weak self] event in
                    guard let controller = self else { return }
                    hostRef.scheduleOnToolThread { controller.liveEvent(event, meetingID: id) }
                }
            )
            started = try session.start(microphoneUID: scribePrefs.inputDevice.isEmpty ? nil : scribePrefs.inputDevice)
        } catch {
            engine.shutdown()
            try? env.store.deleteMeeting(id: id)
            try? FileManager.default.removeItem(at: env.store.audioFolder(for: id))
            let message = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
            throw CommandRefused(message)
        }

        var state = LiveMeeting(meetingID: id, startedAt: now, appBundleID: appBundleID,
                                microphoneName: started.microphone, recordingSystemAudio: started.systemAudio,
                                session: session, engine: engine)
        if let why = started.systemError {
            state.warning = "Only your microphone is being recorded: \(why)"
        }
        live = state
        if let appBundleID { tracker.snooze(appBundleID) }
        offer = nil

        // Load the model now, so the first piece of speech does not wait for it.
        let modelPath = resolved.url.path
        DispatchQueue.global(qos: .userInitiated).async {
            _ = try? engine.ensureRuntime { _ in }
            _ = try? engine.loadModel(modelPath: modelPath)
        }
        ensureSpeakerModel()
        enableLiveSpeakersIfReady()
        reloadRecent()
        changed()
    }

    /// Starts naming the call's voices during the meeting once the speaker model is on this
    /// Mac (it may finish downloading after the meeting starts), with a worker of its own.
    func enableLiveSpeakersIfReady() {
        guard var state = live, !state.stopping, state.speakerEngine == nil, state.recordingSystemAudio,
              settings.liveSpeakers, let model = catalog.model(id: settings.diarizationModel),
              let resolved = resolver.resolve(model) else { return }
        let engine = env.makeEngine()
        state.session.enableLiveSpeakers(modelPath: resolved.url.path, engine: engine)
        state.speakerEngine = engine
        live = state
    }

    public func stopMeeting() {
        guard var state = live, !state.stopping else { return }
        state.stopping = true
        state.stoppedAt = clock()
        live = state
        changed()
        let id = state.meetingID
        let engine = state.engine
        let speakerEngine = state.speakerEngine
        let hostRef = host
        state.session.stop { [weak self] summary in
            engine.shutdown()
            speakerEngine?.shutdown()
            guard let controller = self else { return }
            hostRef.scheduleOnToolThread { controller.finishedRecording(id, summary: summary) }
        }
    }

    private func finishedRecording(_ id: String, summary: MeetingLiveSummary) {
        let endedAt = live?.stoppedAt ?? clock()
        live = nil
        if var meeting = try? env.store.meeting(id: id) {
            meeting.endedAt = endedAt
            meeting.echoSuppressed = summary.echoes
            meeting.status = .processing
            if summary.failures > 0 && summary.segments == 0 {
                meeting.error = "Nothing could be transcribed"
            }
            try? env.store.save(meeting)
        }
        reloadRecent()
        process(meetingID: id, steps: makeProcessor().stepsAfterRecording(), announce: true)
        changed()
    }

    private func liveEvent(_ event: MeetingLiveEvent, meetingID: String) {
        guard var state = live, state.meetingID == meetingID else {
            if windowMeetingID == meetingID { changed() }
            return
        }
        switch event {
        case .segment(let segment, let hidden):
            if !hidden.isEmpty {
                let gone = Set(hidden)
                state.segments.removeAll { gone.contains($0.id) }
            }
            if !segment.isEcho {
                state.segments.append(segment)
                state.segments.sort { ($0.startMs, $0.id) < ($1.startMs, $1.id) }
                if state.segments.count > Self.maxLiveSegments {
                    state.segments.removeFirst(state.segments.count - Self.maxLiveSegments)
                }
            }
        case .speakers(let relabelled):
            let byID = Dictionary(relabelled.map { ($0.id, $0) }, uniquingKeysWith: { _, last in last })
            for index in state.segments.indices {
                if let updated = byID[state.segments[index].id] { state.segments[index] = updated }
            }
        case .problem(let message):
            state.warning = message
            host.log("Meeting: \(message)")
        }
        live = state
        changed()
    }

    // MARK: Processing

    func process(meetingID: String, steps: [MeetingProcessor.Step], announce: Bool = false) {
        guard tasks[meetingID] == nil else {
            host.showMessage("This meeting is already being processed", icon: "hourglass")
            return
        }
        let processor = makeProcessor()
        let hostRef = host
        processing[meetingID] = "Starting…"
        tasks[meetingID] = Task { [weak self] in
            guard let controller = self else { return }
            let result = await processor.run(meetingID: meetingID, steps: steps) { stage in
                hostRef.scheduleOnToolThread {
                    guard controller.processing[meetingID] != nil else { return }
                    controller.processing[meetingID] = stage
                    controller.changed()
                }
            }
            let title = result?.title
            hostRef.scheduleOnToolThread {
                controller.processing[meetingID] = nil
                controller.tasks[meetingID] = nil
                controller.reloadRecent()
                if announce, let title {
                    hostRef.showMessage("“\(title)” is ready", icon: "checkmark.circle")
                }
                controller.changed()
            }
        }
    }

    /// Runs one meeting through Colab (whisperX + pyannote) and puts its speakers in.
    func transcribeOnColab(meetingID: String) {
        guard tasks[meetingID] == nil, let meeting = try? env.store.meeting(id: meetingID),
              let audio = env.store.audioURL(meeting.systemAudio ?? meeting.micAudio),
              FileManager.default.fileExists(atPath: audio.path) else {
            host.showMessage("This meeting has no audio to send to Colab", icon: "exclamationmark.triangle")
            return
        }
        let options = ColabBatchOptions(
            audioPath: audio,
            accelerator: ColabAccelerator(cliString: scribePrefs.colabGpuTier) ?? .l4,
            model: ColabBatchOptions.supportedModels.contains(scribePrefs.colabModel) ? scribePrefs.colabModel
                : "large-v3-turbo",
            diarize: true,
            language: scribePrefs.language == "auto" ? nil : scribePrefs.language
        )
        let processor = makeProcessor()
        let colab = env.colab
        let hostRef = host
        processing[meetingID] = "Starting Colab…"
        changed()
        tasks[meetingID] = Task { [weak self] in
            guard let controller = self else { return }
            var message: String
            do {
                let result = try await colab.transcribe(options: options) { stage, _ in
                    hostRef.scheduleOnToolThread {
                        guard controller.processing[meetingID] != nil else { return }
                        controller.processing[meetingID] = "Colab: \(stage)"
                        controller.changed()
                    }
                }
                if var updated = try processor.store.meeting(id: meetingID) {
                    try processor.applyColabTranscript(result, to: &updated)
                    if updated.exportPath != nil { _ = try? processor.export(&updated) }
                    try processor.store.save(updated)
                }
                message = "Colab transcript ready"
            } catch {
                message = "Colab failed: \((error as? LocalizedError)?.errorDescription ?? error.localizedDescription)"
            }
            let finalMessage = message
            hostRef.scheduleOnToolThread {
                controller.processing[meetingID] = nil
                controller.tasks[meetingID] = nil
                hostRef.showMessage(finalMessage, icon: "cloud.bolt")
                controller.reloadRecent()
                controller.changed()
            }
        }
    }

    // MARK: Speaker model

    public var speakerModel: CatalogModel? {
        settings.diarizationModel.isEmpty ? nil : catalog.model(id: settings.diarizationModel)
    }

    /// Starts downloading the speaker model in the background when it is missing.
    func ensureSpeakerModel() {
        guard let model = speakerModel, resolver.resolve(model) == nil, speakerModelProgress == nil else { return }
        speakerModelProgress = 0
        speakerModelError = nil
        let hostRef = host
        env.downloader.startDownload(
            model: model,
            onProgress: { [weak self] fraction, _ in
                guard let controller = self else { return }
                hostRef.scheduleOnToolThread {
                    guard controller.speakerModelProgress != nil else { return }
                    controller.speakerModelProgress = fraction
                    controller.changed()
                }
            },
            onComplete: { [weak self] result in
                guard let controller = self else { return }
                let failure: String?
                if case .failure(let error) = result {
                    failure = error.localizedDescription
                } else {
                    failure = nil
                }
                hostRef.scheduleOnToolThread {
                    controller.speakerModelProgress = nil
                    controller.speakerModelError = failure
                    controller.changed()
                }
            }
        )
    }

    // MARK: Detection

    private func detect(now: Date) {
        guard settings.detection != .off, isSupported else {
            if offer != nil {
                offer = nil
                changed()
            }
            return
        }
        let activity = env.activity.activity()
        refreshCalendar(now: now)
        refreshWebCalls(activity, now: now)
        // A browser with a call in a tab, or any call app during a calendar meeting, is
        // trusted as soon as a call app would be.
        var trusted = Set(webCalls.keys)
        let calendarMeeting = currentCalendarMeeting(at: now)
        if calendarMeeting != nil {
            for process in activity where process.capturingInput {
                if let app = CallAppCatalog.app(forBundleID: process.bundleID) { trusted.insert(app) }
            }
        }
        let events = tracker.update(activity, now: now, trusted: trusted)
        for event in events {
            switch event {
            case .callStarted(let app):
                guard live == nil else { continue }
                let name = callName(app)
                if settings.detection == .record {
                    do {
                        try startMeeting(appBundleID: app)
                        host.showMessage("Recording your \(name) call", icon: "record.circle")
                    } catch {
                        host.log("Auto-record failed: \((error as? CommandRefused)?.message ?? "\(error)")")
                    }
                } else {
                    offer = app
                    if let title = calendarMeeting?.title, !title.isEmpty {
                        host.showMessage("“\(title)” on \(name): open Scribe to record it", icon: "phone.fill")
                    } else {
                        host.showMessage("\(name) call: open Scribe to record it", icon: "phone.fill")
                    }
                    changed()
                }
            case .callEnded(let app):
                if offer == app {
                    offer = nil
                    changed()
                }
            }
        }
        if let state = live, !state.stopping, settings.stopWhenCallEnds, let app = state.appBundleID,
           let gone = tracker.secondsSinceSeen(app, now: now), gone >= Self.autoStopAfter {
            stopMeeting()
            host.showMessage("The \(callName(app)) call ended: meeting saved", icon: "checkmark.circle")
        }
    }

    /// What to call an app's call: the service open in a browser's tab ("Google Meet"),
    /// else the app ("Zoom").
    public func callName(_ app: String) -> String {
        webCalls[app]?.service ?? CallAppCatalog.name(of: app)
    }

    /// The calendar meeting under way, when the calendar is used and readable.
    public func currentCalendarMeeting(at now: Date) -> CalendarMeeting? {
        guard settings.useCalendar else { return nil }
        return CalendarMeetingPicker.current(calendarMeetings, at: now)
    }

    func refreshCalendar(now: Date) {
        guard settings.useCalendar, env.calendar.access == .granted else {
            calendarMeetings = []
            return
        }
        if let last = calendarReadAt, now.timeIntervalSince(last) < Self.calendarRefresh, now >= last { return }
        calendarReadAt = now
        // Meetings that started hours ago may still be under way.
        calendarMeetings = env.calendar.meetings(from: now.addingTimeInterval(-6 * 3_600),
                                                 to: now.addingTimeInterval(3_600))
    }

    /// Reads the tabs of each browser using the microphone, every few seconds, off the tool
    /// thread; what it finds is used from the next tick.
    private func refreshWebCalls(_ activity: [AudioProcessActivity], now: Date) {
        guard settings.detectWebCalls else {
            webCalls = [:]
            return
        }
        let browsers = Set(activity.filter(\.capturingInput)
            .compactMap { CallAppCatalog.app(forBundleID: $0.bundleID) }
            .filter(WebCallCatalog.canReadTabs))
        for browser in webCalls.keys where !browsers.contains(browser) && live?.appBundleID != browser {
            webCalls[browser] = nil
        }
        for browser in browsers.sorted() where !webCallsReading.contains(browser) {
            if let refused = webCallsRefused[browser], now.timeIntervalSince(refused) < Self.webCallRetryRefused { continue }
            if let last = webCallsReadAt[browser], now.timeIntervalSince(last) < Self.webCallRefresh, now >= last { continue }
            webCallsReading.insert(browser)
            webCallsReadAt[browser] = now
            let probe = env.webCalls
            let hostRef = host
            Task { [weak self] in
                let result = await probe.probe(browser: browser)
                guard let controller = self else { return }
                hostRef.scheduleOnToolThread {
                    controller.webCallsReading.remove(browser)
                    controller.webCallRead(browser, result, at: now)
                }
            }
        }
    }

    func webCallRead(_ browser: String, _ result: WebCallProbeResult, at time: Date) {
        switch result {
        case .read(let call):
            webCallsRefused[browser] = nil
            if webCalls[browser] != call {
                webCalls[browser] = call
                changed()
            }
        case .notAllowed:
            if webCallsRefused[browser] == nil { changed() }
            webCallsRefused[browser] = time
        case .unavailable:
            break
        }
    }

    public func acceptOffer() throws {
        guard let app = offer else { return }
        offer = nil
        try startMeeting(appBundleID: app)
    }

    public func dismissOffer() {
        if let app = offer { tracker.snooze(app) }
        offer = nil
        changed()
    }

    // MARK: Status

    /// The closed island's status while a meeting records, processes or is offered.
    public func islandStatus() -> ScribeIslandStatus? {
        if let state = live {
            return ScribeIslandStatus(
                state: state.warning == nil ? .busy : .attention,
                text: .plain(state.stopping ? "Finishing meeting" : "Recording meeting"),
                icon: "record.circle", activity: nil, since: state.stopping ? nil : state.startedAt
            )
        }
        if let app = offer {
            return ScribeIslandStatus(state: .attention, text: .plain("Record this \(callName(app)) call?"),
                                      icon: "phone.fill")
        }
        if let stage = processing.values.sorted().first {
            return ScribeIslandStatus(state: .busy, text: .plain(stage), icon: "ellipsis.bubble",
                                      activity: .plain("Notes"))
        }
        return nil
    }

    func refusalMessage(_ error: Error) -> String {
        if let refused = error as? CommandRefused { return refused.message }
        return (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
    }
}
