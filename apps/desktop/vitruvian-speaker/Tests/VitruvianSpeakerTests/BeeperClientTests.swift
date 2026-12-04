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

import Foundation
import Testing
@testable import VitruvianSpeakerCore

// Beeper as a chat source. Nothing here reaches the network, and above all
// never the real Beeper Desktop on this Mac (port 23373): every request goes
// to a stand-in session answering in this process, the base URL each monitor
// is given is a made-up loopback port, and the stand-in fails any request to
// 23373, to anywhere but this Mac, or with any method but GET. Each test
// uses a made-up token of its own, which the stand-in keys its answers on,
// so the tests can run side by side. Every fixture is hand-written fake data.

// MARK: - Fixtures (fake)

/// When every fixture's monitor starts.
private let start = Date(timeIntervalSince1970: 1_800_000_000)

private func stamp(_ secondsAfterStart: TimeInterval) -> String {
    ISO8601DateFormatter.fractional.string(from: start.addingTimeInterval(secondsAfterStart))
}

/// A base URL on this Mac that nothing listens on, and is not Beeper's.
private let standInBase = URL(string: "http://localhost:47999")!

private let accountsBody = """
[
  {"accountID": "local-whatsapp_ba_FAKE", "bridge": {"id": "local-whatsapp", "type": "whatsapp", "provider": "local"},
   "network": "WhatsApp", "user": {"id": "@me-wa:fake.test", "isSelf": true, "fullName": "Me"}},
  {"accountID": "local-signal_FAKE", "network": "Signal", "user": {"id": "@me-signal:fake.test", "isSelf": true}},
  {"accountID": "slackgo.TNATIVE-UME1", "network": "Slack", "user": {"id": "@me-slack1:fake.test"}},
  {"accountID": "slackgo.TOTHER-UME2", "network": "Slack", "user": {"id": "@me-slack2:fake.test"}},
  {"accountID": "gmessages.someone@example.test/0", "bridge": {"type": "gmessages"}, "network": "Google Messages",
   "user": {"id": "@me-sms:fake.test"}},
  {"accountID": "googlechat.FAKE", "bridge": {"type": "googlechat"}, "network": "Google Chat", "user": {"id": "@me-gc:fake.test"}}
]
"""

private func message(_ id: String, chat: String, account: String, from: String = "", at: TimeInterval,
                     type: String = "TEXT", text: String = "", isSender: Bool = false, mentions: [String]? = nil) -> String {
    let mentionsJSON = mentions.map { "[" + $0.map { "\"\($0)\"" }.joined(separator: ",") + "]" } ?? "null"
    return """
    {"id": "\(id)", "chatID": "\(chat)", "accountID": "\(account)", "senderID": "@\(from.lowercased()):fake.test",
     "senderName": "\(from)", "timestamp": "\(stamp(at))", "sortKey": "\(Int(at))", "type": "\(type)", "text": "\(text)",
     "isSender": \(isSender), "isHidden": false, "isDeleted": false, "mentions": \(mentionsJSON)}
    """
}

private let chatsBody = """
{
  "wa-dm": {"id": "wa-dm", "type": "single", "title": "Alice", "network": "WhatsApp", "isMuted": false, "isLowPriority": false},
  "sig-family": {"id": "sig-family", "type": "group", "title": "Family", "network": "Signal", "isMuted": false},
  "slack-native-dm": {"id": "slack-native-dm", "type": "single", "title": "Dee", "network": "Slack"},
  "slack-other-dm": {"id": "slack-other-dm", "type": "single", "title": "Dan", "network": "Slack"},
  "sms-dm": {"id": "sms-dm", "type": "single", "title": "Eve", "network": "Google Messages"},
  "muted-dm": {"id": "muted-dm", "type": "single", "title": "Carol", "network": "WhatsApp", "isMuted": true},
  "gc-dm": {"id": "gc-dm", "type": "single", "title": "Gus", "network": "Google Chat"}
}
"""

