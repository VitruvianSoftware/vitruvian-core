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
import Testing
@testable import VitruvianSpeakerCore

// Speaking on this Mac (docs/local-speech.md). Nothing here makes a sound:
// the home speakers, this Mac's voice and the media pause are all fakes.

// MARK: - Fakes

/// Records what happened, in order, across all the fakes of one test.
final class EventLog: @unchecked Sendable {
    private let lock = NSLock()
    private var _events: [String] = []
    var events: [String] { lock.withLock { _events } }
    func add(_ e: String) { lock.withLock { _events.append(e) } }
    func has(_ e: String) -> Bool { events.contains(e) }
}

final class FakeHome: HomeBroadcasting, @unchecked Sendable {
    let log: EventLog
    var error: Error?
    /// When set, the broadcast waits until this Mac has started speaking --
    /// which only happens if both were started together. Done in turn, it
    /// never would: the wait gives up at `until`'s bound, which only a
    /// broken announcer reaches, so the test fails instead of hanging.
    var waitForLocal = false
    private let lock = NSLock()
    private var _configs: [SpeakerConfig?] = []
    var configs: [SpeakerConfig?] { lock.withLock { _configs } }
    private(set) var sawLocalStart = false

    init(log: EventLog) { self.log = log }

    func broadcast(
        text: String, target: SpeakerDevice, structureId: String,
        config: SpeakerConfig?, force: Bool, at date: Date
    ) async throws -> Bool {
        lock.withLock { _configs.append(config) }
        log.add("home:start")
        if waitForLocal {
            await until { log.has("local:start") }
            sawLocalStart = log.has("local:start")
        }
        if let error { log.add("home:failed"); throw error }
        log.add("home:done")
        return true
    }
}

final class FakeLocal: LocalSpeaking, @unchecked Sendable {
    let log: EventLog
    var error: Error?
    private(set) var voices: [String] = []
    private(set) var texts: [String] = []

    init(log: EventLog) { self.log = log }

    func speak(_ text: String, voiceID: String) async throws {
        voices.append(voiceID)
        texts.append(text)
        log.add("local:start")
        try? await Task.sleep(for: .milliseconds(30))
        if let error { log.add("local:failed"); throw error }
        log.add("local:done")
    }
}

struct FakeMedia: MediaPausing {
    let log: EventLog
    func pause(seconds: Double) async { log.add("pause") }
    func extend(seconds: Double) async { log.add("extend(\(seconds))") }
    func resumeNow() async { log.add("resume") }
}

final class FakePhone: PhoneSpeaking, @unchecked Sendable {
    let log: EventLog
    var result: PhoneSpeakResult = .spoken
    var error: Error?
    private let lock = NSLock()
    private var _calls: [(text: String, wav: Data?, pauseMedia: Bool, headphonesOnly: Bool)] = []
    var calls: [(text: String, wav: Data?, pauseMedia: Bool, headphonesOnly: Bool)] { lock.withLock { _calls } }

    init(log: EventLog) { self.log = log }

    func speak(_ text: String, wav: Data?, pauseMedia: Bool, headphonesOnly: Bool) async throws -> PhoneSpeakResult {
        lock.withLock { _calls.append((text, wav, pauseMedia, headphonesOnly)) }
        log.add("phone:start")
        if let error { log.add("phone:failed"); throw error }
        log.add("phone:done")
        return result
    }
}

struct Boom: LocalizedError { var errorDescription: String? { "boom" } }

private let lake = SpeakerDevice(id: "device@lake", type: "GoogleDisplayDevice", name: "Lake Office", room: "Lake Office")

private func config(home: Bool? = nil, local: Bool? = nil, phone: Bool? = nil, pause: Bool = false) -> SpeakerConfig {
    var c = SpeakerConfig(enabled: true, defaultTarget: "lake", structureId: "structure@s", targets: ["lake": lake])
    c.speakHome = home
    c.speakLocal = local
    c.speakPhone = phone
    c.pauseMedia = pause
    return c
}

private struct Rig {
    let log = EventLog()
    let home: FakeHome
    let local: FakeLocal
    let phone: FakePhone
    let announcer: Announcer

    init() {
        home = FakeHome(log: log)
        local = FakeLocal(log: log)
        phone = FakePhone(log: log)
        announcer = Announcer(home: home, local: local, phone: phone, media: FakeMedia(log: log))
    }
}

// MARK: - Config: defaults and backward compatibility

@Suite struct LocalSpeechConfigTests {
    @Test func anOldConfigDecodesToHomeOnly() throws {
        // Written before these keys existed: must behave exactly as before, and
        // any paired phone defaults to its own text-to-speech voice.
        let json = #"{"enabled":true,"default_target":"lake","structure_id":"s","targets":{}}"#
        let c = try JSONDecoder().decode(SpeakerConfig.self, from: Data(json.utf8))
        #expect(c.speakHome == nil && c.speakLocal == nil && c.localVoice == nil)
        #expect(c.speakPhone == nil && c.phoneVoiceEngine == nil && c.phonePauseMedia == nil && c.phoneHeadphonesOnly == nil)
        #expect(c.effectiveSpeakHome == true)
        #expect(c.effectiveSpeakLocal == false)
        #expect(c.effectiveSpeakPhone == false)
        #expect(c.effectivePhoneVoiceEngine == .phone)
        #expect(c.effectivePhonePauseMedia == false)
        #expect(c.effectivePhoneHeadphonesOnly == false)
        #expect(c.effectiveLocalVoice == "com.apple.ttsbundle.siri_Aaron_en-US_premium")

        // A config with speak_phone enabled and no phone_voice_engine key also reads as .phone.
        let phoneJson = #"{"enabled":true,"default_target":"lake","structure_id":"s","targets":{},"speak_phone":true}"#
        let phoneConfig = try JSONDecoder().decode(SpeakerConfig.self, from: Data(phoneJson.utf8))
        #expect(phoneConfig.phoneVoiceEngine == nil)
        #expect(phoneConfig.effectivePhoneVoiceEngine == .phone)
    }

