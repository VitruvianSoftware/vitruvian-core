// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import Foundation
import VitruvianToolKit
import VitruvianToolProtocol

/// The two pages the app draws for the tool, as pure functions of what the
/// tool knows. The island page lists the watched repositories and the
/// person's pull requests; the Settings panel is the account. Every word
/// is `Words`, so the app draws the person's language.
public enum Pages {
    // The ids the events name.
    public static let backButton = "back"
    public static let refreshButton = "refresh"
    public static let rerunButton = "rerun"
    public static let repoRerunButton = "repoRerun"
    public static let pullsList = "pulls"
    public static let reviewsList = "reviews"
    public static let deploymentsList = "deployments"
    public static let checksList = "checks"
    public static let islandActionsBar = "islandActions"
    public static let deploymentActionsBar = "deploymentActions"
    public static let deploymentCommentField = "deploymentComment"
    public static let approveDeploymentButton = "approveDeployment"
    public static let rejectDeploymentButton = "rejectDeployment"
    public static let confirmRejectDeploymentButton = "confirmRejectDeployment"
    public static let cancelRejectDeploymentButton = "cancelRejectDeployment"
    public static let openDeploymentButton = "openDeployment"
    public static let pullActionsBar = "pullActions"
    public static let pullCommentField = "pullComment"
    public static let approvePullButton = "approvePull"
    public static let requestChangesButton = "requestChanges"
    public static let markReadyButton = "markReady"
    public static let enqueuePullButton = "enqueuePull"
    public static let autoMergePullButton = "autoMergePull"
    public static let mergePullButton = "mergePull"
    public static let confirmMergePullButton = "confirmMergePull"
    public static let cancelMergePullButton = "cancelMergePull"
    public static let rerunPullButton = "rerunPull"
    public static let openPullFilesButton = "openPullFiles"
    public static let openPullGitHubButton = "openPullGitHub"
    public static let useCLIButton = "useCLI"
    public static let tokenField = "token"
    public static let useCodeButton = "useCode"
    public static let cancelButton = "cancel"
    public static let signOutButton = "signOut"
    public static let repoPicker = "repoPicker"
    public static let openRepoButton = "openRepo"
    /// Opens the person's pull requests on GitHub, as the `openPulls`
    /// command does: the island's Tools grid leaves an extension's commands
    /// to its own page.
    public static let openPullsButton = "openPulls"
    public static let queueList = "queue"
    public static let branchChecksList = "branchChecks"
    public static let copyCodeButton = "copyCode"
    /// Where a classic token is made, with what the tool reads filled in:
    /// `repo` and `workflow`, as the app's GitHub feature asked, and
    /// `read:org`, without which `GET /user/teams` is refused and a review
    /// asked of the person's team is missed.
    public static let newTokenURL =
        "https://github.com/settings/tokens/new?description=Vitruvian%20Desktop&scopes=repo,workflow,read:org"
    /// The newest pull requests a page lists, the most checks a pull request
    /// page lists, and the most of a title it shows: a page is at most
    /// 256 KB and a list 200 rows, and each row's standing is in fifteen
    /// languages.
    public static let maxPullRows = 100
    public static let maxCheckRows = 150
    public static let maxTitleLength = 120
    /// The most merge-queue entries a page lists, and the most repositories
    /// the picker offers (the protocol's limit on a choice).
    public static let maxQueueRows = 50
    public static let maxPickerOptions = UILimits.maxChoiceOptions

    /// The SF Symbol for a colour.
    public static func icon(for verdict: Verdict) -> String {
        switch verdict {
        case .green: return "checkmark.circle.fill"
        case .amber: return "clock.fill"
        case .red: return "xmark.circle.fill"
        case .grey: return "circle.dashed"
        }
    }

    // A row's id is a name the protocol will read: letters, digits, hyphen
    // and underscore in parts joined by dots, at most
    // `ManifestLimits.maxNameLength` long. The app draws none of a page with
    // one id that is not (1.0.0 sent `repo:acme/web` and `pr:acme/web#2`,
    // and the island page was a spinner for ever). So an owner, a name and a
    // check key are each written with `_` as `__`, `.` as `_d` and `:` as
    // `_c`, which leaves no dot or colon in a part and reads back exactly.

    /// A repository row's id, and the repository it names.
    public static func repoRow(_ repo: RepoKey) -> String {
        named("repo.\(part(repo.owner)).\(part(repo.name))", else: "repo.x\(mark(repo.fullName))")
    }

    public static func repo(ofRow id: String) -> RepoKey? {
        let parts = id.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 3, parts[0] == "repo", let owner = written(parts[1]), let name = written(parts[2])
        else { return nil }
        return RepoKey(fullName: "\(owner)/\(name)")
    }

    /// A pull request row's id, and what it names.
    public static func pullRow(_ repo: RepoKey, _ number: Int) -> String {
        named("pr.\(part(repo.owner)).\(part(repo.name)).\(number)", else: "pr.x\(mark(repo.fullName)).\(number)")
    }