/// One of each case the design lists.
private let everyCase = [
    message("m-wa", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: 10, text: "Dinner at seven"),
    message("m-sig-mention", chat: "sig-family", account: "local-signal_FAKE", from: "Bob", at: 11,
            text: "can you call grandma", mentions: ["@me-signal:fake.test"]),
    message("m-sig-plain", chat: "sig-family", account: "local-signal_FAKE", from: "Bob", at: 12, text: "lol"),
    message("m-slack-native", chat: "slack-native-dm", account: "slackgo.TNATIVE-UME1", from: "Dee", at: 13,
            text: "native workspace"),
    message("m-slack-other", chat: "slack-other-dm", account: "slackgo.TOTHER-UME2", from: "Dan", at: 14,
            text: "other workspace"),
    message("m-sms", chat: "sms-dm", account: "gmessages.someone@example.test/0", from: "Eve", at: 15, text: "Running late"),
    message("m-own", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Me", at: 16, text: "on my way", isSender: true),
    message("m-reaction", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: 17, type: "REACTION", text: "👍"),
    message("m-photo", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: 18, type: "IMAGE"),
    message("m-muted", chat: "muted-dm", account: "local-whatsapp_ba_FAKE", from: "Carol", at: 19, text: "muted hello"),
    message("m-gc", chat: "gc-dm", account: "googlechat.FAKE", from: "Gus", at: 20, text: "google chat dm"),
    message("m-old", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: -60, text: "old news"),
]

private func searchBody(_ items: [String]) -> String {
    #"{"items": ["# + items.joined(separator: ",") + #"], "hasMore": false, "chats": "# + chatsBody + "}"
}

// MARK: - The stand-ins

/// Beeper Desktop, answering in this process, by token.
private final class StandInBeeper: URLProtocol {
    struct Request: Equatable {
        let method: String
        let host: String
        let port: Int?
        let path: String
        let query: [String: String]
        let bearer: String?
    }

    enum Answer {
        /// The body, as it is: no paging, no date filter (a Beeper that
        /// ignores what it is asked).
        case body(String)
        /// These messages, as Beeper serves them: after `dateAfter` only, at
        /// most `limit` (20) a page, newest first unless `newestFirst` is
        /// false, with `hasMore` and cursors to the next page.
        case messages([String], newestFirst: Bool = true)
        case status(Int, String)
        case refused
        /// A 302 to `location`.
        case redirect(String)
        /// The first page of these messages, with paging that never moves on.
        case brokenPaging([String], BrokenPaging)
        /// `answer`, once `gate` opens: the test decides when Beeper answers.
        indirect case held(Gate, Answer)
    }

    /// How a Beeper's paging can fail to move on, all with `hasMore` true.
    enum BrokenPaging: CaseIterable, Sendable {
        /// Page 1 again for any cursor, with the same cursor to go on.
        case repeatsFirstPage
        /// No cursor at all.
        case noCursor
        /// A new cursor each time, but the same messages.
        case nothingNew
    }

    /// What one test's Beeper says. Each poll's first search takes the
    /// next answer (the last one repeats); a search carrying a cursor
    /// continues the same answer's pages.
    final class Scenario: @unchecked Sendable {
        private let lock = NSLock()
        private var accountsAnswers: [Answer]
        private var searchAnswers: [Answer]
        private var current: Answer?
        private var seen: [Request] = []

        init(accounts: [Answer] = [.body(accountsBody)], searches: [Answer]) {
            accountsAnswers = accounts
            searchAnswers = searches
        }

        var requests: [Request] { lock.withLock { seen } }
        var searches: [Request] { requests.filter { $0.path == "/v1/messages/search" } }
        /// The searches that began a poll (no cursor).
        var polls: [Request] { searches.filter { $0.query["cursor"] == nil } }

        func answer(_ request: Request) -> Answer {
            lock.withLock {
                seen.append(request)
                func next(_ list: inout [Answer]) -> Answer {
                    guard let first = list.first else { return .status(500, "{}") }
                    if list.count > 1 { list.removeFirst() }
                    return first
                }
                switch request.path {
                case "/v1/accounts": return next(&accountsAnswers)
                case "/v1/messages/search":
                    if request.query["cursor"] == nil || current == nil { current = next(&searchAnswers) }
                    return current!
                default: return .status(404, #"{"message":"not found"}"#)
                }
            }
        }
    }

    /// Page 1 of `items` (newest first), whatever is asked, with `hasMore`
    /// and the cursors `broken` says.
    static func brokenPage(_ items: [String], _ broken: BrokenPaging, query: [String: String]) -> (Int, String) {
        var (status, body) = page(items, newestFirst: true, query: query.filter { $0.key != "cursor" && $0.key != "direction" })
        guard status == 200,
              var json = try? JSONSerialization.jsonObject(with: Data(body.utf8)) as? [String: Any] else { return (status, body) }
        json["hasMore"] = true
        switch broken {
        case .repeatsFirstPage:
            json["oldestCursor"] = "c20"
        case .noCursor:
            json.removeValue(forKey: "oldestCursor")
            json.removeValue(forKey: "newestCursor")
        case .nothingNew:
            let offset = Int((query["cursor"] ?? "c0").dropFirst()) ?? 0
            json["oldestCursor"] = "c\(offset + 20)"
        }
        body = String(decoding: try! JSONSerialization.data(withJSONObject: json), as: UTF8.self)
        status = 200
        return (status, body)
    }

    /// One page of `items` for `query`, as `Answer.messages` describes.
    static func page(_ items: [String], newestFirst: Bool, query: [String: String]) -> (Int, String) {
        let limit = Int(query["limit"] ?? "") ?? 20
        guard limit >= 1, limit <= 20 else { return (400, #"{"message":"limit must be 1 to 20"}"#) }
        let after = query["dateAfter"].flatMap { ISO8601DateFormatter.fractional.date(from: $0) } ?? .distantPast
        let dated: [(Date, String)] = items.compactMap { item in
            guard let stamp = timestamp(of: item), stamp > after else { return nil }
            return (stamp, item)
        }
        let ordered = dated.sorted { newestFirst ? $0.0 > $1.0 : $0.0 < $1.0 }.map(\.1)
        // Cursors are offsets into that order; going on is "before" when
        // newest first and "after" when oldest first.
        var offset = 0
        if let cursor = query["cursor"] {
            guard query["direction"] == (newestFirst ? "before" : "after"),
                  let n = Int(cursor.dropFirst("c".count)) else { return (400, #"{"message":"bad cursor"}"#) }
            offset = n
        }
        let slice = Array(ordered.dropFirst(offset).prefix(limit))
        let end = offset + slice.count
        let (oldest, newest) = newestFirst ? ("c\(end)", "c\(offset)") : ("c\(offset)", "c\(end)")
        let body = #"{"items": ["# + slice.joined(separator: ",") + #"], "hasMore": "# + (end < ordered.count ? "true" : "false")
            + #", "oldestCursor": ""# + oldest + #"", "newestCursor": ""# + newest + #"", "chats": "# + chatsBody + "}"
        return (200, body)
    }

    /// When `item` was sent, read from its JSON once and remembered: every
    /// page of a long listing looks at every message, and parsing them all
    /// again for each of 50 pages made the flood tests take seconds.
    private static func timestamp(of item: String) -> Date? {
        if let known = lock.withLock({ timestamps[item] }) { return known }
        let stamp = (try? JSONSerialization.jsonObject(with: Data(item.utf8)) as? [String: Any])
            .flatMap { $0["timestamp"] as? String }
            .flatMap { ISO8601DateFormatter.fractional.date(from: $0) }
        lock.withLock { timestamps[item] = .some(stamp) }
        return stamp
    }

    private static let lock = NSLock()
    nonisolated(unsafe) private static var timestamps: [String: Date?] = [:]
    nonisolated(unsafe) private static var scenarios: [String: Scenario] = [:]
    /// Requests no scenario owned, or that broke a rule: any is a failure.
    nonisolated(unsafe) private static var strays: [Request] = []

    static func register(_ scenario: Scenario, token: String) {
        lock.withLock { scenarios[token] = scenario }
    }

    static var badRequests: [Request] { lock.withLock { strays } }

    static var session: URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [StandInBeeper.self]
        return URLSession(configuration: configuration)
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}

    override func startLoading() {
        let url = request.url!
        let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        let bearer = request.value(forHTTPHeaderField: "Authorization").flatMap {
            $0.hasPrefix("Bearer ") ? String($0.dropFirst("Bearer ".count)) : nil
        }
        let seen = Request(
            method: request.httpMethod ?? "GET", host: url.host ?? "", port: url.port, path: url.path,
            query: Dictionary(items.map { ($0.name, $0.value ?? "") }, uniquingKeysWith: { _, last in last }),
            bearer: bearer)
        let scenario = Self.lock.withLock { bearer.flatMap { Self.scenarios[$0] } }
        // Beeper is only ever asked with GET, on this Mac, never on its
        // real port; anything else is recorded as a failure and refused.
        let rulesKept = seen.method == "GET" && ChatAppClient.isLoopback(url) && url.port != 23373
        guard rulesKept, let scenario else {
            Self.lock.withLock { Self.strays.append(seen) }
            finish(status: 418, body: "{}")
            return
        }
        respond(scenario.answer(seen), to: seen)
    }

    fileprivate func respond(_ answer: Answer, to seen: Request) {
        switch answer {
        case .held(let gate, let later):
            let parked = Parked(self, later, seen)
            Task {
                await gate.pass()
                parked.loader.respond(parked.answer, to: parked.seen)
            }
        case .brokenPaging(let items, let broken):
            let (status, body) = Self.brokenPage(items, broken, query: seen.query)
            finish(status: status, body: body)
        case .redirect(let location):
            let response = HTTPURLResponse(url: request.url!, statusCode: 302, httpVersion: "HTTP/1.1",
                                           headerFields: ["Location": location])!
            client?.urlProtocol(self, wasRedirectedTo: URLRequest(url: URL(string: location)!), redirectResponse: response)
            finish(status: 302, body: "{}")
        case .body(let body): finish(status: 200, body: body)
        case .messages(let items, let newestFirst):
            let (status, body) = Self.page(items, newestFirst: newestFirst, query: seen.query)
            finish(status: status, body: body)
        case .status(let code, let body): finish(status: code, body: body)
        case .refused: client?.urlProtocol(self, didFailWithError: URLError(.cannotConnectToHost))
        }
    }

    private func finish(status: Int, body: String) {
        let response = HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: "HTTP/1.1",
                                       headerFields: ["Content-Type": "application/json"])!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}

/// Slack, for `auth.test` (the workspace the token reads) and an empty search.
/// A token starting `fake-slack-flaky` fails its first `auth.test`.
private final class StandInSlack: URLProtocol {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var failedOnce: Set<String> = []
    nonisolated(unsafe) private static var holds: [String: Gate] = [:]

    /// Holds the first answer to `token` until `gate` opens.
    static func hold(_ token: String, until gate: Gate) {
        lock.withLock { holds["Bearer \(token)"] = gate }
    }

    static var session: URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [StandInSlack.self]
        return URLSession(configuration: configuration)
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}

    private var slowDone = false

    override func startLoading() {
        let url = request.url!
        let body: String
        let bearer = request.value(forHTTPHeaderField: "Authorization") ?? ""
        // A token held with `hold(_:until:)` is first answered once its gate opens.
        if !slowDone, let gate = Self.lock.withLock({ Self.holds[bearer] }) {
            slowDone = true
            let parked = ParkedSlack(self)
            Task {
                await gate.pass()
                parked.loader.startLoading()
            }
            return
        }
        let flaky = bearer.hasPrefix("Bearer fake-slack-flaky") && Self.lock.withLock { Self.failedOnce.insert(bearer).inserted }
        switch url.path {
        case "/api/auth.test" where flaky: body = #"{"ok":false,"error":"fatal_error"}"#
        case "/api/auth.test": body = #"{"ok":true,"user_id":"UME1","user":"me","team_id":"TNATIVE","team":"acme"}"#
        case "/api/search.messages": body = #"{"ok":true,"messages":{"matches":[]}}"#
        default: body = #"{"ok":false,"error":"unknown_method"}"#
        }
        let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1",
                                       headerFields: ["Content-Type": "application/json"])!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}

/// This Mac's speech, made silent, remembering what it was asked to say.
private final class RecordingLocal: LocalSpeaking, @unchecked Sendable {
    private let lock = NSLock()
    private var said: [String] = []
    var spoken: [String] { lock.withLock { said } }
    func speak(_ text: String, voiceID: String) async throws { lock.withLock { said.append(text) } }
}

// MARK: - A monitor on a scratch engine

@MainActor
private struct Rig {
    let root: URL
    let engine: VitruvianSpeakerEngine
    let monitor: ChatMonitorService
    let beeper: StandInBeeper.Scenario
    let token: String
    /// Everything said on "this Mac", in order.
    let local = RecordingLocal()

    /// A monitor on an engine in a scratch folder, speaking (silently) on
    /// "this Mac", reading Beeper through the stand-in with `token`.
    /// `plainHistory` writes the history file without the atomic swap and
    /// sync: for the flood tests, which speak hundreds of messages and check
    /// none of the history. An atomic, synced write each was most of their
    /// time. BroadcastHistoryTests cover the atomic write.
    init(monitorConfig: ChatMonitorConfig, beeperToken: String?, slackToken: String? = nil,
         beeper: StandInBeeper.Scenario, plainHistory: Bool = false) throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("vitruvian-speaker-beeper-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let profile = VitruvianSpeakerProfile.extension(
            dataFolder: root.appendingPathComponent("data"), toolFolder: nil,
            messagePrefix: "test.\(UUID().uuidString).vitruvian-speaker")
        for url in [profile.settingsURL, profile.historyURL, profile.secretsURL, profile.monitorStatusURL] {
            try #require(url.path.hasPrefix(root.path + "/"), "\(url.path) is outside the scratch folder")
        }
        // Never the real Beeper: the address the monitor is given is not its port.
        try #require(standInBase.port != 23373 && ChatAppClient.isLoopback(standInBase))
        engine = VitruvianSpeakerEngine(
            profile: profile, session: StandInSlack.session, local: local,
            history: plainHistory
                ? BroadcastHistory(fileURL: profile.historyURL, write: BroadcastHistory.plainWrite)
                : BroadcastHistory(fileURL: profile.historyURL))
        var config = SpeakerConfig(enabled: true, quietHoursEnabled: false, chatMonitor: monitorConfig)
        config.speakHome = false
        config.speakLocal = true
        engine.config.config = config
        try engine.secrets.save(Secrets(slackToken: slackToken, beeperToken: beeperToken))
        token = beeperToken ?? ""
        if let beeperToken { StandInBeeper.register(beeper, token: beeperToken) }
        self.beeper = beeper
        monitor = ChatMonitorService(
            configManager: engine.config, secrets: engine.secrets, home: engine.home, announcer: engine.announcer,
            statusFile: ChatMonitorStatusFile(url: profile.monitorStatusURL), auth: engine.auth,
            chatSession: StandInSlack.session, slackSession: StandInSlack.session,
            beeperSession: StandInBeeper.session, beeperBaseURL: standInBase)
        monitor.runsLoop = false
        monitor.now = { [start] in start }
    }

    mutating func startMonitor() async {
        monitor.start()
        await monitor.readSlackIdentity()
    }

    /// One poll, `seconds` after the monitor started.
    mutating func poll(at seconds: TimeInterval) async {
        let when = start.addingTimeInterval(seconds)
        monitor.now = { when }
        await monitor.pollOnce()
    }

    /// What was spoken, as the history keeps it, oldest first.
    var spoken: [String] { engine.history.load().reversed().filter { $0.source == "Beeper" }.map(\.text) }

    func finish() {
        monitor.stop()
        try? FileManager.default.removeItem(at: root)
    }

    /// Every request carried this test's token, went to the stand-in's
    /// address, and was a GET; nothing broke a rule.
    func expectOnlyGoodGETs(sourceLocation: SourceLocation = #_sourceLocation) {
        #expect(beeper.requests.allSatisfy {
            $0.method == "GET" && $0.bearer == token && $0.port == standInBase.port && $0.host == "localhost"
        }, "\(beeper.requests)", sourceLocation: sourceLocation)
        #expect(StandInBeeper.badRequests.filter { $0.bearer == token }.isEmpty,
                "requests that broke a rule: \(StandInBeeper.badRequests)", sourceLocation: sourceLocation)
    }
}

