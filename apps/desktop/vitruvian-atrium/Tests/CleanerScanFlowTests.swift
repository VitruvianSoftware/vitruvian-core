// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import Foundation
import VitruvianAtriumCore
import VitruvianAtriumDesign
import VitruvianAtriumServices
import VitruvianAtriumUI

/// Production scan, reset, and cleanup run on a manual queue with temporary
/// libraries and recorded cleanup actions.
enum CleanerScanFlowTests {
    typealias Item = JunkCleaner.Item

    enum CleanupAction: Equatable {
        case trash(URL), finderConsent(String), finder([URL]), emptyTrash
    }

    /// Background work and main-queue handoffs wait here until drained, in
    /// the order they were queued. Only the test's own thread touches it.
    nonisolated final class Queue: @unchecked Sendable {
        var pending: [() -> Void] = []
        func drain() {
            while !pending.isEmpty { pending.removeFirst()() }
        }
    }

    /// Tracks inventory lookups and destructive actions during a cleanup test.
    /// Only the test's own thread and the manual queue touch it sequentially.
    nonisolated final class CleaningRecord: @unchecked Sendable {
        var fixtureApps: Set<String> = []
        var fixturePlugins: Set<String>?
        var appReads = 0
        var pluginReads = 0
        var actions: [CleanupAction] = []
        var onAction: ((CleanupAction) -> Bool)?

        @discardableResult
        func perform(_ action: CleanupAction) -> Bool {
            actions.append(action)
            return onAction?(action) ?? true
        }
    }

    /// The categories scanned, in order. Only the test's own thread touches it.
    nonisolated final class Record: @unchecked Sendable {
        var scanned: [CleanerSupport.Category] = []
        var onScan: (@MainActor (CleanerSupport.Category) -> Void)?
    }

    static func scanFixture(places: JunkCleaner.Places, installedApps: Set<String> = []) -> [Item] {
        let pluginIDs = JunkCleaner.installedAudioPluginBundleIDs(places: places)
        let leftovers = JunkCleaner.scanLeftovers(installed: installedApps, audioPluginIDs: pluginIDs, places: places)
        let claimed = Set(leftovers.map { $0.url.standardizedFileURL.path })
        let loginItems = JunkCleaner.scanOrphanedLaunchPlists(installed: installedApps.union(pluginIDs), places: places)
        let caches = JunkCleaner.scanCaches(excluding: claimed, audioPluginIDs: pluginIDs, places: places)
        let logs = JunkCleaner.scanLogs(excluding: claimed, places: places)
        return leftovers + loginItems + caches + logs
    }

    static func cleanFixture(_ item: Item, places: JunkCleaner.Places,
                             installedApps: Set<String>) -> (JunkCleaner.Phase, [CleanupAction]) {
        let result = cleanFixture([item], places: places, installedApps: installedApps)
        return (result.phase, result.actions)
    }

    private static func cleanFixture(_ items: [Item], places: JunkCleaner.Places,
                                     installedApps: Set<String> = [],
                                     fixturePlugins: Set<String>? = nil,
                                     onAction: ((CleanupAction) -> Bool)? = nil)
        -> (phase: JunkCleaner.Phase, actions: [CleanupAction], appReads: Int, pluginReads: Int,
            record: CleaningRecord) {
        let queue = Queue()
        let record = CleaningRecord()
        record.fixtureApps = installedApps
        record.fixturePlugins = fixturePlugins
        record.onAction = onAction
        let cleaning = JunkCleaner.Cleaning(
            installed: {
                record.appReads += 1
                return record.fixtureApps
            },
            audioPluginIDs: {
                record.pluginReads += 1
                return record.fixturePlugins ?? JunkCleaner.installedAudioPluginBundleIDs(places: places)
            },
            emptyTrash: { record.perform(.emptyTrash) },
            trashItem: { url in record.perform(.trash(url)) },
            finderConsent: { record.perform(.finderConsent("com.apple.finder")) },
            trashViaFinder: { urls in _ = record.perform(.finder(urls)) },
            isConfirmedAbsent: { UninstallerSupport.isConfirmedAbsent(at: $0) },
            background: { work in queue.pending.append(work) },
            main: { work in queue.pending.append { MainActor.assumeIsolated { work() } } })
        let cleaner = JunkCleaner(places: places, cleaning: cleaning)
        cleaner.items = items
        cleaner.cleanSelected(escalate: true)
        queue.drain()
        return (cleaner.phase, record.actions, record.appReads, record.pluginReads, record)
    }