    public static func pull(ofRow id: String) -> (repo: RepoKey, number: Int)? {
        let parts = id.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 4, parts[0] == "pr", let owner = written(parts[1]), let name = written(parts[2]),
              let repo = RepoKey(fullName: "\(owner)/\(name)"), let number = Int(parts[3]) else { return nil }
        return (repo, number)
    }

    /// A pull request detail row's id, and what it names.
    public static func pullDetailRow(_ repo: RepoKey, _ number: Int) -> String {
        named("prdetail.\(part(repo.owner)).\(part(repo.name)).\(number)",
              else: "prdetail.x\(mark(repo.fullName)).\(number)")
    }

    public static func pullDetail(ofRow id: String) -> (repo: RepoKey, number: Int)? {
        let parts = id.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 4, parts[0] == "prdetail", let owner = written(parts[1]), let name = written(parts[2]),
              let repo = RepoKey(fullName: "\(owner)/\(name)"), let number = Int(parts[3]) else { return nil }
        return (repo, number)
    }

    /// A check run row's id, and what it names.
    public static func checkRow(_ repo: RepoKey, _ number: Int, _ runID: String) -> String {
        named("check.\(part(repo.owner)).\(part(repo.name)).\(number).\(part(runID))",
              else: "check.x\(mark(repo.fullName)).\(number).x\(mark(runID))")
    }

    public static func check(ofRow id: String) -> (repo: RepoKey, number: Int, runID: String)? {
        let parts = id.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 5, parts[0] == "check", let owner = written(parts[1]), let name = written(parts[2]),
              let repo = RepoKey(fullName: "\(owner)/\(name)"), let number = Int(parts[3]),
              let runID = written(parts[4]) else { return nil }
        return (repo, number, runID)
    }

    /// A deployment approval row's id, and what it names.
    public static func deploymentRow(_ repo: RepoKey, _ runID: Int64) -> String {
        named("deploy.\(part(repo.owner)).\(part(repo.name)).\(runID)",
              else: "deploy.x\(mark(repo.fullName)).\(runID)")
    }

    public static func deployment(ofRow id: String) -> (repo: RepoKey, runID: Int64)? {
        let parts = id.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 4, parts[0] == "deploy", let owner = written(parts[1]), let name = written(parts[2]),
              let repo = RepoKey(fullName: "\(owner)/\(name)"), let runID = Int64(parts[3]) else { return nil }
        return (repo, runID)
    }

    /// A deployment detail header row's id, and what it names.
    public static func deploymentDetailRow(_ repo: RepoKey, _ runID: Int64) -> String {
        named("deploydetail.\(part(repo.owner)).\(part(repo.name)).\(runID)",
              else: "deploydetail.x\(mark(repo.fullName)).\(runID)")
    }

    public static func deploymentDetail(ofRow id: String) -> (repo: RepoKey, runID: Int64)? {
        let parts = id.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 4, parts[0] == "deploydetail", let owner = written(parts[1]), let name = written(parts[2]),
              let repo = RepoKey(fullName: "\(owner)/\(name)"), let runID = Int64(parts[3]) else { return nil }
        return (repo, runID)
    }

    /// A repository's header row on its own page, and the repository it names.
    public static func repoDetailRow(_ repo: RepoKey) -> String {
        named("repodetail.\(part(repo.owner)).\(part(repo.name))", else: "repodetail.x\(mark(repo.fullName))")
    }

    public static func repoDetail(ofRow id: String) -> RepoKey? {
        let parts = id.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 3, parts[0] == "repodetail", let owner = written(parts[1]), let name = written(parts[2])
        else { return nil }
        return RepoKey(fullName: "\(owner)/\(name)")
    }

    /// A default-branch check row's id, and what it names.
    public static func branchCheckRow(_ repo: RepoKey, _ runID: String) -> String {
        named("branchcheck.\(part(repo.owner)).\(part(repo.name)).\(part(runID))",
              else: "branchcheck.x\(mark(repo.fullName)).x\(mark(runID))")
    }

    public static func branchCheck(ofRow id: String) -> (repo: RepoKey, runID: String)? {
        let parts = id.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 4, parts[0] == "branchcheck", let owner = written(parts[1]), let name = written(parts[2]),
              let repo = RepoKey(fullName: "\(owner)/\(name)"), let runID = written(parts[3]) else { return nil }
        return (repo, runID)
    }

    /// A merge-queue entry's row id, and what it names.
    public static func queueRow(_ repo: RepoKey, _ number: Int) -> String {
        named("queue.\(part(repo.owner)).\(part(repo.name)).\(number)", else: "queue.x\(mark(repo.fullName)).\(number)")
    }

    public static func queueEntry(ofRow id: String) -> (repo: RepoKey, number: Int)? {
        let parts = id.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 4, parts[0] == "queue", let owner = written(parts[1]), let name = written(parts[2]),
              let repo = RepoKey(fullName: "\(owner)/\(name)"), let number = Int(parts[3]) else { return nil }
        return (repo, number)
    }