/// A made-up token, unique to the test. // gitleaks:allow (made-up test token)
private func fakeToken() -> String { "fake-beeper-test-token-\(UUID().uuidString)" } // gitleaks:allow (made-up test token)

// MARK: - Pure rules

@Suite struct BeeperRulesTests {
    @Test func classifyGoesByBridgeThenAccountIdThenNetwork() {
        let cases: [(BeeperAccount, ChatAppClient.Kind)] = [
            (BeeperAccount(accountID: "slackgo.T01-U02", network: "Slack"), .slack(team: "T01")),
            (BeeperAccount(accountID: "x", bridgeType: "slackgo", network: ""), .slack(team: nil)),
            (BeeperAccount(accountID: "slackgo.T01-U02", bridgeType: "slackgo", network: "Slack"), .slack(team: "T01")),
            (BeeperAccount(accountID: "local-slack_abc", network: ""), .slack(team: nil)),
            (BeeperAccount(accountID: "abc", network: "Slack"), .slack(team: nil)),
            (BeeperAccount(accountID: "googlechat.abc", network: ""), .googleChat),
            (BeeperAccount(accountID: "abc", bridgeType: "googlechat", network: ""), .googleChat),
            (BeeperAccount(accountID: "abc", network: "Google Chat"), .googleChat),
            // Google Messages is texts and RCS, never Google Chat.
            (BeeperAccount(accountID: "gmessages.me@example.test/0", bridgeType: "gmessages", network: "Google Messages"), .other),
            (BeeperAccount(accountID: "gmessages.me@example.test/0", network: "Google Messages"), .other),
            (BeeperAccount(accountID: "local-whatsapp_ba_x", bridgeType: "whatsapp", network: "WhatsApp"), .other),
            (BeeperAccount(accountID: "local-signal_x", network: "Signal"), .other),
            (BeeperAccount(accountID: "matrix", network: "Beeper"), .other),
        ]
        for (account, kind) in cases {
            #expect(ChatAppClient.classify(account) == kind, "\(account)")
        }
    }

    @Test func slackTeamComesFromASlackgoAccountIdOnly() {
        #expect(ChatAppClient.slackTeam(accountID: "slackgo.T0ABC-U0DEF") == "T0ABC")
        #expect(ChatAppClient.slackTeam(accountID: "slackgo.-U0DEF") == nil)
        #expect(ChatAppClient.slackTeam(accountID: "slackgo.T0ABC") == nil)
        #expect(ChatAppClient.slackTeam(accountID: "gmessages.a-b") == nil)
        #expect(ChatAppClient.slackTeam(accountID: "local-slack_T0-U0") == nil)
    }

