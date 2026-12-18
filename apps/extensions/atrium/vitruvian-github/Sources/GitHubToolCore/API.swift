// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import Foundation

/// One HTTP exchange, answered before it returns. The tool sends through
/// `URLSession`; tests answer themselves, so no test reaches the network.
public protocol Transport {
    func send(_ request: URLRequest) throws -> (Data, HTTPURLResponse)
}

/// Why a request could not be made or read.
public enum APIError: Error, Equatable, Sendable {
    /// No answer at all.
    case unreachable
    /// An answer that was not HTTP, or not the JSON asked for.
    case malformed
    /// GitHub answered with this status.
    case refused(status: Int)
}

/// `URLSession`, waited on. The tool works on one thread and a poll is the
/// only thing it does while it waits, so waiting is the simple and right
/// thing; `timeout` bounds it.
public struct URLSessionTransport: Transport {
    private let session: URLSession
    private let timeout: TimeInterval

    public init(session: URLSession = .shared, timeout: TimeInterval = 15) {
        self.session = session
        self.timeout = timeout
    }

    public func send(_ request: URLRequest) throws -> (Data, HTTPURLResponse) {
        var request = request
        request.timeoutInterval = timeout
        let done = DispatchSemaphore(value: 0)
        // Written by the session's queue, read after the semaphore: the
        // semaphore orders the two.
        nonisolated(unsafe) var answer: (Data, URLResponse)?
        nonisolated(unsafe) var failure: Error?
        session.dataTask(with: request) { data, response, error in
            if let data, let response { answer = (data, response) } else { failure = error }
            done.signal()
        }.resume()
        _ = done.wait(timeout: .now() + timeout + 5)
        guard let answer else { throw failure.map { _ in APIError.unreachable } ?? APIError.unreachable }
        guard let http = answer.1 as? HTTPURLResponse else { throw APIError.malformed }
        return (answer.0, http)
    }
}

/// A decision on a deployment protection rule.
public enum DeploymentDecision: String, Sendable, Equatable {
    case approved
    case rejected
}

/// A pull request review action.
public enum PullReviewEvent: String, Sendable, Equatable {
    case approve = "APPROVE"
    case requestChanges = "REQUEST_CHANGES"
}

/// The result of a write request against GitHub.
public struct ActionOutcome: Sendable, Equatable {
    public let ok: Bool
    public let statusCode: Int
    public let message: String?

    public init(ok: Bool, statusCode: Int, message: String? = nil) {
        self.ok = ok
        self.statusCode = statusCode
        self.message = message
    }
}

/// GitHub's REST API, read with conditional requests (ETags), and the two
/// device-flow requests. Every call waits for its answer.
public final class GitHubAPI {
    public static let defaultAPIURL = URL(string: "https://api.github.com")!
    public static let defaultWebURL = URL(string: "https://github.com")!
    public static let deviceGrantType = "urn:ietf:params:oauth:grant-type:device_code"
    /// The newest concerning pull requests per repository whose check runs
    /// and reviews are fetched on each poll, bounding the request budget.
    public static let maxDetailedPulls = 10
    /// The most waiting workflow runs per repository whose pending deployments
    /// are fetched on each poll.
    public static let maxPendingDeployments = 10
    /// The most conditional-GET responses kept in memory before the cache is
    /// cleared and refilled.
    public static let maxCachedResponses = 512

    private struct Run: Decodable {
        let id: Int64
        let name: String
        let head_branch: String?
        let head_sha: String
        let event: String?
        let status: String
        let conclusion: String?
        let html_url: String?
    }

    private let transport: any Transport
    private let apiURL: URL
    private let webURL: URL
    private var cached: [URL: (etag: String, data: Data)] = [:]

    public init(transport: any Transport = URLSessionTransport(), apiURL: URL = defaultAPIURL,
                webURL: URL = defaultWebURL) {
        self.transport = transport
        self.apiURL = apiURL
        self.webURL = webURL
    }

    /// How many conditional-GET responses are currently cached.
    var cachedResponseCount: Int { cached.count }

    // MARK: Who