    /// The row under a long merge queue that opens the queue on GitHub.
    public static func queuePageRow(_ repo: RepoKey) -> String {
        named("mergequeue.\(part(repo.owner)).\(part(repo.name))", else: "mergequeue.x\(mark(repo.fullName))")
    }

    public static func queuePage(ofRow id: String) -> RepoKey? {
        let parts = id.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 3, parts[0] == "mergequeue", let owner = written(parts[1]), let name = written(parts[2])
        else { return nil }
        return RepoKey(fullName: "\(owner)/\(name)")
    }

    /// `id` when the protocol will read it, or `short`: a repository whose
    /// name is too long for an id still has a row, and a tap on it does
    /// nothing, where an id that is not well formed would cost the page.
    private static func named(_ id: String, else short: String) -> String {
        ManifestRules.isWellFormedName(id) ? id : short
    }

    /// One part of an id, from an owner, a name or a check key.
    private static func part(_ name: String) -> String {
        name.replacingOccurrences(of: "_", with: "__")
            .replacingOccurrences(of: ".", with: "_d")
            .replacingOccurrences(of: ":", with: "_c")
    }

    /// The owner, name or check key a part was written from, or nil when it is none.
    private static func written(_ part: Substring) -> String? {
        var name = ""
        var escaped = false
        for character in part {
            if escaped {
                switch character {
                case "_": name.append("_")
                case "d": name.append(".")
                case "c": name.append(":")
                default: return nil
                }
                escaped = false
            } else if character == "_" {
                escaped = true
            } else {
                name.append(character)
            }
        }
        return escaped || name.isEmpty ? nil : name
    }

    /// Sixteen hex digits that stand for a name too long to write out: the
    /// same for the same name every time, so a row keeps its id from page to
    /// page (FNV-1a, 64 bits).
    private static func mark(_ name: String) -> String {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in name.utf8 {
            hash ^= UInt64(byte)
            hash = hash &* 0x0000_0100_0000_01b3
        }
        let digits = String(hash, radix: 16)
        return String(repeating: "0", count: 16 - digits.count) + digits
    }

    // MARK: The island

    private static func reviewStanding(for state: ReviewState) -> String {
        switch state {
        case .approved: return "approved"
        case .changesRequested: return "changesRequested"
        case .pending: return "reviewPending"
        }
    }

    private static func checkStanding(for check: CheckRun, verdict: Verdict) -> String? {
        if check.status.isAwaitingApproval, verdict != .red { return "awaitingApproval" }
        switch verdict {
        case .red: return "checkFailed"
        case .amber: return "checkRunning"
        case .green: return "checkPassed"
        case .grey: return nil
        }
    }

    private static func checkIcon(for check: CheckRun, verdict: Verdict) -> String {
        if check.status.isAwaitingApproval, verdict != .red { return "hand.raised.fill" }
        return icon(for: verdict)
    }

    private static func checkOrder(_ verdict: Verdict) -> Int {
        switch verdict {
        case .red: return 0
        case .amber: return 1
        case .green: return 2
        case .grey: return 3
        }
    }

    /// Failing first, then running, then passed, then grey; by name, then key.
    public static func sortedChecks(_ checks: some Sequence<CheckRun>) -> [CheckRun] {
        checks.sorted { lhs, rhs in
            let leftOrder = checkOrder(Verdicts.verdict(for: [lhs]))
            let rightOrder = checkOrder(Verdicts.verdict(for: [rhs]))
            if leftOrder != rightOrder { return leftOrder < rightOrder }
            if lhs.name != rhs.name { return lhs.name < rhs.name }
            return lhs.key < rhs.key
        }
    }

    /// The watched repository the island's picker, its merge queue and its
    /// Open in GitHub button are about: `focus` when it is watched, else
    /// the first.
    public static func focused(_ summary: GitHubSummary, focus: RepoKey?) -> GitHubSummary.Repository? {
        summary.repositories.first { $0.repo == focus } ?? summary.repositories.first
    }

    /// `https://github.com/owner/name`.
    public static func webURL(_ repo: RepoKey) -> String { "https://github.com/\(repo.fullName)" }

    /// `Updated at 13:46:40`, the time written as each language writes it,
    /// with seconds, in `timeZone`.
    public static func lastUpdatedText(_ date: Date, timeZone: TimeZone = .current) -> UIText {
        Words.format("lastUpdatedFormat") { language in
            let formatter = DateFormatter()
            formatter.locale = Locale(identifier: language)
            formatter.timeZone = timeZone
            formatter.dateStyle = .none
            formatter.timeStyle = .medium
            return formatter.string(from: date)
        }
    }