    /// James's rule: nothing spoken twice. Slack by workspace; a workspace
    /// not known is skipped; Google Chat while its switch is on.
    @Test func theDuplicatesRule() {
        let native = BeeperAccount(accountID: "slackgo.TNATIVE-U1", network: "Slack")
        let other = BeeperAccount(accountID: "slackgo.TOTHER-U2", network: "Slack")
        let noTeam = BeeperAccount(accountID: "local-slack_x", network: "Slack")
        let chat = BeeperAccount(accountID: "googlechat.x", network: "Google Chat")
        let sms = BeeperAccount(accountID: "gmessages.x/0", network: "Google Messages")
        let whatsapp = BeeperAccount(accountID: "local-whatsapp_x", network: "WhatsApp")
        func skipped(_ a: BeeperAccount, slack: Bool, chatOn: Bool, team: String?) -> Bool {
            ChatAppClient.isSkipped(a, config: ChatMonitorConfig(slackEnabled: slack, googleChatEnabled: chatOn), nativeSlackTeam: team)
        }
        // Slack on, workspace known: only that workspace.
        #expect(skipped(native, slack: true, chatOn: false, team: "TNATIVE"))
        #expect(!skipped(other, slack: true, chatOn: false, team: "TNATIVE"))
        #expect(skipped(noTeam, slack: true, chatOn: false, team: "TNATIVE"))
        // Slack on, workspace unknown: every Slack account.
        #expect(skipped(native, slack: true, chatOn: false, team: nil))
        #expect(skipped(other, slack: true, chatOn: false, team: nil))
        // An Enterprise Grid account may carry the grid's id: the same
        // Slack user is the same workspace, whatever the team says.
        #expect(ChatAppClient.isSkipped(BeeperAccount(accountID: "slackgo.E0GRID-UME1", network: "Slack"),
                                       config: ChatMonitorConfig(slackEnabled: true), nativeSlackTeam: "TNATIVE", nativeSlackUser: "UME1"))
        #expect(!ChatAppClient.isSkipped(BeeperAccount(accountID: "slackgo.E0GRID-UOTHER", network: "Slack"),
                                        config: ChatMonitorConfig(slackEnabled: true), nativeSlackTeam: "TNATIVE", nativeSlackUser: "UME1"))
        #expect(ChatAppClient.slackUser(accountID: "slackgo.T0ABC-U0DEF") == "U0DEF")
        #expect(ChatAppClient.slackUser(accountID: "local-slack_T0-U0") == nil)
        // Slack off: none.
        #expect(!skipped(native, slack: false, chatOn: false, team: "TNATIVE"))
        #expect(!skipped(other, slack: false, chatOn: false, team: nil))
        // Google Chat by its switch; Google Messages never.
        #expect(skipped(chat, slack: false, chatOn: true, team: nil))
        #expect(!skipped(chat, slack: true, chatOn: false, team: nil))
        #expect(!skipped(sms, slack: true, chatOn: true, team: nil))
        #expect(!skipped(whatsapp, slack: true, chatOn: true, team: nil))
    }

    /// A network's key names it in the settings and in a switch's id: the
    /// same for every account on it, and well formed whatever Beeper sends.
    @Test func networkKeyIsStableAndWellFormed() {
        let cases: [(BeeperAccount, String)] = [
            (BeeperAccount(accountID: "local-whatsapp_ba_FAKE", bridgeType: "whatsapp", network: "WhatsApp"), "whatsapp"),
            (BeeperAccount(accountID: "local-signal_FAKE", network: "Signal"), "signal"),
            (BeeperAccount(accountID: "gmessages.someone@example.test/0", network: "Google Messages"), "gmessages"),
            (BeeperAccount(accountID: "matrix", network: "Beeper"), "matrix"),
            (BeeperAccount(accountID: "googlechat.1061", network: "Google Chat"), "googlechat"),
            (BeeperAccount(accountID: "slackgo.TFAKE-UFAKE", network: "Slack"), "slackgo"),
            // The bridge's type wins, in the key's own letters.
            (BeeperAccount(accountID: "slackgo.TFAKE-UFAKE", bridgeType: "SlackGo", network: "Slack"), "slackgo"),
            (BeeperAccount(accountID: "x", bridgeType: "Tele gram!", network: ""), "telegram"),
            (BeeperAccount(accountID: "LOCAL-Telegram_FAKE", network: "Telegram"), "telegram"),
            (BeeperAccount(accountID: "someone@example.test", network: "Email"), "someone"),
            // Nothing usable in the bridge or the id: the network's name.
            (BeeperAccount(accountID: "@x:fake.test", bridgeType: "?", network: "Google Messages"), "googlemessages"),
            (BeeperAccount(accountID: "local-", network: "iMessage"), "imessage"),
            // Nothing at all: still a key.
            (BeeperAccount(accountID: "", network: ""), "beeper"),
            (BeeperAccount(accountID: "/", bridgeType: "", network: "✉️"), "beeper"),
            // Never longer than a block id has room for.
            (BeeperAccount(accountID: "x", bridgeType: String(repeating: "b", count: 300), network: ""),
             String(repeating: "b", count: ChatAppClient.maxNetworkKeyLength)),
        ]
        let wellFormed = try! Regex("^[a-z0-9_-]+$")
        for (account, key) in cases {
            let got = ChatAppClient.networkKey(account)
            #expect(got == key, "\(account)")
            #expect(got.wholeMatch(of: wellFormed) != nil, "\(got)")
        }
        // Two WhatsApp accounts are one network.
        #expect(ChatAppClient.networkKey(BeeperAccount(accountID: "local-whatsapp_ba_ONE", network: "WhatsApp"))
                == ChatAppClient.networkKey(BeeperAccount(accountID: "local-whatsapp_ba_TWO", bridgeType: "whatsapp", network: "WhatsApp")))
    }

    @Test func aNetworkIsMutedByItsKey() {
        let whatsapp = BeeperAccount(accountID: "local-whatsapp_ba_FAKE", bridgeType: "whatsapp", network: "WhatsApp")
        let signal = BeeperAccount(accountID: "local-signal_FAKE", network: "Signal")
        let config = ChatMonitorConfig(beeperEnabled: true, beeperMutedNetworks: ["whatsapp"])
        #expect(ChatAppClient.isMuted(whatsapp, config: config))
        #expect(!ChatAppClient.isMuted(signal, config: config))
        #expect(!ChatAppClient.isMuted(whatsapp, config: ChatMonitorConfig(beeperEnabled: true)))
    }

    @Test func whatIsAnnouncedInEachMode() {
        let me: Set<String> = ["@me:fake.test"]
        let dm = BeeperChat(id: "d", isDirect: true)
        let group = BeeperChat(id: "g", isDirect: false, title: "Family")
        func m(type: String = "TEXT", isSender: Bool = false, mentions: [String] = [], hidden: Bool = false, deleted: Bool = false,
               sender: String = "@alice:fake.test") -> BeeperMessage {
            BeeperMessage(id: "1", chatID: "c", accountID: "a", senderID: sender, timestamp: start, type: type, text: "hi",
                          isSender: isSender, isHidden: hidden, isDeleted: deleted, mentions: mentions)
        }
        func says(_ msg: BeeperMessage, _ chat: BeeperChat?, _ mode: ChatMonitorConfig.BeeperAnnounce, muteOwn: Bool = true) -> Bool {
            ChatAppClient.shouldAnnounce(msg, chat: chat, ownUserIDs: me, mode: mode, muteOwn: muteOwn)
        }
        #expect(says(m(), dm, .directAndMentions))
        #expect(!says(m(), group, .directAndMentions))
        #expect(says(m(mentions: ["@me:fake.test"]), group, .directAndMentions))
        #expect(says(m(mentions: ["@room"]), group, .directAndMentions))
        #expect(!says(m(mentions: ["@someone-else:fake.test"]), group, .directAndMentions))
        #expect(says(m(), group, .all))
        // An unknown chat is treated as a group.
        #expect(!says(m(), nil, .directAndMentions))
        #expect(!says(m(type: "REACTION"), dm, .all))
        #expect(!says(m(hidden: true), dm, .all))
        #expect(!says(m(deleted: true), dm, .all))
        #expect(!says(m(isSender: true), dm, .all))
        #expect(!says(m(sender: "@me:fake.test"), dm, .all))
        #expect(says(m(isSender: true), dm, .all, muteOwn: false))
        #expect(!says(m(), BeeperChat(id: "d", isDirect: true, isMuted: true), .all))
        #expect(!says(m(), BeeperChat(id: "d", isDirect: true, isLowPriority: true), .all))
    }

    @Test func whatIsSaidOfAMessage() {
        func text(_ type: String, _ body: String) -> String? {
            ChatAppClient.spokenText(BeeperMessage(id: "1", chatID: "c", accountID: "a", timestamp: start, type: type, text: body))
        }
        #expect(text("TEXT", "  hello \n there ") == "hello there")
        #expect(text("TEXT", "  ") == nil)
        #expect(text("NOTICE", "server says") == "server says")
        #expect(text("IMAGE", "") == "sent a photo")
        #expect(text("IMAGE", "the view") == "sent a photo: the view")
        #expect(text("VIDEO", "") == "sent a video")
        #expect(text("VOICE", "") == "sent a voice message")
        #expect(text("AUDIO", "") == "sent an audio file")
        #expect(text("FILE", "") == "sent a file")
        #expect(text("STICKER", "") == "sent a sticker")
        #expect(text("LOCATION", "") == "shared a location")
    }

    @Test func theSpokenLineNamesTheNetworkAndTheGroup() {
        let msg = BeeperMessage(id: "1", chatID: "c", accountID: "a", senderName: "Bob", timestamp: start, text: "hi")
        let account = BeeperAccount(accountID: "a", network: "Signal")
        #expect(ChatAppClient.incoming(msg, chat: BeeperChat(id: "c", isDirect: false, title: "Family"), account: account, text: "hi")
                .spokenLine == "Signal message from Bob in Family: hi")
        #expect(ChatAppClient.incoming(msg, chat: BeeperChat(id: "c", isDirect: true, title: "Bob"), account: account, text: "hi")
                .spokenLine == "Signal message from Bob: hi")
        // No account known: the chat's network; neither: Beeper.
        #expect(ChatAppClient.incoming(msg, chat: BeeperChat(id: "c", isDirect: true, network: "Telegram"), account: nil, text: "hi")
                .spokenLine == "Telegram message from Bob: hi")
        #expect(ChatAppClient.incoming(msg, chat: nil, account: nil, text: "hi").spokenLine == "Beeper message from Bob: hi")
        // Slack and Google Chat read as before.
        #expect(IncomingMessage(source: .slack, id: "1", timestamp: start, senderId: "", senderName: "alice", channel: "general",
                                text: "hi").spokenLine == "Slack message from alice in general: hi")
    }

    /// The address can be moved for a test, only on this Mac; anything
    /// else reads nothing rather than falling back to the real Beeper.
    @Test func theAddressStaysOnThisMac() {
        #expect(ChatAppClient.baseURL(environment: [:]) == .success(URL(string: "http://localhost:23373")!))
        #expect(ChatAppClient.baseURL(environment: ["VITRUVIAN_SPEAKER_BEEPER_URL": ""]) == .success(ChatAppClient.defaultBaseURL))
        for good in ["http://localhost:5000", "http://127.0.0.1:5000", "http://[::1]:5000"] {
            #expect(ChatAppClient.baseURL(environment: ["VITRUVIAN_SPEAKER_BEEPER_URL": good]) == .success(URL(string: good)!), "\(good)")
        }
        for bad in ["http://example.com:23373", "https://localhost:5000", "http://192.168.1.10:23373", "localhost:5000",
                    "http://localhost.example.com"] {
            guard case .failure = ChatAppClient.baseURL(environment: ["VITRUVIAN_SPEAKER_BEEPER_URL": bad]) else {
                Issue.record("\(bad) was taken")
                continue
            }
        }
    }

    /// Every test run names a Beeper on this Mac that nothing listens on
    /// (the Bazel test targets' `env`), so a test that
    /// forgets its stand-in can never reach the real Beeper Desktop.
    @Test func testRunsNeverPointAtTheRealBeeper() throws {
        let url = try ChatAppClient.baseURL(environment: ProcessInfo.processInfo.environment).get()
        #expect(url.port != 23373, "run the tests through the Bazel targets, which set VITRUVIAN_SPEAKER_BEEPER_URL")
        #expect(url != ChatAppClient.defaultBaseURL)
    }

    @Test func accountsReadAsAListOrUnderItems() {
        let list = ChatAppClient.parseAccounts(try! JSONSerialization.jsonObject(with: Data(accountsBody.utf8)))
        #expect(list.count == 6)
        #expect(list[0] == BeeperAccount(accountID: "local-whatsapp_ba_FAKE", bridgeType: "whatsapp", network: "WhatsApp",
                                         userID: "@me-wa:fake.test"))
        let wrapped = ChatAppClient.parseAccounts(["items": [["accountID": "a", "network": "Signal"], ["network": "no id"]]])
        #expect(wrapped == [BeeperAccount(accountID: "a", network: "Signal")])
        #expect(ChatAppClient.parseAccounts("nonsense").isEmpty)
    }

    @Test func aSearchReadsOldestFirstWithItsChats() throws {
        let json = try #require(try JSONSerialization.jsonObject(with: Data(searchBody(everyCase.reversed()).utf8)) as? [String: Any])
        let found = ChatAppClient.parseSearch(json)
        #expect(found.messages.count == everyCase.count)
        #expect(found.messages.first?.id == "m-old")
        #expect(found.messages.map(\.timestamp) == found.messages.map(\.timestamp).sorted())
        #expect(found.chats["sig-family"]?.isDirect == false)
        #expect(found.chats["wa-dm"]?.isDirect == true)
        #expect(found.chats["muted-dm"]?.isMuted == true)
        #expect(found.messages.first { $0.id == "m-sig-plain" }?.mentions == [])
    }

    @Test func aCouriersChatOwnReadAloudChoiceWinsOverTheSetting() throws {
        // Courier sends `readAloud` only when the person chose Every Message or Never for the chat.
        let json: [String: Any] = [
            "chats": [
                "g-always": ["id": "g-always", "type": "group", "readAloud": "always"],
                "d-never": ["id": "d-never", "type": "single", "readAloud": "never"],
                "g-plain": ["id": "g-plain", "type": "group"],
                "g-odd": ["id": "g-odd", "type": "group", "readAloud": "sometimes"],
            ],
            "items": [],
        ]
        let chats = ChatAppClient.parseSearch(json).chats
        #expect(chats["g-always"]?.readAloud == .always)
        #expect(chats["d-never"]?.readAloud == .never)
        #expect(chats["g-plain"]?.readAloud == .followSettings)
        #expect(chats["g-odd"]?.readAloud == .followSettings)

        let me: Set<String> = ["@me:fake.test"]
        func says(_ chat: BeeperChat?, _ mode: ChatMonitorConfig.BeeperAnnounce, mine: Bool = false) -> Bool {
            let msg = BeeperMessage(id: "1", chatID: chat?.id ?? "x", accountID: "a",
                                    senderID: mine ? "@me:fake.test" : "@alice:fake.test",
                                    timestamp: start, type: "TEXT", text: "hi", isSender: mine)
            return ChatAppClient.shouldAnnounce(msg, chat: chat, ownUserIDs: me, mode: mode, muteOwn: true)
        }
        // Every Message reads a group even when only direct messages and mentions are read.
        #expect(says(chats["g-always"], .directAndMentions))
        // Never silences even a direct message with every message read.
        #expect(!says(chats["d-never"], .all))
        // No choice behaves as before.
        #expect(!says(chats["g-plain"], .directAndMentions))
        #expect(says(chats["g-plain"], .all))
        // Every Message still skips my own messages, and a muted or low-priority chat stays silent.
        #expect(!says(chats["g-always"], .all, mine: true))
        #expect(!says(BeeperChat(id: "m", isDirect: false, isMuted: true, readAloud: .always), .all))
        #expect(!says(BeeperChat(id: "l", isDirect: false, isLowPriority: true, readAloud: .always), .all))
    }

    @Test func connectionErrorsSayWhatHappened() {
        #expect(ChatAppClient.mapped(URLError(.cannotConnectToHost)) == .beeperNotRunning)
        #expect(ChatAppClient.mapped(URLError(.networkConnectionLost)) == .beeperNotRunning)
        #expect(ChatMonitorError.beeperNotRunning.localizedDescription.contains("isn't running"))
        #expect(ChatAppClient.mapped(URLError(.timedOut)).localizedDescription.contains("did not answer"))
        #expect(ChatAppClient.mapped(URLError(.appTransportSecurityRequiresSecureConnection)).localizedDescription
                .contains("App Transport Security"))
    }

    @Test func beeperOnWithoutATokenIsASetupProblem() {
        let on = ChatMonitorConfig(beeperEnabled: true)
        #expect(ChatMonitorService.setupProblems(config: on, hasSlackToken: false, hasChatScopes: false, gwsInstalled: false,
                                                 hasBeeperToken: false) == [.beeperTokenMissing])
        #expect(ChatMonitorService.setupProblems(config: on, hasSlackToken: false, hasChatScopes: false, gwsInstalled: false,
                                                 hasBeeperToken: true).isEmpty)
        #expect(ChatMonitorService.setupProblems(config: ChatMonitorConfig(), hasSlackToken: false, hasChatScopes: false,
                                                 gwsInstalled: false, hasBeeperToken: false).isEmpty)
    }

    @Test func theReadingLine() {
        #expect(ChatMonitorService.beeperReadingLine(networks: nil, skipped: nil) == nil)
        #expect(ChatMonitorService.beeperReadingLine(networks: ["Signal", "WhatsApp"], skipped: [])
                == "Reading Beeper: Signal, WhatsApp")
        #expect(ChatMonitorService.beeperReadingLine(networks: ["WhatsApp", "Signal"], skipped: ["Slack"])
                == "Reading Beeper: WhatsApp, Signal · Slack skipped (read directly)")
        #expect(ChatMonitorService.beeperReadingLine(networks: [], skipped: nil) == "Reading Beeper: no networks")
    }
}

