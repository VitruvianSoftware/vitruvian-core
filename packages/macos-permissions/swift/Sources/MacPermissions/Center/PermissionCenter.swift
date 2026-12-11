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
    @Published public private(set) var lastRefreshed: Date?

    private let local: any PermissionStatusSource
    private let helper: (any PermissionStatusSource)?
    private let asker: any PermissionAsker
    private let pollInterval: TimeInterval
    private var liveTokens: Set<UUID> = []
    /// How many refreshes are running now. Ticks skip when it isn't zero.
    private var refreshesInFlight = 0
    /// Each refresh takes a number when it starts; only a refresh newer than the
    /// last one applied may publish, so a slow old read can't overwrite a newer one.
    private var nextGeneration = 0
    private var lastAppliedGeneration = -1
    private var timer: Timer?
    // Only read in deinit, to remove the observer.
    nonisolated(unsafe) private var activationObserver: (any NSObjectProtocol)?

    public init(
        requirements: [PermissionRequirement],
        local: any PermissionStatusSource = LocalStatusSource(),
        helper: (any PermissionStatusSource)? = nil,
        asker: any PermissionAsker = LivePermissionAsker(),
        pollInterval: TimeInterval = 2
    ) {
        self.requirements = requirements
        self.local = local
        self.helper = helper
        self.asker = asker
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

    public var requiredRequirements: [PermissionRequirement] { requirements.filter { !$0.isOptional } }
    public var optionalRequirements: [PermissionRequirement] { requirements.filter(\.isOptional) }

    /// Reads every requirement at once and publishes the results.
    public func refresh() async {
        let generation = nextGeneration
        nextGeneration += 1
        refreshesInFlight += 1
        defer { refreshesInFlight -= 1 }
        let local = local
        let helper = helper
        let results = await withTaskGroup(of: (String, RequirementStatus).self) { group in
            for requirement in requirements {
                group.addTask {
                    switch requirement.origin {
                    case .local:
                        return (requirement.id, await local.status(for: requirement))
                    case .helper:
                        let status = await helper?.status(for: requirement)
                            ?? RequirementStatus(overall: .unknown, targets: [:], note: "The helper isn't running")
                        return (requirement.id, status)
                    }
                }
            }
            var all: [String: RequirementStatus] = [:]
            for await (id, status) in group { all[id] = status }
            return all
        }
        let path = await local.responsiblePath()
        // A refresh that started later has already published: this result is stale.
        guard generation > lastAppliedGeneration else { return }
        lastAppliedGeneration = generation
        statuses = results
        responsiblePath = path
        lastRefreshed = Date()
    }

    /// The person clicked Allow on a row. A helper's permission can't be asked
    /// from this process, so that row opens Settings instead.
    public func request(_ id: String) async {
        guard let requirement = requirements.first(where: { $0.id == id }) else { return }
        switch requirement.origin {
        case .helper:
            asker.openSettings(requirement.permission)
        case .local:
            await asker.ask(requirement)
            await refresh()
        }
    }

    /// The person clicked Open Settings on a row.
    public func openSettings(_ id: String) {
        guard let requirement = requirements.first(where: { $0.id == id }) else { return }
        asker.openSettings(requirement.permission)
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

    /// A timer tick or app activation: skip it if a refresh is already running.
    private func refreshIfIdle() async {
        guard refreshesInFlight == 0 else { return }
        await refresh()
    }
}