    /// The island page. `focus` is the repository picked; `offersPicker`
    /// says the app draws a `choice` (3.48 and later), and with more than
    /// one repository watched the page offers one. `lastUpdated` is when
    /// GitHub was last read.
    public static func island(summary: GitHubSummary, auth: AuthState, focus: RepoKey? = nil,
                              offersPicker: Bool = false, offersActions: Bool = false,
                              offersRichRows: Bool = false, lastUpdated: Date? = nil,
                              timeZone: TimeZone = .current) -> UITree {
        guard auth.isSignedIn else {
            return UITree {
                text(Words.text("notSignedInIsland"), style: .secondary)
                if case .failed(let failure) = auth { text(failureText(failure), style: .caption) }
            }
        }
        let focused = focused(summary, focus: focus)
        let pickable = summary.repositories.map(\.repo)
            .filter { $0.fullName.unicodeScalars.count <= UILimits.maxChoiceValueLength }
            .prefix(maxPickerOptions)
        let hasFailedRuns = summary.repositories.contains(where: { !$0.failedRunIDs.isEmpty })
        return UITree {
            if offersPicker, let focused, pickable.count > 1 {
                // A value past the choice's limit would cost the whole page,
                // so a name that long is shown cut, as a row nobody picks.
                choice(repoPicker, title: Words.text("repository"), value: pickerValue(focused.repo),
                       options: pickable.map { UIChoiceOption(value: $0.fullName, title: .plain($0.fullName)) })
            }
            for repository in summary.repositories {
                row(repoRow(repository.repo), .plain(repository.repo.fullName),
                    subtitle: repository.passed + repository.failed + repository.running == 0
                        ? Words.text("noChecks")
                        : Words.format("checksFormat", String(repository.passed), String(repository.failed),
                                       String(repository.running)),
                    icon: icon(for: repository.verdict),
                    trailing: repository.branchAndHead.map { .plain(String($0.prefix(maxTitleLength))) })
            }
            if !summary.pendingDeployments.isEmpty {
                heading(Words.format("deploymentApprovalsFormat", String(summary.pendingDeployments.count)))
                list(deploymentsList, deploymentRows(summary.pendingDeployments, offersRichRows: offersRichRows))
            } else if summary.awaitingApproval {
                text(Words.text("awaitingApproval"), style: .caption)
            }
            if let focused { mergeQueueBlocks(focused.repo, focused.mergeQueue) }
            if !summary.reviewsRequested.isEmpty {
                heading(Words.format("needsYourReviewFormat", String(summary.reviewsRequested.count)))
                list(reviewsList, summary.reviewsRequested.prefix(maxPullRows).map { row in
                    let pull = row.pullRequest
                    return UIListRow(id: pullRow(row.repo, pull.number),
                                     title: .plain("#\(pull.number) \(pull.title.prefix(maxTitleLength))"),
                                     subtitle: .plain("\(row.repo.fullName) · @\(pull.author)"),
                                     icon: icon(for: row.verdict),
                                     trailing: Words.text("reviewAction"),
                                     emphasis: offersRichRows ? true : nil)
                })
            }
            let remainingPulls = summary.otherPullRequests
            if summary.reviewsRequested.isEmpty || !remainingPulls.isEmpty {
                heading(Words.text("pullRequests"))
                if remainingPulls.isEmpty {
                    text(Words.text("noPulls"), style: .secondary)
                } else {
                    list(pullsList, remainingPulls.prefix(maxPullRows).map { row in
                        let pull = row.pullRequest
                        let standing = reviewStanding(for: pull.reviewState)
                        let queueBadge: UIText? = offersRichRows
                            ? pull.mergeQueue.flatMap { $0.position.map { .plain("#\($0)") } }
                            : nil
                        return UIListRow(id: pullRow(row.repo, pull.number),
                                         title: .plain("#\(pull.number) \(pull.title.prefix(maxTitleLength))"),
                                         subtitle: .plain("\(row.repo.fullName) · @\(pull.author)"),
                                         icon: icon(for: row.verdict),
                                         trailing: Words.text(pull.isDraft ? "draft" : standing),
                                         badge: queueBadge)
                    })
                }
            }
            if offersActions {
                actions(islandActionsBar, items: islandActionItems(hasFocused: focused != nil,
                                                                   hasFailedRuns: hasFailedRuns))
            } else {
                button(openPullsButton, Words.text("openMyPulls"))
                button(refreshButton, Words.text("refresh"))
                if focused != nil { button(openRepoButton, Words.text("openInGitHub")) }
                if hasFailedRuns { button(rerunButton, Words.text("rerunFailed"), style: .destructive) }
            }
            if let lastUpdated { text(lastUpdatedText(lastUpdated, timeZone: timeZone), style: .caption) }
        }
    }

    private static func deploymentRows(_ runs: [WaitingDeploymentRun], offersRichRows: Bool) -> [UIListRow] {
        runs.prefix(maxPullRows).map { run in
            let context = run.environmentSummary.isEmpty ? (run.headBranch ?? "") : run.environmentSummary
            let subtitle = context.isEmpty ? run.repo.fullName : "\(run.repo.fullName) · \(context)"
            return UIListRow(
                id: deploymentRow(run.repo, run.runID),
                title: .plain(String(run.name.prefix(maxTitleLength))),
                subtitle: .plain(String(subtitle.prefix(maxTitleLength))),
                icon: "hand.raised.fill",
                trailing: Words.text(run.canApprove ? "approve" : "awaitingApproval"),
                emphasis: offersRichRows && run.canApprove ? true : nil)
        }
    }