// MARK: - Settings and the status file

@Suite struct BeeperSettingsTests {
    @Test func olderSettingsReadWithBeeperOff() throws {
        let old = try JSONDecoder().decode(ChatMonitorConfig.self, from: Data(#"{"slack_enabled": true}"#.utf8))
        #expect(!old.beeperEnabled)
        #expect(old.beeperAnnounce == .directAndMentions)
        #expect(old.anySourceEnabled)
        #expect(!ChatMonitorConfig().anySourceEnabled)
        #expect(ChatMonitorConfig(beeperEnabled: true).anySourceEnabled)
    }

    @Test func beeperSettingsRoundTripUnderTheirSnakeCaseKeys() throws {
        let config = ChatMonitorConfig(beeperEnabled: true, beeperAnnounce: .all)
        let json = try #require(try JSONSerialization.jsonObject(with: JSONEncoder().encode(config)) as? [String: Any])
        #expect(json["beeper_enabled"] as? Bool == true)
        #expect(json["beeper_announce"] as? String == "all")
        #expect(try JSONDecoder().decode(ChatMonitorConfig.self, from: JSONEncoder().encode(config)) == config)
    }

    @Test func mutedNetworksRoundTripAndOlderSettingsMuteNone() throws {
        let old = try JSONDecoder().decode(ChatMonitorConfig.self, from: Data(#"{"beeper_enabled": true}"#.utf8))
        #expect(old.beeperMutedNetworks == [])
        let config = ChatMonitorConfig(beeperEnabled: true, beeperMutedNetworks: ["whatsapp", "telegram"])
        let json = try #require(try JSONSerialization.jsonObject(with: JSONEncoder().encode(config)) as? [String: Any])
        #expect(json["beeper_muted_networks"] as? [String] == ["whatsapp", "telegram"])
        #expect(try JSONDecoder().decode(ChatMonitorConfig.self, from: JSONEncoder().encode(config)) == config)
    }

    @Test func anAnnounceChoiceFromANewerVersionReadsAsTheDefault() throws {
        let read = try JSONDecoder().decode(
            ChatMonitorConfig.self, from: Data(#"{"beeper_enabled": true, "beeper_announce": "only_vips"}"#.utf8))
        #expect(read.beeperEnabled)
        #expect(read.beeperAnnounce == .directAndMentions)
    }

    @Test func theTokenIsKeptBesideTheOthers() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("vitruvian-speaker-beeper-secrets-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = SecretStore(fileURL: dir.appendingPathComponent("secrets.json"))
        try store.save(Secrets(slackToken: "fake-slack")) // gitleaks:allow (made-up test token)
        try store.update { $0.beeperToken = "fake-beeper" } // gitleaks:allow (made-up test token)
        #expect(store.load().beeperToken == "fake-beeper")
        #expect(store.load().slackToken == "fake-slack")
        // An older file, without the key, reads with none.
        try Data(#"{"slackToken":"x"}"#.utf8).write(to: store.fileURL)
        #expect(store.load().beeperToken == nil)
    }

    @Test func theStatusFileCarriesTheNetworksAndOlderFilesRead() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("vitruvian-speaker-beeper-status-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let file = ChatMonitorStatusFile(url: dir.appendingPathComponent(ChatMonitorStatusFile.fileName))
        let status = ChatMonitorStatus(isRunning: true, beeperNetworks: ["Signal", "WhatsApp"],
                                       beeperSkippedNetworks: ["Slack (acme)"], pid: 42)
        try file.write(status)
        #expect(file.read() == status)
        let raw = try String(contentsOf: file.url, encoding: .utf8)
        #expect(raw.contains("\"beeper_networks\"") && raw.contains("\"beeper_skipped_networks\""))
        try Data(#"{"is_running": true, "pid": 7}"#.utf8).write(to: file.url)
        #expect(file.read()?.beeperNetworks == nil)
        #expect(file.read()?.isRunning == true)
    }
}

// MARK: - The monitor reading Beeper

@MainActor
@Suite struct BeeperMonitorTests {
    /// Every case the design lists, in one search: Slack on (its token
    /// reads workspace TNATIVE, "acme"), Google Chat on, Beeper in its
    /// default mode, own messages skipped.
    @Test func everyCaseInOnePoll() async throws {
        let scenario = StandInBeeper.Scenario(searches: [.messages(everyCase)])
        var rig = try Rig(
            monitorConfig: ChatMonitorConfig(slackEnabled: true, googleChatEnabled: true, googleChatSource: .api,
                                             beeperEnabled: true),
            beeperToken: fakeToken(), slackToken: "fake-slack-token", beeper: scenario) // gitleaks:allow (made-up test token)
        defer { rig.finish() }
        await rig.startMonitor()
        try #require(rig.monitor.isRunning, "\(rig.monitor.lastError ?? "")")
        await rig.poll(at: 30)

        #expect(rig.spoken == [
            "WhatsApp message from Alice: Dinner at seven",
            "Signal message from Bob in Family: can you call grandma",
            "Slack message from Dan: other workspace",
            "Google Messages message from Eve: Running late",
            "WhatsApp message from Alice: sent a photo",
        ])
        #expect(rig.monitor.beeperNetworks == ["Google Messages", "Signal", "Slack", "WhatsApp"])
        #expect(rig.monitor.beeperSkippedNetworks == ["Google Chat", "Slack (acme)"])
        let status = try #require(ChatMonitorStatusFile(url: rig.engine.profile.monitorStatusURL).read())
        #expect(status.beeperSkippedNetworks == ["Google Chat", "Slack (acme)"])

        // Asked as the design says: after the start, 20 at most, muted and
        // low-priority chats left out, other people's only.
        let search = try #require(rig.beeper.searches.first)
        #expect(search.query["dateAfter"] == ISO8601DateFormatter.fractional.string(from: start))
        #expect(search.query["limit"] == "20")
        #expect(search.query["includeMuted"] == "false")
        #expect(search.query["excludeLowPriority"] == "true")
        #expect(search.query["sender"] == "others")
        #expect(rig.beeper.requests.map(\.path) == ["/v1/accounts", "/v1/messages/search"])
        rig.expectOnlyGoodGETs()
    }

    /// Slack on with no token: the workspace is not known, so every Slack
    /// account in Beeper is skipped. Google Chat off: its messages speak.
    @Test func slackOnWithAnUnknownWorkspaceSkipsEverySlack() async throws {
        let scenario = StandInBeeper.Scenario(searches: [.messages(everyCase)])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(slackEnabled: true, beeperEnabled: true, beeperAnnounce: .all),
                          beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 30)
        #expect(!rig.spoken.contains { $0.hasPrefix("Slack") })
        #expect(rig.spoken.contains("Google Chat message from Gus: google chat dm"))
        // `.all`: the group message without a mention speaks too.
        #expect(rig.spoken.contains("Signal message from Bob in Family: lol"))
        #expect(rig.monitor.beeperSkippedNetworks == ["Slack"])
        rig.expectOnlyGoodGETs()
    }

    /// A message that arrives late, inside the look-back window, is spoken
    /// once; the one spoken before is not spoken again; nothing from before
    /// the monitor started ever is.
    @Test func theLookBackWindowSpeaksALateMessageOnce() async throws {
        let a = message("a", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: 990, text: "first")
        let late = message("late", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: 995, text: "late one")
        let old = message("old", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: -5, text: "before start")
        let scenario = StandInBeeper.Scenario(searches: [
            .messages([a, old]), .messages([a, late, old]), .messages([a, late]),
        ])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 1000)
        await rig.poll(at: 1060)
        await rig.poll(at: 1120)
        #expect(rig.spoken == ["WhatsApp message from Alice: first", "WhatsApp message from Alice: late one"])
        let after = rig.beeper.polls.map { $0.query["dateAfter"] }
        #expect(after == [
            ISO8601DateFormatter.fractional.string(from: start),
            ISO8601DateFormatter.fractional.string(from: start.addingTimeInterval(1000 - 300)),
            ISO8601DateFormatter.fractional.string(from: start.addingTimeInterval(1060 - 300)),
        ])
        rig.expectOnlyGoodGETs()
    }

    /// The window never empties its memory wholesale: after more than 500
    /// messages (where the monitor's other memory starts again), the ones
    /// still in the window are not spoken again. Six polls 400 s apart, 90
    /// messages in the minute before each: each window holds the last
    /// poll's 90 and the new 90, under the 200 a poll reads.
    @Test func manyMessagesAreNotSpokenAgain() async throws {
        var all: [String] = []
        var answers: [StandInBeeper.Answer] = []
        for poll in 1...6 {
            let at = Double(poll * 400)
            all += (0..<90).map {
                message("p\(poll)n\($0)", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice",
                        at: at - 60 + Double($0) / 2, text: "p\(poll)n\($0)")
            }
            answers.append(.messages(all))
        }
        let scenario = StandInBeeper.Scenario(searches: answers)
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: fakeToken(), beeper: scenario,
                          plainHistory: true)
        defer { rig.finish() }
        await rig.startMonitor()
        for poll in 1...6 { await rig.poll(at: Double(poll * 400)) }
        #expect(rig.local.spoken.count == 540)
        #expect(Set(rig.local.spoken).count == 540)
        await rig.poll(at: 2410)
        #expect(rig.local.spoken.count == 540, "\(rig.local.spoken.count - 540) spoken again")
        #expect(rig.monitor.lastError == nil, "\(rig.monitor.lastError ?? "")")
    }

    // MARK: Paging

    /// The wanted DM is on the second page, behind a page of Slack that is
    /// skipped (it is read directly) and a page of group chat without a
    /// mention: it is spoken, once.
    @Test(arguments: [true, false])
    func aMessageOnALaterPageIsSpokenOnce(newestFirst: Bool) async throws {
        let dm = message("dm", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: newestFirst ? 5 : 40,
                         text: "behind the others")
        let noise = (0..<25).map {
            message("s\($0)", chat: "slack-native-dm", account: "slackgo.TNATIVE-UME1", from: "Dee", at: 10 + Double($0) / 10,
                    text: "busy \($0)")
        } + (0..<25).map {
            message("g\($0)", chat: "sig-family", account: "local-signal_FAKE", from: "Bob", at: 20 + Double($0) / 10, text: "chat \($0)")
        }
        let scenario = StandInBeeper.Scenario(searches: [.messages(noise + [dm], newestFirst: newestFirst)])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(slackEnabled: true, beeperEnabled: true),
                          beeperToken: fakeToken(), slackToken: "fake-slack-token", beeper: scenario) // gitleaks:allow (made-up test token)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 60)
        await rig.poll(at: 90)
        #expect(rig.spoken == ["WhatsApp message from Alice: behind the others"])
        #expect(rig.beeper.polls.count == 2)
        #expect(rig.beeper.searches.count == 6, "three pages a poll: \(rig.beeper.searches.count)")
        let next = rig.beeper.searches.dropFirst()
        #expect(next.first?.query["cursor"] == "c20")
        #expect(next.first?.query["direction"] == (newestFirst ? "before" : "after"))
        #expect(rig.beeper.searches.allSatisfy { $0.query["limit"] == "20" })
        #expect(rig.monitor.lastError == nil, "\(rig.monitor.lastError ?? "")")
        rig.expectOnlyGoodGETs()
    }

