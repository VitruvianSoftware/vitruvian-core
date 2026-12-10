// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation
import MacTestSupport
import XCTest

@testable import VitruvianCourierCore

/// Settings ▸ General ▸ Language: System or a language the app is written in, kept for this app alone, taking effect
/// when the app starts again.
@MainActor
final class LanguagePreferenceTests: XCTestCase {
    private final class FakeRelauncher: AppRelaunching {
        var scheduled: [(appURL: URL, pid: Int32)] = []
        var failure: Error?
        var order: [String] = []

        func scheduleRelaunch(appURL: URL, afterExitOf pid: Int32) throws {
            order.append("schedule")
            if let failure { throw failure }
            scheduled.append((appURL, pid))
        }
    }

    private let appURL = URL(fileURLWithPath: "/Applications/Vitruvian Courier.app")

    private func suite() -> (defaults: UserDefaults, name: String, remove: () -> Void) {
        let name = "test.courier.language.\(UUID().uuidString)"
        let defaults = ScratchDefaults.suite(named: name)!
        return (defaults, name, { defaults.removePersistentDomain(forName: name) })
    }

    private func make(
        _ defaults: UserDefaults, _ domain: String, available: [String] = ["en", "fr", "de"], launch: String = "system",
        relauncher: FakeRelauncher = FakeRelauncher(), quit: @escaping () -> Void = {}
    ) -> LanguagePreference {
        LanguagePreference(defaults: defaults, domain: domain, available: available, launchSelection: launch,
                           relauncher: relauncher, appURL: appURL, processID: 4242, quit: quit)
    }

    func testTheAppsOwnLanguagesAreTheChoicesByTheirOwnNames() {
        let (defaults, domain, remove) = suite()
        defer { remove() }
        let prefs = make(defaults, domain)
        XCTAssertEqual(prefs.choices.map(\.id), ["de", "en", "fr"], "by name")
        XCTAssertEqual(prefs.choices.first { $0.id == "fr" }?.name, "Français")
        XCTAssertEqual(prefs.choices.first { $0.id == "en" }?.name, "English")
        XCTAssertEqual(LanguageSetting.availableLanguages(in: Bundle(for: LanguagePreferenceTests.self)).contains("Base"), false)
    }