    private static func islandActionItems(hasFocused: Bool, hasFailedRuns: Bool) -> [UIAction] {
        var items = [
            UIAction(id: refreshButton, title: Words.text("refresh"), icon: "arrow.clockwise"),
            UIAction(id: openPullsButton, title: Words.text("openMyPulls"), icon: "arrow.triangle.pull"),
        ]
        if hasFocused {
            items.append(UIAction(id: openRepoButton, title: Words.text("openInGitHub"), icon: "arrow.up.right"))
        }
        if hasFailedRuns {
            items.append(UIAction(id: rerunButton, title: Words.text("rerunFailed"), icon: "arrow.clockwise.circle",
                                  style: .destructive))
        }
        return items
    }

    /// The picker's value for a repository: its name, or, past what a
    /// choice's value may hold, the name cut short with an ellipsis.
    static func pickerValue(_ repo: RepoKey) -> String {
        let name = repo.fullName
        guard name.unicodeScalars.count > UILimits.maxChoiceValueLength else { return name }
        return String(String.UnicodeScalarView(name.unicodeScalars.prefix(UILimits.maxChoiceValueLength - 1))) + "…"
    }

    private static func queueStanding(for state: MergeQueueEntryState) -> (word: String, icon: String) {
        switch state {
        case .queued: return ("queueQueued", "clock")
        case .awaitingChecks: return ("queueAwaitingChecks", "clock.fill")
        case .mergeable: return ("queueMergeable", "checkmark.circle.fill")
        case .unmergeable: return ("queueUnmergeable", "xmark.circle.fill")
        case .locked: return ("queueLocked", "lock.fill")
        case .other: return ("queueQueued", "circle.dashed")
        }
    }

    /// A repository's merge queue: a heading, then its entries in queue
    /// order or a line that it is empty; nothing when the branch has no
    /// queue, or GitHub did not say.
    @UITreeBuilder
    static func mergeQueueBlocks(_ repo: RepoKey, _ queue: MergeQueue?) -> [UIBlock] {
        if let queue {
            heading(Words.text("mergeQueue"))
            if queue.entries.isEmpty {
                text(Words.text("mergeQueueEmpty"), style: .secondary)
            } else {
                list(queueList, queueRows(repo, queue))
            }
        }
    }

    static func queueRows(_ repo: RepoKey, _ queue: MergeQueue) -> [UIListRow] {
        let ordered = queue.ordered
        var rows = ordered.prefix(maxQueueRows).map { entry -> UIListRow in
            let standing = queueStanding(for: entry.state)
            let subtitle: UIText?
            switch (entry.position, entry.author.isEmpty) {
            case (let position?, false):
                subtitle = Words.format("queueEntryFormat", String(position), entry.author)
            case (let position?, true):
                subtitle = Words.format("mergeQueuePositionFormat", String(position))
            case (nil, false):
                subtitle = .plain("@\(entry.author)")
            case (nil, true):
                subtitle = nil
            }
            return UIListRow(id: queueRow(repo, entry.number),
                             title: .plain("#\(entry.number) \(entry.title.prefix(maxTitleLength))"),
                             subtitle: subtitle, icon: standing.icon, trailing: Words.text(standing.word))
        }
        let overflow = ordered.count - maxQueueRows
        if overflow > 0 {
            rows.append(UIListRow(id: queuePageRow(repo),
                                  title: Words.format("moreChecksOnGitHubFormat", String(overflow)),
                                  icon: "arrow.up.right"))
        }
        return rows
    }

    /// One repository's default branch, one step in from the island page:
    /// its head, any pending deployment approvals, its merge queue, and its
    /// checks, failing first. The header row opens the repository's Actions page.
    public static func repoDetail(repo: RepoKey, state: RepoState?) -> UITree {
        let summary = GitHubSummary(states: state.map { [repo: $0] } ?? [:], watched: [repo]).repositories.first
        let sorted = sortedChecks(state.map { Array($0.checks.values) } ?? [])
        var rows = sorted.prefix(maxCheckRows).map { check in
            let verdict = Verdicts.verdict(for: [check])
            return UIListRow(id: branchCheckRow(repo, check.key),
                             title: .plain(String(check.name.prefix(maxTitleLength))),
                             icon: checkIcon(for: check, verdict: verdict),
                             trailing: checkStanding(for: check, verdict: verdict).map(Words.text))
        }
        let overflow = sorted.count - maxCheckRows
        if overflow > 0 {
            rows.append(UIListRow(id: repoDetailRow(repo),
                                  title: Words.format("moreChecksOnGitHubFormat", String(overflow)),
                                  icon: "arrow.up.right"))
        }
        let pendingDeployments = state?.pendingDeployments ?? []
        return UITree {
            button(backButton, Words.text("back"))
            row(repoDetailRow(repo), .plain(repo.fullName),
                subtitle: summary?.branchAndHead.map { .plain(String($0.prefix(maxTitleLength))) },
                icon: icon(for: summary?.verdict ?? .grey),
                trailing: Words.text("openInGitHub"))
            if !pendingDeployments.isEmpty {
                heading(Words.format("deploymentApprovalsFormat", String(pendingDeployments.count)))
                list(deploymentsList, deploymentRows(pendingDeployments, offersRichRows: false))
            }
            mergeQueueBlocks(repo, state?.mergeQueue)
            heading(Words.text("checks"))
            if rows.isEmpty {
                text(Words.text("noChecks"), style: .secondary)
            } else {
                list(branchChecksList, rows)
            }
            if !(summary?.failedRunIDs.isEmpty ?? true) {
                button(repoRerunButton, Words.text("rerunFailed"), style: .destructive)
            }
        }
    }