    @Test func anOldConfigRoundTripsWithoutGainingKeys() throws {
        let json = #"{"enabled":true,"default_target":"lake","structure_id":"s","targets":{}}"#
        let c = try JSONDecoder().decode(SpeakerConfig.self, from: Data(json.utf8))
        let out = String(decoding: try JSONEncoder().encode(c), as: UTF8.self)
        #expect(!out.contains("speak_home") && !out.contains("speak_local") && !out.contains("local_voice")
                && !out.contains("speak_phone") && !out.contains("phone_voice_engine")
                && !out.contains("phone_pause_media") && !out.contains("phone_headphones_only"),
                "saving an old config must not switch anything on by writing defaults")
    }

    @Test func theNewKeysRoundTripInSnakeCase() throws {
        var c = config(home: false, local: true, phone: true)
        c.localVoice = "com.apple.voice.premium.en-US.Zoe"
        c.phoneVoiceEngine = .gemini
        c.phonePauseMedia = true
        c.phoneHeadphonesOnly = true
        let data = try JSONEncoder().encode(c)
        let obj = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(obj["speak_home"] as? Bool == false)
        #expect(obj["speak_local"] as? Bool == true)
        #expect(obj["speak_phone"] as? Bool == true)
        #expect(obj["phone_voice_engine"] as? String == "gemini")
        #expect(obj["phone_pause_media"] as? Bool == true)
        #expect(obj["phone_headphones_only"] as? Bool == true)
        #expect(obj["local_voice"] as? String == "com.apple.voice.premium.en-US.Zoe")
        #expect(try JSONDecoder().decode(SpeakerConfig.self, from: data) == c)
    }

    @Test func anEmptyVoiceMeansTheDefault() {
        var c = config()
        c.localVoice = "  "
        #expect(c.effectiveLocalVoice == SpeakerConfig.defaultLocalVoice)
    }

    @Test func theMenuBarNamesTheActiveOutputs() {
        #expect(config().activeOutputsLabel == "Lake Office")
        #expect(config(local: true).activeOutputsLabel == "Lake Office + This Mac")
        #expect(config(phone: true).activeOutputsLabel == "Lake Office + Your phone")
        #expect(config(local: true, phone: true).activeOutputsLabel == "Lake Office + This Mac + Your phone")
        #expect(config(home: false, local: true).activeOutputsLabel == "This Mac")
        #expect(config(home: false, local: false, phone: true).activeOutputsLabel == "Your phone")
        #expect(config(home: false, local: false).activeOutputsLabel == "")
    }

    @Test func snoozeUntilRoundTripsAsISO8601UTC() throws {
        var c = config()
        let until = try #require(SpeakerConfig.parseISO8601("2026-11-10T06:30:00Z"))
        c.snoozeUntil = until
        let data = try JSONEncoder().encode(c)
        let obj = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(obj["snooze_until"] as? String == "2026-11-10T06:30:00Z")
        let decoded = try JSONDecoder().decode(SpeakerConfig.self, from: data)
        #expect(decoded.snoozeUntil == until)
        #expect(decoded == c)
    }

    @Test func snoozeUntilMissingOrGarbageDecodesToNil() throws {
        let missing = #"{"enabled":true,"default_target":"lake","structure_id":"s","targets":{}}"#
        #expect(try JSONDecoder().decode(SpeakerConfig.self, from: Data(missing.utf8)).snoozeUntil == nil)

        for garbage in [#""not-a-timestamp""#, #""""#, "null", "12345", "true"] {
            let json = #"{"enabled":true,"default_target":"lake","structure_id":"s","targets":{},"snooze_until":\#(garbage)}"#
            let decoded = try JSONDecoder().decode(SpeakerConfig.self, from: Data(json.utf8))
            #expect(decoded.snoozeUntil == nil, "garbage \(garbage) must decode to nil")
        }
    }

    @Test func isSnoozedBoundaries() throws {
        let base = try #require(SpeakerConfig.parseISO8601("2026-11-10T06:00:00Z"))
        let until = try #require(SpeakerConfig.parseISO8601("2026-11-10T06:30:00Z"))
        var c = config()
        #expect(!c.isSnoozed(at: base))
        c.snoozeUntil = until
        #expect(c.isSnoozed(at: base))
        #expect(c.isSnoozed(at: until.addingTimeInterval(-1)))
        #expect(!c.isSnoozed(at: until), "exact boundary is not snoozed")
        #expect(!c.isSnoozed(at: until.addingTimeInterval(1)))
    }

    @Test func snoozeISO8601FractionalAndTimezoneAndLocalWording() throws {
        let whole = try #require(SpeakerConfig.parseISO8601("2026-11-10T06:30:00Z"))
        let frac = try #require(SpeakerConfig.parseISO8601("2026-11-10T06:30:00.500Z"))
        #expect(frac == whole.addingTimeInterval(0.5))
        #expect(SpeakerConfig.parseISO8601("2026-11-10T06:30:00") == nil)
        #expect(
            SpeakerConfig.formatISO8601UTC(Date(timeIntervalSince1970: 1_762_754_400.75))
                == "2025-11-10T06:00:00Z")
        #expect(
            SpeakerConfig.formatISO8601UTC(Date(timeIntervalSince1970: 1_794_290_400.75))
                == "2026-11-10T06:00:00Z")

        var laCalendar = Calendar(identifier: .gregorian)
        laCalendar.timeZone = try #require(TimeZone(identifier: "America/Los_Angeles"))
        #expect(SpeakerConfig.snoozedUntilLine(whole, calendar: laCalendar) == "Snoozed until 22:30")
    }
}

// MARK: - The rules, in order

@Suite struct AnnouncerRuleTests {
    @Test func switchedOffSpeaksNowhere() async {
        let rig = Rig()
        var c = config(local: true)
        c.enabled = false
        #expect(await rig.announcer.announce("hello", config: c, force: true) == .disabled)
        #expect(rig.log.events.isEmpty)
    }

    @Test func quietHoursHoldBothOutputs() async {
        let rig = Rig()
        var c = config(local: true, pause: true)
        c.quietHoursEnabled = true
        c.quietHoursStart = "00:00"
        c.quietHoursEnd = "23:59"
        let noon = Calendar.current.date(bySettingHour: 12, minute: 0, second: 0, of: Date())!
        #expect(await rig.announcer.announce("hello", config: c, force: false, at: noon) == .quietHours(until: "23:59"))
        #expect(rig.log.events.isEmpty, "neither output, and no media paused")
        // A deliberate announcement still overrides quiet hours, as before.
        #expect(await rig.announcer.announce("hello", config: c, force: true, at: noon).anySpoke)
    }

