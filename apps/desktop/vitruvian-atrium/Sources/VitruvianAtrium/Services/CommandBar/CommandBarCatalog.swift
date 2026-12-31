// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import VitruvianAtriumCore
import VitruvianAtriumDesign

/// One row the command bar can offer: something to find, read and run.
package struct CommandBarEntry: Identifiable {
    package enum Icon {
        case symbol(String)
        case appIcon(path: String)
        case clipboardImage(name: String)
        case filePath(String)
        case color(ColorValue)
    }

    /// Setup, permission or status information the action needs to show.
    package enum Trouble {
        /// The feature is installed but its switch is off; Return opens the
        /// Settings page where it lives.
        case needsSetup(featureTitle: String, page: SettingsPage)
        /// A system permission is missing; Return runs anyway, which is what
        /// triggers the system prompt.
        case needsPermission
        /// The action is available, but its result needs the user's attention.
        case warning(String)
    }

    package let id: String
    /// What a name, a pin or a habit is filed under. It has to survive what
    /// the id cannot: an app moving folder or being reinstalled somewhere
    /// else keeps its bundle id, while its path changes and would silently
    /// throw the person's name for it away.
    package let stableKey: String
    package let title: String
    package var englishTitle: String?
    package let subtitle: String
    package var keywords: String
    package let icon: Icon
    package let shortcut: GlobalShortcut?
    /// A shortcut that belongs to someone else's menu, already written out.
    package let menuShortcut: String?
    /// A live state worth a small badge (keep awake on, mic muted).
    package let isActive: Bool
    package let trouble: Trouble?
    /// Present on commands that take a number ("brilho 40"); the bound range.
    package let numericRange: ClosedRange<Int>?
    /// True when the number is welcome but not required, so Return without one
    /// still does the obvious thing instead of asking.
    package let numericIsOptional: Bool
    /// The phrase the row shows before a destructive Return.
    package let confirmationPrompt: String?
    /// A fact this row answers, shown on the right in the accent color.
    package let answerValue: String?
    /// The calculator's row: pinned above everything and styled as a result.
    package let isAnswer: Bool
    /// The expression Tab puts back in the field for this answer.
    package let reusableExpression: String?
    /// Only durable identities may retain habits; window IDs and PIDs are reused.
    package let countsUsage: Bool
    /// The text the ranking reads instead of the title, for the rows whose
    /// title carries something that is not a word. An emoji row shows the
    /// glyph first, and a glyph at the front of a title blocks the prefix
    /// bonus that the name deserves: "fire" would find a browser before it
    /// found the flame the bar itself offers as its example.
    package let matchTitle: String?
    /// True for the few rows whose whole point is to leave the field standing:
    /// they put something INTO the bar instead of doing something with it.
    package let keepsBarOpen: Bool
    /// True for a row that reads whatever is typed after its own name, the way
    /// a saved search does. The ranking has to score it against everything
    /// typed, or the words of the argument drop it from the list at the exact
    /// moment it was about to run. A row that does nothing with those words
    /// goes on answering to its name alone.
    package let takesArgument: Bool
    /// Where this row lives on the disk, for the rows that are a real file:
    /// an app, one of the Mac's own folders, a place the person saved. The
    /// rows the bar makes up have no such place, and saying so here is what
    /// keeps ⌘Return and the actions list from ever disagreeing about it.
    package let revealPath: String?
    /// Selection must succeed before the bar replaces search with a review.
    package let uninstallAppURL: URL?
    /// The bar runs its rows from its own keys and clicks, on the main actor.
    package let run: @MainActor (Int?) -> Void

    /// Whether this row can be shown where it lives. One rule, read by the
    /// combination and by the actions list alike.
    package var canRevealInFinder: Bool { revealPath != nil }

    /// Whether running this row asks the person something first. A row that
    /// would confirm, or wait for a number, or send them to a Settings page
    /// must do the same from a global shortcut as it does from the bar.
    package var needsPrompt: Bool {
        if confirmationPrompt != nil { return true }
        if numericRange != nil, !numericIsOptional { return true }
        if case .needsSetup = trouble { return true }
        if uninstallAppURL != nil { return true }
        return false
    }

    /// The same row with a different caption, for the browse list: under a
    /// heading that already says "Tools", every row repeating "Tools" is noise.
    package func withSubtitle(_ subtitle: String) -> CommandBarEntry {
        CommandBarEntry(id: id, stableKey: stableKey, title: title, englishTitle: englishTitle, subtitle: subtitle,
                        keywords: keywords, icon: icon, shortcut: shortcut,
                        menuShortcut: menuShortcut, isActive: isActive, trouble: trouble,
                        numericRange: numericRange, numericIsOptional: numericIsOptional,
                        confirmationPrompt: confirmationPrompt, answerValue: answerValue,
                        isAnswer: isAnswer, reusableExpression: reusableExpression, countsUsage: countsUsage,
                        matchTitle: matchTitle, keepsBarOpen: keepsBarOpen,
                        takesArgument: takesArgument, revealPath: revealPath,
                        uninstallAppURL: uninstallAppURL, run: run)
    }

    /// System answers require a name, not a short prefix or a broad keyword.
    /// The English name follows the same gate as the displayed local name.
    package func matchesAnswerName(_ firstToken: String) -> Bool {
        guard firstToken.count >= 3 else { return false }
        return CommandBarSearch.normalized(title).hasPrefix(firstToken)
            || (englishTitle.map { CommandBarSearch.normalized($0).hasPrefix(firstToken) } ?? false)
    }

    package var isColor: Bool {
        if case .color = icon { return true }
        return false
    }

    /// Glyph rows get a tinted plate behind the icon; real app, file and
    /// image icons are drawn on their own.
    package var usesPlateIcon: Bool {
        if case .symbol = icon { return true }
        if case .clipboardImage = icon { return false }
        return false
    }

    package init(id: String,
         stableKey: String? = nil,
         title: String,
         englishTitle: String? = nil,
         subtitle: String,
         keywords: String = "",
         icon: Icon,
         shortcut: GlobalShortcut? = nil,
         menuShortcut: String? = nil,
         isActive: Bool = false,
         trouble: Trouble? = nil,
         numericRange: ClosedRange<Int>? = nil,
         numericIsOptional: Bool = false,
         confirmationPrompt: String? = nil,
         answerValue: String? = nil,
         isAnswer: Bool = false,
         reusableExpression: String? = nil,
         countsUsage: Bool = true,
         matchTitle: String? = nil,
         keepsBarOpen: Bool = false,
         takesArgument: Bool = false,
         revealPath: String? = nil,
         uninstallAppURL: URL? = nil,
         run: @escaping @MainActor (Int?) -> Void) {
        self.id = id
        self.stableKey = stableKey ?? id
        self.title = title
        self.englishTitle = englishTitle
        self.subtitle = subtitle
        self.keywords = keywords
        self.icon = icon
        self.shortcut = shortcut
        self.menuShortcut = menuShortcut
        self.isActive = isActive
        self.trouble = trouble
        self.numericRange = numericRange
        self.numericIsOptional = numericIsOptional
        self.confirmationPrompt = confirmationPrompt
        self.answerValue = answerValue
        self.isAnswer = isAnswer
        self.reusableExpression = reusableExpression
        self.countsUsage = countsUsage
        self.matchTitle = matchTitle
        self.keepsBarOpen = keepsBarOpen
        self.takesArgument = takesArgument
        self.revealPath = revealPath
        self.uninstallAppURL = uninstallAppURL
        self.run = run
    }
}