    /// One waiting deployment run's detail & approval controls.
    public static func deploymentDetail(run: WaitingDeploymentRun, commentDraft: String = "",
                                        confirmingReject: Bool = false, offersActions: Bool = false) -> UITree {
        let subtitle = run.headBranch.map { "\(run.repo.fullName) · \($0)" } ?? run.repo.fullName
        return UITree {
            button(backButton, Words.text("back"))
            row(deploymentDetailRow(run.repo, run.runID),
                .plain(String(run.name.prefix(maxTitleLength))),
                subtitle: .plain(String(subtitle.prefix(maxTitleLength))),
                icon: "hand.raised.fill",
                trailing: Words.text("openInGitHub"))
            heading(Words.text("environments"))
            if run.deployments.isEmpty {
                text(Words.text("awaitingApproval"), style: .secondary)
            } else {
                for env in run.deployments {
                    row(nil, .plain(env.environmentName),
                        icon: env.currentUserCanApprove ? "checkmark.shield.fill" : "clock.fill",
                        trailing: Words.text(env.currentUserCanApprove ? "canApprove" : "awaitingApproval"))
                }
            }
            if run.canApprove {
                field(deploymentCommentField, value: commentDraft,
                      placeholder: Words.text("deploymentCommentPlaceholder"))
                if confirmingReject {
                    text(Words.text("confirmRejectDeployment"), style: .secondary)
                    if offersActions {
                        actions(deploymentActionsBar, items: [
                            UIAction(id: confirmRejectDeploymentButton, title: Words.text("confirmReject"),
                                     icon: "xmark.circle.fill", style: .destructive),
                            UIAction(id: cancelRejectDeploymentButton, title: Words.text("cancel"), style: .plain),
                        ])
                    } else {
                        button(confirmRejectDeploymentButton, Words.text("confirmReject"), style: .destructive)
                        button(cancelRejectDeploymentButton, Words.text("cancel"))
                    }
                } else {
                    if offersActions {
                        actions(deploymentActionsBar, items: [
                            UIAction(id: approveDeploymentButton, title: Words.text("approve"),
                                     icon: "checkmark.circle.fill", style: .prominent),
                            UIAction(id: rejectDeploymentButton, title: Words.text("reject"),
                                     icon: "xmark.circle.fill", style: .destructive),
                            UIAction(id: openDeploymentButton, title: Words.text("openInGitHub"),
                                     icon: "arrow.up.right", style: .plain),
                        ])
                    } else {
                        button(approveDeploymentButton, Words.text("approve"), style: .prominent)
                        button(rejectDeploymentButton, Words.text("reject"), style: .destructive)
                        button(openDeploymentButton, Words.text("openInGitHub"))
                    }
                }
            } else {
                text(Words.text("cannotApproveDeployment"), style: .secondary)
                button(openDeploymentButton, Words.text("openInGitHub"))
            }
        }
    }

