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

import AppKit
import Combine
import Foundation

/// What the permission views observe: the requirements, their live statuses, and
/// the clicks. It reads status without prompting; only `request` can prompt, and
/// only because the person clicked.
@MainActor
public final class PermissionCenter: ObservableObject {
    public let requirements: [PermissionRequirement]
    @Published public private(set) var statuses: [String: RequirementStatus] = [:]
    /// The app macOS holds responsible for this process's permissions, if known.
    @Published public private(set) var responsiblePath: String?
    /// The app macOS holds responsible for the helper's permissions: read only
    /// when a requirement is a helper's, and only once the helper reports it.
    @Published public private(set) var helperResponsiblePath: String?
    @Published public private(set) var lastRefreshed: Date?
    /// The IDs of the rows whose ask is running now. A row in here shows a
    /// spinner and a disabled button, and `request` ignores a second click.
    @Published public private(set) var asking: Set<String> = []
    /// True while any row's ask runs. Asks go one at a time (a helper takes one
    /// request at a time, and two macOS dialogs shouldn't stack), so every
    /// Allow button reads this.
    public var isAnyAsking: Bool { !asking.isEmpty }
    /// Sends a permission each time a row hands the person to its System
    /// Settings pane: Open Settings, a helper row that can't ask, and an ask
    /// that ends in Settings (Accessibility, Screen Recording, Full Disk
    /// Access). The permissions window docks beside System Settings on it.
    /// Sent on the main actor.
    public var settingsPaneOpened: AnyPublisher<MacPermission, Never> { paneOpened.eraseToAnyPublisher() }
    private let paneOpened = PassthroughSubject<MacPermission, Never>()
    /// The ID of the row whose System Settings pane opened last, as
    /// `settingsPaneOpened` says. The docked panel's drag section follows it.
    @Published private(set) var lastOpenedPane: String?
    /// The permissions macOS doesn't ask for in a dialog of its own: asking
    /// opens their Settings pane (see `LivePermissionAsker.ask`).
    static let askEndsInSettings: Set<MacPermission> = [.accessibility, .screenRecording, .fullDiskAccess]

    // Internal so tests can see which source and asker the center built.
    let local: any PermissionStatusSource
    let helper: (any PermissionStatusSource)?
    let asker: any PermissionAsker
    private let pollInterval: TimeInterval
    private var liveTokens: Set<UUID> = []
    /// How many reads of each row are running now. A tick skips a row that is
    /// still being read (the Local Network browse can take 2 seconds) and reads
    /// the rest, so a slow row never holds up the others.
    private var readsInFlight: [String: Int] = [:]
    /// Each refresh takes a number when it starts. A result is published only
    /// if it is newer than the one showing, so a slow old read can't overwrite
    /// a newer one. Kept per row, per path and for the time stamp.
    private var nextGeneration = 0
    private var rowGenerations: [String: Int] = [:]
    private var pathGeneration = -1
    private var helperPathGeneration = -1
    private var stampGeneration = -1
    private var timer: Timer?
    // Only read in deinit, to remove the observer.
    nonisolated(unsafe) private var activationObserver: (any NSObjectProtocol)?