    private static func checkCleanupInventories(_ suite: TestSuite) throws {
        let fm = FileManager.default
        let sandbox = fm.temporaryDirectory.resolvingSymlinksInPath()
            .appendingPathComponent("vitruvian-inventory-\(UUID().uuidString)", isDirectory: true)
        let home = sandbox.appendingPathComponent("user", isDirectory: true)
        let places = CleanerEligibilityTests.places(home: home)
        defer { try? fm.removeItem(at: sandbox) }
        let agents = home.appendingPathComponent("Library/LaunchAgents", isDirectory: true)
        let preferences = home.appendingPathComponent("Library/Preferences", isDirectory: true)
        try fm.createDirectory(at: agents, withIntermediateDirectories: true)
        try fm.createDirectory(at: preferences, withIntermediateDirectories: true)
        let missing = home.appendingPathComponent("missing").path
        let orphanLabel = "org.orphan.helper"
        let labels = ["app.editor.helper", "audio.synth.helper", orphanLabel]
        for label in labels {
            try PropertyListSerialization.data(fromPropertyList: ["Label": label, "Program": missing],
                                               format: .xml, options: 0)
                .write(to: agents.appendingPathComponent(label + ".plist"))
            try Data([1]).write(to: preferences.appendingPathComponent(label + ".plist"))
        }
        let found = scanFixture(places: places, installedApps: [])
        let items = found.filter { $0.category == .loginItems }
        guard Set(items.map(\.detail)) == Set(labels),
              let orphan = items.first(where: { $0.detail == orphanLabel }) else {
            suite.expect(false, "all three unowned agents must be selectable before cleanup")
            return
        }
        let ordinary = cleanFixture(items, places: places)
        let directMoves = items.map { CleanupAction.trash($0.url) }
        let total = items.reduce(Int64(0)) { $0 + $1.size }
        suite.expect(ordinary.actions == directMoves && ordinary.phase == .done(freed: total, failed: 0)
                     && ordinary.appReads == 1 && ordinary.pluginReads == 1,
                     "the direct Trash pass shares each inventory across all selected login items")

        let trash = Item(url: home.appendingPathComponent(".Trash"), category: .trash, size: 64,
                         detail: "", recommended: true)
        let emptyQueue = Queue()
        let emptyRecord = CleaningRecord()
        let emptyCleaner = JunkCleaner(
            places: places,
            cleaning: JunkCleaner.Cleaning(
                installed: { emptyRecord.appReads += 1; return emptyRecord.fixtureApps },
                audioPluginIDs: {
                    emptyRecord.pluginReads += 1
                    return emptyRecord.fixturePlugins ?? JunkCleaner.installedAudioPluginBundleIDs(places: places)
                },
                emptyTrash: {
                    let ok = emptyRecord.perform(.emptyTrash)
                    emptyRecord.fixtureApps = ["app.editor"]
                    emptyRecord.fixturePlugins = ["audio.synth"]
                    return ok
                },
                trashItem: { emptyRecord.perform(.trash($0)) },
                finderConsent: { emptyRecord.perform(.finderConsent("com.apple.finder")) },
                trashViaFinder: { _ = emptyRecord.perform(.finder($0)) },
                isConfirmedAbsent: { UninstallerSupport.isConfirmedAbsent(at: $0) },
                background: { emptyQueue.pending.append($0) },
                main: { work in emptyQueue.pending.append { MainActor.assumeIsolated { work() } } }))
        emptyCleaner.items = [trash] + items
        emptyCleaner.cleanSelected(escalate: true)
        emptyQueue.drain()
        suite.expect(emptyRecord.actions == [.emptyTrash, .trash(orphan.url)]
                     && emptyCleaner.phase == .done(freed: trash.size + orphan.size, failed: 2),
                     "owners installed while the Trash is being emptied protect their agents from the first move")

        let refusedAgents = cleanFixture(items, places: places) { _ in false }
        suite.expect(refusedAgents.actions == directMoves && refusedAgents.phase == .done(freed: 0, failed: items.count),
                     "failed login item moves count as failures without asking Finder for consent")

        var leftovers = found.filter { $0.category == .leftovers }
        guard Set(leftovers.map(\.detail)) == Set(labels),
              let unownedPreference = leftovers.first(where: { $0.detail == orphanLabel }) else {
            suite.expect(false, "all three unowned preferences must be available for review")
            return
        }
        for index in leftovers.indices { leftovers[index].include = true }
        let mixed = [orphan] + leftovers
        let consent = CleanupAction.finderConsent("com.apple.finder")
        let consentQueue = Queue()
        let consentRecord = CleaningRecord()
        let consentCleaner = JunkCleaner(
            places: places,
            cleaning: JunkCleaner.Cleaning(
                installed: { consentRecord.appReads += 1; return consentRecord.fixtureApps },
                audioPluginIDs: {
                    consentRecord.pluginReads += 1
                    return consentRecord.fixturePlugins ?? JunkCleaner.installedAudioPluginBundleIDs(places: places)
                },
                emptyTrash: { consentRecord.perform(.emptyTrash) },
                trashItem: { url in
                    _ = consentRecord.perform(.trash(url))
                    return false
                },
                finderConsent: {
                    let ok = consentRecord.perform(consent)
                    consentRecord.fixtureApps = ["app.editor"]
                    consentRecord.fixturePlugins = ["audio.synth"]
                    return ok
                },
                trashViaFinder: { _ = consentRecord.perform(.finder($0)) },
                isConfirmedAbsent: { UninstallerSupport.isConfirmedAbsent(at: $0) },
                background: { consentQueue.pending.append($0) },
                main: { work in consentQueue.pending.append { MainActor.assumeIsolated { work() } } }))
        consentCleaner.items = mixed
        consentCleaner.cleanSelected(escalate: true)
        consentQueue.drain()
        let mixedMoves = mixed.map { CleanupAction.trash($0.url) }
        suite.expect(consentRecord.actions == mixedMoves + [consent, .finder([unownedPreference.url])]
                     && consentCleaner.phase == .done(freed: 0, failed: mixed.count)
                     && consentRecord.appReads == 2 && consentRecord.pluginReads == 2,
                     "Finder receives only the still-unowned preference after consent, leaving the login item in place")
    }