/// Builds everything the bar can offer right now: the app's own actions,
/// the Settings pages, the saved snippets and the installed apps. Rebuilt on
/// every open, so availability, live states and shortcuts are always current;
/// nothing here observes anything while the bar is closed.
package enum CommandBarCatalog {
    /// Ids worth discovering before any habit forms; suggestion fill-ins.
    package static let curatedSuggestionIDs = [
        "action.screenshot", "action.scrollingScreenshot", "action.keepAwake", "action.screenOCR",
        "action.clipboardWindow", "action.colorPicker", "action.darkMode",
        "action.snippetLibrary",
    ]

    /// The bar builds this on the main actor, so the rows can read live states.
    @MainActor
    package static func build(automationDenied: Bool) -> [CommandBarEntry] {
        let s = L10n.shared.s
        let language = L10n.shared.language
        let bar = FeatureStrings.commandBar(language)
        var entries = builtInEntries(s, language: language, bar: bar,
                                     automationDenied: automationDenied)
        if language != .enUS {
            let english = builtInEntries(.enUS, language: .enUS,
                                         bar: FeatureStrings.commandBar(.enUS),
                                         automationDenied: automationDenied)
            entries = includingEnglishNames(entries, english: english)
        }
        entries.append(contentsOf: snippetEntries(bar))
        entries.append(contentsOf: linkEntries(
            CommandBarLinks.decode(UserDefaults.standard[Preferences.commandBarLinks]),
            bar: bar))
        return entries
    }

    package static func micMuteEntry(strings s: Strings,
                                     subtitle: String,
                                     shortcut: GlobalShortcut?,
                                     isMuted: Bool,
                                     controlSymbol: String,
                                     warningMessage: String?,
                                     run: @escaping @MainActor (Int?) -> Void) -> CommandBarEntry {
        CommandBarEntry(
            id: "action.micMute",
            title: isMuted ? s.micUnmuteName : s.micMuteName,
            subtitle: subtitle,
            icon: .symbol(controlSymbol),
            shortcut: shortcut,
            isActive: isMuted,
            trouble: warningMessage.map { .warning($0) },
            run: run)
    }

    // MARK: - Registry commands

    /// A row for each registry command that asked for the bar and can run
    /// now. The bar records a use before it runs a row, so a command that
    /// cannot run gets no row. The app's own commands do not ask: their rows
    /// are the hand-built ones above, with their arguments, confirmations and
    /// live states.
    ///
    /// The rows are made when the bar opens, and a command can stop being
    /// runnable while it is open: its tool says so, stops, is switched off
    /// or is removed. Return on such a row runs nothing, and `refuse` says
    /// so with the alert sound, as a shortcut does for a command that cannot
    /// run. A pick is never silent.
    @MainActor
    package static func toolEntries(registry: ToolRegistry, language: AppLanguage,
                                    refuse: @escaping @MainActor () -> Void = { NSSound.beep() }) -> [CommandBarEntry] {
        registry.commands(on: .commandBar).filter { registry.canRun($0.id) }.map { command in
            let title = registry.title(for: command.id, language: language) ?? command.title
            return CommandBarEntry(
                id: "tool.\(command.id.rawValue)",
                title: title,
                subtitle: registry.name(for: command.id.tool, language: language) ?? "",
                keywords: title,
                icon: .symbol(command.symbol),
                run: { _ in
                    if !registry.run(command.id) { refuse() }
                })
        }
    }

    @MainActor
    private static func builtInEntries(_ s: Strings,
                                       language: AppLanguage,
                                       bar: CommandBarFeatureStrings,
                                       automationDenied: Bool) -> [CommandBarEntry] {
        var actions = actionEntries(s, language: language, bar: bar, automationDenied: automationDenied)
        let settings = settingsEntries(SettingsDirectory.searchItems(s, language: language),
                                      language: language, settingsTitle: s.settingsTitle, actions: &actions)
        return actions + toggleEntries(s, language: language, bar: bar)
            + toolEntries(registry: .shared, language: language)
            + systemAnswerEntries(s, bar: bar) + settings
    }

    /// Read both languages from the same definitions, including live action
    /// states, and keep one localized row with its original identity and rank.
    package static func includingEnglishNames(_ entries: [CommandBarEntry],
                                              english: [CommandBarEntry]) -> [CommandBarEntry] {
        let englishByID = Dictionary(english.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        return entries.map { entry in
            guard let name = englishByID[entry.id] else { return entry }
            var entry = entry
            entry.englishTitle = name.title
            entry.keywords = [entry.keywords, name.title, name.keywords].joined(separator: " ")
            return entry
        }
    }

    /// The human name of the area a feature lives in, the same words the hub
    /// uses, so a row and its heading never disagree.
    package static func groupTitle(_ group: FeatureGroup, hub: FeatureHubStrings) -> String {
        switch group {
        case .windowsDock: return hub.groupWindowsDock
        case .mouseKeyboard: return hub.groupMouseKeyboard
        case .clipboardFiles: return hub.groupClipboardFiles
        case .sound: return hub.groupSound
        case .energyDisplay: return hub.groupEnergyDisplay
        case .tools: return hub.groupTools
        case .dynamicIsland: return FeatureStrings.notch(L10n.shared.language).title
        case .monitor: return hub.groupMonitor
        }
    }

    /// Every feature that is a plain on-or-off preference becomes a row that
    /// flips it, generated from the catalog itself. This is what makes the bar
    /// enough on its own: the app has twenty switches that until now needed
    /// somebody to find the right page in Settings first, and a feature added
    /// tomorrow gets its row for free.
    @MainActor
    package static func toggleEntries(_ s: Strings,
                              language: AppLanguage,
                              bar: CommandBarFeatureStrings,
                              defaults: UserDefaults = .standard,
                              accessible: Bool = Permissions.shared.accessibility) -> [CommandBarEntry] {
        let hub = FeatureStrings.hub(language)
        func entry(for feature: AppFeature,
                   key: String,
                   name: String,
                   id: String) -> CommandBarEntry {
            let isOn = defaults.bool(forKey: key)
            let needsAccessibility = feature.permissions.contains(.accessibility)
                && !accessible
            return CommandBarEntry(
                id: id,
                title: String(format: isOn ? bar.turnOffFormat : bar.turnOnFormat, name),
                subtitle: groupTitle(feature.group, hub: hub),
                keywords: name,
                icon: .symbol(feature.symbolName),
                isActive: isOn,
                trouble: needsAccessibility ? .needsPermission : nil,
                run: { _ in
                    defaults.set(!isOn, forKey: key)
                    FeatureRuntime.shared.sync([feature])
                    QuickToolHUD.show(icon: feature.symbolName, message: name)
                })
        }

        return AppFeature.allCases.flatMap { feature -> [CommandBarEntry] in
            guard feature.isAvailable(in: defaults) else { return [] }
            if feature == .scrollInverter {
                return [
                    entry(for: feature,
                          key: DefaultsKey.scrollInverterEnabled,
                          name: s.invertVerticalScroll,
                          id: "toggle.scrollInverter.vertical"),
                    entry(for: feature,
                          key: DefaultsKey.scrollInverterHorizontalEnabled,
                          name: s.invertHorizontalScroll,
                          id: "toggle.scrollInverter.horizontal"),
                ]
            }
            if feature == .mouseButtonShortcuts {
                let buttons = FeatureStrings.mouseButtons(language)
                return [
                    entry(for: feature,
                          key: DefaultsKey.mouseButtonShortcutsEnabled,
                          name: feature.hubTitle(s, hub: hub, language: language),
                          id: "toggle.mouseButtonShortcuts"),
                    entry(for: feature,
                          key: DefaultsKey.mouseSpacesGestureEnabled,
                          name: buttons.spacesEnableLabel,
                          id: "toggle.mouseButtonShortcuts.spacesGesture"),
                ]
            }
            // Two keys means two different switches; which one a single row
            // would flip is a guess, and a guess here changes the person's Mac.
            guard feature.enabledKeys.count == 1,
                  let key = feature.enabledKeys.first else { return [] }
            let name = feature.hubTitle(s, hub: hub, language: language)
            return [entry(for: feature,
                          key: key,
                          name: name,
                          id: "toggle.\(feature.rawValue)")]
        }
    }

    // MARK: - App actions

    @MainActor
    private static func actionEntries(_ s: Strings,
                                      language: AppLanguage,
                                      bar: CommandBarFeatureStrings,
                                      automationDenied: Bool) -> [CommandBarEntry] {
        let hub = FeatureStrings.hub(language)
        var entries: [CommandBarEntry] = []

        /// Where the action lives. When the feature's name IS the row title
        /// ("Screenshot" under "Screenshot" reads silly), the group name
        /// stands in.
        func area(_ feature: AppFeature, under title: String = "") -> String {
            let hubTitle = feature.hubTitle(s, hub: hub, language: language)
            guard hubTitle == title else { return hubTitle }
            return groupTitle(feature.group, hub: hub)
        }
        /// A shortcut is only shown while it actually fires (its enables on),
        /// so the bar never teaches a dead combination.
        func roleShortcut(_ role: GlobalShortcutRole) -> GlobalShortcut? {
            guard role.isAvailable(using: { $0.isAvailable }),
                  role.requiredEnableKeys.allSatisfy({ UserDefaults.standard.bool(forKey: $0) })
            else { return nil }
            return role.assignedShortcut()
        }
        func accessibilityTrouble() -> CommandBarEntry.Trouble? {
            Permissions.shared.accessibility ? nil : .needsPermission
        }

        // Screen tools first: the beat lets the bar leave before capture.
        if AppFeature.screenshot.isAvailable {
            let screenshot = FeatureStrings.screenshot(language)
            let autoScroll = UserDefaults.standard[Preferences.screenshotScrollingAutoScroll]
            entries.append(CommandBarEntry(
                id: "action.screenshot",
                title: screenshot.pageTitle,
                subtitle: area(.screenshot, under: screenshot.pageTitle),
                icon: .symbol("camera.viewfinder"),
                shortcut: roleShortcut(.screenshot),
                trouble: Permissions.shared.screenRecording ? nil : .needsPermission,
                run: { _ in afterBeat { ScreenshotService.shared.capture() } }))
            entries.append(CommandBarEntry(
                id: "action.scrollingScreenshot",
                title: screenshot.scrollingCaptureTitle,
                subtitle: area(.screenshot, under: screenshot.pageTitle),
                icon: .symbol("rectangle.stack"),
                shortcut: roleShortcut(.screenshotScrolling),
                trouble: Permissions.shared.screenRecording && (!autoScroll || Permissions.shared.accessibility)
                    ? nil : .needsPermission,
                run: { _ in afterBeat { ScreenshotService.shared.captureScrolling() } }))
        }
        if AppFeature.screenRecorder.isAvailable {
            let recorder = FeatureStrings.recorder(language)
            let running = ScreenRecorderService.shared.isRecording
            entries.append(CommandBarEntry(
                id: "action.screenRecorder",
                title: running ? recorder.stopButton : recorder.pageTitle,
                subtitle: area(.screenRecorder, under: recorder.pageTitle),
                icon: .symbol(running ? "stop.circle" : "record.circle"),
                shortcut: roleShortcut(.screenRecorder),
                trouble: Permissions.shared.screenRecording ? nil : .needsPermission,
                run: { _ in afterBeat { ScreenRecorderService.shared.toggle() } }))
        }
        if AppFeature.screenshot.isAvailable || AppFeature.screenRecorder.isAvailable {
            let recent = FeatureStrings.recentCaptures(language)
            entries.append(CommandBarEntry(
                id: "action.recentCaptures",
                title: recent.title,
                subtitle: groupTitle(.tools, hub: hub),
                keywords: [recent.screenshot, recent.recording,
                           RecentCaptureStrings.enUS.title].joined(separator: " "),
                icon: .symbol("clock.arrow.circlepath"),
                run: { _ in afterBeat(0.1) {
                    RecentCaptureService.shared.showHistoryWindow()
                } }))
        }
        if AppFeature.screenOCR.isAvailable {
            entries.append(CommandBarEntry(
                id: "action.screenOCR",
                title: s.ocrName,
                subtitle: area(.screenOCR, under: s.ocrName),
                icon: .symbol("text.viewfinder"),
                shortcut: roleShortcut(.screenOCR),
                trouble: Permissions.shared.screenRecording ? nil : .needsPermission,
                run: { _ in afterBeat { ScreenTextService.shared.capture() } }))
        }
        if AppFeature.colorPicker.isAvailable {
            entries.append(CommandBarEntry(
                id: "action.colorPicker",
                title: s.colorPickerName,
                subtitle: area(.colorPicker, under: s.colorPickerName),
                icon: .symbol("eyedropper"),
                shortcut: roleShortcut(.colorPicker),
                run: { _ in afterBeat { ColorSamplerService.shared.pick() } }))
        }
        if AppFeature.clipboardHistory.isAvailable {
            let clipboard = FeatureStrings.clipboard(language)
            let keepsHistory = UserDefaults.standard[Preferences.clipboardHistoryEnabled]
            let canUseHistory = CommandBarClipboardAccess.canUseHistory(
                captureEnabled: keepsHistory,
                hasSavedItems: !ClipboardHistoryService.shared.entries.isEmpty)
            entries.append(CommandBarEntry(
                id: "action.clipboardWindow",
                title: clipboard.title,
                subtitle: area(.clipboardHistory, under: clipboard.title),
                icon: .symbol("doc.on.clipboard"),
                shortcut: keepsHistory ? roleShortcut(.clipboard) : nil,
                trouble: canUseHistory ? nil
                    : .needsSetup(featureTitle: clipboard.title, page: .clipboard),
                run: { _ in afterBeat(0.1) { ClipboardHistoryService.shared.showHistoryWindow() } }))
            // Counted when the bar lists it: a copy made before confirming is kept.
            entries.append(clipboardClearEntry(
                clipboard, subtitle: area(.clipboardHistory),
                trouble: canUseHistory ? nil : .needsSetup(featureTitle: clipboard.title, page: .clipboard),
                recentIDs: ClipboardHistoryService.shared.recentEntriesSnapshot,
                clear: { ClipboardHistoryService.shared.clearRecent($0) }))
        }
        if AppFeature.textSnippets.isAvailable {
            entries.append(CommandBarEntry(
                id: "action.snippetLibrary",
                title: FeatureStrings.snippets(language).libraryTitle,
                subtitle: area(.textSnippets),
                icon: .symbol("text.append"),
                shortcut: roleShortcut(.snippetLibrary),
                run: { _ in afterBeat { SnippetLibraryService.shared.show() } }))
        }
        if AppFeature.scratchpad.isAvailable {
            entries.append(CommandBarEntry(
                id: "action.scratchpad",
                title: FeatureStrings.scratchpad(language).pageTitle,
                subtitle: area(.scratchpad, under: FeatureStrings.scratchpad(language).pageTitle),
                icon: .symbol("note.text"),
                shortcut: roleShortcut(.scratchpad),
                run: { _ in afterBeat { ScratchpadService.shared.show() } }))
        }
        if AppFeature.cameraPreview.isAvailable {
            entries.append(CommandBarEntry(
                id: "action.cameraPreview",
                title: FeatureStrings.cameraPreview(language).pageTitle,
                subtitle: area(.cameraPreview, under: FeatureStrings.cameraPreview(language).pageTitle),
                icon: .symbol("web.camera"),
                shortcut: roleShortcut(.cameraPreview),
                trouble: Permissions.shared.camera == .granted ? nil : .needsPermission,
                run: { _ in afterBeat { CameraPreviewService.shared.show() } }))
        }
        if AppFeature.shelf.isAvailable {
            let enabled = UserDefaults.standard[Preferences.shelfEnabled]
            entries.append(CommandBarEntry(
                id: "action.shelf",
                title: s.shelfName,
                subtitle: area(.shelf, under: s.shelfName),
                icon: .symbol("tray.full"),
                shortcut: enabled ? roleShortcut(.shelf) : nil,
                trouble: enabled ? nil : .needsSetup(featureTitle: s.shelfName, page: .shelf),
                run: { _ in afterBeat { ShelfService.shared.summon() } }))
        }
        if AppFeature.pastePlain.isAvailable {
            entries.append(CommandBarEntry(
                id: "action.pastePlain",
                title: s.pastePlainName,
                subtitle: area(.pastePlain, under: s.pastePlainName),
                icon: .symbol("doc.plaintext"),
                shortcut: roleShortcut(.pastePlain),
                trouble: accessibilityTrouble(),
                // Paste as plain text is a tool: its command runs through the registry.
                run: { _ in afterBeat { ToolRegistry.shared.run(PastePlainService.paste) } }))
        }
        if AppFeature.cleaningMode.isAvailable {
            entries.append(CommandBarEntry(
                id: "action.cleaningMode",
                title: s.cleaningMenuItem,
                subtitle: area(.cleaningMode, under: s.cleaningMenuItem),
                icon: .symbol("keyboard"),
                trouble: accessibilityTrouble(),
                run: { _ in afterBeat(0.1) { CleaningModeManager.shared.activate() } }))
        }

        if AppFeature.keepAwake.isAvailable {
            entries += keepAwakeEntries(s, bar: bar, subtitle: area(.keepAwake),
                                        shortcut: roleShortcut(.keepAwake),
                                        isActive: KeepAwakeManager.shared.isActive,
                                        toggle: { KeepAwakeManager.shared.toggle() },
                                        activate: { KeepAwakeManager.shared.activate(minutes: $0) })
        }

        if AppFeature.micMute.isAvailable {
            let micMute = MicMuteService.shared
            entries.append(micMuteEntry(
                strings: s,
                subtitle: area(.micMute),
                shortcut: roleShortcut(.micMute),
                isMuted: micMute.isMuted,
                controlSymbol: micMute.controlSymbol,
                warningMessage: micMute.warning?.message,
                run: { _ in MicMuteService.shared.toggle() }))
        }

        if AppFeature.brightness.isAvailable {
            let enabled = UserDefaults.standard[Preferences.brightnessControlEnabled]
            entries.append(CommandBarEntry(
                id: "action.brightness",
                title: bar.brightnessTitle,
                subtitle: enabled
                    ? String(format: bar.argumentRangeFormat, 0, 100)
                    : area(.brightness),
                // The Displays page name and the everyday word for the screen
                // both find this row, so "screen 40" still sets brightness.
                keywords: FeatureStrings.brightness(language).pageTitle + " " + bar.brightnessKeywords,
                icon: .symbol("sun.max"),
                trouble: enabled ? nil
                    : .needsSetup(featureTitle: FeatureStrings.brightness(language).pageTitle,
                                  page: .energy),
                numericRange: enabled ? 0...100 : nil,
                run: { value in
                    guard let value else { return }
                    applyBrightness(percent: value)
                }))
        }

        if AppFeature.mixer.isAvailable {
            entries.append(CommandBarEntry(
            id: "action.volume",
            title: bar.volumeTitle,
            subtitle: String(format: bar.argumentRangeFormat, 0, 100),
            icon: .symbol("speaker.wave.2"),
            numericRange: 0...100,
            run: { value in
                guard let value else { return }
                let level = Double(value) / 100
                guard AppVolumeMixer.setSystemOutputVolume(level) else {
                    NSSound.beep()
                    return
                }
                confirmVolume(level, percent: value,
                              island: { NotchSupport.routes(.volume) && NotchService.shared.showVolume($0) },
                              float: { QuickToolHUD.show(icon: $0, message: $1) })
            }))
        }

        if AppFeature.mixer.isAvailable, let muted = AppVolumeMixer.systemOutputIsMuted() {
            entries.append(CommandBarEntry(
                id: "action.soundMute",
                title: muted ? bar.soundUnmute : bar.soundMute,
                subtitle: bar.volumeTitle,
                icon: .symbol(muted ? "speaker.slash.fill" : "speaker.wave.2"),
                isActive: muted,
                run: { _ in
                    if !AppVolumeMixer.setSystemOutputMuted(!muted) { NSSound.beep() }
                }))
        }

        if AppFeature.soundOutputSwitcher.isAvailable, AppFeature.mixer.isAvailable {
            let devices = AppVolumeMixer.shared.outputDevices.filter(\.canBeDefaultOutput)
            for device in devices {
                entries.append(CommandBarEntry(
                    id: "action.soundOutput.\(device.uid)",
                    title: device.name,
                    subtitle: device.isDefault ? bar.soundOutputCurrent : bar.soundOutputSubtitle,
                    keywords: bar.soundOutputSubtitle,
                    icon: .symbol(device.isHeadphones ? "headphones" : "hifispeaker"),
                    isActive: device.isDefault,
                    run: { _ in AppVolumeMixer.shared.setUniversalOutputDeviceUID(device.uid) }))
            }
        }

        if AppFeature.quickToggles.isAvailable {
            let toggles = QuickTogglesService.shared
            let togglesText = FeatureStrings.quickToggles(language)
            let togglesArea = area(.quickToggles)
            let isDark = toggles.systemAppearanceIsDark ?? false
            entries.append(CommandBarEntry(
                id: "action.darkMode",
                title: isDark ? togglesText.darkModeToLight : togglesText.darkModeToDark,
                subtitle: togglesArea,
                icon: .symbol(isDark ? "sun.max.fill" : "moon.fill"),
                run: { _ in QuickTogglesService.shared.toggleDarkMode() }))
            entries.append(CommandBarEntry(
                id: "action.lockScreen",
                title: togglesText.lockScreenTitle,
                subtitle: togglesArea,
                icon: .symbol("lock.fill"),
                run: { _ in afterBeat { QuickTogglesService.shared.lockScreen() } }))
            entries.append(CommandBarEntry(
                id: "action.displayOff",
                title: togglesText.displayOffTitle,
                subtitle: togglesArea,
                icon: .symbol("display"),
                run: { _ in afterBeat { QuickTogglesService.shared.turnDisplayOff() } }))
            entries.append(CommandBarEntry(
                id: "action.screenSaver",
                title: togglesText.screenSaverTitle,
                subtitle: togglesArea,
                icon: .symbol("sparkles.tv"),
                run: { _ in afterBeat { QuickTogglesService.shared.startScreenSaver() } }))
            entries.append(CommandBarEntry(
                id: "action.ejectDisks",
                title: togglesText.ejectTitle,
                subtitle: togglesArea,
                icon: .symbol("eject.fill"),
                run: { _ in QuickTogglesService.shared.ejectAllDisks() }))
            entries.append(CommandBarEntry(
                id: "action.hiddenFiles",
                title: toggles.hiddenFilesShown ? togglesText.hiddenFilesHide : togglesText.hiddenFilesShow,
                subtitle: togglesArea,
                icon: .symbol(toggles.hiddenFilesShown ? "eye.slash" : "eye"),
                run: { _ in QuickTogglesService.shared.toggleHiddenFiles() }))
            entries.append(CommandBarEntry(
                id: "action.desktopIcons",
                title: toggles.desktopIconsShown ? togglesText.desktopIconsHide : togglesText.desktopIconsShow,
                subtitle: togglesArea,
                icon: .symbol("desktopcomputer"),
                run: { _ in QuickTogglesService.shared.toggleDesktopIcons() }))
            entries.append(CommandBarEntry(
                id: "action.emptyTrash",
                title: togglesText.emptyTrashTitle,
                subtitle: togglesArea,
                icon: .symbol("trash"),
                trouble: automationDenied ? .needsPermission : nil,
                confirmationPrompt: togglesText.emptyTrashConfirmTitle,
                run: { _ in QuickTogglesService.shared.emptyTrashConfirmed() }))
        }

        if AppFeature.quitApps.isAvailable {
            let quitText = FeatureStrings.quickToggles(L10n.shared.language)
            // Both open the Quit apps window, which is the confirmation.
            entries.append(CommandBarEntry(
                id: "action.quitAllApps",
                title: quitText.quitAllTitle,
                subtitle: area(.quitApps),
                icon: .symbol("xmark.app"),
                shortcut: roleShortcut(.quitAll),
                run: { _ in QuickTogglesService.shared.showQuitApps(scope: .all) }))
            entries.append(CommandBarEntry(
                id: "action.quitAllExceptFront",
                title: quitText.quitOthersTitle,
                subtitle: area(.quitApps),
                icon: .symbol("xmark.app"),
                shortcut: roleShortcut(.quitAllExceptFront),
                run: { _ in QuickTogglesService.shared.showQuitApps(scope: .allExceptFront) }))
        }

        if AppFeature.urlCleaner.isAvailable {
            entries.append(CommandBarEntry(
                id: "action.cleanURL",
                title: bar.actionCleanURL,
                subtitle: area(.urlCleaner),
                keywords: s.urlCleanerName,
                icon: .symbol("link"),
                // The cleaner is a tool: its command runs through the registry.
                run: { _ in ToolRegistry.shared.run(URLCleanerService.cleanClipboard) }))
        }

        if AppFeature.windowLayout.isAvailable {
            let layoutText = FeatureStrings.windowLayout(language)
            let layoutArea = area(.windowLayout)
            let axTrouble = accessibilityTrouble()
            for action in WindowLayoutAction.allCases {
                // The two ways of taking the whole screen answer to each
                // other's names: someone typing "full screen" means either.
                var keywords = layoutText.title
                if action == .maximize { keywords += " " + layoutText.fullScreen }
                if action == .fullScreen { keywords += " " + layoutText.maximize }
                entries.append(CommandBarEntry(
                    id: "action.layout.\(action.rawValue)",
                    title: action.title(layoutText),
                    subtitle: layoutArea,
                    keywords: keywords,
                    icon: .symbol(action.symbolName),
                    shortcut: action.savedShortcut,
                    trouble: axTrouble,
                    run: { _ in
                        afterBeat {
                            if case .failure = WindowLayoutService.shared.apply(action) {
                                NSSound.beep()
                            }
                        }
                    }))
            }
        }

        if AppFeature.appUpdates.isAvailable {
            entries.append(CommandBarEntry(
                id: "action.appUpdates",
                title: bar.actionCheckAppUpdates,
                subtitle: area(.appUpdates),
                keywords: FeatureStrings.appUpdates(language).pageTitle,
                icon: .symbol("arrow.down.app"),
                run: { _ in
                    AppUpdatesService.shared.check()
                    openSettings(at: .appUpdates)
                }))
        }
        if AppFeature.cleaner.isAvailable {
            entries.append(CommandBarEntry(
                id: "action.cleaner",
                title: s.cleanerName,
                subtitle: area(.cleaner, under: s.cleanerName),
                icon: .symbol("sparkle"),
                run: { _ in openSettings(at: .cleaner) }))
        }
        if AppFeature.uninstaller.isAvailable {
            entries.append(CommandBarEntry(
                id: "action.uninstaller",
                title: s.uninstallerName,
                subtitle: area(.uninstaller, under: s.uninstallerName),
                icon: .symbol("trash"),
                run: { _ in openSettings(at: .uninstaller) }))
            if UserDefaults.standard[Preferences.uninstallerCommandBarEnabled] {
                entries.append(CommandBarEntry(
                    id: "uninstall.browse",
                    title: s.uninstallerCommandBarBrowseTitle,
                    subtitle: s.uninstallerName,
                    icon: .symbol("trash"),
                    // A habit boost on this row could otherwise outweigh the
                    // Finder selection's fixed rank bias after enough clicks,
                    // putting the wrong "Uninstall" row first; a plain
                    // navigation entry has no business competing on habit.
                    countsUsage: false,
                    keepsBarOpen: true,
                    run: { _ in
                        let service = CommandBarService.shared
                        service.query = ""
                        service.setCategory(.uninstallApps)
                    }))
                entries.append(CommandBarEntry(
                    id: "uninstall.finder",
                    title: s.uninstallerCommandBarFinderTitle,
                    subtitle: s.uninstallerName,
                    icon: .symbol("app.badge"),
                    countsUsage: false,
                    keepsBarOpen: true,
                    run: { _ in CommandBarService.shared.uninstallFinderSelection() }))
            }
        }
        if AppFeature.quickLauncher.isAvailable {
            entries.append(CommandBarEntry(
                id: "action.quickLauncher",
                title: s.launcherName,
                subtitle: area(.quickLauncher, under: s.launcherName),
                icon: .symbol("square.grid.3x3"),
                shortcut: roleShortcut(.quickLauncher),
                run: { _ in afterBeat { QuickLauncherService.shared.show() } }))
        }
        entries.append(CommandBarEntry(
            id: CommandBarPreferences.emojiBrowserRowID,
            title: bar.sourceEmoji,
            subtitle: bar.pageTitle,
            keywords: bar.kindEmoji,
            icon: .symbol("face.smiling"),
            keepsBarOpen: true,
            run: { _ in CommandBarService.shared.setCategory(.emoji) }))
        if AppFeature.killProcess.isAvailable,
           UserDefaults.standard[Preferences.killProcessCommandBarEnabled] {
            let killStrings = FeatureStrings.killProcess(language)
            entries.append(CommandBarEntry(
                id: CommandBarPreferences.killProcessBrowserRowID,
                title: killStrings.pageTitle,
                subtitle: killStrings.browseSubtitle,
                icon: .symbol("xmark.octagon"),
                keepsBarOpen: true,
                run: { _ in
                    CommandBarService.shared.setCategory(.killProcess)
                    CommandBarService.shared.query = ""
                }))
        }
        let feedback = FeatureStrings.feedback(language)
        entries.append(CommandBarEntry(
            id: "action.feedback.bug",
            title: feedback.commandBug,
            subtitle: feedback.commandSubtitle,
            icon: .symbol("ladybug"),
            run: { _ in afterBeat { appShell()?.openFeedbackWindow(kind: .bug) } }))
        entries.append(CommandBarEntry(
            id: "action.feedback.feature",
            title: feedback.commandFeature,
            subtitle: feedback.commandSubtitle,
            icon: .symbol("lightbulb"),
            run: { _ in afterBeat { appShell()?.openFeedbackWindow(kind: .feature) } }))
        entries.append(restartAppEntry(bar: bar, relaunch: { FeatureRuntime.shared.relaunchApp() }))
        // What people try on day one: put the Mac to sleep, restart it, turn
        // Wi-Fi off. Everything but sleep confirms on the row first.
        for action in CommandBarExtras.PowerAction.allCases {
            let title: String
            let confirmation: String?
            switch action {
            case .sleep: title = bar.powerSleep; confirmation = nil
            case .restart: title = bar.powerRestart; confirmation = bar.powerRestartConfirm
            case .shutDown: title = bar.powerShutDown; confirmation = bar.powerShutDownConfirm
            case .logOut: title = bar.powerLogOut; confirmation = bar.powerLogOutConfirm
            }
            entries.append(CommandBarEntry(
                id: "action.power.\(action.rawValue)",
                title: title,
                subtitle: s.tabGeneral,
                icon: .symbol(action.symbolName),
                confirmationPrompt: confirmation,
                run: { _ in CommandBarExtras.run(action) }))
        }

        if let wifiOn = CommandBarExtras.cachedWiFiPower {
            entries.append(CommandBarEntry(
                id: "action.wifi",
                title: wifiOn ? bar.wifiOff : bar.wifiOn,
                subtitle: s.tabGeneral,
                keywords: "wifi wi-fi",
                icon: .symbol(wifiOn ? "wifi.slash" : "wifi"),
                isActive: wifiOn,
                run: { _ in CommandBarExtras.setWiFiPower(!wifiOn) }))
        }

        // The folders every Mac has. A fixed set of destinations, never a
        // search through anyone's files.
        for folder in CommandBarExtras.standardFolders() {
            entries.append(CommandBarEntry(
                id: "folder.\(folder.url.path)",
                title: folder.name,
                subtitle: bar.kindFolder,
                keywords: bar.kindFolder + " " + folder.url.lastPathComponent,
                icon: .filePath(folder.url.path),
                countsUsage: true,
                revealPath: folder.url.path,
                run: { _ in NSWorkspace.shared.open(folder.url) }))
        }

        entries.append(contentsOf: dateAnswerEntries(bar: bar))

        entries.append(CommandBarEntry(
            id: "action.openSettings",
            title: bar.actionOpenSettings,
            subtitle: s.settingsTitle,
            icon: .symbol("gearshape"),
            run: { _ in openSettings(at: .general) }))
        return entries
    }

    // MARK: - Settings pages

    /// Collect only visible labels, under the row that actually opens their
    /// control. `isAvailable` stands in for the hub in tests; a row asks it
    /// again when it runs.
    @MainActor
    package static func settingsEntries(_ items: [SettingsSearchItem], language: AppLanguage,
                                        settingsTitle: String, actions: inout [CommandBarEntry],
                                        isAvailable: @escaping @MainActor (AppFeature) -> Bool = { $0.isAvailable })
        -> [CommandBarEntry] {
        var rows = items.filter { item in
            guard FeatureVisibilitySupport.isPageVisible(item.destination.page, isAvailable: { isAvailable($0) })
            else { return false }
            if case .page = item.id { return true }
            return item.feature.map { isAvailable($0) } ?? true
        }
        var labels: [SettingsSearchItem.ID: [String]] = [:]
        for item in rows {
            for group in item.terms where group.isVisible({ isAvailable($0) }) && !group.titles.isEmpty {
                let target = group.item(on: item)
                if case .notch(let location) = target.id, labels[target.id] == nil {
                    rows.append(SettingsSearchItem(id: target.id, destination: target.destination,
                                                   title: location.title(language), icon: target.icon))
                }
                labels[target.id, default: []].append(contentsOf: group.titles)
            }
        }

        // These actions only navigate. Checking for app updates also starts a scan,
        // so its preferences get their own navigation row.
        let navigationActions: [SettingsPage: String] = [
            .general: "action.openSettings", .cleaner: "action.cleaner", .uninstaller: "action.uninstaller",
        ]
        return rows.compactMap { item in
            let keywords = SettingsSearchSupport.commandKeywords([item.title] + (labels[item.id] ?? []))
            let id: String
            switch item.id {
            case .page(let page):
                if let actionID = navigationActions[page],
                   let index = actions.firstIndex(where: { $0.id == actionID }) {
                    actions[index].keywords += " " + keywords
                    return nil
                }
                id = "settings.\(page)"
            case .feature(let feature): id = "settings.feature.\(feature.rawValue)"
            case .setting(let anchor): id = "settings.setting.\(anchor.rawValue)"
            case .notch(let location): id = "settings.notch.\(location.id)"
            }
            return CommandBarEntry(
                id: id, title: item.title,
                subtitle: item.destination.notchLocation == nil ? settingsTitle : FeatureStrings.notch(language).title,
                keywords: keywords, icon: .symbol(item.icon),
                run: { _ in
                    let routed = SettingsSearchSupport.route(for: item, isAvailable: { isAvailable($0) })
                    openSettings(at: routed.destination, targetFeature: routed.targetFeature,
                                 sidebarFeature: item.feature)
                })
        }
    }

    // MARK: - Files

    /// One row per file Spotlight found in the folders the person named.
    ///
    /// A found file is a passing thing, like something copied: it is not
    /// pinned, named or learned from, because the row exists for exactly as
    /// long as the words that found it. What it does keep is where it lives,
    /// so ⌘Return shows it in Finder.
    package static func fileEntries(_ paths: [String],
                            bar: CommandBarFeatureStrings) -> [CommandBarEntry] {
        let home = NSHomeDirectory()
        return paths.map { path in
            let url = URL(fileURLWithPath: path)
            let folder = CommandBarFileSearchSupport.abbreviating(
                url.deletingLastPathComponent().path, homeDirectory: home)
            return CommandBarEntry(
                id: "file.\(path)",
                title: url.lastPathComponent,
                subtitle: folder,
                keywords: bar.sourceFiles,
                icon: .filePath(path),
                countsUsage: false,
                revealPath: path,
                run: { _ in
                    guard FileManager.default.fileExists(atPath: path) else {
                        QuickToolHUD.show(icon: "doc.questionmark", message: url.lastPathComponent)
                        return
                    }
                    NSWorkspace.shared.open(url)
                })
        }
    }

    // MARK: - The Mac's own Settings panes

    /// One row per pane System Settings shows, opened by the address macOS
    /// gives it. The names come from macOS and are the ones it shows itself;
    /// the words underneath them are translated, so the pane answers in the
    /// language the person is typing even where its name does not.
    package static func macSettingsEntries(_ panes: [CommandBarSystemSettings.Pane],
                                   bar: CommandBarFeatureStrings) -> [CommandBarEntry] {
        panes.map { pane in
            CommandBarEntry(
                id: "macsettings.\(pane.bundleID)",
                title: pane.name,
                subtitle: bar.sourceMacSettings,
                keywords: pane.keywords,
                icon: .symbol("gearshape.2"),
                run: { _ in
                    guard let url = CommandBarSystemSettings.url(for: pane.bundleID) else {
                        NSSound.beep()
                        return
                    }
                    NSWorkspace.shared.open(url)
                })
        }
    }

    // MARK: - Snippets

    @MainActor
    private static func snippetEntries(_ bar: CommandBarFeatureStrings) -> [CommandBarEntry] {
        guard AppFeature.textSnippets.isAvailable,
              let data = UserDefaults.standard.data(forKey: DefaultsKey.textSnippets)
        else { return [] }
        return TextSnippetSupport.decode(data)
            .filter { $0.enabled && !$0.name.isEmpty }
            .map { snippet in
                CommandBarEntry(
                    id: "snippet.\(snippet.id.uuidString)",
                    title: snippet.name,
                    subtitle: bar.kindSnippet,
                    keywords: snippet.trigger + " " + snippet.folder,
                    icon: .symbol("text.append"),
                    trouble: Permissions.shared.accessibility ? nil : .needsPermission,
                    run: { _ in
                        SnippetLibraryService.shared.insert(snippet)
                    })
            }
    }

    // MARK: - Installed apps

    /// Every installed app as one row. A running app keeps the same row (it
    /// activates instead of launching, which is what the person wants either
    /// way) and wears the live dot.
    package static func appEntries(_ apps: [InstalledApps.InstalledApp],
                           runningBundleIDs: Set<String>,
                           runningPaths: Set<String>,
                           bar: CommandBarFeatureStrings) -> [CommandBarEntry] {
        // Offering ourselves is a dead end: activating a menu bar app shows
        // nothing, so the row would look broken.
        let ownBundleID = Bundle.main.bundleIdentifier
        return apps.filter { $0.bundleID != ownBundleID }.map { app in
            let isRunning = app.bundleID.map { runningBundleIDs.contains($0) } ?? false
                || runningPaths.contains(app.url.standardizedFileURL.path)
            // The title may be localized while the bundle keeps the name the
            // person learned, and an ideographic title may be easier to type
            // by sound.
            let diskName = app.url.deletingPathExtension().lastPathComponent
            let keywords = CommandBarSearch.applicationKeywords(
                title: app.name, diskName: diskName, alternateNames: app.alternateNames)
            return CommandBarEntry(
                id: "app.\(app.id)",
                // Two copies of one app need two rows, so the row is keyed by
                // where it lives; what the person named stays with the app.
                stableKey: CommandBarRowShortcuts.appKey(bundleID: app.bundleID, path: app.id),
                title: app.name,
                subtitle: bar.kindApp,
                keywords: keywords,
                icon: .appIcon(path: app.url.path),
                isActive: isRunning,
                revealPath: app.url.path,
                run: { _ in
                    NSWorkspace.shared.openApplication(at: app.url,
                                                       configuration: NSWorkspace.OpenConfiguration()) { _, error in
                        if error != nil { DispatchQueue.main.async { NSSound.beep() } }
                    }
                })
        }
    }

    // MARK: - Running apps and their windows

    /// Menu commands of the app in front, each one runnable and each one
    /// showing its own shortcut. This is how the bar reaches past Vitruvian Atrium
    /// without searching files or the internet.
    package static func menuEntries(_ items: [CommandBarMenuItem],
                            appName: String,
                            bar: CommandBarFeatureStrings) -> [CommandBarEntry] {
        // A list of recently closed things holds the same words over and over,
        // one row per window. Five rows nobody can tell apart are worse than
        // one, and they crowd out everything else, so the first of each name
        // is the one offered.
        var seen = Set<String>()
        return items.enumerated().compactMap { index, item in
            // The menu item's element is an immutable reference to the app's
            // menu, pressed on the main thread when the row runs.
            nonisolated(unsafe) let item = item
            let path = item.path.joined(separator: " › ")
            guard seen.insert(path + "\u{1}" + item.title).inserted else { return nil }
            return CommandBarEntry(
                id: "menu.\(index).\(item.title)",
                title: item.title,
                subtitle: CommandBarMenuPath.crumb(appName: appName, path: item.path),
                keywords: bar.kindMenu + " " + appName + " " + path,
                icon: .symbol("filemenu.and.selection"),
                menuShortcut: item.shortcut,
                // What a menu does belongs to its app, not to this Mac: a
                // count of runs would mean nothing the next time around.
                countsUsage: false,
                run: { _ in
                    if !CommandBarMenus.press(item) { NSSound.beep() }
                })
        }
    }

    /// One "quit" row per running app. Quitting is graceful, so an app with
    /// unsaved work still gets to ask; the bar confirms first all the same.
    package static func quitEntries(_ apps: [NSRunningApplication],
                            bar: CommandBarFeatureStrings) -> [CommandBarEntry] {
        // Two copies of one app run under one bundle id, and two rows sharing
        // an id is undefined behaviour in a SwiftUI list. The first one wins.
        var seen = Set<String>()
        return apps.compactMap { app in
            guard let name = app.localizedName, !name.isEmpty,
                  app.bundleIdentifier != Bundle.main.bundleIdentifier else { return nil }
            let pid = app.processIdentifier
            guard seen.insert(app.bundleIdentifier ?? String(pid)).inserted else { return nil }
            return CommandBarEntry(
                id: "quit.\(app.bundleIdentifier ?? String(pid))",
                title: String(format: bar.quitFormat, name),
                subtitle: bar.kindApp,
                keywords: String(format: FeatureStrings.commandBar(.enUS).quitFormat, name),
                icon: app.bundleURL.map { .appIcon(path: $0.path) } ?? .symbol("xmark.circle"),
                confirmationPrompt: String(format: bar.quitConfirmFormat, name),
                countsUsage: app.bundleIdentifier != nil,
                run: { _ in
                    guard let running = NSRunningApplication(processIdentifier: pid),
                          !running.isTerminated else {
                        NSSound.beep()
                        return
                    }
                    // An app with unsaved work answers a quit with a dialog.
                    // Bringing it forward first means that dialog is seen
                    // instead of waiting invisibly behind everything.
                    running.activate()
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.12) {
                        running.terminate()
                    }
                })
        }
    }

    /// One row per running process, so typing its name finds and can kill it
    /// directly. Force Kill, Kill All and Kill Process Tree live in the row's
    /// Actions panel, the same place Force Quit and Restart live for apps.
    package static func killProcessEntries(_ processes: [KillProcessEntry],
                                   killStrings: KillProcessFeatureStrings) -> [CommandBarEntry] {
        processes.filter { !$0.isProtected }.map { process in
            CommandBarEntry(
                id: "kill.\(process.pid)",
                title: process.name,
                subtitle: String(format: killStrings.pidLabelFormat, process.pid),
                keywords: process.path,
                icon: process.bundleURL.map { .appIcon(path: $0.path) } ?? .symbol("xmark.octagon"),
                confirmationPrompt: String(format: killStrings.confirmKillFormat, process.name),
                countsUsage: false,
                run: { _ in
                    KillProcessService.shared.kill(process, force: false)
                })
        }
    }

    /// One row per installed app the uninstaller will take, offered only
    /// inside the "Uninstall Application" category browse - never in the flat
    /// search pool, since a few hundred destructive rows have no business
    /// sitting in a list someone might arrow through by accident. Selecting
    /// one opens the full leftover-files review, the same as picking the app
    /// straight from Finder does. `uninstallable` holds the ids its own check
    /// accepted during the background scan.
    package static func uninstallEntries(_ apps: [InstalledApps.InstalledApp],
                                 uninstallable: Set<String>,
                                 bar: CommandBarFeatureStrings,
                                 defaults: UserDefaults = .standard) -> [CommandBarEntry] {
        guard AppFeature.uninstaller.isAvailable(in: defaults),
              defaults[Preferences.uninstallerCommandBarEnabled]
        else { return [] }
        let ownBundleID = Bundle.main.bundleIdentifier
        return apps.filter {
            !$0.isSystem && $0.bundleID != ownBundleID && uninstallable.contains($0.id)
        }.map { app in
            CommandBarEntry(
                id: "uninstall.\(app.id)",
                stableKey: app.bundleID.map { "uninstall.bundle.\($0)" } ?? "uninstall.\(app.id)",
                title: app.name,
                subtitle: bar.kindApp,
                keywords: app.alternateNames.joined(separator: " "),
                icon: .appIcon(path: app.url.path),
                revealPath: app.url.path,
                uninstallAppURL: app.url,
                run: { _ in })
        }
    }

    /// What the background app scan keeps for the uninstall browse: the apps
    /// the uninstaller's own checks accept, and none while the browse is off.
    /// The check reads every bundle from disk, so it runs with the scan.
    package static func uninstallableAppIDs(_ apps: [InstalledApps.InstalledApp],
                                            listsUninstallable: Bool) -> Set<String> {
        listsUninstallable ? UninstallerSupport.acceptedApplicationIDs(apps) : []
    }

    /// Whether an app's row offers to uninstall it: only while the uninstaller
    /// is available, and only for an app its own checks take, so the action
    /// never leads to a page that refuses the app.
    package static func offersUninstall(
        of url: URL, defaults: UserDefaults = .standard,
        uninstallerTakes: (URL) -> Bool = { UninstallerSupport.selection(for: $0) != nil }
    ) -> Bool {
        AppFeature.uninstaller.isAvailable(in: defaults) && uninstallerTakes(url)
    }

    /// One row for whatever single app is selected in Finder's Applications
    /// folder, so uninstalling it never needs the bar's own picker first.
    /// An app the uninstaller would refuse gets no row.
    package static func uninstallSelectionEntries(
        urls: [URL], automationDenied: Bool, defaults: UserDefaults = .standard,
        isInApplications: (URL) -> Bool = { InstalledApps.isInApplicationsFolder($0) },
        uninstallerTakes: (URL) -> Bool = { UninstallerSupport.selection(for: $0) != nil }
    ) -> [CommandBarEntry] {
        guard AppFeature.uninstaller.isAvailable(in: defaults),
              defaults[Preferences.uninstallerCommandBarEnabled],
              urls.count == 1, let url = urls.first,
              url.pathExtension.lowercased() == "app",
              isInApplications(url),
              uninstallerTakes(url)
        else { return [] }
        let bar = FeatureStrings.commandBar(L10n.shared.language)
        var name = FileManager.default.displayName(atPath: url.path)
        if name.hasSuffix(".app") { name.removeLast(4) }
        return [CommandBarEntry(
            id: "selection.uninstall",
            title: String(format: bar.uninstallAppFormat, name),
            subtitle: L10n.shared.s.uninstallerName,
            keywords: String(format: FeatureStrings.commandBar(.enUS).uninstallAppFormat, name),
            icon: .appIcon(path: url.path),
            trouble: automationDenied ? .needsPermission : nil,
            revealPath: url.path,
            uninstallAppURL: url,
            run: { _ in })]
    }

    /// The keep awake rows. Keep awake only honours the preset durations and
    /// turns any other number into an indefinite session, so the plain row
    /// takes no number and each preset has a row of its own.
    package static func keepAwakeEntries(_ s: Strings, bar: CommandBarFeatureStrings, subtitle: String,
                                         shortcut: GlobalShortcut?, isActive: Bool,
                                         toggle: @escaping @MainActor () -> Void,
                                         activate: @escaping @MainActor (_ minutes: Int) -> Void) -> [CommandBarEntry] {
        let plain = CommandBarEntry(
            id: "action.keepAwake",
            title: isActive ? s.menuDisableAwake : s.menuEnableAwake,
            subtitle: subtitle,
            keywords: s.keepAwakeTitle,
            icon: .symbol(isActive ? "bolt.fill" : "bolt"),
            shortcut: shortcut,
            isActive: isActive,
            run: { _ in toggle() })
        let durations: [(String, String, Int)] = [
            ("action.keepAwake.15", s.minutes15, 15),
            ("action.keepAwake.30", s.minutes30, 30),
            ("action.keepAwake.60", s.hour1, 60),
            ("action.keepAwake.120", s.hours2, 120),
            ("action.keepAwake.240", s.hours4, 240),
            ("action.keepAwake.480", s.hours8, 480),
        ]
        return [plain] + durations.map { id, label, minutes in
            CommandBarEntry(
                id: id,
                title: String(format: bar.keepAwakeForFormat, label),
                subtitle: subtitle,
                keywords: s.keepAwakeTitle,
                icon: .symbol("bolt.badge.clock"),
                run: { _ in activate(minutes) })
        }
    }

    /// The row that clears the clipboard history's unpinned items, once the
    /// person confirms.
    package static func clipboardClearEntry(_ clipboard: ClipboardFeatureStrings, subtitle: String,
                                            trouble: CommandBarEntry.Trouble?, recentIDs: [UUID: Date],
                                            clear: @escaping @MainActor ([UUID: Date]) -> Void) -> CommandBarEntry {
        CommandBarEntry(
            id: "action.clipboardClearRecent",
            title: clipboard.clearRecent,
            subtitle: subtitle,
            keywords: [clipboard.title, ClipboardFeatureStrings.enUS.title,
                       ClipboardFeatureStrings.enUS.clearRecent,
                       clipboard.recent, ClipboardFeatureStrings.enUS.recent,
                       clipboard.clearRecentKeywords,
                       ClipboardFeatureStrings.enUS.clearRecentKeywords].joined(separator: " "),
            icon: .symbol("trash"),
            trouble: trouble,
            confirmationPrompt: String(format: clipboard.clearRecentConfirmFormat, recentIDs.count),
            run: { _ in clear(recentIDs) })
    }

    /// The row that relaunches Vitruvian Atrium, named for it in the person's language.
    package static func restartAppEntry(bar: CommandBarFeatureStrings,
                                        relaunch: @escaping @MainActor () -> Void) -> CommandBarEntry {
        CommandBarEntry(
            id: "action.restartApp",
            title: String(format: bar.restartAppFormat, AppInfo.name),
            subtitle: bar.sourceActions,
            icon: .symbol("arrow.clockwise"),
            run: { _ in relaunch() })
    }

    /// Confirms a volume set from the bar. Dynamic Island shows the level
    /// itself when it takes volume, and a floating copy would sit right below
    /// it, so the floating one appears only otherwise.
    package static func confirmVolume(_ level: Double, percent: Int, island: (Double) -> Bool,
                                      float: (_ icon: String, _ message: String) -> Void) {
        if island(level) { return }
        float("speaker.wave.2", "\(FeatureStrings.commandBar(L10n.shared.language).volumeTitle) \(percent)%")
    }

    /// One row per open window, so a person with six windows of the same app
    /// can name the one they want. Titles come from the window server, which
    /// only fills them in with Screen Recording granted; without it there is
    /// nothing honest to show and the caller skips this entirely.
    package static func windowEntries(
        _ windows: [SwitcherItem], bar: CommandBarFeatureStrings,
        frontmost: @escaping @MainActor () -> pid_t? = { NSWorkspace.shared.frontmostApplication?.processIdentifier },
        later: @escaping @MainActor (_ delay: TimeInterval, _ work: @escaping @MainActor () -> Void) -> Void
            = { afterBeat($0, $1) },
        activate: @escaping @MainActor (_ pid: pid_t, _ windowID: CGWindowID?, _ appName: String,
                                        _ handoffSourcePID: pid_t?) -> Void
            = { WindowActivator.activate(pid: $0, windowID: $1, appName: $2, handoffSourcePID: $3) }
    ) -> [CommandBarEntry] {
        windows.compactMap { window in
            let title = window.title.trimmingCharacters(in: .whitespacesAndNewlines)
            // A window whose only name is its app repeats the app row.
            guard !title.isEmpty,
                  title.caseInsensitiveCompare(window.appName) != .orderedSame else { return nil }
            let pid = window.pid
            let windowID = window.windowID
            let appName = window.appName
            return CommandBarEntry(
                id: "window.\(window.id)",
                title: title,
                subtitle: appName.isEmpty ? bar.kindWindow : appName,
                keywords: bar.kindWindow + " " + appName,
                icon: NSRunningApplication(processIdentifier: pid)?.bundleURL
                    .map { .appIcon(path: $0.path) } ?? .symbol("macwindow"),
                countsUsage: false,
                run: { _ in
                    // Capture before the beat: the bar never activates, so this
                    // is still the app in front, and a switch during the delay
                    // must not become the handoff source for a later reclaim.
                    let handoffSourcePID = frontmost()
                    later(0.1) {
                        activate(pid, windowID, appName, handoffSourcePID)
                    }
                })
        }
    }

    // MARK: - Answers about this Mac

    /// Facts the Mac can answer instantly, read on demand with public calls
    /// and no permission: nothing here polls or stays alive.
    package static func systemAnswerEntries(_ s: Strings,
                                    bar: CommandBarFeatureStrings) -> [CommandBarEntry] {
        var entries: [CommandBarEntry] = []

        if let battery = cachedBattery {
            let value = "\(battery.percent)%"
            // The row said "Plugged" beside a battery drawn without its bolt;
            // text and icon now answer from the same reading.
            let state = BatteryPowerSupport.state(isCharging: battery.isCharging,
                                                  externalConnected: battery.isOnExternalPower,
                                                  hasBattery: true)
            let detail: String
            switch state {
            case .charging: detail = bar.answerBatteryCharging
            case .externalPower: detail = bar.answerBatteryPlugged
            case .onBattery, .unavailable: detail = bar.answerBatteryLabel
            }
            entries.append(CommandBarEntry(
                id: "answer.battery",
                title: bar.answerBatteryLabel,
                subtitle: detail,
                icon: .symbol(state == .onBattery ? "battery.75" : "battery.100.bolt"),
                answerValue: value,
                countsUsage: false,
                run: { _ in copyAnswer(value) }))
        }

        if AppFeature.monitorMemory.isAvailable,
           let memory = cachedMemory, memory.total > 0 {
            let metric = Defaults.sanitizedMonitorMemoryMetric(
                UserDefaults.standard[Preferences.monitorMemoryMetric])
            let selected = MetricFormat.selectedMemory(used: memory.used,
                                                       app: memory.appUsed,
                                                       metric: metric)
            let used = MetricFormat.bytes(min(selected, memory.total))
            let total = MetricFormat.bytes(memory.total)
            let percent = Int((Double(selected) / Double(memory.total) * 100).rounded())
            entries.append(CommandBarEntry(
                id: "answer.memory",
                title: metric == "app" ? s.memoryMetricApp : bar.answerMemoryLabel,
                subtitle: String(format: bar.answerMemoryFormat, used, total),
                icon: .symbol("memorychip"),
                answerValue: "\(percent)%",
                countsUsage: false,
                run: { _ in copyAnswer("\(used) / \(total)") }))
        }

        if let storage = cachedBootVolumeSpace {
            let free = MetricFormat.diskBytes(storage.free)
            let total = MetricFormat.diskBytes(storage.total)
            // The chip carries the headline, the caption the detail: repeating
            // the same number twice on one row reads as a mistake.
            let freePercent = Int((Double(storage.free) / Double(storage.total) * 100).rounded())
            entries.append(CommandBarEntry(
                id: "answer.storage",
                title: bar.answerStorageLabel,
                subtitle: String(format: bar.answerStorageFormat, free, total),
                icon: .symbol("internaldrive"),
                answerValue: "\(freePercent)%",
                countsUsage: false,
                run: { _ in copyAnswer(free) }))
        }
        return entries
    }

    /// Today's date and the time right now, written the way this Mac writes
    /// them, ready to be copied.
    private static func dateAnswerEntries(bar: CommandBarFeatureStrings) -> [CommandBarEntry] {
        let now = Date()
        let longDate = DateFormatter()
        longDate.dateStyle = .full
        longDate.timeStyle = .none
        let shortDate = DateFormatter()
        shortDate.dateStyle = .short
        shortDate.timeStyle = .none
        let timeFormatter = DateFormatter()
        timeFormatter.dateStyle = .none
        timeFormatter.timeStyle = .medium
        let dateText = shortDate.string(from: now)
        let timeText = timeFormatter.string(from: now)
        return [
            CommandBarEntry(
                id: "answer.date",
                title: bar.answerDateLabel,
                subtitle: longDate.string(from: now),
                icon: .symbol("calendar"),
                answerValue: dateText,
                countsUsage: false,
                run: { _ in copyAnswer(dateText) }),
            CommandBarEntry(
                id: "answer.time",
                title: bar.answerTimeLabel,
                subtitle: timeText,
                icon: .symbol("clock"),
                answerValue: timeText,
                countsUsage: false,
                run: { _ in copyAnswer(timeText) }),
        ]
    }

    /// Filled in by the service from a background pass; nil until the first
    /// one lands, which simply means the row is not offered yet. Main thread
    /// only: the service stores it there, and the catalog is built there.
    nonisolated(unsafe) package static var cachedBootVolumeSpace: (free: UInt64, total: UInt64)?

    /// The battery and the memory pressure are read the same way and for the
    /// same reason: both cross into the kernel (IOKit power sources, the mach
    /// VM statistics), and the bar opens on a keystroke. Main thread only,
    /// like the storage above.
    nonisolated(unsafe) package static var cachedBattery: BatteryInfo?
    nonisolated(unsafe) package static var cachedMemory: (used: UInt64, appUsed: UInt64, total: UInt64,
                              compressed: UInt64, cached: UInt64, swapUsed: UInt64?)?

    /// Stores one background reading of the boot volume, then answers whether
    /// its row has to be redrawn. The whole sample is stored before the
    /// comparison, which names only the free space: deciding first would leave
    /// the rest at whatever it was when the free space last moved.
    package static func storeBootVolumeSpace(_ space: (free: UInt64, total: UInt64)?) -> Bool {
        let changed = cachedBootVolumeSpace?.free != space?.free
        cachedBootVolumeSpace = space
        return changed
    }

    /// The same for the battery and memory pass: the comparison names the
    /// three memory figures the row shows, and the whole sample is stored
    /// before it.
    package static func storeSystemAnswers(
        battery: BatteryInfo?,
        memory: (used: UInt64, appUsed: UInt64, total: UInt64,
                 compressed: UInt64, cached: UInt64, swapUsed: UInt64?)?
    ) -> Bool {
        let changed = cachedBattery != battery
            || cachedMemory?.used != memory?.used
            || cachedMemory?.appUsed != memory?.appUsed
            || cachedMemory?.total != memory?.total
        cachedBattery = battery
        cachedMemory = memory
        return changed
    }

    package static func readBootVolumeSpace() -> (free: UInt64, total: UInt64)? {
        let url = URL(fileURLWithPath: "/")
        guard let values = try? url.resourceValues(forKeys: [
            .volumeAvailableCapacityForImportantUsageKey,
            .volumeAvailableCapacityKey,
            .volumeTotalCapacityKey,
        ]) else { return nil }
        let free = values.volumeAvailableCapacityForImportantUsage.map { UInt64(max(0, $0)) }
            ?? values.volumeAvailableCapacity.map { UInt64(max(0, $0)) }
        guard let free, let total = values.volumeTotalCapacity, total > 0 else { return nil }
        return (free, UInt64(total))
    }

    /// The HUD travels with the write rather than racing it: it says the value
    /// is on the clipboard, so it appears once it is. The bar itself is never
    /// held up — the lane can be wedged behind an app that promised pasteboard
    /// content and stopped answering (issue #887).
    private static func copyAnswer(_ value: String) {
        copyAnswer(value, copy: { value, then in
            GeneralPasteboardAccess.shared.async({
                NSPasteboard.general.clearContents()
                NSPasteboard.general.declareAtriumSource()
                return NSPasteboard.general.setString(value, forType: .string)
            }, then: then)
        }, show: { QuickToolHUD.show(icon: $0, message: $1) })
    }

    /// `copy` writes the value and reports whether the pasteboard took it;
    /// `show` floats the outcome. The bar passes the general pasteboard's
    /// lane and the HUD; the tests pass a pasteboard that can refuse the
    /// write and a recorder (REFACTOR.md step 4b).
    package static func copyAnswer(_ value: String,
                                   copy: (String, _ then: @escaping @MainActor (Bool) -> Void) -> Void,
                                   show: @escaping @MainActor (_ icon: String, _ message: String) -> Void) {
        copy(value) { copied in
            show(copied ? "doc.on.doc" : "exclamationmark.circle",
                 copied ? value : FeatureStrings.commandBar(L10n.shared.language).copyFailed)
        }
    }

    // MARK: - Emoji

    /// Emoji rows, which type themselves at the caret the way a snippet does.
    /// The names come from Unicode and never change.
    /// The tone is read here, because the bar has to rebuild this on every
    /// opening and a chosen tone has to arrive with it. The settings, the
    /// permission and the typing are the bar's own unless a test passes others.
    @MainActor
    package static func emojiEntries(bar: CommandBarFeatureStrings, defaults: UserDefaults = .standard,
                                     accessible: Bool = Permissions.shared.accessibility,
                                     type: @escaping @MainActor (String) -> Void = { typeAtCursor($0) })
        -> [CommandBarEntry] {
        let tone = CommandBarPreferences.skinTone(
            from: defaults[Preferences.commandBarEmojiSkinTone])
        return CommandBarEmoji.emoji.map { emoji in
            let character = CommandBarEmoji.applying(tone, to: emoji.character)
            return CommandBarEntry(
                id: CommandBarPreferences.emojiRowID(identity: emoji.identity),
                title: character + "  " + emoji.name,
                subtitle: bar.kindEmoji,
                keywords: emoji.name + " " + emoji.keywords + " " + bar.kindEmoji,
                icon: .symbol("face.smiling"),
                trouble: accessible ? nil : .needsPermission,
                matchTitle: emoji.name,
                run: { _ in type(character) })
        }
    }

    /// Types text into whatever has the caret, through the routine the
    /// snippets already use, after the keyboard comes clean of modifiers.
    @MainActor
    package static func typeAtCursor(_ text: String) {
        guard NSWorkspace.shared.frontmostApplication?.processIdentifier
                != ProcessInfo.processInfo.processIdentifier else {
            NSSound.beep()
            return
        }
        guard AXIsProcessTrusted() else {
            Permissions.shared.requestAccessibility()
            return
        }
        CommandBarTyping.post(text: text, attempt: 0)
    }

    // MARK: - The places the person saved

    /// Rows for the links, folders and searches the person saved themselves.
    /// A saved search reads whatever was typed after its name at the moment it
    /// runs, so one row serves both "gh" and "gh vitruvian".
    package static func linkEntries(_ links: [CommandBarLink],
                            bar: CommandBarFeatureStrings) -> [CommandBarEntry] {
        links.map { link in
            CommandBarEntry(
                id: "link.\(link.id.uuidString)",
                title: link.name,
                subtitle: link.kind == .script
                    ? (link.runsWithoutArgument ? bar.scriptBareSearchHint : bar.scriptSearchHint)
                    : (link.takesArgument ? bar.linkSearchHint : bar.kindLink),
                keywords: bar.kindLink,
                icon: .symbol(link.kind.symbolName),
                // A saved search, or a script, may still need to be told what
                // to look for, and it cannot ask from behind a closed panel.
                keepsBarOpen: link.takesArgument,
                // Only a search or a script reads the words that follow its
                // name; a plain site or folder opens the same either way.
                takesArgument: link.takesArgument,
                revealPath: CommandBarLinks.revealPath(for: link),
                run: { _ in
                    if link.kind == .script {
                        runScript(link)
                    } else {
                        open(link)
                    }
                })
        }
    }

    @MainActor
    private static func open(_ link: CommandBarLink) {
        let service = CommandBarService.shared
        // What was typed and what was selected are read from the moment the
        // row ran: closing the bar wipes both, and a saved search lives on
        // exactly the words that were typed after its name.
        let typed = service.queryWhenRun.trimmingCharacters(in: .whitespaces)
        let argument = CommandBarLinks.trailingArgument(query: typed, name: link.name) ?? ""
        // A saved search with nothing to search for puts its own name in the
        // field instead of opening an empty result page. The bar was kept open
        // for this, so there is a field to put it in.
        if link.takesQuery, argument.isEmpty {
            service.prefill(link.name + " ")
            return
        }
        // Everything below opens something, so the bar is done. A row that
        // takes a query is still on screen; one that does not was already
        // hidden, and hiding twice costs nothing. It goes now, not when the
        // clipboard answers, which may be never.
        let date = DateFormatter.localizedString(from: Date(), dateStyle: .short, timeStyle: .none)
        let selection = service.selectionWhenRun
        service.hide()
        withClipboard(neededBy: link.destination) { copied in
            let expanded = CommandBarLinks.expand(link.destination,
                                                  kind: link.kind,
                                                  query: argument,
                                                  clipboard: copied,
                                                  selection: selection,
                                                  date: date)
            guard let url = CommandBarLinks.url(for: link, expanded: expanded) else {
                NSSound.beep()
                return
            }
            if link.kind == .place, !FileManager.default.fileExists(atPath: url.path) {
                QuickToolHUD.show(icon: "folder.badge.questionmark", message: link.name)
                return
            }
            NSWorkspace.shared.open(url)
        }
    }

    /// The general pasteboard, handed back on the main queue. A destination
    /// without the clipboard placeholder never reads it at all, and one that
    /// does reads it on the shared lane, so a stalled pasteboard provider
    /// delays this one row rather than freezing the app (issue #887).
    @MainActor
    private static func withClipboard(neededBy destination: String,
                                      _ body: @escaping @MainActor (String) -> Void) {
        guard destination.contains(CommandBarLinkPlaceholder.clipboard.token) else {
            body("")
            return
        }
        GeneralPasteboardAccess.shared.async({
            NSPasteboard.general.string(forType: .string) ?? ""
        }, then: body)
    }

    /// A global shortcut pressed on a script marked as running directly: the
    /// file runs for its side effects, with no argument and nothing on
    /// screen — not the bar, not a result to copy. A failure beeps, the way
    /// an app shortcut that would not open does.
    package static func runScriptDirectly(_ link: CommandBarLink) {
        let path = (link.destination as NSString).expandingTildeInPath
        DispatchQueue.global(qos: .userInitiated).async {
            let (status, _) = Shell.run(path, [], maxOutputBytes: 64 * 1024)
            if status != 0 { DispatchQueue.main.async { NSSound.beep() } }
        }
    }

    /// Return pressed before a script's debounced run has answered yet: runs
    /// at once instead of waiting, and leaves the bar open the way a search
    /// does, since there is nothing to copy until the row shows an answer.
    /// A row reached by part of its name never shows one, and neither does a
    /// search inside a category, so that run copies its own answer and closes
    /// the bar once it lands, unless the person has typed on or the bar has
    /// moved on to something else in the meantime.
    @MainActor
    private static func runScript(_ link: CommandBarLink) {
        let service = CommandBarService.shared
        let typed = service.queryWhenRun.trimmingCharacters(in: .whitespaces)
        let argument = CommandBarLinks.trailingArgument(query: typed, name: link.name) ?? ""
        // A script that needs something to work on asks for it rather than
        // running on nothing; one marked as needing nothing just runs.
        if argument.isEmpty, !link.runsWithoutArgument {
            service.prefill(link.name + " ")
            return
        }
        if let cached = service.scriptRunner.cachedResult(linkID: link.id, argument: argument) {
            copyAnswer(cached.text)
            service.hide()
            return
        }
        let savedLinks = CommandBarLinks.decode(UserDefaults.standard[Preferences.commandBarLinks])
        guard service.activeCategory != nil
                || !CommandBarLinks.queryShowsAnswer(for: link, argument: argument,
                                                     query: typed, in: savedLinks) else {
            service.scriptRunner.runNow(link: link, argument: argument)
            return
        }
        let queryWhenActivated = service.query
        let categoryWhenActivated = service.activeCategory
        service.scriptRunner.runNow(link: link, argument: argument) { result in
            // Opening a category or a row's actions, or being asked for a
            // name or a value, can leave the field as it was, so the field
            // alone cannot tell that the bar has moved on.
            guard case .search = service.mode,
                  service.activeCategory == categoryWhenActivated,
                  service.query == queryWhenActivated else { return }
            copyAnswer(result.text)
            service.hide()
        }
    }

    /// The row a saved script shows once it has answered: the same shape as
    /// the calculator's own answer, so Return copies it the same way.
    package static func scriptAnswerEntry(link: CommandBarLink,
                                  result: CommandBarScriptRunner.Result,
                                  bar: CommandBarFeatureStrings) -> CommandBarEntry {
        CommandBarEntry(
            id: "link.\(link.id.uuidString)",
            title: result.text,
            subtitle: bar.copyHint,
            icon: .symbol(link.kind.symbolName),
            isAnswer: true,
            countsUsage: false,
            run: { _ in copyAnswer(result.text) })
    }

    // MARK: - What is selected right now

    /// Rows that act on the text the person had selected when the bar opened.
    /// This is the bar meeting them where they already are: the alternative is
    /// copying, opening something, pasting, fixing it and coming back.
    ///
    /// Everything here is offered only when it would actually do something —
    /// a link row only for a link, a case row only when the case would change.
    ///
    /// `text` is the trimmed selection. `exactly` is the selection as the app
    /// holds it, with its spaces and line breaks. The case rows type over that
    /// selection, so they change `exactly` and keep those spaces and breaks.
    /// `typesOver` is false where typed letters would not reach the selection;
    /// then the case rows are not offered.
    /// `typeOver` and `copy` are the bar's own typing and copying unless a
    /// test passes its own.
    @MainActor
    package static func selectionEntries(_ text: String,
                                 exactly selected: String? = nil,
                                 typesOver: Bool = true,
                                 bar: CommandBarFeatureStrings,
                                 typeOver: (@MainActor (String) -> Void)? = nil,
                                 copy: (@MainActor (String) -> Void)? = nil,
                                 useInSearch: @escaping (String) -> Void) -> [CommandBarEntry] {
        guard !text.isEmpty else { return [] }
        let typeOver = typeOver ?? { typeAtCursor($0) }
        let copy = copy ?? { copyAnswer($0) }
        let english = FeatureStrings.commandBar(.enUS)
        let kind = bar.kindSelection
        var entries: [CommandBarEntry] = []

        entries.append(CommandBarEntry(
            id: "selection.copy",
            title: bar.selectionCopy,
            subtitle: kind,
            keywords: english.selectionCopy,
            icon: .symbol("doc.on.doc"),
            run: { _ in copy(text) }))

        entries.append(CommandBarEntry(
            id: "selection.search",
            title: bar.selectionSearch,
            subtitle: kind,
            keywords: english.selectionSearch,
            icon: .symbol("magnifyingglass"),
            // The bar stays open for this one: the whole point is to convert,
            // add up or look the selection up without retyping it.
            countsUsage: false,
            keepsBarOpen: true,
            run: { _ in useInSearch(text) }))

        if AppFeature.urlCleaner.isAvailable,
           let cleaned = ToolHost.shared.tool(URLCleanerService.self).clean(text), cleaned.url != text {
            entries.append(CommandBarEntry(
                id: "selection.cleanLink",
                title: bar.actionCleanURL,
                subtitle: kind,
                keywords: [L10n.shared.s.urlCleanerName, Strings.enUS.urlCleanerName,
                           english.actionCleanURL].joined(separator: " "),
                icon: .symbol("link"),
                run: { _ in
                    ToolHost.shared.tool(URLCleanerService.self).copy(cleaned.url)
                    QuickToolHUD.show(icon: "link", message: cleaned.removed.isEmpty
                        ? L10n.shared.s.urlCleanerCleaned
                        : String(format: L10n.shared.s.urlCleanerRemovedFormat,
                                 cleaned.removed.joined(separator: ", ")))
                }))
        }

        // Retyping a whole document would be slower than doing it by hand, and
        // the case rows only earn their place when the case would change.
        let replacement = selected ?? text
        if typesOver, replacement.count <= 5_000 {
            let cases: [(String, String, String, String, (String) -> String)] = [
                ("selection.upper", bar.selectionUpper, english.selectionUpper, "textformat.size.larger",
                 { $0.localizedUppercase }),
                ("selection.lower", bar.selectionLower, english.selectionLower, "textformat.size.smaller",
                 { $0.localizedLowercase }),
                ("selection.titleCase", bar.selectionTitleCase, english.selectionTitleCase, "textformat",
                 { $0.localizedCapitalized }),
            ]
            for (id, title, englishTitle, symbol, transform) in cases
            where CommandBarText.changesCase(text, to: transform) {
                entries.append(CommandBarEntry(
                    id: id,
                    title: title,
                    subtitle: kind,
                    keywords: englishTitle,
                    icon: .symbol(symbol),
                    trouble: Permissions.shared.accessibility ? nil : .needsPermission,
                    run: { _ in typeOver(transform(replacement)) }))
            }
        }

        if AppFeature.shelf.isAvailable,
           UserDefaults.standard[Preferences.shelfEnabled] {
            entries.append(CommandBarEntry(
                id: "selection.shelf",
                title: bar.selectionShelf,
                subtitle: kind,
                keywords: [L10n.shared.s.shelfName, Strings.enUS.shelfName,
                           english.selectionShelf].joined(separator: " "),
                icon: .symbol("tray.full"),
                run: { _ in keepOnShelf(text) }))
        }

        let words = CommandBarText.wordCount(text)
        let characters = CommandBarText.characterCount(text)
        let count = String(format: bar.selectionCountFormat, words, characters)
        entries.append(CommandBarEntry(
            id: "selection.count",
            title: bar.selectionCount,
            subtitle: count,
            keywords: english.selectionCount,
            icon: .symbol("number"),
            answerValue: "\(characters)",
            countsUsage: false,
            run: { _ in copyAnswer(count) }))
        return entries
    }

    /// Puts the selection on the shelf without disturbing what the person has
    /// copied: a pasteboard of our own carries it across.
    @MainActor
    private static func keepOnShelf(_ text: String) {
        let board = NSPasteboard(name: NSPasteboard.Name("com.vitruviansoftware.vitruvian.commandbar.selection"))
        board.clearContents()
        board.setString(text, forType: .string)
        guard ShelfService.shared.accept(pasteboard: board) else {
            NSSound.beep()
            return
        }
        QuickToolHUD.show(icon: "tray.full", message: L10n.shared.s.shelfName)
    }

    // MARK: - The calculator answer

    /// The pinned first row when what was typed is a sum or a conversion.
    /// Enter copies it.
    package static func answerEntry(for query: String, bar: CommandBarFeatureStrings, enabled: Bool = true) -> CommandBarEntry? {
        guard enabled else { return nil }
        if let result = CommandBarCalculator.evaluate(query) {
            var expression = query.trimmingCharacters(in: .whitespacesAndNewlines)
            if expression.hasSuffix("=") { expression.removeLast() }
            let completed = result.closingBrackets.isEmpty ? ""
                : expression.trimmingCharacters(in: .whitespaces) + result.closingBrackets + " · "
            return CommandBarEntry(
                id: "math.result",
                title: result.formatted,
                subtitle: completed + bar.copyHint,
                icon: .symbol("equal.square"),
                isAnswer: true,
                reusableExpression: result.reusableExpression,
                countsUsage: false,
                run: { _ in copyAnswer(result.formatted) })
        }
        if let converted = CommandBarColors.convert(query) {
            return CommandBarEntry(
                id: "color.result",
                title: converted.formatted,
                subtitle: bar.copyHint,
                icon: .color(converted.color),
                isAnswer: true,
                countsUsage: false,
                run: { _ in copyAnswer(converted.formatted) })
        }
        if let color = ColorValue(text: query) {
            let value = query.trimmingCharacters(in: .whitespacesAndNewlines)
            return CommandBarEntry(
                id: "color.preview",
                title: value,
                subtitle: bar.copyHint,
                icon: .color(color),
                isAnswer: true,
                countsUsage: false,
                run: { _ in copyAnswer(value) })
        }
        // Dates last: a sum and a conversion are stricter, and "3" alone must
        // never become a date.
        if let dated = CommandBarDates.evaluate(query) {
            return CommandBarEntry(
                id: "date.result",
                title: dated.formatted,
                subtitle: dated.detail,
                icon: .symbol("calendar"),
                isAnswer: true,
                countsUsage: false,
                run: { _ in copyAnswer(dated.formatted) })
        }
        return nil
    }

    /// A row that opens what was typed as a web address, offered only when the
    /// text reads like one. It leads the list the way the calculator answer
    /// does, so Return opens it at once.
    package static func openURLEntry(for query: String, bar: CommandBarFeatureStrings) -> CommandBarEntry? {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let url = CommandBarLinks.typedURL(trimmed) else { return nil }
        return CommandBarEntry(
            id: "action.openURL",
            title: trimmed,
            subtitle: bar.openInBrowser,
            icon: .symbol("globe"),
            countsUsage: false,
            run: { _ in NSWorkspace.shared.open(url) })
    }

    // MARK: - Clipboard history

    /// Rows for history items matching the query, capped so pasted text never
    /// crowds out actions. Never offered on an empty query and never counted
    /// as usage; the items come and go with the clipboard.
    @MainActor
    package static func clipboardEntries(matching query: String,
                                 bar: CommandBarFeatureStrings,
                                 limit: Int = 4,
                                 onDeferredResults: @escaping @MainActor @Sendable () -> Void,
                                 paste: @escaping (ClipboardHistoryEntry) -> Void) -> [CommandBarEntry] {
        guard AppFeature.clipboardHistory.isAvailable,
              !query.isEmpty else { return [] }
        let history = ClipboardHistoryService.shared
        guard CommandBarClipboardAccess.canUseHistory(
            captureEnabled: UserDefaults.standard[Preferences.clipboardHistoryEnabled],
            hasSavedItems: !history.entries.isEmpty) else { return [] }
        let imageLabel = FeatureStrings.clipboard(L10n.shared.language).imageEntryLabel
        return history.filteredEntries(matching: query, surface: .commandBar, onDeferredResults: onDeferredResults)
            .prefix(limit)
            .map { clipboardRow($0, imageLabel: imageLabel, bar: bar, matchingQuery: query, paste: paste) }
    }

    @MainActor
    private static func clipboardRow(_ entry: ClipboardHistoryEntry,
                                     imageLabel: String,
                                     bar: CommandBarFeatureStrings,
                                     matchingQuery: String = "",
                                     paste: @escaping (ClipboardHistoryEntry) -> Void)
        -> CommandBarEntry {
        let icon: CommandBarEntry.Icon
        switch entry.kind {
        case .text: icon = .symbol("doc.on.clipboard")
        case .image: icon = entry.imageFile.map { .clipboardImage(name: $0) } ?? .symbol("photo")
        case .files: icon = entry.filePaths.first.map { .filePath($0) } ?? .symbol("folder")
        }
        let id = entry.id
        return CommandBarEntry(
            id: "clipboard.\(entry.id.uuidString)",
            title: entry.kind == .image
                ? entry.searchableText(imageLabel: imageLabel)
                : entry.preview,
            subtitle: bar.kindClipboard,
            keywords: matchingQuery,
            icon: icon,
            trouble: Permissions.shared.accessibility ? nil : .needsPermission,
            countsUsage: false,
            run: { _ in
                guard let current = ClipboardHistoryService.shared.entries.first(where: { $0.id == id }) else { return }
                paste(current)
            })
    }

    /// The last few things copied, for the browse list at the bottom of the
    /// empty bar. It sits last on purpose: it is there to be found by someone
    /// scrolling through what the bar can do, not put on screen over whatever
    /// they were doing every single time the bar opens.
    @MainActor
    package static func clipboardBrowseEntries(limit: Int,
                                       bar: CommandBarFeatureStrings,
                                       paste: @escaping (ClipboardHistoryEntry) -> Void)
        -> [CommandBarEntry] {
        guard AppFeature.clipboardHistory.isAvailable else { return [] }
        let history = ClipboardHistoryService.shared
        guard CommandBarClipboardAccess.canUseHistory(
            captureEnabled: UserDefaults.standard[Preferences.clipboardHistoryEnabled],
            hasSavedItems: !history.entries.isEmpty) else { return [] }
        let imageLabel = FeatureStrings.clipboard(L10n.shared.language).imageEntryLabel
        return history.entries.prefix(limit).map { entry in
            clipboardRow(entry, imageLabel: imageLabel, bar: bar, paste: paste)
        }
    }

    // MARK: - Shared helpers

    /// The pause every surface gives a non-activating panel to leave the
    /// screen before the action captures, presents or resolves focus. The
    /// action then runs on the main queue, so it is main-actor code.
    package static func afterBeat(_ delay: TimeInterval = 0.15, _ work: @escaping @MainActor () -> Void) {
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) { work() }
    }

    private static func openSettings(at page: SettingsPage) {
        openSettings(at: FeatureSettingsDestination(page))
    }

    private static func openSettings(at destination: FeatureSettingsDestination,
                                     targetFeature: AppFeature? = nil,
                                     sidebarFeature: AppFeature? = nil) {
        // Commands run on the main queue.
        MainActor.assumeIsolated {
            SettingsRouter.shared.request(destination, targetFeature: targetFeature,
                                          sidebarFeature: sidebarFeature)
            appShell()?.openSettingsWindow()
        }
    }

    /// Brightness lands on the display under the pointer, the screen where
    /// the bar was just used, and never on another one. The routes may need
    /// one refresh when the panel or Settings never opened this session, and
    /// the retry looks for that same display wherever the pointer went since.
    @MainActor
    package static func applyBrightness(percent: Int, display: CGDirectDisplayID? = nil,
                                        route: BrightnessRoute = .system) {
        let value = Double(percent) / 100
        let target = display ?? route.pointerDisplay()
        if let id = target, route.drivable().contains(id) {
            route.set(value, id)
            return
        }
        guard display == nil, let target else {
            route.refuse()
            return
        }
        route.refresh()
        route.retry {
            applyBrightness(percent: percent, display: target, route: route)
        }
    }

    /// What the bar's brightness command reaches: the display under the
    /// pointer, the displays the brightness service drives, and the service.
    @MainActor
    package struct BrightnessRoute {
        package var pointerDisplay: () -> CGDirectDisplayID?
        package var drivable: () -> [CGDirectDisplayID]
        package var set: (Double, CGDirectDisplayID) -> Void
        package var refresh: () -> Void
        package var refuse: () -> Void
        package var retry: (@escaping @MainActor () -> Void) -> Void

        package init(pointerDisplay: @escaping () -> CGDirectDisplayID?, drivable: @escaping () -> [CGDirectDisplayID],
                     set: @escaping (Double, CGDirectDisplayID) -> Void, refresh: @escaping () -> Void,
                     refuse: @escaping () -> Void, retry: @escaping (@escaping @MainActor () -> Void) -> Void) {
            self.pointerDisplay = pointerDisplay
            self.drivable = drivable
            self.set = set
            self.refresh = refresh
            self.refuse = refuse
            self.retry = retry
        }

        package static var system: BrightnessRoute {
            BrightnessRoute(
                pointerDisplay: {
                    let pointer = NSEvent.mouseLocation
                    let screen = NSScreen.screens.first { NSMouseInRect(pointer, $0.frame, false) }
                    let number = screen?.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber
                    return number?.uint32Value
                },
                drivable: { BrightnessService.shared.displays.map(\.id) },
                set: { BrightnessService.shared.setBrightness($0, for: $1, showOSD: true) },
                refresh: { BrightnessService.shared.refresh() },
                refuse: { NSSound.beep() },
                retry: { work in DispatchQueue.main.asyncAfter(deadline: .now() + 0.7) { work() } })
        }
    }
}