    /// `GET /user`, and the teams when the token may read them.
    public func identity(token: String) throws -> GitHubIdentity {
        let (data, response) = try send(url: apiURL.appendingPathComponent("user"), token: token)
        guard response.statusCode == 200 else { throw APIError.refused(status: response.statusCode) }
        struct User: Decodable { let login: String }
        guard let user = try? JSONDecoder().decode(User.self, from: data) else { throw APIError.malformed }
        var teams: Set<String> = []
        if let (teamData, teamResponse) = try? send(url: apiURL.appendingPathComponent("user/teams"), token: token),
           teamResponse.statusCode == 200 {
            struct Team: Decodable {
                let slug: String
                let organization: Org?
                struct Org: Decodable { let login: String }
            }
            for team in (try? JSONDecoder().decode([Team].self, from: teamData)) ?? [] {
                teams.insert(team.organization.map { "\($0.login)/\(team.slug)" } ?? team.slug)
            }
        }
        return GitHubIdentity(login: user.login, teams: teams)
    }

    // MARK: A repository

    /// A snapshot of the default branch, its checks and the open pull
    /// requests that concern `identity` (or all when `identity` is nil); nil
    /// when the repository could not be read (a status other than 200 and
    /// 401). A 401 is thrown: the token is dead.
    public func snapshot(repo: RepoKey, token: String, identity: GitHubIdentity? = nil,
                         known: RepoState? = nil, now: Date = Date()) throws -> RepoState? {
        let base = apiURL.appendingPathComponent("repos/\(repo.owner)/\(repo.name)")
        let defaultBranch: String
        if let known {
            defaultBranch = known.defaultBranch
        } else {
            let (data, response) = try send(url: base, token: token)
            guard response.statusCode == 200 else {
                if response.statusCode == 401 { throw APIError.refused(status: 401) }
                return nil
            }
            struct Info: Decodable { let default_branch: String }
            guard let info = try? JSONDecoder().decode(Info.self, from: data) else { return nil }
            defaultBranch = info.default_branch
        }

        let (commitData, commitResponse) = try send(url: base.appendingPathComponent("commits/\(defaultBranch)"), token: token)
        guard commitResponse.statusCode == 200 else {
            if commitResponse.statusCode == 401 { throw APIError.refused(status: 401) }
            return nil
        }
        struct Commit: Decodable { let sha: String }
        guard let headSHA = (try? JSONDecoder().decode(Commit.self, from: commitData))?.sha else { return nil }

        var checks = checkRuns(base: base, sha: headSHA, token: token) ?? [:]
        // The head commit's workflow runs on the default branch, plus all waiting
        // workflow runs across the repository (including release tags and deploy
        // branches, which often pause at environment protection gates).
        struct WorkflowRuns: Decodable { let workflow_runs: [Run] }
        var branchRunsURL = URLComponents(url: base.appendingPathComponent("actions/runs"), resolvingAgainstBaseURL: false)
        branchRunsURL?.queryItems = [URLQueryItem(name: "branch", value: defaultBranch), URLQueryItem(name: "per_page", value: "10")]
        if let url = branchRunsURL?.url, let (data, response) = try? send(url: url, token: token), response.statusCode == 200,
           let decoded = try? JSONDecoder().decode(WorkflowRuns.self, from: data) {
            for run in decoded.workflow_runs
            where run.head_sha == headSHA || CheckStatus(raw: run.status).isAwaitingApproval {
                checks["workflow_run:\(run.id)"] = CheckRun(
                    key: "workflow_run:\(run.id)", name: run.name, headSHA: run.head_sha,
                    status: CheckStatus(raw: run.status), conclusion: run.conclusion.map(CheckConclusion.init(raw:)),
                    htmlURL: run.html_url.flatMap(URL.init(string:)), workflowRunID: run.id)
            }
        }

        var waitingRunsByID: [Int64: Run] = [:]
        var waitingRunsURL = URLComponents(url: base.appendingPathComponent("actions/runs"), resolvingAgainstBaseURL: false)
        waitingRunsURL?.queryItems = [URLQueryItem(name: "status", value: "waiting"), URLQueryItem(name: "per_page", value: "20")]
        if let url = waitingRunsURL?.url, let (data, response) = try? send(url: url, token: token), response.statusCode == 200,
           let decoded = try? JSONDecoder().decode(WorkflowRuns.self, from: data) {
            for run in decoded.workflow_runs {
                waitingRunsByID[run.id] = run
                if run.head_branch == defaultBranch || run.head_sha == headSHA {
                    checks["workflow_run:\(run.id)"] = CheckRun(
                        key: "workflow_run:\(run.id)", name: run.name, headSHA: run.head_sha,
                        status: CheckStatus(raw: run.status), conclusion: run.conclusion.map(CheckConclusion.init(raw:)),
                        htmlURL: run.html_url.flatMap(URL.init(string:)), workflowRunID: run.id)
                }
            }
        }

        let pendingDeployments: [WaitingDeploymentRun] = waitingRunsByID.values
            .sorted { $0.id > $1.id }
            .prefix(Self.maxPendingDeployments)
            .map { run in
                let envs = self.pendingDeployments(base: base, runID: run.id, token: token)
                return WaitingDeploymentRun(
                    repo: repo, runID: run.id, name: run.name, headBranch: run.head_branch,
                    headSHA: run.head_sha, event: run.event, htmlURL: run.html_url.flatMap(URL.init(string:)),
                    deployments: envs)
            }

        // One query a poll, whatever pull requests there are: the island
        // shows the whole queue, and the person's pull requests take their
        // positions from it.
        let queue = mergeQueue(repo: repo, branch: defaultBranch, token: token)
        var pulls: [Int: PullRequest] = [:]
        var pullParts = URLComponents(url: base.appendingPathComponent("pulls"), resolvingAgainstBaseURL: false)
        pullParts?.queryItems = [URLQueryItem(name: "state", value: "open"), URLQueryItem(name: "per_page", value: "100")]
        if let url = pullParts?.url, let (data, response) = try? send(url: url, token: token), response.statusCode == 200 {
            struct Pull: Decodable {
                let number: Int
                let node_id: String?
                let title: String
                let draft: Bool?
                let html_url: String?
                struct AutoMerge: Decodable {}
                let auto_merge: AutoMerge?
                struct User: Decodable { let login: String }
                let user: User?
                struct Ref: Decodable {
                    let sha: String
                    let ref: String?
                }
                let head: Ref?
                struct BaseRef: Decodable { let ref: String? }
                let base: BaseRef?
                struct Reviewer: Decodable { let login: String }
                let requested_reviewers: [Reviewer]?
                struct Team: Decodable { let slug: String }
                let requested_teams: [Team]?
            }
            var candidates: [PullRequest] = []
            for pull in (try? JSONDecoder().decode([Pull].self, from: data)) ?? [] {
                let candidate = PullRequest(
                    number: pull.number, title: pull.title, author: pull.user?.login ?? "",
                    headSHA: pull.head?.sha ?? "", isDraft: pull.draft ?? false,
                    htmlURL: pull.html_url.flatMap(URL.init(string:)),
                    requestedReviewers: Set((pull.requested_reviewers ?? []).map(\.login)),
                    requestedTeams: Set((pull.requested_teams ?? []).map(\.slug)),
                    nodeID: pull.node_id, autoMergeEnabled: pull.auto_merge != nil,
                    headRef: pull.head?.ref, baseRef: pull.base?.ref)
                if let identity, !Verdicts.concerns(candidate, in: repo, identity: identity) { continue }
                candidates.append(candidate)
            }
            var queuePositions: [Int: MergeQueueState] = [:]
            for entry in queue?.entries ?? [] { queuePositions[entry.number] = MergeQueueState(position: entry.position) }
            candidates.sort { $0.number > $1.number }
            for (index, var candidate) in candidates.enumerated() {
                candidate.mergeQueue = queuePositions[candidate.number]
                let previous = known?.pullRequests[candidate.number]
                let sameHead = previous?.headSHA == candidate.headSHA
                if index < Self.maxDetailedPulls {
                    candidate.checks = checkRuns(base: base, sha: candidate.headSHA, token: token)
                        ?? (sameHead ? previous?.checks ?? [:] : [:])
                    candidate.reviews = pullReviews(base: base, number: candidate.number, token: token)
                        ?? previous?.reviews ?? [:]
                } else {
                    candidate.checks = sameHead ? previous?.checks ?? [:] : [:]
                    candidate.reviews = previous?.reviews ?? [:]
                }
                pulls[candidate.number] = candidate
            }
        }
        return RepoState(repo: repo, defaultBranch: defaultBranch, headSHA: headSHA, checks: checks,
                         pullRequests: pulls, mergeQueue: queue, pendingDeployments: pendingDeployments, updatedAt: now)
    }