    static func run(_ suite: TestSuite) {
        let queue = Queue()
        let record = Record()
        let scanning = JunkCleaner.Scanning(
            installed: { [] },
            screenshotSearch: { ([], 30) },
            category: { category, _, _, _ in
                record.scanned.append(category)
                // The manual queue runs this on the test's thread.
                MainActor.assumeIsolated { record.onScan?(category) }
                return [JunkCleaner.Item(url: URL(fileURLWithPath: "/fixture/\(category.rawValue)"),
                                         category: category, size: 1, detail: "", recommended: false)]
            },
            background: { work in queue.pending.append(work) },
            main: { work in queue.pending.append { MainActor.assumeIsolated { work() } } })
        let cleaner = JunkCleaner(scanning: scanning)
        let all = CleanerSupport.Category.allCases
        defer {
            queue.pending = []
            record.onScan = nil
            record.scanned = []
            cleaner.reset()
        }

        cleaner.scan(attended: true)
        queue.drain()
        suite.expect(record.scanned == all && cleaner.phase == .results && cleaner.items.count == all.count,
                     "an uninterrupted scan visits every category and delivers its results")

        cleaner.reset()
        record.scanned = []
        cleaner.scan(attended: true)
        cleaner.reset()
        queue.drain()
        suite.expect(record.scanned.isEmpty && cleaner.phase == .idle,
                     "canceling before the scan starts skips every category")

        record.scanned = []
        record.onScan = { if $0 == .caches { cleaner.reset() } }
        cleaner.scan(attended: true)
        queue.drain()
        record.onScan = nil
        suite.expect(record.scanned == [.leftovers, .loginItems, .caches]
                     && cleaner.phase == .idle && cleaner.items.isEmpty,
                     "canceling mid-scan stops at the next category and delivers nothing")

        record.scanned = []
        cleaner.scan(attended: true)
        cleaner.reset()
        cleaner.scan(attended: true)
        queue.drain()
        suite.expect(record.scanned == all && cleaner.phase == .results && cleaner.items.count == all.count,
                     "a scan started right after a cancel runs alone, without the canceled one")

        cleaner.reset()
        record.scanned = []
        cleaner.scan(attended: false)
        queue.drain()
        suite.expect(record.scanned == all.filter { $0 != .screenshots } && cleaner.phase == .results,
                     "an unattended scan never reads the screenshot folders")

        do {
            try checkCleanupInventories(suite)
        } catch {
            suite.expect(false, "cleanup inventory fixture failed: \(error)")
        }
    }
}