    /// One pull request's detail, review actions, comments, and check list.
    public static func pullDetail(repo: RepoKey, pull: PullRequest, detail: PullRequestDetail? = nil,
                                  currentUserLogin: String? = nil, hasMergeQueue: Bool = false,
                                  commentDraft: String = "", confirmingMerge: Bool = false,
                                  offersActions: Bool = false, offersComposer: Bool = false,
                                  offersMessages: Bool = false) -> UITree {
        let ordered = sortedChecks(pull.checks.values)
        var rows = ordered.prefix(maxCheckRows).map { check in
            let verdict = Verdicts.verdict(for: [check])
            return UIListRow(id: checkRow(repo, pull.number, check.key),
                             title: .plain(String(check.name.prefix(maxTitleLength))),
                             icon: checkIcon(for: check, verdict: verdict),
                             trailing: checkStanding(for: check, verdict: verdict).map(Words.text))
        }
        let overflow = ordered.count - maxCheckRows
        if overflow > 0 {
            rows.append(UIListRow(id: pullDetailRow(repo, pull.number),
                                  title: Words.format("moreChecksOnGitHubFormat", String(overflow)),
                                  icon: "arrow.up.right"))
        }
        let standing = reviewStanding(for: pull.reviewState)
        let approvedReviewers = pull.reviews.filter { $0.value == .approved }.keys.sorted()
        let pendingReviewers = (pull.requestedReviewers.map { "@\($0)" } + pull.requestedTeams.map { "@\($0)" }).sorted()
        let actionItems = pullActionItems(pull: pull, detail: detail, currentUserLogin: currentUserLogin,
                                          hasMergeQueue: hasMergeQueue)
        let bodyPreview = condensedPreview(detail?.body)
        return UITree {
            button(backButton, Words.text("back"))
            row(pullDetailRow(repo, pull.number),
                .plain("#\(pull.number) \(pull.title.prefix(maxTitleLength))"),
                subtitle: .plain("\(repo.fullName) · @\(pull.author)"),
                icon: icon(for: Verdicts.verdict(for: pull)),
                trailing: Words.text(pull.isDraft ? "draft" : standing))
            if let queue = pull.mergeQueue {
                row(nil,
                    queue.position.map { Words.format("mergeQueuePositionFormat", String($0)) }
                        ?? Words.text("mergeQueueQueued"),
                    icon: "arrow.triangle.merge")
            }
            if detail?.mergeable == false || detail?.mergeableState == "dirty" {
                row(nil, Words.text("hasMergeConflicts"), icon: "exclamationmark.triangle.fill")
            }
            if pull.autoMergeEnabled && pull.mergeQueue == nil {
                row(nil, Words.text("autoMergeEnabled"), icon: "bolt.circle.fill")
            }
            if let additions = detail?.additions, let deletions = detail?.deletions, let files = detail?.changedFiles {
                text(Words.format("diffStatsFormat", String(additions), String(deletions), String(files)),
                     style: .caption)
            }
            if !approvedReviewers.isEmpty {
                text(Words.format("reviewersApprovedFormat",
                                  approvedReviewers.map { "@\($0)" }.joined(separator: ", ")),
                     style: .caption)
            }
            if !pendingReviewers.isEmpty {
                text(Words.format("reviewersRequestedFormat", pendingReviewers.joined(separator: ", ")),
                     style: .caption)
            }
            if let bodyPreview {
                text(.plain(bodyPreview), style: .secondary, lines: 3)
            }
            if currentUserLogin != nil {
                if confirmingMerge {
                    text(Words.text("confirmMergePull"), style: .secondary)
                    if offersActions {
                        actions(pullActionsBar, items: [
                            UIAction(id: confirmMergePullButton, title: Words.text("confirmMerge"),
                                     icon: "checkmark.circle.fill", style: .prominent),
                            UIAction(id: cancelMergePullButton, title: Words.text("cancel"), style: .plain),
                        ])
                    } else {
                        button(confirmMergePullButton, Words.text("confirmMerge"), style: .prominent)
                        button(cancelMergePullButton, Words.text("cancel"))
                    }
                } else if !actionItems.isEmpty {
                    let capped = Array(actionItems.prefix(UILimits.maxActions))
                    if offersActions {
                        actions(pullActionsBar, items: capped)
                    } else {
                        for item in capped {
                            button(item.id, item.title, style: item.style)
                        }
                    }
                }
                field(pullCommentField, value: commentDraft,
                      placeholder: Words.text("pullCommentPlaceholder"),
                      submitTitle: offersComposer ? Words.text("commentAction") : nil,
                      submitIcon: offersComposer ? "paperplane.fill" : nil,
                      clearOnSubmit: offersComposer ? true : nil)
            }
            if let comments = detail?.comments, !comments.isEmpty {
                heading(Words.text("recentComments"))
                for comment in comments.suffix(3) {
                    let snippet = condensedPreview(comment.body) ?? ""
                    if offersMessages {
                        message(sender: .plain("@\(comment.author)"), text: .plain(snippet),
                                outgoing: currentUserLogin.map { comment.author.lowercased() == $0.lowercased() })
                    } else {
                        row(nil, .plain("@\(comment.author)"), subtitle: .plain(snippet), icon: "text.bubble")
                    }
                }
            }
            heading(Words.text("checks"))
            if rows.isEmpty {
                text(Words.text("noChecks"), style: .secondary)
            } else {
                list(checksList, rows)
            }
        }
    }