    /// The default branch's merge queue, every entry in it, from GraphQL:
    /// REST has no merge queue. Nil when the branch has none, or the answer
    /// was not one. GraphQL is a `POST`, which GitHub answers without an
    /// ETag, so this is asked in full each poll.
    public func mergeQueue(repo: RepoKey, branch: String, token: String) -> MergeQueue? {
        struct Query: Encodable {
            let query: String
            let variables: [String: String]
        }
        guard let body = try? JSONEncoder().encode(Query(
            query: Self.mergeQueueQuery,
            variables: ["owner": repo.owner, "name": repo.name, "branch": branch]
        )),
        let (data, response) = try? send(url: apiURL.appendingPathComponent("graphql"), token: token, method: "POST",
                                         body: body),
        response.statusCode == 200 else { return nil }
        return Self.mergeQueue(from: data)
    }

    static let mergeQueueQuery = """
        query($owner: String!, $name: String!, $branch: String!) {
          repository(owner: $owner, name: $name) {
            mergeQueue(branch: $branch) {
              url
              entries(first: 100) {
                nodes { position state pullRequest { number title url author { login } } }
              }
            }
          }
        }
        """

    /// The queue in a GraphQL answer; nil when it names none. An entry
    /// without a pull request is left out.
    static func mergeQueue(from data: Data) -> MergeQueue? {
        struct Response: Decodable {
            struct DataField: Decodable {
                struct Repository: Decodable {
                    struct Queue: Decodable {
                        struct Entries: Decodable {
                            struct Node: Decodable {
                                struct Pull: Decodable {
                                    struct Author: Decodable { let login: String? }
                                    let number: Int
                                    let title: String?
                                    let url: String?
                                    let author: Author?
                                }
                                let position: Int?
                                let state: String?
                                let pullRequest: Pull?
                            }
                            let nodes: [Node?]?
                        }
                        let url: String?
                        let entries: Entries?
                    }
                    let mergeQueue: Queue?
                }
                let repository: Repository?
            }
            let data: DataField?
        }
        guard let decoded = try? JSONDecoder().decode(Response.self, from: data),
              let queue = decoded.data?.repository?.mergeQueue else { return nil }
        let entries = (queue.entries?.nodes ?? []).compactMap { node -> MergeQueueEntry? in
            guard let node, let pull = node.pullRequest else { return nil }
            return MergeQueueEntry(position: node.position, number: pull.number, title: pull.title ?? "",
                                   author: pull.author?.login ?? "",
                                   state: MergeQueueEntryState(raw: node.state ?? ""),
                                   htmlURL: pull.url.flatMap(URL.init(string:)))
        }
        return MergeQueue(entries: entries, htmlURL: queue.url.flatMap(URL.init(string:)))
    }