    @Test func snoozeSuppressesUnlessForced() async {
        let rig = Rig()
        var c = config(local: true, pause: true)
        let now = Date(timeIntervalSince1970: 1_762_754_400)
        let until = now.addingTimeInterval(30 * 60)
        c.snoozeUntil = until
        #expect(await rig.announcer.announce("hello", config: c, force: false, at: now) == .snoozed(until: until))
        #expect(rig.log.events.isEmpty, "snoozed: neither output speaks and no media paused")
        // Force (human-initiated) still speaks while snoozed.
        #expect(await rig.announcer.announce("hello", config: c, force: true, at: now).anySpoke)
        // Once snoozeUntil is reached, unforced announcements speak again.
        #expect(await rig.announcer.announce("hello", config: c, force: false, at: until).anySpoke)
    }

    @Test func neitherOutputSpeaksNowhere() async {
        let rig = Rig()
        #expect(await rig.announcer.announce("hello", config: config(home: false, local: false), force: true) == .noOutputs)
        #expect(rig.log.events.isEmpty)
        #expect(AnnounceOutcome.noOutputsMessage == "No outputs selected (home speakers and this Mac are both off)")
    }

    @Test func homeOnlyIsTheOldPathUntouched() async {
        let rig = Rig()
        let c = config(pause: true)
        #expect(await rig.announcer.announce("hello", config: c, force: false) == .announced(home: .spoken, local: .off))
        #expect(rig.local.texts.isEmpty)
        #expect(!rig.log.has("pause"), "home only: GoogleHomeClient pauses media itself, as it always did")
        #expect(rig.home.configs.first??.pauseMedia == true, "the config reaches broadcast unchanged")
    }

    @Test func localOnlyNeverTouchesGoogle() async {
        let rig = Rig()
        var c = config(home: false, local: true)
        c.targets = [:]   // no Google setup at all
        #expect(await rig.announcer.announce("hello", config: c, force: false) == .announced(home: .off, local: .spoken))
        #expect(rig.home.configs.isEmpty)
        #expect(rig.local.voices == [SpeakerConfig.defaultLocalVoice])
    }

    @Test func bothSpeakStartedTogether() async {
        let rig = Rig()
        rig.home.waitForLocal = true
        let outcome = await rig.announcer.announce("hello", config: config(local: true), force: false)
        #expect(outcome == .announced(home: .spoken, local: .spoken))
        #expect(rig.home.sawLocalStart, "the Mac started while the home broadcast was still in flight")
        #expect(outcome.spokenLabel(homeName: "Lake Office") == "Lake Office + This Mac")
    }

    @Test func aHomeFailureDoesNotStopTheMac() async {
        let rig = Rig()
        rig.home.error = BroadcastError.http(500)
        let outcome = await rig.announcer.announce("hello", config: config(local: true), force: false)
        #expect(outcome == .announced(home: .failed("Google Home returned HTTP 500."), local: .spoken))
        #expect(outcome.anySpoke)
        #expect(outcome.failureMessages == ["Home speakers: Google Home returned HTTP 500."])
    }

    @Test func aMacFailureDoesNotStopTheHome() async {
        let rig = Rig()
        rig.local.error = Boom()
        let outcome = await rig.announcer.announce("hello", config: config(local: true), force: false)
        #expect(outcome == .announced(home: .spoken, local: .failed("boom")))
        #expect(outcome.failureMessages == ["This Mac: boom"])
    }

    @Test func noSpeakerPickedStillLetsTheMacSpeak() async {
        let rig = Rig()
        var c = config(local: true)
        c.defaultTarget = ""
        let outcome = await rig.announcer.announce("hello", config: c, force: false)
        #expect(outcome == .announced(home: .failed("No speaker selected."), local: .spoken))
    }

    @Test func bothOutputsGetTheSameCleanedText() async {
        let rig = Rig()
        var c = config(local: true)
        c.speechLength = .headline
        _ = await rig.announcer.announce("**Done.** See `x`. Third. Fourth.", config: c, force: false)
        #expect(rig.local.texts == [GoogleHomeClient.cleanForSpeech("**Done.** See `x`. Third. Fourth.", length: .headline)])
    }

    @Test func textThatCleansToNothingSpeaksNowhere() async {
        let rig = Rig()
        #expect(await rig.announcer.announce("```\ncode\n```", config: config(local: true), force: false) == .nothingToSay)
        #expect(rig.log.events.isEmpty)
    }
}

// MARK: - Pause media once

@Suite struct AnnouncerMediaPauseTests {
    @Test func bothOutputsPauseOnceAndHoldPastTheMac() async {
        let rig = Rig()
        _ = await rig.announcer.announce("hello there", config: config(local: true, pause: true), force: false)
        let pauses = rig.log.events.filter { $0 == "pause" }
        #expect(pauses.count == 1, "one pause for both outputs")
        #expect(rig.log.events.first == "pause", "paused before either output starts")
        #expect(rig.home.configs.allSatisfy { $0?.pauseMedia == false }, "the home broadcast must not pause again")
        #expect(rig.log.events.last == "extend(1.0)", "held until the Mac has finished, plus the extra second")
        #expect(!rig.log.has("resume"))
    }

    @Test func everythingFailingResumesAtOnce() async {
        let rig = Rig()
        rig.home.error = Boom()
        rig.local.error = Boom()
        _ = await rig.announcer.announce("hello", config: config(local: true, pause: true), force: false)
        #expect(rig.log.events.filter { $0 == "pause" }.count == 1)
        #expect(rig.log.events.last == "resume")
    }

    @Test func pauseOffTouchesNoMedia() async {
        let rig = Rig()
        _ = await rig.announcer.announce("hello", config: config(local: true, pause: false), force: false)
        #expect(!rig.log.events.contains { $0 == "pause" || $0 == "resume" || $0.hasPrefix("extend") })
    }
}

// MARK: - Voice choice