    /// The picker is the bundle's localizations, so a language added to the app shows up with no change here.
    func testThePickerListsTheBundlesLocalizations() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("courier-lang-\(UUID().uuidString).bundle")
        defer { try? FileManager.default.removeItem(at: root) }
        let fm = FileManager.default
        for lproj in ["Base.lproj", "en.lproj", "fr.lproj", "de.lproj"] {
            try fm.createDirectory(at: root.appendingPathComponent("Contents/Resources/\(lproj)"), withIntermediateDirectories: true)
            try Data().write(to: root.appendingPathComponent("Contents/Resources/\(lproj)/Localizable.strings"))
        }
        let info: [String: Any] = ["CFBundleIdentifier": "test.courier.langs", "CFBundleDevelopmentRegion": "en"]
        try (info as NSDictionary).write(to: root.appendingPathComponent("Contents/Info.plist"))
        let bundle = try XCTUnwrap(Bundle(url: root))
        let available = LanguageSetting.availableLanguages(in: bundle)
        XCTAssertEqual(Set(available), ["en", "fr", "de"], "Base is not a language")
        let (defaults, domain, remove) = suite()
        defer { remove() }
        let prefs = make(defaults, domain, available: available)
        XCTAssertEqual(prefs.choices.map(\.id), ["de", "en", "fr"], "sorted by name, each in its own language")
        XCTAssertEqual(prefs.choices.map(\.name), ["Deutsch", "English", "Français"])
    }

    func testSystemIsChosenUntilTheAppIsToldAnother() {
        let (defaults, domain, remove) = suite()
        defer { remove() }
        XCTAssertEqual(make(defaults, domain).selection, LanguagePreference.systemID)
        XCTAssertFalse(make(defaults, domain).needsRestart)
        // A Mac's own language list (the global domain) is not this app's choice: only what is kept for the app.
        XCTAssertEqual(LanguageSetting.stored(in: .standard, domain: "com.example.no-such-app", available: ["en"]), "system")
    }

    func testAChoiceIsAppScopedAndKeptForTheNextStart() {
        let (defaults, domain, remove) = suite()
        defer { remove() }
        let prefs = make(defaults, domain)
        prefs.selection = "fr"
        XCTAssertEqual(defaults.persistentDomain(forName: domain)?["AppleLanguages"] as? [String], ["fr"])
        XCTAssertEqual(make(defaults, domain).selection, "fr", "the next start reads it back")
        prefs.selection = LanguagePreference.systemID
        XCTAssertNil(defaults.persistentDomain(forName: domain)?["AppleLanguages"], "System takes the entry away")
        XCTAssertEqual(make(defaults, domain).selection, "system")
    }

    func testAChangeAsksForARestartAndChangingBackTakesItBack() {
        let (defaults, domain, remove) = suite()
        defer { remove() }
        let prefs = make(defaults, domain, launch: "system")
        XCTAssertFalse(prefs.needsRestart)
        prefs.selection = "de"
        XCTAssertTrue(prefs.needsRestart, "the app still shows the language it started in")
        prefs.selection = "system"
        XCTAssertFalse(prefs.needsRestart)

        let started = make(defaults, domain, launch: "fr")
        XCTAssertTrue(started.needsRestart, "it started in French and System is chosen")
        started.selection = "fr"
        XCTAssertFalse(started.needsRestart)
    }

    func testStoredLanguagesAreMatchedToWhatTheAppHas() {
        XCTAssertEqual(LanguageSetting.match("fr-CA", in: ["en", "fr"]), "fr")
        XCTAssertEqual(LanguageSetting.match("FR", in: ["en", "fr"]), "fr")
        XCTAssertEqual(LanguageSetting.match("pt_BR", in: ["en", "pt-BR"]), "pt-BR")
        XCTAssertNil(LanguageSetting.match("ja", in: ["en", "fr"]))
        let (defaults, domain, remove) = suite()
        defer { remove() }
        defaults.set(["ja"], forKey: "AppleLanguages")
        XCTAssertEqual(make(defaults, domain).selection, "system", "a language the app is not written in is System")
    }

    func testRestartSchedulesTheNewCopyBeforeQuitting() {
        let (defaults, domain, remove) = suite()
        defer { remove() }
        let relauncher = FakeRelauncher()
        var quit = 0
        let prefs = make(defaults, domain, relauncher: relauncher, quit: { quit += 1; relauncher.order.append("quit") })
        prefs.selection = "fr"
        prefs.restart()
        XCTAssertEqual(relauncher.order, ["schedule", "quit"])
        XCTAssertEqual(relauncher.scheduled.first?.appURL, appURL)
        XCTAssertEqual(relauncher.scheduled.first?.pid, 4242)
        XCTAssertEqual(quit, 1)
        XCTAssertNil(prefs.restartProblem)
    }

    func testARestartThatCannotBeScheduledKeepsTheAppRunning() {
        let (defaults, domain, remove) = suite()
        defer { remove() }
        let relauncher = FakeRelauncher()
        relauncher.failure = NSError(domain: NSPOSIXErrorDomain, code: 1)
        var quit = 0
        let prefs = make(defaults, domain, relauncher: relauncher, quit: { quit += 1 })
        prefs.selection = "fr"
        prefs.restart()
        XCTAssertEqual(quit, 0, "never quit with nothing to start it again")
        XCTAssertNotNil(prefs.restartProblem)
        prefs.selection = "de"
        XCTAssertNil(prefs.restartProblem, "a new choice clears it")
    }

    func testTheRelaunchScriptTakesItsArgumentsApartFromItsText() {
        let script = SystemAppRelauncher.script
        XCTAssertTrue(script.contains("kill -0 \"$1\""))
        XCTAssertTrue(script.contains("open -n \"$2\""))
        XCTAssertFalse(script.contains("Courier"), "the path is an argument, never in the script")
    }
}