    private func checkRuns(base: URL, sha: String, token: String) -> [String: CheckRun]? {
        struct CheckRuns: Decodable { let check_runs: [Run] }
        var parts = URLComponents(url: base.appendingPathComponent("commits/\(sha)/check-runs"), resolvingAgainstBaseURL: false)
        parts?.queryItems = [URLQueryItem(name: "per_page", value: "100")]
        guard !sha.isEmpty, let url = parts?.url,
              let (data, response) = try? send(url: url, token: token),
              response.statusCode == 200,
              let decoded = try? JSONDecoder().decode(CheckRuns.self, from: data) else { return nil }
        var checks: [String: CheckRun] = [:]
        for run in decoded.check_runs {
            checks["check_run:\(run.id)"] = CheckRun(
                key: "check_run:\(run.id)", name: run.name, headSHA: run.head_sha,
                status: CheckStatus(raw: run.status), conclusion: run.conclusion.map(CheckConclusion.init(raw:)),
                htmlURL: run.html_url.flatMap(URL.init(string:)))
        }
        return checks
    }

    private func pullReviews(base: URL, number: Int, token: String) -> [String: ReviewState]? {
        struct Review: Decodable {
            struct User: Decodable { let login: String }
            let user: User?
            let state: String?
        }
        var parts = URLComponents(url: base.appendingPathComponent("pulls/\(number)/reviews"), resolvingAgainstBaseURL: false)
        parts?.queryItems = [URLQueryItem(name: "per_page", value: "100")]
        guard let url = parts?.url,
              let (data, response) = try? send(url: url, token: token),
              response.statusCode == 200,
              let decoded = try? JSONDecoder().decode([Review].self, from: data) else { return nil }
        return Self.reviews(from: decoded.map { ($0.user?.login ?? "", $0.state ?? "") })
    }