@Suite struct LocalVoiceChoiceTests {
    static let voices = [
        LocalVoice(id: "com.apple.voice.compact.en-US.Samantha", name: "Samantha", language: "en-US", quality: .standard),
        LocalVoice(id: "com.apple.voice.enhanced.en-US.Evan", name: "Evan", language: "en-US", quality: .enhanced),
        LocalVoice(id: "com.apple.voice.premium.en-GB.Jamie", name: "Jamie", language: "en-GB", quality: .premium),
        LocalVoice(id: "com.apple.voice.premium.en-US.Zoe", name: "Zoe", language: "en-US", quality: .premium),
        LocalVoice(id: "com.apple.voice.premium.en-US.Ava", name: "Ava", language: "en-US", quality: .premium),
        LocalVoice(id: "com.apple.voice.compact.fr-FR.Thomas", name: "Thomas", language: "fr-FR", quality: .standard),
    ]

    @Test func anInstalledVoiceIsUsedAsAsked() {
        let choice = LocalSpeaker.chooseVoice(requested: "com.apple.voice.enhanced.en-US.Evan", from: Self.voices)
        #expect(choice.voice?.name == "Evan")
    }

    @Test func aMissingVoiceFallsBackToTheBestUSEnglishVoice() {
        let choice = LocalSpeaker.chooseVoice(requested: SpeakerConfig.defaultLocalVoice, from: Self.voices)
        // Premium beats enhanced; en-GB Jamie is premium but not en-US; ties by name.
        #expect(choice.voice?.name == "Ava")
        #expect(choice.note.contains("not installed") && choice.note.contains("Ava"), "the choice is logged")
    }

    @Test func noUSVoiceFallsBackToAnyEnglishThenTheSystemVoice() {
        let gb = Self.voices.filter { $0.language != "en-US" }
        #expect(LocalSpeaker.chooseVoice(requested: "x", from: gb).voice?.name == "Jamie")
        let none = LocalSpeaker.chooseVoice(requested: "x", from: Self.voices.filter { $0.language == "fr-FR" })
        #expect(none.voice == nil, "nil means the system voice -- never silence")
    }

    @Test func thePickerListsEnglishVoicesBestFirst() {
        let speaker = LocalSpeaker(synthesizer: FakeSynth(voices: Self.voices), log: { _ in })
        #expect(speaker.englishVoices().map(\.name) == ["Ava", "Jamie", "Zoe", "Evan", "Samantha"])
        #expect(speaker.englishVoices().first?.pickerLabel == "Ava (en-US) · Premium")
    }

    @Test func speakUsesTheChosenVoiceAndLogsIt() async throws {
        let synth = FakeSynth(voices: Self.voices)
        let notes = EventLog()
        let speaker = LocalSpeaker(synthesizer: synth, log: { notes.add($0) })
        try await speaker.speak("hi", voiceID: "com.apple.siri.natural.Aaron")
        #expect(synth.spokeWith == ["com.apple.voice.premium.en-US.Ava"])
        #expect(notes.events.count == 1)
    }
}

final class FakeSynth: SpeechSynthesizing, @unchecked Sendable {
    let voices: [LocalVoice]
    private(set) var spokeWith: [String?] = []
    init(voices: [LocalVoice]) { self.voices = voices }
    func installedVoices() -> [LocalVoice] { voices }
    func speak(_ text: String, voiceID: String?) async throws { spokeWith.append(voiceID) }
}

// MARK: - Extending a pause

@MainActor
@Suite(.serialized) struct MediaPauseExtendTests {
    @Test func extendNeverPausesAnythingNew() async {
        let runner = FakeRunner()
        runner.spotify = .success("1")
        let coordinator = MediaPauseCoordinator(
            controller: MediaController(runner: runner), audio: { ["com.spotify.client"] }, safariRunning: { false })
        coordinator.extend(for: 5)
        #expect(!coordinator.isHolding)
        #expect(runner.ran.isEmpty, "nothing was paused, so nothing is touched")
    }

    // Found on the Mac: every remaining voice was "Default" quality, so the
    // alphabetical tie-break chose Albert, a novelty voice. Never again.
    @Test func fallbackNeverPicksANoveltyVoice() {
        let voices = [
            LocalVoice(id: "com.apple.speech.synthesis.voice.Albert", name: "Albert", language: "en-US", quality: .standard),
            LocalVoice(id: "com.apple.eloquence.en-US.Eddy", name: "Eddy", language: "en-US", quality: .standard),
            LocalVoice(id: "com.apple.voice.compact.en-US.Samantha", name: "Samantha", language: "en-US", quality: .standard),
        ]
        let choice = LocalSpeaker.chooseVoice(requested: "com.apple.siri.natural.Aaron", from: voices)
        #expect(choice.voice?.name == "Samantha")
    }
}

// MARK: - Speaking on this phone

@Suite struct PhoneSpeakerTests {
    private final class CapturedRequest: @unchecked Sendable {
        var request: URLRequest?
    }

    @Test func postsPayloadToRemoteAgentAndHandlesSpokenAndSkipped() async throws {
        let box = CapturedRequest()
        let speaker = PhoneSpeaker(endpoint: URL(string: "http://127.0.0.1:7411/v1/speaker/phone-say")!) { req in
            box.request = req
            let json = #"{"ok":true,"spoken":true}"#
            return (Data(json.utf8), HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!)
        }
        let wav = Data("RIFF".utf8)
        let res = try await speaker.speak("Hello phone", wav: wav, pauseMedia: true, headphonesOnly: true)
        #expect(res == .spoken)
        let req = try #require(box.request)
        #expect(req.httpMethod == "POST")
        let body = try #require(try JSONSerialization.jsonObject(with: req.httpBody ?? Data()) as? [String: Any])
        #expect(body["text"] as? String == "Hello phone")
        #expect(body["wav_base64"] as? String == wav.base64EncodedString())
        #expect(body["pause_media"] as? Bool == true)
        #expect(body["headphones_only"] as? Bool == true)

        let skipping = PhoneSpeaker(endpoint: URL(string: "http://127.0.0.1:7411/v1/speaker/phone-say")!) { req in
            let json = #"{"ok":true,"spoken":false,"skipped":true,"reason":"no headphones connected"}"#
            return (Data(json.utf8), HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!)
        }
        let skipped = try await skipping.speak("Hello", wav: nil, pauseMedia: false, headphonesOnly: true)
        #expect(skipped == .skipped("no headphones connected"))

        let skippingString = PhoneSpeaker(endpoint: URL(string: "http://127.0.0.1:7411/v1/speaker/phone-say")!) { req in
            let json = #"{"ok":true,"spoken":false,"skipped":"no_headphones"}"#
            return (Data(json.utf8), HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!)
        }
        let skippedStr = try await skippingString.speak("Hello", wav: nil, pauseMedia: false, headphonesOnly: true)
        #expect(skippedStr == .skipped("no_headphones"))
    }

