// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import Combine
import Foundation

/// Settings ▸ General ▸ Language: which language Vitruvian Courier shows itself in. "System" follows this Mac's
/// language list; any other choice is one of the languages the app is written in, kept for this app alone (the
/// `AppleLanguages` entry of the app's own preferences, which macOS reads when the app starts). So a change shows
/// once the app has started again, and the pane offers a restart.
public enum LanguageSetting {
    /// The preference macOS reads the app's languages from.
    public static let appleLanguagesKey = "AppleLanguages"

    /// The choice that follows this Mac.
    public static let systemID = "system"

    /// The languages the app is written in: its bundle's localizations, as the language codes they are in
    /// (`en`), sorted by the order they appear in the bundle.
    public static func availableLanguages(in bundle: Bundle = .main) -> [String] {
        var seen: Set<String> = []
        return bundle.localizations.filter { $0 != "Base" && seen.insert($0).inserted }
    }

    /// A language's name in that language ("English", "Français"): how a person looking for theirs finds it.
    public static func nativeName(of code: String) -> String {
        let locale = Locale(identifier: code)
        let name = locale.localizedString(forIdentifier: code) ?? code
        return name.prefix(1).uppercased(with: locale) + name.dropFirst()
    }

    /// What is chosen for this app in `defaults`' `domain` (the app's bundle identifier): the language code, or
    /// `systemID` when there is no entry of the app's own, or its first language is not one the app is written in
    /// (a Mac's own list is not read: only what this app was told).
    public static func stored(in defaults: UserDefaults, domain: String?, available: [String]) -> String {
        guard let domain, let languages = defaults.persistentDomain(forName: domain)?[appleLanguagesKey] as? [String],
              let first = languages.first else { return systemID }
        return match(first, in: available) ?? systemID
    }

    /// Keeps `selection` for this app: the language alone, or nothing at all for System, so the Mac's list rules again.
    public static func store(_ selection: String, in defaults: UserDefaults) {
        if selection == systemID {
            defaults.removeObject(forKey: appleLanguagesKey)
        } else {
            defaults.set([selection], forKey: appleLanguagesKey)
        }
    }

    /// The available language a stored one stands for: `fr-CA` is `fr`, and case does not matter.
    static func match(_ language: String, in available: [String]) -> String? {
        let lowered = language.lowercased().replacingOccurrences(of: "_", with: "-")
        if let exact = available.first(where: { $0.lowercased().replacingOccurrences(of: "_", with: "-") == lowered }) {
            return exact
        }
        let base = lowered.split(whereSeparator: { $0 == "-" || $0 == "_" }).first.map(String.init) ?? lowered
        return available.first { $0.lowercased() == base }
    }
}

/// What starts the app again: it waits for this one to quit, then opens a new copy. The script outlives the app (its
/// own session, as the updater's installer is), because the app is quitting while it works.
public protocol AppRelaunching {
    /// Starts the helper that opens `appURL` once the process `pid` has quit.
    func scheduleRelaunch(appURL: URL, afterExitOf pid: Int32) throws
}

/// The relaunch the app uses: `/bin/sh` waiting for the quit, then `/usr/bin/open -n`.
public struct SystemAppRelauncher: AppRelaunching {
    public init() {}

    /// The helper's script. The process and the app are its arguments (`$1`, `$2`), never part of its text. It
    /// waits at most 20 seconds for the quit.
    public static let script = """
    n=0
    while kill -0 "$1" 2>/dev/null && [ "$n" -lt 100 ]; do sleep 0.2; n=$((n+1)); done
    exec /usr/bin/open -n "$2"
    """