    /// Each reviewer's latest approval or change request, in the order
    /// GitHub returned them; comments do not change standing, and a
    /// dismissed review drops out.
    public static func reviews(from entries: [(reviewer: String, state: String)]) -> [String: ReviewState] {
        var out: [String: ReviewState] = [:]
        for entry in entries {
            let reviewer = entry.reviewer.lowercased()
            guard !reviewer.isEmpty else { continue }
            switch entry.state.lowercased() {
            case "approved": out[reviewer] = .approved
            case "changes_requested": out[reviewer] = .changesRequested
            case "dismissed": out[reviewer] = nil
            default: break
            }
        }
        return out
    }

    /// `GET /repos/{owner}/{repo}/actions/runs/{run_id}/pending_deployments`.
    private func pendingDeployments(base: URL, runID: Int64, token: String) -> [PendingDeployment] {
        struct Entry: Decodable {
            struct Environment: Decodable {
                let id: Int64
                let name: String
                let html_url: String?
            }
            let environment: Environment
            let wait_timer: Int?
            let current_user_can_approve: Bool?
        }
        let url = base.appendingPathComponent("actions/runs/\(runID)/pending_deployments")
        guard let (data, response) = try? send(url: url, token: token), response.statusCode == 200,
              let decoded = try? JSONDecoder().decode([Entry].self, from: data) else { return [] }
        return decoded.map {
            PendingDeployment(
                environmentID: $0.environment.id,
                environmentName: $0.environment.name,
                currentUserCanApprove: $0.current_user_can_approve ?? false,
                waitTimer: $0.wait_timer ?? 0,
                htmlURL: $0.environment.html_url.flatMap(URL.init(string:)))
        }
    }

    /// Fetches on-demand details for a single pull request when opened.
    public func pullDetail(repo: RepoKey, number: Int, headSHA: String, token: String)
        -> (detail: PullRequestDetail, checks: [String: CheckRun]?, reviews: [String: ReviewState]?)
    {
        let base = apiURL.appendingPathComponent("repos/\(repo.owner)/\(repo.name)")
        struct PullMeta: Decodable {
            struct Head: Decodable { let sha: String }
            let body: String?
            let additions: Int?
            let deletions: Int?
            let changed_files: Int?
            let mergeable: Bool?
            let mergeable_state: String?
            let head: Head?
        }
        var detail = PullRequestDetail()
        var resolvedSHA = headSHA
        if let (data, response) = try? send(url: base.appendingPathComponent("pulls/\(number)"), token: token),
           response.statusCode == 200,
           let meta = try? JSONDecoder().decode(PullMeta.self, from: data) {
            detail.body = meta.body
            detail.additions = meta.additions
            detail.deletions = meta.deletions
            detail.changedFiles = meta.changed_files
            detail.mergeable = meta.mergeable
            detail.mergeableState = meta.mergeable_state
            if let sha = meta.head?.sha, !sha.isEmpty { resolvedSHA = sha }
        }

        let checks = checkRuns(base: base, sha: resolvedSHA, token: token)
        let reviews = pullReviews(base: base, number: number, token: token)

        if !resolvedSHA.isEmpty {
            struct WorkflowRuns: Decodable { let workflow_runs: [Run] }
            var parts = URLComponents(url: base.appendingPathComponent("actions/runs"), resolvingAgainstBaseURL: false)
            parts?.queryItems = [URLQueryItem(name: "head_sha", value: resolvedSHA), URLQueryItem(name: "per_page", value: "20")]
            if let url = parts?.url, let (data, response) = try? send(url: url, token: token),
               response.statusCode == 200,
               let decoded = try? JSONDecoder().decode(WorkflowRuns.self, from: data) {
                detail.failedWorkflowRunIDs = decoded.workflow_runs
                    .filter { $0.conclusion.map(CheckConclusion.init(raw:))?.isFailing == true }
                    .map(\.id)
                    .sorted()
            }
        }

        struct IssueComment: Decodable {
            struct User: Decodable { let login: String }
            let id: Int64
            let user: User?
            let body: String?
            let created_at: String?
        }
        var commentParts = URLComponents(url: base.appendingPathComponent("issues/\(number)/comments"),
                                         resolvingAgainstBaseURL: false)
        commentParts?.queryItems = [URLQueryItem(name: "per_page", value: "30")]
        if let url = commentParts?.url, let (data, response) = try? send(url: url, token: token),
           response.statusCode == 200,
           let comments = try? JSONDecoder().decode([IssueComment].self, from: data) {
            detail.comments = comments.suffix(5).compactMap { comment in
                guard let body = comment.body else { return nil }
                return PullRequestComment(
                    id: comment.id,
                    author: comment.user?.login ?? "",
                    body: body,
                    createdAt: comment.created_at)
            }
        }
        return (detail, checks, reviews)
    }