    /// `local` and `asker` default to the live ones, both built on `defaults`,
    /// so the Local Network "asked" flag the asker writes is the one the
    /// source reads. A source or asker passed in is used as given.
    ///
    /// Every requirement needs its own ID: two with the same ID stop the app
    /// here (pass `id:` to tell them apart).
    public init(
        requirements: [PermissionRequirement],
        local: (any PermissionStatusSource)? = nil,
        helper: (any PermissionStatusSource)? = nil,
        asker: (any PermissionAsker)? = nil,
        pollInterval: TimeInterval = 2,
        defaults: UserDefaults = .standard
    ) {
        let duplicates = Self.duplicateIDs(in: requirements)
        precondition(
            duplicates.isEmpty,
            "PermissionCenter: requirement IDs must be unique; repeated: \(duplicates.joined(separator: ", ")). "
                + "Pass id: to tell them apart.")
        self.requirements = requirements
        self.local = local ?? LocalStatusSource(defaults: defaults)
        self.helper = helper
        self.asker = asker ?? LivePermissionAsker(defaults: defaults)
        self.pollInterval = pollInterval
        activationObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main
        ) { [weak self] _ in
            Task { @MainActor in await self?.refreshIfIdle() }
        }
    }

    deinit {
        // A leftover timer needs no teardown here: its closure holds `self` weakly
        // and invalidates the timer on its next tick once `self` is gone.
        if let activationObserver { NotificationCenter.default.removeObserver(activationObserver) }
    }

    /// The IDs used by more than one requirement, each once, in the order they
    /// first repeat. `init` stops on any; an app's test can check its list here.
    public static func duplicateIDs(in requirements: [PermissionRequirement]) -> [String] {
        var seen: Set<String> = []
        var repeated: [String] = []
        for requirement in requirements where !seen.insert(requirement.id).inserted {
            if !repeated.contains(requirement.id) { repeated.append(requirement.id) }
        }
        return repeated
    }

    public var requiredRequirements: [PermissionRequirement] { requirements.filter { !$0.isOptional } }
    public var optionalRequirements: [PermissionRequirement] { requirements.filter(\.isOptional) }

    /// Reads every requirement and publishes each result as it arrives, so a
    /// fast row doesn't wait for a slow one. When the local source reads its
    /// plain rows together (`readsPlainRowsTogether`, one child process with
    /// fresh reads on), they come from one read and show together; every other
    /// row is read on its own. Returns once every read is done.
    public func refresh() async {
        await refresh(requirements)
    }

    /// The person clicked Allow on a row. A helper's permission can't be asked
    /// from this process, so that row opens Settings instead, unless it is
    /// marked `helperCanAsk` and hasn't been asked yet: then the helper is asked
    /// (`PermissionAsker.askHelper`), and Settings opens only if it can't. A
    /// click on a row that is already asking does nothing, and neither does any
    /// ask (this app's or a helper's) while another ask runs.
    public func request(_ id: String) async {
        guard let requirement = requirements.first(where: { $0.id == id }), !asking.contains(id) else { return }
        switch requirement.origin {
        case .helper:
            // Only a row that has never been asked can show a dialog: macOS
            // doesn't ask again after a "No", so the rest go to Settings.
            guard requirement.helperCanAsk, statuses[id]?.overall == .notDetermined else {
                openPane(requirement)
                return
            }
            guard asking.isEmpty else { return }
            asking.insert(id)
            defer { asking.remove(id) }
            let taken = await asker.askHelper(requirement)
            // A cancelled task never got an answer from the person, so it isn't a "No".
            if !taken, !Task.isCancelled { openPane(requirement) }
            await refresh([requirement])
        case .local:
            // One dialog at a time, whoever asks: a second ask while another
            // row's dialog is up would stack two macOS dialogs.
            guard asking.isEmpty else { return }
            asking.insert(id)
            // Cleared once the row's new status shows, so the button doesn't
            // flash back to "Allow…" first. Only this row is read again: a
            // slow other row (the Local Network browse) must not keep the
            // spinner going after the answer is in.
            defer { asking.remove(id) }
            await asker.ask(requirement)
            if Self.askEndsInSettings.contains(requirement.permission) { notePaneOpened(requirement) }
            await refresh([requirement])
        }
    }

    /// The person clicked Open Settings on a row.
    public func openSettings(_ id: String) {
        guard let requirement = requirements.first(where: { $0.id == id }) else { return }
        openPane(requirement)
    }

    /// Opens `requirement`'s pane and says so.
    private func openPane(_ requirement: PermissionRequirement) {
        asker.openSettings(requirement.permission)
        notePaneOpened(requirement)
    }

    /// `requirement`'s pane is open: on `settingsPaneOpened`, and in `lastOpenedPane`.
    private func notePaneOpened(_ requirement: PermissionRequirement) {
        lastOpenedPane = requirement.id
        paneOpened.send(requirement.permission)
    }

    /// Starts polling for as long as at least one view holds a token. Polling
    /// stops soon after the last token ends: a tick already queued may still
    /// run one more refresh.
    public func beginLiveUpdates(_ token: UUID) {
        liveTokens.insert(token)
        guard timer == nil else { return }
        let timer = Timer(timeInterval: pollInterval, repeats: true) { [weak self] timer in
            guard let self else {
                timer.invalidate()
                return
            }
            Task { @MainActor in await self.refreshIfIdle() }
        }
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
        Task { await refreshIfIdle() }
    }

    /// Ends one view's hold on polling. See `beginLiveUpdates`.
    public func endLiveUpdates(_ token: UUID) {
        liveTokens.remove(token)
        guard liveTokens.isEmpty else { return }
        timer?.invalidate()
        timer = nil
    }

    /// A timer tick or app activation: read the rows that aren't being read
    /// already. A row still being read gets its answer from that read.
    private func refreshIfIdle() async {
        let idle = requirements.filter { readsInFlight[$0.id] == nil }
        guard !idle.isEmpty else { return }
        await refresh(idle)
    }

    /// One result of a refresh, published as soon as it arrives.
    private enum Update: Sendable {
        case row(id: String, status: RequirementStatus)
        /// The local rows with a plain check, from one read of a source that
        /// reads them together: with fresh reads on, one child per refresh.
        case plainRows(StatusReport)
        case responsiblePath(String?)
        /// The helper's rows and path, from one read of the helper.
        case helper(StatusReport)
    }

    private func refresh(_ rows: [PermissionRequirement]) async {
        let generation = nextGeneration
        nextGeneration += 1
        // A row counts as being read until its own answer arrives, not until
        // the whole refresh ends, so the next tick reads it again on time.
        var unanswered = Set(rows.map(\.id))
        for id in unanswered { readsInFlight[id, default: 0] += 1 }
        func answered(_ id: String) {
            guard unanswered.remove(id) != nil else { return }
            let left = (readsInFlight[id] ?? 1) - 1
            readsInFlight[id] = left > 0 ? left : nil
        }
        defer { for id in Array(unanswered) { answered(id) } }
        let local = local
        let helper = helper
        let localRows = rows.filter { if case .local = $0.origin { true } else { false } }
        // Together only where the source says one read is cheaper (a child
        // process per read); otherwise each row on its own, as fast as it answers.
        let together = local.readsPlainRowsTogether
        let plainRows = together ? localRows.filter(\.permission.hasPlainCheck) : []
        let separateRows = together ? localRows.filter { !$0.permission.hasPlainCheck } : localRows
        let helperRows = rows.filter { if case .helper = $0.origin { true } else { false } }
        await withTaskGroup(of: Update.self) { group in
            group.addTask { .responsiblePath(await local.responsiblePath()) }
            if !plainRows.isEmpty {
                group.addTask { .plainRows(await local.statuses(for: plainRows)) }
            }
            for row in separateRows {
                group.addTask { .row(id: row.id, status: await local.status(for: row)) }
            }
            if !helperRows.isEmpty {
                group.addTask {
                    guard let helper else {
                        let down = RequirementStatus(overall: .unknown, targets: [:], note: "The helper isn't running")
                        return .helper(StatusReport(statuses: Dictionary(
                            helperRows.map { ($0.id, down) }, uniquingKeysWith: { first, _ in first })))
                    }
                    return .helper(await helper.statuses(for: helperRows))
                }
            }
            for await update in group {
                apply(update, generation: generation)
                switch update {
                case .row(let id, _): answered(id)
                case .plainRows: plainRows.forEach { answered($0.id) }
                case .helper: helperRows.forEach { answered($0.id) }
                case .responsiblePath: break
                }
            }
        }
        // An older refresh finishing after a newer one leaves the stamp alone.
        guard generation > stampGeneration else { return }
        stampGeneration = generation
        lastRefreshed = Date()
    }

    private func apply(_ update: Update, generation: Int) {
        switch update {
        case .row(let id, let status):
            publish(status, for: id, generation: generation)
        case .plainRows(let report):
            // The path comes from its own read above.
            for (id, status) in report.statuses { publish(status, for: id, generation: generation) }
        case .responsiblePath(let path):
            guard generation > pathGeneration else { return }
            pathGeneration = generation
            if responsiblePath != path { responsiblePath = path }
        case .helper(let report):
            for (id, status) in report.statuses { publish(status, for: id, generation: generation) }
            guard generation > helperPathGeneration else { return }
            helperPathGeneration = generation
            if helperResponsiblePath != report.responsiblePath { helperResponsiblePath = report.responsiblePath }
        }
    }

    /// Shows `status` unless a newer read of the row already shows. An
    /// unchanged status isn't set again, so the views don't redraw for nothing.
    private func publish(_ status: RequirementStatus, for id: String, generation: Int) {
        guard generation > rowGenerations[id, default: -1] else { return }
        rowGenerations[id] = generation
        if statuses[id] != status { statuses[id] = status }
    }
}