    private final class SynthGemini: GeminiSpeaking, @unchecked Sendable {
        var synthCalls = 0
        var speakCalls = 0
        let wav = Data("RIFF-WAV".utf8)
        func speak(_ text: String, voice: String, apiKey: String, started: @escaping @Sendable (Double) async -> Void) async throws {
            speakCalls += 1
            await started(1.0)
        }
        func synthesizeWAV(_ text: String, voice: String, apiKey: String) async throws -> Data? {
            synthCalls += 1
            return wav
        }
    }

    @Test func phoneOnlyAndSkippedAndGeminiSynthesisTests() async throws {
        let rig = Rig()
        var c = config(home: false, local: false, phone: true)
        c.phonePauseMedia = true
        c.phoneHeadphonesOnly = true
        let outcome = await rig.announcer.announce("Build finished.", config: c, force: false)
        #expect(outcome == .announced(home: .off, local: .off, phone: .spoken))
        #expect(outcome.anySpoke)
        #expect(outcome.spokenLabel(homeName: "Lake Office") == "Your phone")
        #expect(outcome.spokenLines(homeName: "Lake Office") == ["sent to your phone"])
        #expect(rig.phone.calls.count == 1)
        #expect(rig.phone.calls.first?.text == "Build finished.")
        #expect(rig.phone.calls.first?.pauseMedia == true)
        #expect(rig.phone.calls.first?.headphonesOnly == true)

        rig.phone.result = .skipped("no headphones connected")
        let skippedOutcome = await rig.announcer.announce("Quiet update.", config: c, force: false)
        #expect(skippedOutcome == .announced(home: .off, local: .off, phone: .skipped("no headphones connected")))
        #expect(!skippedOutcome.anySpoke)
        #expect(skippedOutcome.anySkipped)
        #expect(skippedOutcome.failureMessages.isEmpty)
        #expect(skippedOutcome.spokenLines(homeName: "Lake Office") == ["skipped on your phone (no headphones connected)"])

        // Gemini synthesis passes WAV payload to PhoneSpeaker when phoneVoiceEngine is gemini and speaks on Home + Mac + Phone.
        let log = EventLog()
        let home = FakeHome(log: log)
        let local = FakeLocal(log: log)
        let phone = FakePhone(log: log)
        let gemini = SynthGemini()
        let gemAnnouncer = Announcer(home: home, local: local, phone: phone, media: FakeMedia(log: log), gemini: gemini, geminiKey: { "gem-key" })
        var gemConfig = config(home: true, local: true, phone: true)
        gemConfig.localEngine = .gemini
        gemConfig.phoneVoiceEngine = .gemini
        let gemOutcome = await gemAnnouncer.announce("All three outputs.", config: gemConfig, force: false)
        #expect(gemOutcome == .announced(home: .spoken, local: .spoken, phone: .spoken))
        #expect(gemOutcome.spokenLabel(homeName: "Lake Office") == "Lake Office + This Mac + Your phone")
        #expect(gemini.synthCalls == 1)
        #expect(phone.calls.first?.wav == gemini.wav)
    }