    /// `POST /repos/{owner}/{repo}/actions/runs/{id}/rerun-failed-jobs` for
    /// each run. The ids of the runs GitHub accepted.
    @discardableResult
    public func rerunFailedJobs(repo: RepoKey, runIDs: [Int64], token: String) -> [Int64] {
        let accepted = runIDs.filter { id in
            let url = apiURL.appendingPathComponent("repos/\(repo.owner)/\(repo.name)/actions/runs/\(id)/rerun-failed-jobs")
            guard let (_, response) = try? send(url: url, token: token, method: "POST") else { return false }
            return response.statusCode == 201
        }
        if !accepted.isEmpty { clearCache(for: repo) }
        return accepted
    }

    /// `POST /repos/{owner}/{repo}/actions/runs/{run_id}/pending_deployments`.
    public func reviewPendingDeployments(repo: RepoKey, runID: Int64, environmentIDs: [Int64],
                                         decision: DeploymentDecision, comment: String = "",
                                         token: String) -> ActionOutcome {
        struct Payload: Encodable {
            let environment_ids: [Int64]
            let state: String
            let comment: String
        }
        guard !environmentIDs.isEmpty else {
            return ActionOutcome(ok: false, statusCode: 0, message: "no approvable environments")
        }
        let url = apiURL.appendingPathComponent("repos/\(repo.owner)/\(repo.name)/actions/runs/\(runID)/pending_deployments")
        let outcome = sendWrite(url: url, method: "POST",
                                payload: Payload(environment_ids: environmentIDs, state: decision.rawValue, comment: comment),
                                token: token)
        if outcome.ok { clearCache(for: repo) }
        return outcome
    }

    /// `POST /repos/{owner}/{repo}/pulls/{number}/reviews`.
    public func submitPullReview(repo: RepoKey, number: Int, event: PullReviewEvent, body: String = "",
                                 token: String) -> ActionOutcome {
        struct Payload: Encodable {
            let event: String
            let body: String?
        }
        let trimmed = body.trimmingCharacters(in: .whitespacesAndNewlines)
        let url = apiURL.appendingPathComponent("repos/\(repo.owner)/\(repo.name)/pulls/\(number)/reviews")
        let outcome = sendWrite(url: url, method: "POST",
                                payload: Payload(event: event.rawValue, body: trimmed.isEmpty ? nil : trimmed),
                                token: token)
        if outcome.ok { clearCache(for: repo) }
        return outcome
    }