    public func scheduleRelaunch(appURL: URL, afterExitOf pid: Int32) throws {
        var attributes: posix_spawnattr_t?
        posix_spawnattr_init(&attributes)
        defer { posix_spawnattr_destroy(&attributes) }
        posix_spawnattr_setflags(&attributes, Int16(POSIX_SPAWN_SETSID | POSIX_SPAWN_CLOEXEC_DEFAULT))

        var fileActions: posix_spawn_file_actions_t?
        posix_spawn_file_actions_init(&fileActions)
        defer { posix_spawn_file_actions_destroy(&fileActions) }
        posix_spawn_file_actions_addopen(&fileActions, 0, "/dev/null", O_RDONLY, 0)
        posix_spawn_file_actions_addopen(&fileActions, 1, "/dev/null", O_WRONLY, 0)
        posix_spawn_file_actions_addopen(&fileActions, 2, "/dev/null", O_WRONLY, 0)

        let executable = "/bin/sh"
        let arguments = [executable, "-c", Self.script, "vitruvian-courier-relaunch", String(pid), appURL.path]
        let argv: [UnsafeMutablePointer<CChar>?] = arguments.map { strdup($0) } + [nil]
        defer { for argument in argv { free(argument) } }

        var child: pid_t = 0
        let status = posix_spawn(&child, executable, &fileActions, &attributes, argv, environ)
        guard status == 0 else {
            throw NSError(domain: NSPOSIXErrorDomain, code: Int(status),
                          userInfo: [NSLocalizedDescriptionKey: String(cString: strerror(status))])
        }
    }
}

/// The Language row of Settings ▸ General.
@MainActor
public final class LanguagePreference: ObservableObject {
    public static let systemID = LanguageSetting.systemID

    /// A language in the picker.
    public struct Choice: Identifiable, Equatable, Sendable {
        /// The language code, as `AppleLanguages` keeps it.
        public let id: String
        /// Its name in itself.
        public let name: String
    }

    /// What was chosen when this run of the app started: what the app is showing now. Read the first time anything
    /// asks (the app asks as it starts), so it is the state before any change made while it runs.
    public static let launchSelection: String = LanguageSetting.stored(
        in: .standard, domain: Bundle.main.bundleIdentifier, available: LanguageSetting.availableLanguages()
    )

    /// The languages to pick from besides System, by name.
    public let choices: [Choice]

    /// What is chosen: `systemID` or a language code. Setting it keeps it for the app's next start.
    @Published public var selection: String {
        didSet {
            guard !isInitializing, selection != oldValue else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                selection = oldValue
                isInitializing = false
                return
            }
            LanguageSetting.store(selection, in: defaults)
            restartProblem = nil
        }
    }

    /// Why the app could not be restarted, when that failed.
    @Published public private(set) var restartProblem: String?

    /// Whether the app is showing a language other than the one chosen: it shows "Restart Vitruvian Courier to
    /// change the language" and a Restart button.
    public var needsRestart: Bool { selection != runningSelection }

    private let defaults: UserDefaults
    private let runningSelection: String
    private let relauncher: any AppRelaunching
    private let appURL: URL
    private let processID: Int32
    private let quit: () -> Void
    private var isInitializing = true

    public init(
        defaults: UserDefaults = .standard,
        domain: String? = Bundle.main.bundleIdentifier,
        available: [String] = LanguageSetting.availableLanguages(),
        launchSelection: String? = nil,
        relauncher: any AppRelaunching = SystemAppRelauncher(),
        appURL: URL = Bundle.main.bundleURL,
        processID: Int32 = ProcessInfo.processInfo.processIdentifier,
        quit: @escaping () -> Void = LanguagePreference.quitApplication
    ) {
        self.defaults = defaults
        self.relauncher = relauncher
        self.appURL = appURL
        self.processID = processID
        self.quit = quit
        self.runningSelection = launchSelection ?? Self.launchSelection
        self.choices = available.map { Choice(id: $0, name: LanguageSetting.nativeName(of: $0)) }
            .sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
        self.selection = LanguageSetting.stored(in: defaults, domain: domain, available: available)
        isInitializing = false
    }

    /// Quits and starts the app again, so it shows the chosen language. When the new copy cannot be scheduled, the app
    /// keeps running and says so.
    public func restart() {
        do {
            try relauncher.scheduleRelaunch(appURL: appURL, afterExitOf: processID)
        } catch {
            restartProblem = String(localized: "Vitruvian Courier could not restart itself. Quit it and open it again.")
            return
        }
        quit()
    }

    /// Asks the app to quit on the main run loop, outside any `@MainActor` task: `terminate(_:)` can spin a nested
    /// modal loop while the engine stops, which must not happen with the main-actor executor on the stack.
    public static func quitApplication() {
        RunLoop.main.perform(inModes: [.default, .modalPanel, .eventTracking]) {
            NSApp.terminate(nil)
        }
    }
}
