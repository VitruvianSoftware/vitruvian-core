// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import Combine
import Foundation
import os
import VitruvianAtriumCore

/// The list of tools, kept current: fetched with its signature, verified,
/// remembered, and asked which tools from the catalog have a newer version.
///
/// It fetches when the person opens the catalog or presses Check for Updates
/// there, and, while at least one tool from the catalog is installed, at
/// launch and once a day after. With none installed it fetches nothing on
/// its own. Every one of those is the same fetch (`refresh`), one at a
/// time. Each fetch sends the ETag of the list it has, so an unchanged list
/// costs one small answer. The last list that verified is kept in the app's
/// support folder, with its signature and its ETag, and is verified again
/// whenever it is read.
@MainActor
package final class CatalogueWatch: ObservableObject {
    package enum State: Equatable, Sendable {
        /// Nothing fetched and nothing kept.
        case unknown
        /// A fetch is in flight and there is nothing to show yet.
        case loading
        /// A list that verified.
        case ready(Catalogue)
        /// The list could not be fetched, and none was kept.
        case unreachable
        /// A list was fetched and its signature is not ours, or it is older
        /// than one accepted before.
        case notOurs
    }

    /// What the last check the person asked for came to (`checkNow`).
    package enum Checked: Equatable, Sendable {
        /// The list was fetched and verified, or is unchanged since the one
        /// kept: the rows now say which tools have a newer version.
        case done
        /// The list could not be fetched. The one kept from before, if any,
        /// is still used.
        case unreachable
        /// The list fetched is not signed with the app's key, or is older
        /// than one accepted before. It is not used.
        case notOurs
    }

    package struct Parts {
        package var fetcher: any CatalogueFetching
        package var source: CatalogueSource
        package var clock: any ToolClock
        /// The file the last list that verified is kept in; nil keeps none.
        package var kept: URL?
        /// This app's version, as `CFBundleShortVersionString` gives it.
        package var appVersion: String
        /// The tools the person added, as the store lists them.
        package var listed: @MainActor () -> [ExternalToolStore.Listed]
        package var toMain: @Sendable (@escaping @Sendable @MainActor () -> Void) -> Void

        package init(fetcher: any CatalogueFetching, source: CatalogueSource, clock: any ToolClock, kept: URL?,
                     appVersion: String, listed: @escaping @MainActor () -> [ExternalToolStore.Listed],
                     toMain: @escaping @Sendable (@escaping @Sendable @MainActor () -> Void) -> Void) {
            self.fetcher = fetcher
            self.source = source
            self.clock = clock
            self.kept = kept
            self.appVersion = appVersion
            self.listed = listed
            self.toMain = toMain
        }

        @MainActor package static var live: Parts {
            Parts(fetcher: URLSessionCatalogueFetcher(), source: CatalogueSource.inUse, clock: SystemToolClock.shared,
                  kept: ToolFolders.live?.root.appendingPathComponent(CatalogueWatch.keptFileName),
                  appVersion: AppInfo.version, listed: { ExternalToolStore.shared.listed },
                  toMain: { work in DispatchQueue.main.async { MainActor.assumeIsolated { work() } } })
        }
    }

    /// How long between two fetches made on the app's own: a day of the Mac
    /// being awake, as `SystemToolClock` counts.
    package static let day: TimeInterval = 86_400
    /// The file in the app's support folder the last list is kept in.
    package static let keptFileName = "Catalog.json"

    package static let shared = CatalogueWatch(parts: .live)

    @Published package private(set) var state: State = .unknown
    /// True while a fetch is in flight, whoever started it.
    @Published package private(set) var checking = false
    /// What the last check the person asked for came to, until the page
    /// opens again or a fetch the app makes on its own ends; nil before
    /// one has finished.
    @Published package private(set) var checked: Checked?

    private let parts: Parts
    /// The last list that verified: its bytes, its signature and its ETag.
    private var last: Kept?
    /// True from the person's press until the fetch that answers it ends.
    private var asked = false
    private var daily: (any ToolTimer)?

    package init(parts: Parts) {
        self.parts = parts
    }

    /// At launch: reads the list kept from before, fetches a new one when a
    /// tool from the catalog is installed, and does the same once a day.
    package func start() {
        if let (file, catalogue) = Self.readKept(at: parts.kept, source: parts.source) {
            last = file
            state = .ready(catalogue)
        }
        if watchesSomething { refresh() }
        scheduleDaily()
    }

    /// The list kept from the last launch, verified again, or nil when none
    /// is kept or it no longer verifies.
    package static func keptCatalogue(at kept: URL?, source: CatalogueSource) -> Catalogue? {
        readKept(at: kept, source: source)?.1
    }

    private static func readKept(at kept: URL?, source: CatalogueSource) -> (Kept, Catalogue)? {
        guard let kept, let data = FileManager.default.contents(atPath: kept.path),
              let file = try? JSONDecoder().decode(Kept.self, from: data),
              CatalogueSigning.verify(file.list, signatureFile: file.signature, publicKey: source.publicKey),
              let catalogue = Catalogue.read(file.list, permits: source.permits) else { return nil }
        return (file, catalogue)
    }

    /// The person's Check for Updates: the same fetch as at launch, once a
    /// day and when the page opens, with its signature checked the same
    /// way. A press while a fetch is in flight starts nothing: that fetch
    /// answers it. It counts as the day's fetch, so the daily one comes a
    /// day after it.
    package func checkNow() {
        asked = true
        checked = nil
        scheduleDaily()
        refresh()
    }

    /// Forgets what the last check came to: the page's line answers a press,
    /// and goes when the page is opened again.
    package func forgetCheck() {
        checked = nil
    }

    /// Fetches the list now, unless a fetch is already in flight.
    package func refresh() {
        guard !checking else { return }
        checking = true
        if last == nil { state = .loading }
        let list = Buffer(limit: Catalogue.mostBytes)
        let toMain = parts.toMain
        parts.fetcher.fetch(
            CatalogueRequest(url: parts.source.list, etag: last?.etag, limit: Catalogue.mostBytes),
            permits: { [source = parts.source] in source.permits($0) }, body: { list.append($0) },
            done: { response in
                toMain { [weak self] in self?.listArrived(response, list.data) }
            })
    }

    /// The entries this app can install.
    package var entries: [CatalogueEntry] {
        guard case .ready(let catalogue) = state else { return [] }
        return catalogue.installable(appVersion: parts.appVersion)
    }

    /// The newer version the catalog lists of a tool the person added, or
    /// nil. A tool installed from the catalog is compared at the version it
    /// was installed at (`ToolRecord.catalogue`). One added from a folder is
    /// matched by its id and compared at the version the person agreed to:
    /// updating it from the catalog moves it onto the catalog. The same
    /// version, or an older one, is never offered.
    ///
    /// A tool whose id the catalog no longer lists, and that an entry names
    /// as one it replaces (`CatalogueEntry.replaces`), is offered that
    /// entry, whatever its version: it is the same tool under its new name,
    /// and the old name gets no more updates. Not when a tool with the new
    /// id is added already: the person has both, and each stays as it is.
    package func update(for listed: ExternalToolStore.Listed) -> CatalogueEntry? {
        guard let installed = Self.comparedVersion(of: listed) else { return nil }
        let entries = entries
        if entries.contains(where: { $0.id == listed.id }) {
            return entries.first { $0.id == listed.id && Catalogue.isNewer($0.version, than: installed) }
        }
        let added = Set(parts.listed().map(\.id))
        return entries.first { $0.replaces.contains(listed.id) && !added.contains($0.id) }
    }

    /// The version an added tool is compared with the catalog at; nil for
    /// one that is never compared. A tool from the catalog is compared at
    /// the entry it came from, when that entry is its own id. One added from
    /// a folder is compared at the version the person agreed to, unless it
    /// is held back: its copy is then no version they agreed to, and only
    /// its folder brings it back.
    package static func comparedVersion(of listed: ExternalToolStore.Listed) -> String? {
        guard let origin = listed.record.catalogue else {
            return listed.isHeld ? nil : listed.record.agreement.version
        }
        return origin.id == listed.id.rawValue ? origin.version : nil
    }

    // MARK: - Fetching

    private var watchesSomething: Bool {
        parts.listed().contains { $0.record.catalogue != nil }
    }

    private func scheduleDaily() {
        daily?.cancel()
        daily = parts.clock.after(Self.day) { [weak self] in
            guard let self else { return }
            if watchesSomething { refresh() }
            scheduleDaily()
        }
    }

    private func listArrived(_ response: CatalogueResponse, _ data: Data) {
        switch response {
        case .notModified:
            guard let last else { return failed() }
            accept(list: last.list, signature: last.signature, etag: last.etag)
        case .complete(let etag):
            let signature = Buffer(limit: CatalogueSigning.signatureFileBytes)
            let toMain = parts.toMain
            parts.fetcher.fetch(
                CatalogueRequest(url: parts.source.signature, limit: CatalogueSigning.signatureFileBytes),
                permits: { [source = parts.source] in source.permits($0) }, body: { signature.append($0) },
                done: { response in
                    toMain { [weak self] in
                        guard case .complete = response else {
                            self?.failed()
                            return
                        }
                        self?.accept(list: data, signature: signature.data, etag: etag)
                    }
                })
        case .stopped, .failed:
            failed()
        }
    }

    /// Verifies a list, and takes it when it is ours and no older than the
    /// last one taken.
    private func accept(list: Data, signature: Data, etag: String?) {
        guard CatalogueSigning.verify(list, signatureFile: signature, publicKey: parts.source.publicKey) else {
            state = .notOurs
            return finished(.notOurs)
        }
        guard let catalogue = Catalogue.read(list, permits: parts.source.permits) else {
            failed()
            return
        }
        if let before = last.flatMap({ Catalogue.read($0.list, permits: parts.source.permits) }),
           catalogue.generated < before.generated {
            state = .notOurs
            return finished(.notOurs)
        }
        let file = Kept(list: list, signature: signature, etag: etag)
        if file != last, let kept = parts.kept, let data = try? JSONEncoder().encode(file),
           PrivateFileStore.createDirectory(at: kept.deletingLastPathComponent(),
                                            container: kept.deletingLastPathComponent()) {
            _ = PrivateFileStore.write(data, to: kept)
        }
        last = file
        state = .ready(catalogue)
        finished(.done)
    }

    /// A fetch that did not work: the list kept from before stays.
    private func failed() {
        defer { finished(.unreachable) }
        if case .ready = state { return }
        state = last.flatMap { Catalogue.read($0.list, permits: parts.source.permits) }.map(State.ready) ?? .unreachable
    }

    /// The fetch in flight has ended: another may start, and a press it
    /// answers is told what it came to. A fetch nobody pressed for takes
    /// the last answer away, since the list may no longer match it.
    private func finished(_ outcome: Checked) {
        checking = false
        checked = asked ? outcome : nil
        asked = false
    }

    /// The list as it is kept: its bytes and signature in base64, and the
    /// ETag that came with it.
    private struct Kept: Codable, Equatable {
        let list: Data
        let signature: Data
        let etag: String?
    }

    /// Bytes as they arrive, no more than `limit`.
    private final class Buffer: @unchecked Sendable {
        private let lock = NSLock()
        private let limit: Int
        private var bytes = Data()

        init(limit: Int) {
            self.limit = limit
        }

        func append(_ chunk: Data) -> Bool {
            lock.lock()
            defer { lock.unlock() }
            guard bytes.count + chunk.count <= limit else { return false }
            bytes.append(chunk)
            return true
        }

        var data: Data {
            lock.lock()
            defer { lock.unlock() }
            return bytes
        }
    }
}