    /// `POST /repos/{owner}/{repo}/issues/{number}/comments`.
    public func commentOnPull(repo: RepoKey, number: Int, body: String, token: String) -> ActionOutcome {
        struct Payload: Encodable { let body: String }
        let trimmed = body.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return ActionOutcome(ok: false, statusCode: 0, message: "empty comment") }
        let url = apiURL.appendingPathComponent("repos/\(repo.owner)/\(repo.name)/issues/\(number)/comments")
        let outcome = sendWrite(url: url, method: "POST", payload: Payload(body: trimmed), token: token)
        if outcome.ok { clearCache(for: repo) }
        return outcome
    }

    /// `PUT /repos/{owner}/{repo}/pulls/{number}/merge`.
    public func mergePull(repo: RepoKey, number: Int, method: String = "squash", token: String) -> ActionOutcome {
        struct Payload: Encodable { let merge_method: String }
        let url = apiURL.appendingPathComponent("repos/\(repo.owner)/\(repo.name)/pulls/\(number)/merge")
        let outcome = sendWrite(url: url, method: "PUT", payload: Payload(merge_method: method), token: token)
        if outcome.ok { clearCache(for: repo) }
        return outcome
    }

    /// GraphQL `markPullRequestReadyForReview`.
    public func markPullReadyForReview(repo: RepoKey, nodeID: String, token: String) -> ActionOutcome {
        let query = """
            mutation($id: ID!) {
              markPullRequestReadyForReview(input: { pullRequestId: $id }) {
                pullRequest { id isDraft }
              }
            }
            """
        return performGraphQLMutation(repo: repo, query: query, variables: ["id": nodeID], token: token)
    }

    /// GraphQL `enqueuePullRequest`.
    public func enqueuePull(repo: RepoKey, nodeID: String, token: String) -> ActionOutcome {
        let query = """
            mutation($id: ID!) {
              enqueuePullRequest(input: { pullRequestId: $id }) {
                mergeQueueEntry { position }
              }
            }
            """
        return performGraphQLMutation(repo: repo, query: query, variables: ["id": nodeID], token: token)
    }

    /// GraphQL `enablePullRequestAutoMerge`.
    public func enableAutoMerge(repo: RepoKey, nodeID: String, token: String) -> ActionOutcome {
        let query = """
            mutation($id: ID!) {
              enablePullRequestAutoMerge(input: { pullRequestId: $id, mergeMethod: SQUASH }) {
                pullRequest { id }
              }
            }
            """
        return performGraphQLMutation(repo: repo, query: query, variables: ["id": nodeID], token: token)
    }

    func clearCache(for repo: RepoKey) {
        let prefix = "/repos/\(repo.owner.lowercased())/\(repo.name.lowercased())"
        for url in Array(cached.keys) where url.path.lowercased().hasPrefix(prefix) {
            cached.removeValue(forKey: url)
        }
    }

    private func sendWrite<Body: Encodable>(url: URL, method: String, payload: Body, token: String) -> ActionOutcome {
        guard let body = try? JSONEncoder().encode(payload) else {
            return ActionOutcome(ok: false, statusCode: 0, message: "malformed payload")
        }
        guard let (data, response) = try? send(url: url, token: token, method: method, body: body) else {
            return ActionOutcome(ok: false, statusCode: 0, message: "GitHub unreachable")
        }
        let ok = (200..<300).contains(response.statusCode)
        return ActionOutcome(ok: ok, statusCode: response.statusCode, message: ok ? nil : Self.errorMessage(from: data))
    }

    private func performGraphQLMutation(repo: RepoKey, query: String, variables: [String: String],
                                        token: String) -> ActionOutcome {
        struct RequestBody: Encodable {
            let query: String
            let variables: [String: String]
        }
        struct GraphQLResponse: Decodable {
            struct GraphQLError: Decodable { let message: String? }
            let errors: [GraphQLError]?
        }
        guard let body = try? JSONEncoder().encode(RequestBody(query: query, variables: variables)) else {
            return ActionOutcome(ok: false, statusCode: 0, message: "malformed payload")
        }
        let url = apiURL.appendingPathComponent("graphql")
        guard let (data, response) = try? send(url: url, token: token, method: "POST", body: body) else {
            return ActionOutcome(ok: false, statusCode: 0, message: "GitHub unreachable")
        }
        guard (200..<300).contains(response.statusCode) else {
            return ActionOutcome(ok: false, statusCode: response.statusCode, message: Self.errorMessage(from: data))
        }
        if let decoded = try? JSONDecoder().decode(GraphQLResponse.self, from: data),
           let firstError = decoded.errors?.first?.message, !firstError.isEmpty {
            return ActionOutcome(ok: false, statusCode: response.statusCode, message: firstError)
        }
        clearCache(for: repo)
        return ActionOutcome(ok: true, statusCode: response.statusCode, message: nil)
    }

    static func errorMessage(from data: Data) -> String? {
        struct ErrorBody: Decodable {
            struct ErrorItem: Decodable { let message: String? }
            let message: String?
            let errors: [ErrorItem]?
        }
        guard let decoded = try? JSONDecoder().decode(ErrorBody.self, from: data) else { return nil }
        if let item = decoded.errors?.first?.message, !item.isEmpty { return item }
        if let message = decoded.message, !message.isEmpty { return message }
        return nil
    }

    // MARK: A code

    /// `POST https://github.com/login/device/code`.
    public func deviceCode(clientID: String) throws -> DeviceCode {
        let request = Self.form(webURL.appendingPathComponent("login/device/code"), ["client_id": clientID])
        let data: Data
        do { (data, _) = try transport.send(request) } catch { throw APIError.unreachable }
        struct Answer: Decodable {
            let device_code: String?
            let user_code: String?
            let verification_uri: String?
            let expires_in: Int?
            let interval: Int?
            let error: String?
        }
        let answer = try? JSONDecoder().decode(Answer.self, from: data)
        guard let answer, let deviceCode = answer.device_code, let userCode = answer.user_code,
              let uri = answer.verification_uri.flatMap(URL.init(string:)) else {
            throw DeviceCodeRefused(reason: answer?.error ?? "no_device_code")
        }
        return DeviceCode(deviceCode: deviceCode, userCode: userCode, verificationURI: uri,
                          expiresIn: TimeInterval(answer.expires_in ?? 900), interval: TimeInterval(answer.interval ?? 5))
    }

    /// GitHub would not start the code sign-in; `reason` is its `error`.
    public struct DeviceCodeRefused: Error, Equatable, Sendable {
        public let reason: String
    }

    /// One `POST https://github.com/login/oauth/access_token`. A network
    /// blip is read as "still waiting", so the code stays usable until it
    /// expires.
    public func pollDeviceCode(clientID: String, deviceCode: String) -> DevicePollResult {
        let request = Self.form(webURL.appendingPathComponent("login/oauth/access_token"),
                                ["client_id": clientID, "device_code": deviceCode, "grant_type": Self.deviceGrantType])
        guard let (data, _) = try? transport.send(request) else { return .pending }
        struct Answer: Decodable {
            let access_token: String?
            let error: String?
        }
        guard let answer = try? JSONDecoder().decode(Answer.self, from: data) else { return .failure("unreadable_response") }
        if let token = answer.access_token, !token.isEmpty { return .token(AccessToken(token)) }
        return DevicePollResult(errorCode: answer.error ?? "no_token")
    }

    // MARK: Plumbing

    private func send(url: URL, token: String, method: String = "GET", body: Data? = nil) throws -> (Data, HTTPURLResponse) {
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        request.setValue("2022-11-28", forHTTPHeaderField: "X-GitHub-Api-Version")
        if let body {
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.httpBody = body
        }
        if method == "GET", let entry = cached[url] {
            request.setValue(entry.etag, forHTTPHeaderField: "If-None-Match")
        }
        let (data, response): (Data, HTTPURLResponse)
        do { (data, response) = try transport.send(request) } catch { throw APIError.unreachable }
        if method == "GET" {
            if response.statusCode == 304, let entry = cached[url] {
                let etag = response.value(forHTTPHeaderField: "ETag") ?? entry.etag
                cached[url] = (etag, entry.data)
                let replayed = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: ["ETag": etag])!
                return (entry.data, replayed)
            }
            if response.statusCode == 200, let etag = response.value(forHTTPHeaderField: "ETag") {
                if cached[url] == nil, cached.count >= Self.maxCachedResponses {
                    cached.removeAll()
                }
                cached[url] = (etag, data)
            }
        }
        return (data, response)
    }

    static func form(_ url: URL, _ fields: [String: String]) -> URLRequest {
        var components = URLComponents()
        components.queryItems = fields.sorted { $0.key < $1.key }.map { URLQueryItem(name: $0.key, value: $0.value) }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.httpBody = Data((components.percentEncodedQuery ?? "").utf8)
        return request
    }
}