    private static func pullActionItems(pull: PullRequest, detail: PullRequestDetail?,
                                        currentUserLogin: String?, hasMergeQueue: Bool) -> [UIAction] {
        guard let login = currentUserLogin else { return [] }
        var items: [UIAction] = []
        if login.lowercased() != pull.author.lowercased() {
            items.append(UIAction(id: approvePullButton, title: Words.text("approve"),
                                  icon: "checkmark.circle.fill", style: .prominent))
            items.append(UIAction(id: requestChangesButton, title: Words.text("requestChanges"),
                                  icon: "exclamationmark.bubble.fill", style: .destructive))
        }
        if pull.isDraft {
            items.append(UIAction(id: markReadyButton, title: Words.text("markReady"),
                                  icon: "checkmark.seal", style: .prominent))
        }
        if !(detail?.failedWorkflowRunIDs.isEmpty ?? true) {
            items.append(UIAction(id: rerunPullButton, title: Words.text("rerunFailed"),
                                  icon: "arrow.clockwise", style: .destructive))
        }
        if !pull.isDraft && pull.mergeQueue == nil {
            if hasMergeQueue {
                if pull.nodeID != nil {
                    items.append(UIAction(id: enqueuePullButton, title: Words.text("addToMergeQueue"),
                                          icon: "arrow.triangle.merge", style: .prominent))
                    if !pull.autoMergeEnabled {
                        items.append(UIAction(id: autoMergePullButton, title: Words.text("enableAutoMerge"),
                                              icon: "bolt.circle", style: .plain))
                    }
                }
            } else if detail?.mergeable != false {
                items.append(UIAction(id: mergePullButton, title: Words.text("squashAndMerge"),
                                      icon: "arrow.triangle.merge", style: .prominent))
            }
        }
        if pull.htmlURL != nil {
            items.append(UIAction(id: openPullFilesButton, title: Words.text("openFiles"),
                                  icon: "doc.text.magnifyingglass", style: .plain))
        }
        return items
    }

    private static func condensedPreview(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let singleLine = raw
            .split(whereSeparator: \.isWhitespace)
            .joined(separator: " ")
        guard !singleLine.isEmpty else { return nil }
        if singleLine.count <= 240 { return singleLine }
        return String(singleLine.prefix(239)) + "…"
    }

    // MARK: Settings

    /// What the Settings panel is drawn from.
    public struct SettingsInput: Equatable, Sendable {
        public var auth: AuthState
        /// The GitHub CLI's login, when it has one.
        public var cliLogin: String?
        /// The mouse command in use, or nil when none was found.
        public var mouseCommand: String?
        /// The path the person set does not run.
        public var mouseConfiguredIgnored: Bool
        /// The person shows the status on the mouse.
        public var mouseIndicator: Bool

        public init(auth: AuthState, cliLogin: String? = nil, mouseCommand: String? = nil,
                    mouseConfiguredIgnored: Bool = false, mouseIndicator: Bool = true) {
            self.auth = auth
            self.cliLogin = cliLogin
            self.mouseCommand = mouseCommand
            self.mouseConfiguredIgnored = mouseConfiguredIgnored
            self.mouseIndicator = mouseIndicator
        }
    }

    public static func settings(_ input: SettingsInput) -> UITree {
        UITree {
            heading(Words.text("account"))
            switch input.auth {
            case .signedOut:
                text(Words.text("notConnected"), style: .secondary)
                signInControls(input)
            case .checking:
                text(Words.text("connecting"), style: .secondary)
                progress()
            case .deviceFlow(let userCode, let verificationURL):
                text(Words.text("codeHint"))
                text(.plain(userCode), style: .monospaced)
                button(copyCodeButton, Words.text("copy"))
                link(Words.text("openDevicePage"), url: verificationURL.absoluteString)
                button(cancelButton, Words.text("cancel"))
            case .signedIn(let login):
                text(Words.format("connectedAsFormat", login))
                button(signOutButton, Words.text("disconnect"), style: .destructive)
            case .failed(let failure):
                text(failureText(failure), style: .secondary)
                signInControls(input)
            }
            text(Words.text("browserStays"), style: .caption)
            divider()
            if let command = input.mouseCommand {
                text(Words.format("mouseFoundFormat", command), style: .caption)
            } else {
                text(Words.text("mouseMissingHomebrew"), style: .caption)
            }
            if input.mouseConfiguredIgnored { text(Words.text("mouseCommandIgnored"), style: .caption) }
            // Each light on demand, as the app's GitHub feature had a Test
            // button beside each: only with a mouse command to run, and the
            // mouse showing the status.
            if input.mouseCommand != nil, input.mouseIndicator {
                text(Words.text("mouseTestHint"), style: .caption)
                for test in MouseTest.allCases { button(test.rawValue, Words.text(test.wordKey)) }
            }
        }
    }

    @UITreeBuilder
    private static func signInControls(_ input: SettingsInput) -> [UIBlock] {
        if let login = input.cliLogin {
            button(useCLIButton, Words.format("useCLIFormat", login), style: .prominent)
        }
        field(tokenField, title: Words.text("token"), placeholder: Words.text("tokenPlaceholder"), kind: .secret)
        link(Words.text("createToken"), url: newTokenURL)
        button(useCodeButton, Words.text("useCode"))
    }

    /// What Settings says about a sign-in that did not finish.
    public static func failureText(_ failure: AuthFailure) -> UIText {
        switch failure {
        case .notConfigured: return Words.text("notConfiguredHint")
        case .unreachable: return Words.text("gitHubUnreachable")
        case .refused(let status): return Words.format("gitHubRefusedFormat", String(status))
        case .tokenRejected: return Words.text("tokenRejected")
        case .deviceFlow(.denied): return Words.text("denied")
        case .deviceFlow(.expired): return Words.text("codeExpired")
        case .deviceFlow(.other(let reason)): return Words.format("deviceFlowFormat", reason)
        }
    }
}