    /// 250 new messages to speak at once: 200 are read, and the page and
    /// the status file say some may be missed.
    @Test func tooManyNewMessagesSaySo() async throws {
        let many = (0..<250).map {
            message("m\($0)", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: 10 + Double($0) / 10, text: "m\($0)")
        }
        let scenario = StandInBeeper.Scenario(searches: [.messages(many)])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: fakeToken(), beeper: scenario,
                          plainHistory: true)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 60)
        #expect(rig.beeper.searches.count == ChatAppClient.unseenBudget / ChatAppClient.pageLimit)
        #expect(rig.local.spoken.count == 200)
        let said = ChatMonitorError.beeperTooMany.localizedDescription
        #expect(said == "Beeper: too many messages at once; some may be missed. Mute busy chats in Beeper.")
        #expect(rig.monitor.lastError == said)
        #expect(ChatMonitorStatusFile(url: rig.engine.profile.monitorStatusURL).read()?.lastError == said)
        rig.expectOnlyGoodGETs()
    }

    /// A busy window of 300 messages already handled and one new direct
    /// message: the DM is spoken, and nothing says messages were missed,
    /// because none were. Three polls 60 s apart, 150 messages before each
    /// of the first two, the DM before the third; the look-back keeps all
    /// 301 in the third poll's window.
    @Test func aBusyWindowOfHandledMessagesIsNoAlarm() async throws {
        var all: [String] = []
        var answers: [StandInBeeper.Answer] = []
        for poll in 1...2 {
            let at = 340 + Double(poll) * 60
            all += (0..<150).map {
                message("p\(poll)n\($0)", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice",
                        at: at - 50 + Double($0) / 4, text: "p\(poll)n\($0)")
            }
            answers.append(.messages(all))
        }
        let dm = message("dm", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: 515, text: "the new one")
        answers.append(.messages(all + [dm]))
        let scenario = StandInBeeper.Scenario(searches: answers)
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: fakeToken(), beeper: scenario,
                          plainHistory: true)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 400)
        await rig.poll(at: 460)
        #expect(rig.local.spoken.count == 300)
        #expect(rig.monitor.lastError == nil, "\(rig.monitor.lastError ?? "")")
        let before = rig.beeper.searches.count
        await rig.poll(at: 520)
        #expect(rig.beeper.searches.count - before == 16, "301 messages, 20 a page, all read")
        #expect(rig.local.spoken.count == 301)
        #expect(rig.spoken.last == "WhatsApp message from Alice: the new one")
        #expect(rig.monitor.lastError == nil, "\(rig.monitor.lastError ?? "")")
        #expect(ChatMonitorStatusFile(url: rig.engine.profile.monitorStatusURL).read()?.lastError == nil)
        rig.expectOnlyGoodGETs()
    }

    /// A flood of new Slack messages that are skipped (read directly) does
    /// not use up the budget: the DM behind them is spoken, with no alarm.
    @Test func aFloodOfSkippedMessagesIsNoAlarm() async throws {
        let flood = (0..<400).map {
            message("s\($0)", chat: "slack-native-dm", account: "slackgo.TNATIVE-UME1", from: "Dee", at: 20 + Double($0) / 20,
                    text: "busy \($0)")
        }
        let dm = message("dm", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: 10, text: "behind the flood")
        let scenario = StandInBeeper.Scenario(searches: [.messages(flood + [dm])])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(slackEnabled: true, beeperEnabled: true),
                          beeperToken: fakeToken(), slackToken: "fake-slack-token", beeper: scenario) // gitleaks:allow (made-up test token)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 60)
        #expect(rig.spoken == ["WhatsApp message from Alice: behind the flood"])
        #expect(rig.monitor.lastError == nil, "\(rig.monitor.lastError ?? "")")
    }

    /// The safety bound: more than 1000 messages, even ones that do not
    /// count, stop the reading and say some may be missed.
    @Test func theSafetyBoundSaysSo() async throws {
        let flood = (0..<1100).map {
            message("s\($0)", chat: "slack-native-dm", account: "slackgo.TNATIVE-UME1", from: "Dee", at: 10 + Double($0) / 40,
                    text: "busy \($0)")
        }
        let scenario = StandInBeeper.Scenario(searches: [.messages(flood)])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(slackEnabled: true, beeperEnabled: true),
                          beeperToken: fakeToken(), slackToken: "fake-slack-token", beeper: scenario) // gitleaks:allow (made-up test token)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 60)
        #expect(rig.beeper.searches.count == ChatAppClient.maxPages)
        #expect(rig.monitor.lastError == ChatMonitorError.beeperTooMany.localizedDescription)
    }

    /// A Beeper that sends messages older than asked for (or one that
    /// ignores `dateAfter`): nothing from before the monitor started is
    /// spoken.
    @Test func nothingFromBeforeTheStartIsSpoken() async throws {
        let old = message("old", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: -5, text: "before start")
        let new = message("new", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: 5, text: "after start")
        let scenario = StandInBeeper.Scenario(searches: [.body(searchBody([old, new]))])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 30)
        #expect(rig.spoken == ["WhatsApp message from Alice: after start"])
    }

    /// An account id Beeper never lists makes the accounts be listed again
    /// once, not on every poll.
    @Test func anUnknownAccountIsListedForOnce() async throws {
        let stray = message("x", chat: "wa-dm", account: "local-unknown_FAKE", from: "Zed", at: 5, text: "who")
        let scenario = StandInBeeper.Scenario(searches: [.messages([stray])])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        for at in [30.0, 60, 90] { await rig.poll(at: at) }
        #expect(rig.beeper.requests.filter { $0.path == "/v1/accounts" }.count == 2)
        // Its chat's network names it.
        #expect(rig.spoken == ["WhatsApp message from Zed: who"])
    }

    /// A redirect is not followed: the token stays on this Mac.
    @Test func aRedirectIsNotFollowed() async throws {
        let scenario = StandInBeeper.Scenario(searches: [.redirect("https://example.com/steal")])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 30)
        #expect(rig.monitor.lastError?.contains("redirect") == true, "\(rig.monitor.lastError ?? "")")
        #expect(StandInBeeper.badRequests.allSatisfy { $0.host != "example.com" })
        rig.expectOnlyGoodGETs()
    }

    /// Slack's `auth.test` failing at start is asked again at the next
    /// poll; once it answers, only that workspace is skipped.
    @Test func theSlackWorkspaceIsAskedAgainUntilKnown() async throws {
        let scenario = StandInBeeper.Scenario(searches: [.messages([])])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(slackEnabled: true, beeperEnabled: true),
                          beeperToken: fakeToken(), slackToken: "fake-slack-flaky-\(UUID().uuidString)", // gitleaks:allow (made-up test token)
                          beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        #expect(rig.monitor.slackUser == nil, "auth.test failed at start")
        await rig.poll(at: 30)
        #expect(rig.monitor.slackUser == "me")
        #expect(rig.monitor.beeperSkippedNetworks == ["Slack (acme)"])
        #expect(rig.monitor.beeperNetworks?.contains("Slack") == true, "the other workspace is read")
    }

    /// Paging that never moves on, while Beeper says there is more: page
    /// 1's direct message is spoken once, and the notice says some may be
    /// missed, rather than reading page 1 alone in silence.
    @Test(arguments: StandInBeeper.BrokenPaging.allCases)
    fileprivate func pagingThatDoesNotMoveOnSaysSo(broken: StandInBeeper.BrokenPaging) async throws {
        let dm = message("dm", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: 50, text: "on page one")
        let chatter = (0..<29).map {
            message("g\($0)", chat: "sig-family", account: "local-signal_FAKE", from: "Bob", at: 10 + Double($0), text: "chat \($0)")
        }
        let scenario = StandInBeeper.Scenario(searches: [.brokenPaging([dm] + chatter, broken)])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 60)
        await rig.poll(at: 90)
        #expect(rig.spoken == ["WhatsApp message from Alice: on page one"])
        #expect(rig.monitor.lastError == ChatMonitorError.beeperTooMany.localizedDescription, "\(rig.monitor.lastError ?? "")")
        #expect(ChatMonitorStatusFile(url: rig.engine.profile.monitorStatusURL).read()?.lastError
                == ChatMonitorError.beeperTooMany.localizedDescription)
        #expect(rig.beeper.searches.count <= 4, "it stops, rather than asking again and again")
        rig.expectOnlyGoodGETs()
    }

    /// Slack's answer arriving after the monitor restarted is not taken as
    /// the new run's.
    @Test func aSlackAnswerFromBeforeARestartWritesNothing() async throws {
        let scenario = StandInBeeper.Scenario(searches: [.messages([])])
        let slow = "fake-slack-slow-\(UUID().uuidString)" // gitleaks:allow (made-up test token)
        let rig = try Rig(monitorConfig: ChatMonitorConfig(slackEnabled: true, beeperEnabled: true),
                          beeperToken: fakeToken(), slackToken: slow,
                          beeper: scenario)
        defer { rig.finish() }
        let gate = Gate()
        StandInSlack.hold(slow, until: gate)
        defer { gate.open() }   // never leave a request parked if the test stops early
        let monitor = rig.monitor
        monitor.start()
        let stale = Task { @MainActor in await monitor.readSlackIdentity(); gate.done() }
        // The old run's question has reached Slack and waits for its answer.
        try #require(await gate.entered(), "the old run never asked Slack")
        monitor.stop()
        monitor.start()
        gate.open()
        await stale.value
        #expect(monitor.slackUser == nil, "the old run's answer was written into the new one")
    }

    /// A poll still waiting on Beeper when the monitor restarts writes
    /// nothing when it resumes: no old labels, no "cancelled".
    @Test func aPollFromBeforeARestartWritesNothing() async throws {
        let gate = Gate()
        let scenario = StandInBeeper.Scenario(accounts: [.held(gate, .body(accountsBody)), .body(accountsBody)],
                                              searches: [.messages([])])
        defer { gate.open() }   // never leave a request parked if the test stops early
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        let monitor = rig.monitor
        let stale = Task { @MainActor in await monitor.pollOnce(); gate.done() }
        // The old run's poll has reached Beeper and waits for its answer.
        try #require(await gate.entered(), "the old run never asked Beeper")
        monitor.stop()
        monitor.start()
        gate.open()
        await stale.value
        #expect(monitor.beeperNetworks == nil, "\(monitor.beeperNetworks ?? [])")
        #expect(monitor.lastError == nil, "\(monitor.lastError ?? "")")
    }

    /// Messages that came while broadcasting was off are not spoken once it
    /// is back on, as with Slack.
    @Test func messagesWhileBroadcastingIsOffAreNotSpokenLater() async throws {
        let wa = message("wa", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: 20, text: "while off")
        let scenario = StandInBeeper.Scenario(searches: [.messages([wa])])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        var config = rig.engine.config.config
        config.enabled = false
        rig.engine.config.config = config
        await rig.startMonitor()
        await rig.poll(at: 30)
        config.enabled = true
        rig.engine.config.config = config
        await rig.poll(at: 60)
        #expect(rig.local.spoken.isEmpty)
    }

    /// Beeper not running: the monitor runs anyway, says so, and reads it
    /// at the next poll once it is.
    @Test func beeperNotRunningSaysSoAndRecovers() async throws {
        let wa = message("wa", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: 50, text: "back")
        let scenario = StandInBeeper.Scenario(accounts: [.refused, .body(accountsBody)], searches: [.messages([wa])])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        #expect(rig.monitor.isRunning)
        await rig.poll(at: 30)
        #expect(rig.monitor.lastError == ChatMonitorError.beeperNotRunning.localizedDescription)
        #expect(rig.monitor.statusSnapshot.lastError?.contains("Beeper Desktop isn't running") == true)
        await rig.poll(at: 60)
        #expect(rig.monitor.lastError == nil)
        #expect(rig.spoken == ["WhatsApp message from Alice: back"])
        rig.expectOnlyGoodGETs()
    }

    @Test func aRefusedTokenSaysToMakeANewOne() async throws {
        let scenario = StandInBeeper.Scenario(
            accounts: [.status(401, #"{"message":"Unauthorized: Invalid or missing token","code":"unauthorized"}"#)],
            searches: [])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 30)
        #expect(rig.monitor.lastError?.contains("the saved token was refused") == true)
        #expect(rig.beeper.searches.isEmpty)
        rig.expectOnlyGoodGETs()
    }

    /// 429: the next poll leaves Beeper alone; the one after asks again.
    @Test func askedToSlowDownSkipsOnePoll() async throws {
        let scenario = StandInBeeper.Scenario(searches: [.status(429, "{}"), .messages([])])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 30)
        #expect(rig.monitor.lastError == ChatMonitorError.beeperSlowDown.localizedDescription)
        await rig.poll(at: 60)
        #expect(rig.beeper.searches.count == 1)
        await rig.poll(at: 90)
        #expect(rig.beeper.searches.count == 2)
        #expect(rig.monitor.lastError == nil)
        rig.expectOnlyGoodGETs()
    }

    @Test func anotherErrorSaysBeepersOwnMessage() async throws {
        let scenario = StandInBeeper.Scenario(searches: [.status(500, #"{"message":"database is locked"}"#)])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 30)
        #expect(rig.monitor.lastError == "Beeper: database is locked")
    }

    /// Beeper on with no token: a setup problem, no monitor, and nothing
    /// asked of Beeper at all.
    @Test func noTokenAsksNothing() async throws {
        let scenario = StandInBeeper.Scenario(searches: [.messages(everyCase)])
        let token = fakeToken()
        StandInBeeper.register(scenario, token: token)
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true), beeperToken: nil, beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        #expect(!rig.monitor.isRunning)
        #expect(rig.monitor.lastError == ChatMonitorError.beeperTokenMissing.localizedDescription)
        await rig.poll(at: 30)
        #expect(scenario.requests.isEmpty)
    }

    // MARK: Muted networks

    private static let waDinner = message("m-wa", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: 10,
                                          text: "Dinner at seven")
    private static let sigMention = message("m-sig-mention", chat: "sig-family", account: "local-signal_FAKE", from: "Bob", at: 11,
                                            text: "can you call grandma", mentions: ["@me-signal:fake.test"])

    @Test func aMutedNetworkIsNotAnnounced() async throws {
        let scenario = StandInBeeper.Scenario(searches: [.messages([Self.waDinner, Self.sigMention])])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(beeperEnabled: true, beeperMutedNetworks: ["whatsapp"]),
                          beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 30)
        #expect(rig.spoken == ["Signal message from Bob in Family: can you call grandma"])
        #expect(!(rig.monitor.beeperNetworks ?? []).contains("WhatsApp"), "a muted network is not read")
        rig.expectOnlyGoodGETs()
    }

    /// Muting is read at each poll: saving it does not restart the
    /// monitor, which would drop what arrived meanwhile.
    @Test func mutingWhileRunningDoesNotRestart() async throws {
        let on = ChatMonitorConfig(beeperEnabled: true)
        var muted = on
        muted.beeperMutedNetworks = ["whatsapp"]
        #expect(ChatMonitorReconciliation.decide(old: on, new: muted, isRunning: true) == .none)
        #expect(ChatMonitorReconciliation.decide(old: muted, new: on, isRunning: true) == .none)
        #expect(ChatMonitorReconciliation.decide(old: on, new: muted, isRunning: false) == .none)
        var faster = muted
        faster.pollIntervalSeconds = 5
        #expect(ChatMonitorReconciliation.decide(old: on, new: faster, isRunning: true) == .restart, "any other change still restarts")

        let later = message("m-wa-2", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Alice", at: 40, text: "still on?")
        let sigLater = message("m-sig-2", chat: "sig-family", account: "local-signal_FAKE", from: "Bob", at: 41,
                               text: "call me", mentions: ["@me-signal:fake.test"])
        let scenario = StandInBeeper.Scenario(searches: [.messages([Self.waDinner]), .messages([Self.waDinner, later, sigLater])])
        var rig = try Rig(monitorConfig: on, beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 30)
        #expect(rig.spoken == ["WhatsApp message from Alice: Dinner at seven"])
        rig.engine.config.config.effectiveChatMonitor.beeperMutedNetworks = ["whatsapp"]
        await rig.poll(at: 60)
        #expect(rig.spoken == ["WhatsApp message from Alice: Dinner at seven", "Signal message from Bob in Family: call me"],
                "the next poll applies the mute")
        #expect(rig.monitor.isRunning)
        let states = try #require(ChatMonitorStatusFile(url: rig.engine.profile.monitorStatusURL).read()?.beeperNetworkStates)
        #expect(states.first { $0.key == "whatsapp" }?.state == .muted, "the status says so without a restart")
        #expect(rig.beeper.requests.filter { $0.path == "/v1/accounts" }.count == 1, "the accounts were not listed again")
    }

    /// Google Chat's own switch on and WhatsApp muted: every network once,
    /// by its key, read, skipped or muted. The older lists keep their
    /// meaning: networks read, and networks Vitruvian Speaker reads itself.
    @Test func statesListReadingSkippedAndMuted() async throws {
        let scenario = StandInBeeper.Scenario(searches: [.messages([])])
        var rig = try Rig(
            monitorConfig: ChatMonitorConfig(googleChatEnabled: true, googleChatSource: .api, beeperEnabled: true,
                                             beeperMutedNetworks: ["whatsapp"]),
            beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 30)
        let expected = [
            BeeperNetworkState(key: "googlechat", name: "Google Chat", state: .skipped),
            BeeperNetworkState(key: "gmessages", name: "Google Messages", state: .reading),
            BeeperNetworkState(key: "signal", name: "Signal", state: .reading),
            BeeperNetworkState(key: "slackgo", name: "Slack", state: .reading),
            BeeperNetworkState(key: "whatsapp", name: "WhatsApp", state: .muted),
        ]
        #expect(rig.monitor.beeperNetworkStates == expected, "two Slack accounts are one row")
        let status = try #require(ChatMonitorStatusFile(url: rig.engine.profile.monitorStatusURL).read())
        #expect(status.beeperNetworkStates == expected)
        #expect(status.beeperNetworks == ["Google Messages", "Signal", "Slack"], "the muted one is not read")
        #expect(status.beeperSkippedNetworks == ["Google Chat"], "skipped as before")
        let raw = try String(contentsOf: rig.engine.profile.monitorStatusURL, encoding: .utf8)
        #expect(raw.contains("\"beeper_network_states\""))

        rig.monitor.stop()
        #expect(rig.monitor.beeperNetworkStates == nil, "nil while not running")
        #expect(ChatMonitorStatusFile(url: rig.engine.profile.monitorStatusURL).read()?.beeperNetworkStates == nil)
    }

    /// Own messages are left out by the search itself, and again by the
    /// monitor; with "Skip messages I sent" off, they are asked for.
    @Test func ownMessagesFollowTheSwitch() async throws {
        let own = message("own", chat: "wa-dm", account: "local-whatsapp_ba_FAKE", from: "Me", at: 20, text: "mine", isSender: true)
        let scenario = StandInBeeper.Scenario(searches: [.messages([own])])
        var rig = try Rig(monitorConfig: ChatMonitorConfig(muteOwnMessages: false, beeperEnabled: true),
                          beeperToken: fakeToken(), beeper: scenario)
        defer { rig.finish() }
        await rig.startMonitor()
        await rig.poll(at: 30)
        #expect(rig.beeper.searches.first?.query["sender"] == nil)
        #expect(rig.spoken == ["WhatsApp message from Me: mine"])
    }
}

/// A Beeper request parked until its gate opens, carried into the task
/// that answers it.
private final class Parked: @unchecked Sendable {
    let loader: StandInBeeper, answer: StandInBeeper.Answer, seen: StandInBeeper.Request
    init(_ loader: StandInBeeper, _ answer: StandInBeeper.Answer, _ seen: StandInBeeper.Request) {
        self.loader = loader; self.answer = answer; self.seen = seen
    }
}

/// A Slack request parked until its gate opens.
private final class ParkedSlack: @unchecked Sendable {
    let loader: StandInSlack
    init(_ loader: StandInSlack) { self.loader = loader }
}