    @Test func phoneVoiceDefaultSkipsGeminiAndOmitsWavBase64() async throws {
        // (a) With phone (the default) and Home not casting, no Gemini call is made
        // and POST /v1/speaker/phone-say has no wav_base64 key.
        let box = CapturedRequest()
        let realPhone = PhoneSpeaker(endpoint: URL(string: "http://127.0.0.1:7411/v1/speaker/phone-say")!) { req in
            box.request = req
            return (Data(#"{"ok":true,"spoken":true}"#.utf8),
                    HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!)
        }
        let log = EventLog()
        let gemini = SynthGemini()
        let announcer = Announcer(
            home: FakeHome(log: log),
            local: FakeLocal(log: log),
            phone: realPhone,
            media: FakeMedia(log: log),
            gemini: gemini,
            geminiKey: { "gem-key" }
        )
        var c = config(home: false, local: false, phone: true)
        c.localEngine = .gemini // even when Mac uses Gemini, phone defaults to its own voice
        let outcome = await announcer.announce("Build green.", config: c, force: false)
        #expect(outcome == .announced(home: .off, local: .off, phone: .spoken))
        #expect(gemini.synthCalls == 0)
        #expect(gemini.speakCalls == 0)
        let req = try #require(box.request)
        let body = try #require(try JSONSerialization.jsonObject(with: req.httpBody ?? Data()) as? [String: Any])
        #expect(body["text"] as? String == "Build green.")
        #expect(body["wav_base64"] == nil)

        // When Home IS casting Gemini audio while phone is in default mode, Gemini synthesizes
        // for the Home cast, but the phone still receives text only without wav_base64.
        let castPhone = FakePhone(log: log)
        let castLog = EventLog()
        let cast = FakeCast(log: castLog)
        let castGemini = SynthGemini()
        let castAnnouncer = Announcer(
            home: FakeHome(log: castLog),
            local: FakeLocal(log: castLog),
            phone: castPhone,
            cast: cast,
            media: FakeMedia(log: castLog),
            gemini: castGemini,
            geminiKey: { "gem-key" }
        )
        var castConfig = config(home: true, local: false, phone: true)
        castConfig.localEngine = .gemini
        castConfig.homeCastVoice = true
        castConfig.phoneVoiceEngine = .phone
        let castOutcome = await castAnnouncer.announce("Home casts, phone speaks natively.", config: castConfig, force: false)
        #expect(castOutcome == .announced(home: .spoken, local: .off, phone: .spoken))
        #expect(castGemini.synthCalls == 1)
        #expect(cast.calls.count == 1)
        #expect(castPhone.calls.count == 1)
        #expect(castPhone.calls.first?.wav == nil)
    }

    @Test func phoneVoiceGeminiSendsWavWhenKeyPresent() async throws {
        // (b) With phone_voice_engine: gemini and a saved key, POST /v1/speaker/phone-say includes wav_base64
        // even when Mac uses Apple's voice and Home is off.
        let box = CapturedRequest()
        let realPhone = PhoneSpeaker(endpoint: URL(string: "http://127.0.0.1:7411/v1/speaker/phone-say")!) { req in
            box.request = req
            return (Data(#"{"ok":true,"spoken":true}"#.utf8),
                    HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!)
        }
        let log = EventLog()
        let gemini = SynthGemini()
        let announcer = Announcer(
            home: FakeHome(log: log),
            local: FakeLocal(log: log),
            phone: realPhone,
            media: FakeMedia(log: log),
            gemini: gemini,
            geminiKey: { "gem-key" }
        )
        var c = config(home: false, local: false, phone: true)
        c.localEngine = .apple
        c.phoneVoiceEngine = .gemini
        let outcome = await announcer.announce("Hello in Gemini.", config: c, force: false)
        #expect(outcome == .announced(home: .off, local: .off, phone: .spoken))
        #expect(gemini.synthCalls == 1)
        let req = try #require(box.request)
        let body = try #require(try JSONSerialization.jsonObject(with: req.httpBody ?? Data()) as? [String: Any])
        #expect(body["text"] as? String == "Hello in Gemini.")
        #expect(body["wav_base64"] as? String == gemini.wav.base64EncodedString())
    }

    @Test func phoneVoiceGeminiWithoutKeyFallsBackToTextOnly() async throws {
        // (c) With phone_voice_engine: gemini and no Gemini key, Gemini is not called and
        // POST /v1/speaker/phone-say sends text only without wav_base64.
        let box = CapturedRequest()
        let realPhone = PhoneSpeaker(endpoint: URL(string: "http://127.0.0.1:7411/v1/speaker/phone-say")!) { req in
            box.request = req
            return (Data(#"{"ok":true,"spoken":true}"#.utf8),
                    HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!)
        }
        let log = EventLog()
        let gemini = SynthGemini()
        let announcer = Announcer(
            home: FakeHome(log: log),
            local: FakeLocal(log: log),
            phone: realPhone,
            media: FakeMedia(log: log),
            gemini: gemini,
            geminiKey: { nil }
        )
        var c = config(home: false, local: false, phone: true)
        c.phoneVoiceEngine = .gemini
        let outcome = await announcer.announce("Fallback text only.", config: c, force: false)
        #expect(outcome == .announced(home: .off, local: .off, phone: .spoken))
        #expect(gemini.synthCalls == 0)
        let req = try #require(box.request)
        let body = try #require(try JSONSerialization.jsonObject(with: req.httpBody ?? Data()) as? [String: Any])
        #expect(body["text"] as? String == "Fallback text only.")
        #expect(body["wav_base64"] == nil)
    }

    @Test func concurrentAnnouncementsWaitInLineOnSpeechLock() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("speech-lock-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let lockURL = dir.appendingPathComponent("speech.lock")

        let log = EventLog()
        let (firstStartedStream, firstStartedCont) = AsyncStream<Void>.makeStream()
        // The first announcement keeps speaking until the test lets it go, so
        // the "lock is busy" check and the second announcement's start can't
        // race a fixed sleep on a busy machine.
        let (releaseFirstStream, releaseFirstCont) = AsyncStream<Void>.makeStream()
        final class TaggedLocal: LocalSpeaking, @unchecked Sendable {
            let log: EventLog
            let onFirstStart: @Sendable () -> Void
            let releaseFirst: AsyncStream<Void>
            init(log: EventLog, releaseFirst: AsyncStream<Void>, onFirstStart: @escaping @Sendable () -> Void) {
                self.log = log
                self.releaseFirst = releaseFirst
                self.onFirstStart = onFirstStart
            }
            func speak(_ text: String, voiceID: String) async throws {
                log.add("start:\(text)")
                if text == "first" {
                    onFirstStart()
                    var it = releaseFirst.makeAsyncIterator()
                    _ = await it.next()
                }
                log.add("done:\(text)")
            }
        }
        let local = TaggedLocal(log: log, releaseFirst: releaseFirstStream) { firstStartedCont.yield() }
        let a1 = Announcer(home: FakeHome(log: log), local: local, phone: FakePhone(log: log),
                           media: FakeMedia(log: log), speechLockURL: lockURL)
        let a2 = Announcer(home: FakeHome(log: log), local: local, phone: FakePhone(log: log),
                           media: FakeMedia(log: log), speechLockURL: lockURL)
        let c = config(home: false, local: true)

        async let first = a1.announce("first", config: c, force: true)
        var iterator = firstStartedStream.makeAsyncIterator()
        _ = await iterator.next()
        #expect(SpeechLock.isBusy(at: lockURL), "lock must report busy while first announcement is speaking")
        async let second = a2.announce("second", config: c, force: true)
        // Wait until the second announcement is waiting at the lock (or, if
        // broken, has already started): starting before the first lets go is the bug.
        await until { SpeechLock.waiters(at: lockURL) == 1 || log.events.count > 1 }
        #expect(log.events == ["start:first"], "second announcement started while the first still held the lock")
        releaseFirstCont.yield()
        let (o1, o2) = await (first, second)
        #expect(o1.anySpoke && o2.anySpoke)
        #expect(!SpeechLock.isBusy(at: lockURL))
        #expect(log.events == ["start:first", "done:first", "start:second", "done:second"],
                "second announcement must not start speaking until first announcement finishes")
    }

    @Test func homeOnlyAnnouncementsHonorSpeakerCooldownOnSpeechLock() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("home-cooldown-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let lockURL = dir.appendingPathComponent("speech.lock")

        final class CooldownHome: HomeBroadcasting, @unchecked Sendable {
            private let lock = NSLock()
            private var timestamps: [(String, Date)] = []
            func speakerHoldSeconds(for text: String) -> TimeInterval { 0.12 }
            func broadcast(
                text: String, target: SpeakerDevice, structureId: String,
                config: SpeakerConfig?, force: Bool, at date: Date
            ) async throws -> Bool {
                lock.withLock { timestamps.append((text, Date())) }
                return true
            }
            var recorded: [(String, Date)] { lock.withLock { timestamps } }
        }

        let home = CooldownHome()
        let log = EventLog()
        let announcer = Announcer(home: home, local: FakeLocal(log: log), phone: FakePhone(log: log),
                                  media: FakeMedia(log: log), speechLockURL: lockURL)
        let c = config(home: true, local: false)

        let o1 = await announcer.announce("first home broadcast", config: c, force: true)
        #expect(o1.anySpoke)
        // Asked as of the broadcast, not of whenever this line runs: a busy
        // machine can reach it after the 0.12 s cooldown is over (#5749).
        let broadcastAt = try #require(home.recorded.first?.1)
        #expect(SpeechLock.isBusy(at: lockURL, now: broadcastAt), "lock must stay busy during the home speaker cooldown window")
        #expect(SpeechLock.isBusy(at: lockURL, now: broadcastAt.addingTimeInterval(0.11)), "busy for the whole cooldown")

        let o2 = await announcer.announce("second home broadcast", config: c, force: true)
        #expect(o2.anySpoke)
        let calls = home.recorded
        #expect(calls.count == 2)
        if calls.count == 2 {
            let gap = calls[1].1.timeIntervalSince(calls[0].1)
            #expect(gap >= 0.09, "second home broadcast must wait for the first speaker cooldown (\(gap)s)")
        }
    }

    @Test func profileSpeechLockURLSharesDefaultAcrossProductionDoorsAndIsolatesScratch() {
        let home = FileManager.default.homeDirectoryForCurrentUser
        let prodApp = VitruvianSpeakerProfile.app(home: home)
        let prodExt = VitruvianSpeakerProfile.extension(
            dataFolder: home.appendingPathComponent("Library/Application Support/com.vitruviansoftware.vitruvian/Data/dev.vitruvian.speaker"),
            toolFolder: nil)
        #expect(prodApp.speechLockURL == SpeechLock.defaultURL)
        #expect(prodExt.speechLockURL == SpeechLock.defaultURL)

        let scratchDir = FileManager.default.temporaryDirectory.appendingPathComponent("profile-lock-test")
        let testApp = VitruvianSpeakerProfile.app(home: scratchDir)
        let testExt = VitruvianSpeakerProfile.extension(dataFolder: scratchDir.appendingPathComponent("data"), toolFolder: nil)
        #expect(testApp.speechLockURL != SpeechLock.defaultURL)
        #expect(testExt.speechLockURL != SpeechLock.defaultURL)
        #expect(testApp.speechLockURL.path.hasPrefix(scratchDir.path))
        #expect(testExt.speechLockURL.path.hasPrefix(scratchDir.path))
    }

    @Test func speechLockCooldownHonorsUpTo120Seconds() throws {
        #expect(SpeechLock.maxCooldownSeconds == 120)
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("speech-lock-120-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let lockURL = dir.appendingPathComponent("speech.lock")

        let now = Date()
        let lease = try #require(SpeechLock.tryAcquire(at: lockURL, now: now))
        lease.release(cooldownUntil: now.addingTimeInterval(90))

        // At +75 s (past the old 60 s cap), the lock must still report busy.
        #expect(SpeechLock.isBusy(at: lockURL, now: now.addingTimeInterval(75)))
        // At +95 s (past the 90 s cooldown), it is free again.
        #expect(!SpeechLock.isBusy(at: lockURL, now: now.addingTimeInterval(95)))
    }

    @Test func speechLockSkipsBodyInsteadOfSpeakingWhenMaxWaitExpires() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("speech-lock-timeout-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let lockURL = dir.appendingPathComponent("speech.lock")

        let lease = try #require(SpeechLock.tryAcquire(at: lockURL))
        defer { lease.release() }

        let log = EventLog()
        let outcome = await SpeechLock.withLock(at: lockURL, maxWait: 0.05) {
            log.add("body")
            return "spoke"
        }
        #expect(outcome == .skippedQueueTooLong)
        #expect(log.events.isEmpty, "body must never run without holding the speech lock")
    }

    @Test func announcerSkipsWithoutSpeakingWhenSpeechLockTimesOut() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("announcer-timeout-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let lockURL = dir.appendingPathComponent("speech.lock")

        let lease = try #require(SpeechLock.tryAcquire(at: lockURL))
        defer { lease.release() }

        let log = EventLog()
        let messages = EventLog()
        let announcer = Announcer(
            home: FakeHome(log: log), local: FakeLocal(log: log), phone: FakePhone(log: log),
            media: FakeMedia(log: log), speechLockURL: lockURL, speechLockMaxWait: 0.05,
            log: { messages.add($0) })
        let (outcome, spoken) = await announcer.announceReporting(
            "hello", config: config(home: false, local: true), force: true, source: "Claude Code")
        #expect(outcome == .queueTooLong)
        #expect(spoken == nil)
        #expect(log.events.isEmpty, "announcer must never speak when the speech lock wait expires")
        #expect(!outcome.anySpoke)
        #expect(messages.events.contains { $0.contains("Skipped announcement from Claude Code") })
    }

    @Test func speechLockSkipsWhenActiveCooldownExceedsMaxWait() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("speech-lock-cooldown-timeout-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let lockURL = dir.appendingPathComponent("speech.lock")

        let lease = try #require(SpeechLock.tryAcquire(at: lockURL))
        let released = Date()
        lease.release(cooldownUntil: released.addingTimeInterval(30))

        let log = EventLog()
        let outcome = await SpeechLock.withLock(at: lockURL, maxWait: 0.05) {
            log.add("body")
            return "spoke"
        }
        #expect(outcome == .skippedQueueTooLong)
        #expect(log.events.isEmpty, "body must not run when remaining speaker cooldown exceeds maxWait")
        // Asked as of the release, not of whenever this line runs: a busy Mac
        // reached it after the 30 s cooldown was over. What is checked is
        // that the skipped wait left the cooldown in the file.
        #expect(SpeechLock.isBusy(at: lockURL, now: released), "active cooldown must remain intact after skipped wait")
    }

    @Test func speechLockMaxQueueWaitIsTenMinutes() {
        #expect(SpeechLock.maxQueueWaitSeconds == 600)
    }

    @Test func headlessAllowanceTracksSpeechQueueWaitCeiling() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("headless-allowance-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let lockURL = dir.appendingPathComponent("speech.lock")

        let lease = try #require(SpeechLock.tryAcquire(at: lockURL))
        // The waiter stays in the queue until the test lets the lock go: with
        // a 5 s wait of its own, a busy Mac gave up on it before this test saw
        // it waiting, and the allowance had no wait to extend for. Its wait is
        // bounded only by the test's hang guard, not by how fast it ran.
        async let waiter = SpeechLock.withLock(at: lockURL, maxWait: waitLeftSeconds()) { "done" }
        await until { SpeechLock.waiters(at: lockURL) == 1 }

        let started = Date()
        let baseTimeout: TimeInterval = 30
        let nearCeiling = VitruvianSpeakerCommandLine.headlessAllowance(
            timeout: baseTimeout, extendsForSpeechQueue: true, now: started.addingTimeInterval(595))
        #expect(nearCeiling >= baseTimeout + SpeechLock.maxQueueWaitSeconds - 10)
        #expect(nearCeiling <= baseTimeout + SpeechLock.maxQueueWaitSeconds)
        #expect(nearCeiling > baseTimeout + 180)

        let capped = VitruvianSpeakerCommandLine.headlessAllowance(
            timeout: baseTimeout, extendsForSpeechQueue: true, now: started.addingTimeInterval(900))
        #expect(capped == baseTimeout + SpeechLock.maxQueueWaitSeconds)

        let unextended = VitruvianSpeakerCommandLine.headlessAllowance(
            timeout: baseTimeout, extendsForSpeechQueue: false, now: started.addingTimeInterval(595))
        #expect(unextended == baseTimeout)

        lease.release()
        #expect(await waiter == .ran("done"), "the waiter waited for the lock, and got it")
    }

    @Test func commandLineAnnouncementSkipsWithoutRecordingHistoryWhenQueueTooLong() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("cli-queue-timeout-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let lockURL = dir.appendingPathComponent("speech.lock")

        let lease = try #require(SpeechLock.tryAcquire(at: lockURL))
        defer { lease.release() }

        let log = EventLog()
        let spokeLog = EventLog()
        let announcer = Announcer(
            home: FakeHome(log: log), local: FakeLocal(log: log), phone: FakePhone(log: log),
            media: FakeMedia(log: log), speechLockURL: lockURL, speechLockMaxWait: 0.05)
        let history = BroadcastHistory(fileURL: dir.appendingPathComponent("history.json"))
        let out = await VitruvianSpeakerCommandLine.announcement(
            "hello", force: true, source: "Say", config: config(home: false, local: true),
            announcer: announcer, history: history, at: Date(), spoke: { spokeLog.add("spoke") })
        #expect(out.exitCode == 0)
        #expect(out.stdout.isEmpty)
        #expect(out.stderr == [AnnounceOutcome.queueTooLongMessage])
        #expect(history.load().isEmpty)
        #expect(spokeLog.events.isEmpty)
        #expect(log.events.isEmpty)
    }

    @Test func snoozeQueueHoldsItemsWhenSpeechQueueTooLong() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("snooze-queue-timeout-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let lockURL = dir.appendingPathComponent("speech.lock")

        let lease = try #require(SpeechLock.tryAcquire(at: lockURL))
        defer { lease.release() }

        let log = EventLog()
        let announcer = Announcer(
            home: FakeHome(log: log), local: FakeLocal(log: log), phone: FakePhone(log: log),
            media: FakeMedia(log: log), speechLockURL: lockURL, speechLockMaxWait: 0.05)
        let queue = SnoozeQueue(fileURL: dir.appendingPathComponent("snooze_queue.json"))
        let item = SnoozeQueueItem(text: "queued message", source: "Claude Code")
        try queue.append(item)

        let disposition = await queue.drainIfReady(
            configProvider: { config(home: false, local: true) },
            announcer: announcer)
        #expect(disposition == .held(reason: .queueTooLong))
        #expect(queue.load().map(\.id) == [item.id])
        #expect(log.events.isEmpty)
    }

    @Test @MainActor func chatMonitorDefaultAnnouncerUsesAppSpeechLockURL() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("chat-monitor-lock-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let secrets = SecretStore(fileURL: dir.appendingPathComponent("s.json"))
        let manager = ConfigManager(
            configPath: dir.appendingPathComponent("c.json"),
            historyPath: dir.appendingPathComponent("h.json"),
            secrets: secrets)
        let monitor = ChatMonitorService(configManager: manager, secrets: secrets)
        #expect(monitor.announcer.speechLockURL == VitruvianSpeakerProfile.app().speechLockURL)
    }

    @Test func speechLockSpeaksWithoutLockWhenLockPathCannotBeOpened() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("speech-lock-eisdir-\(UUID().uuidString)")
        let lockDirURL = dir.appendingPathComponent("speech.lock", isDirectory: true)
        try FileManager.default.createDirectory(at: lockDirURL, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let log = EventLog()
        let messages = EventLog()
        let outcome = await SpeechLock.withLock(at: lockDirURL, maxWait: 0.05, log: { messages.add($0) }) {
            log.add("body")
            return "spoke"
        }
        #expect(outcome == .ranWithoutLock("spoke", errno: EISDIR))
        #expect(log.events == ["body"], "body must still run when the lock path cannot be opened")
        #expect(messages.events.contains { $0.localizedCaseInsensitiveContains("lock unavailable") })
        #expect(!messages.events.contains {
            $0.localizedCaseInsensitiveContains("queue too long") || $0.localizedCaseInsensitiveContains("timed out")
        })
    }

    @Test func announcerSpeaksWithoutLockAndLogsWhenLockPathCannotBeOpened() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("announcer-eisdir-\(UUID().uuidString)")
        let lockDirURL = dir.appendingPathComponent("speech.lock", isDirectory: true)
        try FileManager.default.createDirectory(at: lockDirURL, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let log = EventLog()
        let messages = EventLog()
        let local = FakeLocal(log: log)
        let announcer = Announcer(
            home: FakeHome(log: log), local: local, phone: FakePhone(log: log),
            media: FakeMedia(log: log), speechLockURL: lockDirURL, speechLockMaxWait: 0.05,
            log: { messages.add($0) })
        let (outcome, spoken) = await announcer.announceReporting(
            "hello", config: config(home: false, local: true), force: true, source: "Claude Code")
        #expect(outcome.anySpoke)
        #expect(spoken == "hello")
        #expect(log.events.contains("local:done"))
        #expect(local.texts == ["hello"])
        #expect(messages.events.contains { $0.localizedCaseInsensitiveContains("lock unavailable") })
        #expect(!messages.events.contains {
            $0.localizedCaseInsensitiveContains("queue too long") || $0.localizedCaseInsensitiveContains("timed out")
        })
    }
}
