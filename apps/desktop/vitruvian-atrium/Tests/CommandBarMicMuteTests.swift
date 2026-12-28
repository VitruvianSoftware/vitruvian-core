// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import Combine
import Foundation
import VitruvianAtriumCore
import VitruvianAtriumServices
import VitruvianAtriumUI

/// The production catalog row, observer wiring, browse grouping and VoiceOver
/// label for the microphone mute action, with a controllable publisher behind
/// the open bar.
enum CommandBarMicMuteTests {
    private final class MicMuteDouble: ObservableObject {
        @Published var isMuted = false
        @Published var warning: MicMuteService.Warning?
        var controlSymbol: String {
            MicMuteService.controlSymbol(isMuted: isMuted, hasWarning: warning != nil)
        }
    }

    static func run(_ suite: TestSuite) {
        MainActor.assumeIsolated {
            runOnMain(suite)
        }
    }

    @MainActor
    private static func runOnMain(_ suite: TestSuite) {
        let mic = MicMuteDouble()
        let text = FeatureStrings.commandBar(.enUS)
        var isVisible = true
        var catalog: [CommandBarEntry] = []
        var micMuteChanges: AnyCancellable?
        var refreshes = 0
        var lifecycle = CommandBarPresentationLifecycle()
        let presentationID = UUID()
        var pendingAnswerRefresh: UUID?

        func rebuild() {
            CommandBarService.syncMicMuteObserver(
                isVisible: isVisible,
                isAvailable: true,
                publisher: mic.$isMuted.combineLatest(mic.$warning).eraseToAnyPublisher(),
                cancellable: &micMuteChanges) {
                let alreadyQueued = pendingAnswerRefresh != nil
                pendingAnswerRefresh = presentationID
                guard !alreadyQueued else { return }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.03) {
                    guard let id = pendingAnswerRefresh else { return }
                    pendingAnswerRefresh = nil
                    guard lifecycle.acceptsSharedCacheCompletion(
                        startedBy: id, currentID: presentationID, isVisible: isVisible) else { return }
                    rebuild()
                    refreshes += 1
                }
            }
            catalog = [CommandBarCatalog.micMuteEntry(
                strings: .enUS,
                subtitle: "Microphone tools",
                shortcut: nil,
                isMuted: mic.isMuted,
                controlSymbol: mic.controlSymbol,
                warningMessage: mic.warning?.message,
                run: { _ in })]
        }

        func accessibilityLabel(_ entry: CommandBarEntry) -> String {
            CommandBarView.accessibilityLabel(for: entry, text: text, shortcutDisplay: nil, isPinned: false)
        }

        lifecycle.beginHome(presentationID)
        lifecycle.completeHomeHydration(presentationID, isVisible: true)
        rebuild()

        func waitForRefresh(after previous: Int) {
            let deadline = Date().addingTimeInterval(1)
            while refreshes == previous && Date() < deadline {
                RunLoop.current.run(until: Date().addingTimeInterval(0.01))
            }
        }

        mic.isMuted = true
        waitForRefresh(after: 0)
        suite.expect(catalog.first?.title == Strings.enUS.micUnmuteName,
                     "an open command bar reflects a microphone toggle elsewhere")

        let active = refreshes
        mic.warning = .muteUnconfirmed
        waitForRefresh(after: active)
        suite.expect(refreshes > active
                     && catalog.first.map(accessibilityLabel)?.contains(Strings.enUS.micMutePartialHUD) == true,
                     "losing coverage without toggling refreshes the visible microphone row")

        rebuild()
        guard let row = catalog.first else { return suite.expect(false, "missing microphone action") }
        suite.expect(CommandBarService.shared.browseGroup(for: row, bar: text) == "Microphone tools" && !row.needsPrompt,
                     "a partial mute stays runnable under the microphone group")

        let browseLabel = accessibilityLabel(row.withSubtitle(""))
        suite.expect(browseLabel.contains(Strings.enUS.micMutePartialHUD) && browseLabel.contains(text.stateOn),
                     "the browsed action announces both the active feature and the unconfirmed microphone")

        let partial = refreshes
        mic.warning = nil
        waitForRefresh(after: partial)
        suite.expect(refreshes > partial
                     && catalog.first.map(accessibilityLabel)?.contains(Strings.enUS.micMutePartialHUD) == false,
                     "the open bar clears a stale warning when all inputs are confirmed")

        let confirmed = refreshes
        mic.isMuted = false
        mic.warning = .manualRestore
        waitForRefresh(after: confirmed)
        suite.expect(catalog.first?.isActive == false
                     && catalog.first.map(accessibilityLabel)?.contains(Strings.enUS.micManualRestore) == true,
                     "the open bar announces manual recovery while the Mic Mute action is off")

        isVisible = false
        let count = refreshes
        mic.warning = nil
        RunLoop.current.run(until: Date().addingTimeInterval(0.07))
        suite.expect(refreshes == count, "a closed bar does not refresh its rows for a microphone change")
    }
}
