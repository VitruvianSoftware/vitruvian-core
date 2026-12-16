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

// The one Style picker: "As written", then every rewording style once per
// model. It is drawn from the two settings the file has always held
// (`announcement_style`, `style_model`) and writes them back, so an older
// version reads what a newer one saved and the other way round.

@Suite struct StyleChoiceTests {
    /// The list exactly as a person reads it, model by model.
    static let expectedLabels = [
        "As written",
        "Written for listening — on this Mac",
        "Plain summary — on this Mac",
        "Status update — on this Mac",
        "Conversational — on this Mac",
        "Custom — on this Mac…",
        "Written for listening — oMLX",
        "Plain summary — oMLX",
        "Status update — oMLX",
        "Conversational — oMLX",
        "Custom — oMLX…",
        "Written for listening — Gemini",
        "Plain summary — Gemini",
        "Status update — Gemini",
        "Conversational — Gemini",
        "Custom — Gemini…",
    ]

    @Test func theListIsAsWrittenThenEachRewordingStyleOncePerModel() {
        #expect(StyleChoice.all.map(\.label) == Self.expectedLabels)
        #expect(StyleChoice.all.map(\.value) == [
            "verbatim",
            "listening.apple", "plain.apple", "briefing.apple", "casual.apple", "custom.apple",
            "listening.omlx", "plain.omlx", "briefing.omlx", "casual.omlx", "custom.omlx",
            "listening.gemini", "plain.gemini", "briefing.gemini", "casual.gemini", "custom.gemini",
        ])
        #expect(SettingsCatalog.styleChoices().map(\.label) == Self.expectedLabels)
        #expect(SettingsCatalog.styleChoices().map(\.value) == StyleChoice.all.map(\.value))
    }

    @Test func theGroupsAreAsWrittenThenOneGroupPerModel() {
        #expect(StyleChoice.groups.map { $0.map(\.value) } == [
            ["verbatim"],
            ["listening.apple", "plain.apple", "briefing.apple", "casual.apple", "custom.apple"],
            ["listening.omlx", "plain.omlx", "briefing.omlx", "casual.omlx", "custom.omlx"],
            ["listening.gemini", "plain.gemini", "briefing.gemini", "casual.gemini", "custom.gemini"],
        ])
        #expect(StyleChoice.groups.flatMap { $0 } == StyleChoice.all)
    }

    /// A future model adds one group with no other change: every rewording
    /// style appears once per model, and As written once.
    @Test func everyModelGetsEveryRewordingStyle() {
        let rewording = AnnouncementStyle.allCases.filter { $0 != .verbatim }
        #expect(StyleChoice.all.count == 1 + rewording.count * StyleModel.allCases.count)
        for model in StyleModel.allCases {
            #expect(StyleChoice.all.filter { $0.model == model }.map(\.style) == rewording)
        }
        #expect(Set(StyleChoice.all.map(\.value)).count == StyleChoice.all.count, "no two rows share a value")
    }

    @Test(arguments: StyleChoice.all)
    func eachValueRoundTripsThroughBothSettings(_ choice: StyleChoice) throws {
        #expect(StyleChoice(value: choice.value) == choice)
        var config = SpeakerConfig()
        config.announceClaudeCode = true
        #expect(try SettingsActions.applyStyleChoice(choice.value, to: &config) == (choice != StyleChoice(config: SpeakerConfig())))
        #expect(config.effectiveAnnouncementStyle == choice.style)
        if let model = choice.model { #expect(config.effectiveStyleModel == model) }
        #expect(StyleChoice(config: config) == choice)

        // What the file holds is still the two old keys, each either the
        // row's value or absent where absent already means it (As written,
        // Apple's model), so an older reader sees the same style and model.
        let data = try JSONEncoder().encode(config)
        let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        let savedStyle = json["announcement_style"] as? String ?? AnnouncementStyle.verbatim.rawValue
        #expect(savedStyle == choice.style.rawValue)
        if let model = choice.model {
            #expect((json["style_model"] as? String ?? StyleModel.apple.rawValue) == model.rawValue)
        }
        #expect(StyleChoice(config: try JSONDecoder().decode(SpeakerConfig.self, from: data)) == choice)
        #expect(json.keys.filter { $0.contains("style") }.sorted().allSatisfy {
            ["announcement_style", "custom_style_prompt", "style_model"].contains($0)
        }, "no new key in the settings file")
    }

    /// Settings saved before the combined picker show as their row.
    @Test func legacySettingsShowAsTheMatchingRow() throws {
        func shown(_ json: String) throws -> String {
            let base = #"{"enabled":true,"default_target":"","structure_id":"","targets":{}"#
            let config = try JSONDecoder().decode(SpeakerConfig.self, from: Data((base + json + "}").utf8))
            return StyleChoice(config: config).label
        }
        #expect(try shown("") == "As written", "nothing set reads as written")
        #expect(try shown(#","announcement_style":"listening""#) == "Written for listening — on this Mac",
                "no model saved: Apple's, as before")
        #expect(try shown(#","announcement_style":"listening","style_model":"gemini""#) == "Written for listening — Gemini")
        #expect(try shown(#","announcement_style":"listening","style_model":"omlx""#) == "Written for listening — oMLX")
        #expect(try shown(#","announcement_style":"briefing","style_model":"apple""#) == "Status update — on this Mac")
        #expect(try shown(#","announcement_style":"custom","style_model":"gemini""#) == "Custom — Gemini…")
        #expect(try shown(#","announcement_style":"verbatim","style_model":"gemini""#) == "As written",
                "As written uses no model, whatever is saved")
        #expect(try shown(#","announcement_style":"haiku","style_model":"claude""#) == "As written",
                "values this version does not know read as before")
    }

    @Test func asWrittenKeepsTheSavedModelForLater() throws {
        var config = SpeakerConfig()
        config.announcementStyle = .plain
        config.styleModel = .gemini
        #expect(try SettingsActions.applyStyleChoice("verbatim", to: &config))
        #expect(config.effectiveAnnouncementStyle == .verbatim)
        #expect(config.styleModel == .gemini, "As written leaves the model as it was")
    }

    @Test func pickingAppleWithNoModelSavedWritesNoModel() throws {
        var config = SpeakerConfig()
        #expect(try SettingsActions.applyStyleChoice("listening.apple", to: &config))
        #expect(config.announcementStyle == .listening)
        #expect(config.styleModel == nil, "Apple is already what an unset model means")
        #expect(try SettingsActions.applyStyleChoice("listening.apple", to: &config) == false, "the same row changes nothing")
    }

    @Test func aBareStyleKeepsTheModel() throws {
        var config = SpeakerConfig()
        config.styleModel = .gemini
        #expect(try SettingsActions.applyStyleChoice("briefing", to: &config))
        #expect(StyleChoice(config: config) == StyleChoice(style: .briefing, model: .gemini))
    }

    @Test(arguments: ["", "haiku", "listening.claude", "verbatim.gemini", "listening.gemini.extra", "Listening.apple"])
    func anUnknownValueIsRefusedAndChangesNothing(_ value: String) {
        var config = SpeakerConfig()
        config.announcementStyle = .casual
        let before = config
        #expect(throws: SettingsActions.Refusal.self) { try SettingsActions.applyStyleChoice(value, to: &config) }
        #expect(config == before)
    }

    /// Where a Gemini key cannot be typed (the menu bar), Gemini rows only
    /// once a key is saved; the row in use always, so the picker is never blank.
    @Test func withoutAKeyTheGeminiRowsAreLeftOutButTheCurrentOneStays() {
        let apple = StyleChoice(style: .listening, model: .apple)
        let noKey = StyleChoice.offered(hasGeminiKey: false, current: apple)
        #expect(noKey.map(\.label) == Array(Self.expectedLabels.prefix(11)))
        #expect(StyleChoice.offered(hasGeminiKey: true, current: apple) == StyleChoice.all)

        let gemini = StyleChoice(style: .plain, model: .gemini)
        let kept = StyleChoice.offered(hasGeminiKey: false, current: gemini)
        #expect(kept.map(\.label) == Array(Self.expectedLabels.prefix(11)) + ["Plain summary — Gemini"],
                "a Gemini row saved with no key stays, so the picker shows what is set")

        #expect(SettingsCatalog.styleChoices(hasGeminiKey: false, config: {
            var c = SpeakerConfig(); c.announcementStyle = .plain; c.styleModel = .gemini; return c
        }()).map(\.value) == kept.map(\.value))
        #expect(SettingsCatalog.styleChoices(hasGeminiKey: true).map(\.value) == StyleChoice.all.map(\.value))
    }

    /// The Gemini key field goes with a Gemini row, as it went with "Style
    /// with: Gemini"; never with As written or an on-this-Mac row.
    @Test(arguments: StyleChoice.all)
    func theGeminiKeyFieldShowsForGeminiRowsOnly(_ choice: StyleChoice) throws {
        var config = SpeakerConfig()
        config.announceClaudeCode = true
        config.effectiveSpeakLocal = true
        config.effectiveLocalEngine = .apple
        _ = try SettingsActions.applyStyleChoice(choice.value, to: &config)
        #expect(config.showsStyleGeminiKey == choice.needsGeminiKey,
                "the field follows the row's model, so a new model that needs the key gets it too")
        #expect(choice.needsGeminiKey == (choice.model?.needsGeminiKey ?? false))

        // Where the Gemini voice already shows the key, not twice.
        config.effectiveLocalEngine = .gemini
        #expect(!config.showsStyleGeminiKey)
    }

    @Test func onlyGeminiNeedsTheKey() {
        #expect(!StyleModel.apple.needsGeminiKey, "Apple's model runs on this Mac with no key")
        #expect(!StyleModel.omlx.needsGeminiKey, "oMLX runs locally with no Gemini key")
        #expect(StyleModel.gemini.needsGeminiKey)
        #expect(StyleChoice.all.filter(\.needsGeminiKey).map(\.value)
                == ["listening.gemini", "plain.gemini", "briefing.gemini", "casual.gemini", "custom.gemini"])
        #expect(!StyleChoice(style: .verbatim, model: nil).needsGeminiKey)
    }

    /// The caption under the picker names the rows as the picker does, and
    /// is one text for the app and the extension.
    @Test func theCaptionNamesTheRowsAsThePickerDoes() {
        #expect(SettingsCatalog.styleModelHelp.contains("On this Mac rows use Apple's model"))
        #expect(SettingsCatalog.styleModelHelp.contains("oMLX rows use a local OpenAI-compatible oMLX server"))
        #expect(SettingsCatalog.styleModelHelp.contains("Gemini rows send the reply to Google"))
        #expect(SettingsCatalog.styleModelHelp.contains("Apple's model is tried next, then the reply as written"))
    }

    /// The app's pickers save through the config manager: one pick, both
    /// keys on disk, in a scratch file (never the real settings).
    @Test @MainActor func theConfigManagerSavesBothSettingsFromOnePick() throws {
        let files = MemoryFiles()
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("vitruvian-speaker-style-\(UUID().uuidString)")
        let url = scratch.appendingPathComponent("speaker_broadcast.json")
        let manager = ConfigManager(configPath: url, historyPath: scratch.appendingPathComponent("history.json"),
                                    secrets: SecretStore(fileURL: scratch.appendingPathComponent("secrets.json")),
                                    fileSystem: files)
        #expect(manager.applyStyleChoice("listening.gemini"))
        guard case .loaded(let saved) = SpeakerConfigFile(url: url, fileSystem: files).read() else {
            Issue.record("nothing saved")
            return
        }
        #expect(saved.announcementStyle == .listening)
        #expect(saved.styleModel == .gemini)
        #expect(manager.applyStyleChoice("listening.gemini") == false, "the same row writes nothing")
        #expect(manager.applyStyleChoice("haiku.gemini") == false, "an unknown row writes nothing")
        #expect(StyleChoice(config: manager.config).label == "Written for listening — Gemini")
    }

    /// A blank key is no key, for the menu bar's Gemini rows.
    @Test @MainActor func theConfigManagerSaysWhetherAGeminiKeyIsSaved() throws {
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("vitruvian-speaker-style-key-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: scratch) }
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
        let secrets = SecretStore(fileURL: scratch.appendingPathComponent("secrets.json"))
        let manager = ConfigManager(configPath: scratch.appendingPathComponent("speaker_broadcast.json"),
                                    historyPath: scratch.appendingPathComponent("history.json"),
                                    secrets: secrets, fileSystem: MemoryFiles())
        #expect(!manager.hasGeminiKey)
        try secrets.save(Secrets(geminiApiKey: "   "))
        manager.checkConnection()
        #expect(!manager.hasGeminiKey, "blank counts as none")

        // Saved elsewhere: kept as last read until the next check, so a
        // view never reads the file as it draws.
        try secrets.save(Secrets(geminiApiKey: "test-gemini-key")) // gitleaks:allow
        #expect(!manager.hasGeminiKey)
        manager.checkConnection()
        #expect(manager.hasGeminiKey)

        // Saved here: at once, trimmed; blank clears it.
        try manager.saveGeminiKey("")
        #expect(!manager.hasGeminiKey)
        #expect(secrets.load().geminiApiKey == nil)
        try manager.saveGeminiKey("  test-gemini-key  ") // gitleaks:allow
        #expect(manager.hasGeminiKey)
        #expect(secrets.load().geminiApiKey == "test-gemini-key")
    }

    /// A pick the file will not take leaves the settings in memory as they were.
    @Test @MainActor func aPickThatCannotBeSavedChangesNothing() throws {
        final class FailingWrites: ConfigFileSystem, @unchecked Sendable {
            struct Refused: Error {}
            func read(_ url: URL) throws -> Data? { nil }
            func write(_ data: Data, to url: URL) throws { throw Refused() }
        }
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("vitruvian-speaker-style-fail-\(UUID().uuidString)")
        let manager = ConfigManager(configPath: scratch.appendingPathComponent("speaker_broadcast.json"),
                                    historyPath: scratch.appendingPathComponent("history.json"),
                                    secrets: SecretStore(fileURL: scratch.appendingPathComponent("secrets.json")),
                                    fileSystem: FailingWrites())
        let before = manager.config
        #expect(manager.applyStyleChoice("casual.gemini") == false)
        #expect(manager.config == before)
        #expect(StyleChoice(config: manager.config).label == "As written")
    }

    @Test func theCatalogKeepsBothSettingsForThePhone() {
        // The phone and the Mac helper still read and write the two keys
        // through `--state`/`--apply`; the combined list is the Mac's way of
        // drawing them.
        let catalog = SettingsCatalog(config: SpeakerConfig())
        #expect(catalog.entry(forKey: "announcement_style") != nil)
        #expect(catalog.entry(forKey: "style_model") != nil)
    }
}
