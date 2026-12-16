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

// Local oMLX OpenAI-compatible stylist (`style_model: omlx`): URL normalization,
// auth resolution (`OMLX_API_KEY` -> `~/.omlx/settings.json` -> none), model
// auto-discovery (`GET /v1/models`), `<think>...</think>` stripping, timeouts,
// fallback to Apple -> reply as written, and catalog/actions/state round-trips.
// Nothing here reaches the network or reads the real home directory.

private final class RecordedRequests: @unchecked Sendable {
    private let lock = NSLock()
    private var items: [URLRequest] = []
    func add(_ r: URLRequest) { lock.withLock { items.append(r) } }
    var all: [URLRequest] { lock.withLock { items } }
}

private final class OMLXFakeModel: StyleRewriting, @unchecked Sendable {
    enum Behaviour { case answer(String), fail, stall }
    private let lock = NSLock()
    private let behaviour: Behaviour
    private var _calls: [(text: String, instructions: String, apiKey: String?, maxOutputTokens: Int?)] = []
    var calls: [(text: String, instructions: String, apiKey: String?, maxOutputTokens: Int?)] { lock.withLock { _calls } }
    private var _gaveUp = false
    var gaveUp: Bool { lock.withLock { _gaveUp } }

    init(_ behaviour: Behaviour) { self.behaviour = behaviour }

    func rewrite(_ text: String, instructions: String, apiKey: String?) async throws -> String {
        try await rewrite(text, instructions: instructions, apiKey: apiKey, maxOutputTokens: nil)
    }

    func rewrite(_ text: String, instructions: String, apiKey: String?, maxOutputTokens: Int?) async throws -> String {
        lock.withLock { _calls.append((text, instructions, apiKey, maxOutputTokens)) }
        switch behaviour {
        case .answer(let out): return out
        case .fail: throw StyleRewriteError.unavailable("offline")
        case .stall:
            do { try await Task.sleep(for: .seconds(3600)) } catch {
                lock.withLock { _gaveUp = true }
                throw error
            }
            return "too late"
        }
    }
}

private final class CapturedLines: @unchecked Sendable {
    private let lock = NSLock()
    private var items: [String] = []
    func add(_ line: String) { lock.withLock { items.append(line) } }
    var all: [String] { lock.withLock { items } }
}

private func httpResponse(_ request: URLRequest, status: Int = 200, body: String) -> (Data, URLResponse) {
    (
        Data(body.utf8),
        HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!
    )
}

private let sampleTableReply = """
    Both PRs are open and green.

    | PR | Change | Before | After |
    |---|---|---|---|
    | #6277 | Cache the crate hub | 51.4s | 12.9s |
    | #6281 | Share test helpers | 197 s | 140 s |

    The change is in `apps/desktop/vitruvian-speaker/Sources/VitruvianSpeakerCore/AnnouncementStylist.swift`.
    Next: James approves PR #6277.
    """

private let sampleFaithfulRewrite = """
    Both pull requests are open and green. PR 6277 caches the crate hub: it went from about 51 seconds \
    to about 13 seconds. PR 6281 shares test helpers: it went from 197 seconds to 140 seconds. The change \
    is in the AnnouncementStylist file. Next, James approves PR 6277.
    """

private let sampleLongReply = """
    ## Done
    I fixed the **flaky test** in `Sources/App/Foo.swift` and updated the CI workflow. See https://example.test/pr/1.
    Next: run the full suite again and watch the merge queue.
    """

// MARK: - OMLXStyleRewriter unit tests

@Suite struct OMLXStyleRewriterTests {
    private let fakeHome = URL(fileURLWithPath: "/nonexistent-test-home", isDirectory: true)

    @Test func baseURLNormalizesTrailingSlashesAndOptionalV1() throws {
        #expect(try OMLXStyleRewriter.normalizedBaseURL(nil).absoluteString == "http://127.0.0.1:8000/v1")
        #expect(try OMLXStyleRewriter.normalizedBaseURL("   ").absoluteString == "http://127.0.0.1:8000/v1")
        #expect(try OMLXStyleRewriter.normalizedBaseURL("http://127.0.0.1:8000").absoluteString == "http://127.0.0.1:8000/v1")
        #expect(try OMLXStyleRewriter.normalizedBaseURL("http://127.0.0.1:8000/").absoluteString == "http://127.0.0.1:8000/v1")
        #expect(try OMLXStyleRewriter.normalizedBaseURL("http://127.0.0.1:8000/v1").absoluteString == "http://127.0.0.1:8000/v1")
        #expect(try OMLXStyleRewriter.normalizedBaseURL("http://127.0.0.1:8000/v1/").absoluteString == "http://127.0.0.1:8000/v1")
        #expect(try OMLXStyleRewriter.normalizedBaseURL("http://127.0.0.1:8000/v1///").absoluteString == "http://127.0.0.1:8000/v1")
        #expect(try OMLXStyleRewriter.normalizedBaseURL("https://omlx.lan:9000/proxy/").absoluteString == "https://omlx.lan:9000/proxy/v1")
        #expect(try OMLXStyleRewriter.normalizedBaseURL("https://omlx.lan:9000/proxy/v1/").absoluteString == "https://omlx.lan:9000/proxy/v1")

        #expect(throws: StyleRewriteError.self) {
            _ = try OMLXStyleRewriter.normalizedBaseURL("ftp://127.0.0.1:8000")
        }
        #expect(throws: StyleRewriteError.self) {
            _ = try OMLXStyleRewriter.normalizedBaseURL("not a url")
        }
        #expect(OMLXStyleRewriter.urlProblem("") == nil)
        #expect(OMLXStyleRewriter.urlProblem("http://127.0.0.1:8000") == nil)
        #expect(OMLXStyleRewriter.urlProblem("ftp://bad") != nil)
    }

    @Test func explicitModelPostsDirectlyToChatCompletionsWithoutModelsLookup() async throws {
        let recorded = RecordedRequests()
        let rewriter = OMLXStyleRewriter(
            baseURL: "http://127.0.0.1:8000/",
            model: "Qwen4-14B-4bit",
            send: { req in
                recorded.add(req)
                return httpResponse(req, body: #"{"choices":[{"message":{"role":"assistant","content":"All done."}}]}"#)
            },
            env: { _ in nil },
            homeDirectory: fakeHome,
            readFile: { _ in nil }
        )

        let shortOut = try await rewriter.rewrite("hello", instructions: "be brief", apiKey: nil)
        #expect(shortOut == "All done.")
        #expect(recorded.all.count == 1)

        let req = try #require(recorded.all.first)
        #expect(req.httpMethod == "POST")
        #expect(req.url?.absoluteString == "http://127.0.0.1:8000/v1/chat/completions")
        #expect(req.value(forHTTPHeaderField: "Content-Type") == "application/json")
        #expect(req.value(forHTTPHeaderField: "Authorization") == nil, "no key -> Authorization omitted")

        let body = try #require(JSONSerialization.jsonObject(with: req.httpBody ?? Data()) as? [String: Any])
        #expect(body["model"] as? String == "Qwen4-14B-4bit")
        #expect(body["max_tokens"] as? Int == 200)
        #expect(body["temperature"] as? Double == 0.4)
        let messages = try #require(body["messages"] as? [[String: Any]])
        #expect(messages.count == 2)
        #expect(messages[0]["role"] as? String == "system")
        #expect(messages[0]["content"] as? String == "be brief")
        #expect(messages[1]["role"] as? String == "user")
        #expect(messages[1]["content"] as? String == "hello")

        // Listening mode passes larger token budget and lower temperature.
        _ = try await rewriter.rewrite("hello", instructions: "keep facts", apiKey: nil, maxOutputTokens: 2048)
        let listenReq = try #require(recorded.all.last)
        let listenBody = try #require(JSONSerialization.jsonObject(with: listenReq.httpBody ?? Data()) as? [String: Any])
        #expect(listenBody["max_tokens"] as? Int == 2048)
        #expect(listenBody["temperature"] as? Double == 0.2)
    }

    @Test func apiKeyResolutionPrefersEnvThenSettingsFileThenOmitsHeader() async throws {
        let settingsURL = fakeHome.appendingPathComponent(".omlx/settings.json")
        let settingsData = Data(#"{"auth":{"api_key":"file-key-123"}}"#.utf8)

        // 1. OMLX_API_KEY env var takes precedence over ~/.omlx/settings.json.
        let envRequests = RecordedRequests()
        let envRewriter = OMLXStyleRewriter(
            model: "chat-1",
            send: { req in
                envRequests.add(req)
                return httpResponse(req, body: #"{"choices":[{"message":{"content":"ok"}}]}"#)
            },
            env: { $0 == "OMLX_API_KEY" ? "  env-key-999  " : nil },
            homeDirectory: fakeHome,
            readFile: { $0 == settingsURL ? settingsData : nil }
        )
        _ = try await envRewriter.rewrite("x", instructions: "y", apiKey: nil)
        #expect(envRequests.all.first?.value(forHTTPHeaderField: "Authorization") == "Bearer env-key-999")

        // 2. Blank env var falls back to ~/.omlx/settings.json auth.api_key.
        let fileRequests = RecordedRequests()
        let fileRewriter = OMLXStyleRewriter(
            model: "chat-1",
            send: { req in
                fileRequests.add(req)
                return httpResponse(req, body: #"{"choices":[{"message":{"content":"ok"}}]}"#)
            },
            env: { $0 == "OMLX_API_KEY" ? "   " : nil },
            homeDirectory: fakeHome,
            readFile: { $0 == settingsURL ? settingsData : nil }
        )
        _ = try await fileRewriter.rewrite("x", instructions: "y", apiKey: nil)
        #expect(fileRequests.all.first?.value(forHTTPHeaderField: "Authorization") == "Bearer file-key-123")

        // 3. Neither present omits Authorization header.
        let noKeyRequests = RecordedRequests()
        let noKeyRewriter = OMLXStyleRewriter(
            model: "chat-1",
            send: { req in
                noKeyRequests.add(req)
                return httpResponse(req, body: #"{"choices":[{"message":{"content":"ok"}}]}"#)
            },
            env: { _ in nil },
            homeDirectory: fakeHome,
            readFile: { _ in nil }
        )
        _ = try await noKeyRewriter.rewrite("x", instructions: "y", apiKey: nil)
        #expect(noKeyRequests.all.first?.value(forHTTPHeaderField: "Authorization") == nil)

        // 4. Non-loopback URL must not receive ~/.omlx/settings.json's local API key.
        let remoteRequests = RecordedRequests()
        let remoteRewriter = OMLXStyleRewriter(
            baseURL: "https://remote-omlx.example/v1",
            model: "chat-1",
            send: { req in
                remoteRequests.add(req)
                return httpResponse(req, body: #"{"choices":[{"message":{"content":"ok"}}]}"#)
            },
            env: { _ in nil },
            homeDirectory: fakeHome,
            readFile: { $0 == settingsURL ? settingsData : nil }
        )
        _ = try await remoteRewriter.rewrite("x", instructions: "y", apiKey: nil)
        #expect(remoteRequests.all.first?.value(forHTTPHeaderField: "Authorization") == nil)
    }

    @Test func autoDiscoversFirstChatModelSkippingNonChatModelTypes() async throws {
        let recorded = RecordedRequests()
        let modelsPayload = """
        {
          "object": "list",
          "data": [
            {"id": "qwen-tts", "model_type": "audio_tts"},
            {"id": "whisper-large", "model_type": "audio_stt"},
            {"id": "bge-m3", "model_type": "embedding"},
            {"id": "bge-reranker", "model_type": "reranker"},
            {"id": "Qwen4-8B-4bit", "model_type": "llm"},
            {"id": "Llama-3-8B", "model_type": "llm"}
          ]
        }
        """
        let rewriter = OMLXStyleRewriter(
            baseURL: "http://127.0.0.1:8000/v1/",
            model: "   ",
            send: { req in
                recorded.add(req)
                if req.httpMethod == "GET" {
                    return httpResponse(req, body: modelsPayload)
                }
                return httpResponse(req, body: #"{"choices":[{"message":{"content":"Rewritten."}}]}"#)
            },
            env: { $0 == "OMLX_API_KEY" ? "omlx-secret" : nil },
            homeDirectory: fakeHome,
            readFile: { _ in nil }
        )

        let out = try await rewriter.rewrite("hi", instructions: "reword", apiKey: nil)
        #expect(out == "Rewritten.")
        #expect(recorded.all.count == 2)
        #expect(recorded.all[0].httpMethod == "GET")
        #expect(recorded.all[0].url?.absoluteString == "http://127.0.0.1:8000/v1/models")
        #expect(recorded.all[0].value(forHTTPHeaderField: "Authorization") == "Bearer omlx-secret")

        let chatReq = recorded.all[1]
        #expect(chatReq.httpMethod == "POST")
        #expect(chatReq.url?.absoluteString == "http://127.0.0.1:8000/v1/chat/completions")
        let body = try #require(JSONSerialization.jsonObject(with: chatReq.httpBody ?? Data()) as? [String: Any])
        #expect(body["model"] as? String == "Qwen4-8B-4bit")
    }

    @Test func autoDiscoveryAcceptsModelsWithoutModelTypeAndFailsWhenOnlyNonChatExist() async throws {
        // Standard OpenAI /v1/models entries without model_type are treated as chat models.
        let plainModels = #"{"data":[{"id":"tts-1","model_type":"AUDIO_TTS"},{"id":"generic-chat"}]}"#
        let rewriter = OMLXStyleRewriter(
            send: { req in
                if req.httpMethod == "GET" { return httpResponse(req, body: plainModels) }
                let body = try? JSONSerialization.jsonObject(with: req.httpBody ?? Data()) as? [String: Any]
                let used = body?["model"] as? String ?? ""
                return httpResponse(req, body: #"{"choices":[{"message":{"content":"used \#(used)"}}]}"#)
            },
            env: { _ in nil },
            homeDirectory: fakeHome,
            readFile: { _ in nil }
        )
        #expect(try await rewriter.rewrite("hi", instructions: "go", apiKey: nil) == "used generic-chat")

        // Only non-chat models -> unavailable error.
        let onlyAudio = #"{"data":[{"id":"tts-1","model_type":"audio_tts"},{"id":"emb-1","model_type":"embedding"}]}"#
        let unavailableRewriter = OMLXStyleRewriter(
            send: { req in httpResponse(req, body: onlyAudio) },
            env: { _ in nil },
            homeDirectory: fakeHome,
            readFile: { _ in nil }
        )
        await #expect(throws: StyleRewriteError.unavailable("No chat model available on oMLX server.")) {
            _ = try await unavailableRewriter.rewrite("hi", instructions: "go", apiKey: nil)
        }
    }

    @Test func stripsThinkReasoningBlocksBeforeReturningText() async throws {
        #expect(OMLXStyleRewriter.stripThinkBlocks("<think>\nStep 1.\nStep 2.\n</think>\n\nThe build passed.") == "The build passed.")
        #expect(OMLXStyleRewriter.stripThinkBlocks("<THINK>internal</THINK>Hello <think>more</think>world.") == "Hello world.")
        #expect(OMLXStyleRewriter.stripThinkBlocks("Clean answer.<think>unclosed tail") == "Clean answer.")
        #expect(OMLXStyleRewriter.stripThinkBlocks("<think>only thinking, truncated") == "")

        let withThink = #"{"choices":[{"message":{"content":"<think>\nCheck PR 6277.\n</think>\nPR 6277 is green."}}]}"#
        let rewriter = OMLXStyleRewriter(
            model: "qwen4-thinking",
            send: { req in httpResponse(req, body: withThink) },
            env: { _ in nil },
            homeDirectory: fakeHome,
            readFile: { _ in nil }
        )
        #expect(try await rewriter.rewrite("x", instructions: "y", apiKey: nil) == "PR 6277 is green.")

        // Think-only answer yields badResponse (so stylist falls back cleanly).
        let thinkOnly = #"{"choices":[{"message":{"content":"<think>ran out of tokens</think>   "}}]}"#
        let emptyRewriter = OMLXStyleRewriter(
            model: "qwen4-thinking",
            send: { req in httpResponse(req, body: thinkOnly) },
            env: { _ in nil },
            homeDirectory: fakeHome,
            readFile: { _ in nil }
        )
        await #expect(throws: StyleRewriteError.badResponse("oMLX's answer had no text.")) {
            _ = try await emptyRewriter.rewrite("x", instructions: "y", apiKey: nil)
        }
    }

    @Test func httpErrorsReportServerMessageWithoutLeakingKey() async {
        let openAIErr = OMLXStyleRewriter(
            model: "m",
            send: { req in
                httpResponse(req, status: 401, body: #"{"error":{"message":"Invalid API key"}}"#)
            },
            env: { $0 == "OMLX_API_KEY" ? "super-secret-omlx-key" : nil },
            homeDirectory: fakeHome,
            readFile: { _ in nil }
        )
        do {
            _ = try await openAIErr.rewrite("x", instructions: "y", apiKey: nil)
            Issue.record("expected 401 to throw")
        } catch {
            #expect(error.localizedDescription == "oMLX answered 401: Invalid API key")
            #expect(!error.localizedDescription.contains("super-secret-omlx-key"))
        }

        let fastAPIErr = OMLXStyleRewriter(
            model: "m",
            send: { req in
                httpResponse(req, status: 503, body: #"{"detail":"Model still loading"}"#)
            },
            env: { _ in nil },
            homeDirectory: fakeHome,
            readFile: { _ in nil }
        )
        do {
            _ = try await fastAPIErr.rewrite("x", instructions: "y", apiKey: nil)
            Issue.record("expected 503 to throw")
        } catch {
            #expect(error.localizedDescription == "oMLX answered 503: Model still loading")
        }
    }
}

// MARK: - AnnouncementStylist + oMLX fallback & timeouts

@Suite struct OMLXStylistIntegrationTests {
    private func config(
        style: AnnouncementStyle,
        model: StyleModel = .omlx,
        url: String? = nil,
        omlxModel: String? = nil,
        length: SpeechLength = .full
    ) -> SpeakerConfig {
        var c = SpeakerConfig()
        c.announcementStyle = style
        c.styleModel = model
        c.omlxURL = url
        c.omlxModel = omlxModel
        c.speechLength = length
        return c
    }

    @Test func omlxShortStyleRewritesWithoutCallingGeminiOrApple() async {
        let gemini = OMLXFakeModel(.answer("Gemini"))
        let omlx = OMLXFakeModel(.answer("Fixed the flaky test and updated CI."))
        let apple = OMLXFakeModel(.answer("Apple"))
        let seen = CapturedLines()
        let stylist = AnnouncementStylist(
            gemini: gemini,
            omlxFactory: { cfg in
                seen.add("\(cfg.effectiveOMLXURL)|\(cfg.effectiveOMLXModel)")
                return omlx
            },
            apple: apple,
            geminiKey: { "gem-key" },
            timeout: 1
        )

        let out = await stylist.style(
            sampleLongReply,
            config: config(style: .plain, url: "http://127.0.0.1:9000/v1", omlxModel: "Qwen4-8B", length: .summary)
        )
        #expect(out == "Fixed the flaky test and updated CI.")
        #expect(seen.all == ["http://127.0.0.1:9000/v1|Qwen4-8B"])
        #expect(omlx.calls.count == 1)
        #expect(omlx.calls.first?.apiKey == nil, "Gemini key is never handed to oMLX")
        #expect(gemini.calls.isEmpty, "Gemini is never called when oMLX is chosen")
        #expect(apple.calls.isEmpty)
    }

    @Test func omlxFailureAndTimeoutFallBackToAppleThenAsWritten() async {
        // 1. oMLX fails -> Apple succeeds, Gemini never called.
        let gemini1 = OMLXFakeModel(.answer("Gemini"))
        let omlx1 = OMLXFakeModel(.fail)
        let apple1 = OMLXFakeModel(.answer("Apple fallback."))
        let stylist1 = AnnouncementStylist(gemini: gemini1, omlx: omlx1, apple: apple1, geminiKey: { "k" }, timeout: 1)
        let out1 = await stylist1.style(sampleLongReply, config: config(style: .briefing, length: .summary))
        #expect(out1 == "Apple fallback.")
        #expect(omlx1.calls.count == 1)
        #expect(apple1.calls.count == 1)
        #expect(gemini1.calls.isEmpty)

        // 2. oMLX stalls, Apple stalls -> both cancelled, reads reply as written.
        let gemini2 = OMLXFakeModel(.answer("Gemini"))
        let omlx2 = OMLXFakeModel(.stall)
        let apple2 = OMLXFakeModel(.stall)
        let stylist2 = AnnouncementStylist(gemini: gemini2, omlx: omlx2, apple: apple2, geminiKey: { "k" }, timeout: 0.2)
        let out2 = await stylist2.style(sampleLongReply, config: config(style: .briefing, length: .summary))
        #expect(out2 == GoogleHomeClient.cleanForSpeech(sampleLongReply, length: .summary))
        #expect(omlx2.calls.count == 1 && omlx2.gaveUp)
        #expect(apple2.calls.count == 1 && apple2.gaveUp)
        #expect(gemini2.calls.isEmpty)
    }

    @Test func listeningWithOMLXChecksFidelityAndFallsBackToAppleThenAsWritten() async {
        // 1. Faithful oMLX rewrite passes ListeningFidelity and is spoken.
        let omlxGood = OMLXFakeModel(.answer(sampleFaithfulRewrite))
        let appleUnused = OMLXFakeModel(.answer("Apple"))
        let geminiUnused = OMLXFakeModel(.answer("Gemini"))
        let stylistGood = AnnouncementStylist(
            gemini: geminiUnused, omlx: omlxGood, apple: appleUnused,
            geminiKey: { "k" },
            listeningTimeouts: .init(gemini: 4, omlx: 4, apple: 4)
        )
        let goodOut = await stylistGood.style(sampleTableReply, config: config(style: .listening))
        #expect(goodOut == GoogleHomeClient.cleanForSpeech(sampleFaithfulRewrite, length: .full))
        #expect(omlxGood.calls.first?.maxOutputTokens == AnnouncementStylist.listeningOutputTokens)
        #expect(appleUnused.calls.isEmpty)
        #expect(geminiUnused.calls.isEmpty)

        // 2. Unfaithful oMLX rewrite (drops PR numbers) falls back to Apple.
        let log = CapturedLines()
        let omlxBad = OMLXFakeModel(.answer("Everything looks good, 99 bottles on the wall."))
        let appleGood = OMLXFakeModel(.answer(sampleFaithfulRewrite))
        let stylistFallback = AnnouncementStylist(
            gemini: geminiUnused, omlx: omlxBad, apple: appleGood,
            geminiKey: { "k" },
            listeningTimeouts: .init(gemini: 4, omlx: 4, apple: 4),
            log: { log.add($0) }
        )
        let fallbackOut = await stylistFallback.style(sampleTableReply, config: config(style: .listening))
        #expect(fallbackOut == GoogleHomeClient.cleanForSpeech(sampleFaithfulRewrite, length: .full))
        #expect(omlxBad.calls.count == 1)
        #expect(appleGood.calls.count == 1)
        #expect(geminiUnused.calls.isEmpty)
        #expect(log.all.contains { $0.contains("oMLX") && $0.contains("not used") })

        // 3. oMLX stalls at listening timeout -> cancelled, falls back to Apple -> stalls -> as written.
        let omlxStall = OMLXFakeModel(.stall)
        let appleStall = OMLXFakeModel(.stall)
        let stylistStall = AnnouncementStylist(
            gemini: geminiUnused, omlx: omlxStall, apple: appleStall,
            listeningTimeouts: .init(gemini: 0.2, omlx: 0.2, apple: 0.2)
        )
        let stallOut = await stylistStall.style(sampleTableReply, config: config(style: .listening))
        #expect(stallOut == GoogleHomeClient.cleanForSpeech(sampleTableReply, length: .full))
        #expect(omlxStall.calls.count == 1 && omlxStall.gaveUp)
        #expect(appleStall.calls.count == 1 && appleStall.gaveUp)
    }

    @Test func listeningTimeoutAndWorstCaseBudgetCoverOMLX() {
        #expect(AnnouncementStylist.listeningTimeouts.omlx == 15)
        let listeningOMLX = config(style: .listening, model: .omlx)
        #expect(
            AnnouncementStylist.worstCaseSeconds(for: listeningOMLX)
                == AnnouncementStylist.listeningTimeouts.omlx + AnnouncementStylist.listeningTimeouts.apple
        )
        let plainOMLX = config(style: .plain, model: .omlx)
        #expect(AnnouncementStylist.worstCaseSeconds(for: plainOMLX) == AnnouncementStylist.worstCaseSeconds)
    }
}

// MARK: - Config, SettingsCatalog, SettingsActions & StateContract round-trips

@Suite struct OMLXSettingsAndContractTests {
    @Test func speakerConfigBackwardsCompatibilityAndSnakeCaseRoundTrip() throws {
        // Older config without omlx_url / omlx_model still decodes cleanly with effective defaults.
        let legacyJSON = #"{"enabled":true,"default_target":"","structure_id":"","targets":{}}"#
        let legacy = try JSONDecoder().decode(SpeakerConfig.self, from: Data(legacyJSON.utf8))
        #expect(legacy.omlxURL == nil)
        #expect(legacy.omlxModel == nil)
        #expect(legacy.effectiveOMLXURL == "http://127.0.0.1:8000/v1")
        #expect(legacy.effectiveOMLXModel == "")

        var c = SpeakerConfig()
        c.announcementStyle = .listening
        c.styleModel = .omlx
        c.omlxURL = "http://127.0.0.1:8080/v1"
        c.omlxModel = "Qwen4-14B-4bit"
        let encoded = try JSONEncoder().encode(c)
        let dict = try #require(JSONSerialization.jsonObject(with: encoded) as? [String: Any])
        #expect(dict["style_model"] as? String == "omlx")
        #expect(dict["omlx_url"] as? String == "http://127.0.0.1:8080/v1")
        #expect(dict["omlx_model"] as? String == "Qwen4-14B-4bit")

        let decoded = try JSONDecoder().decode(SpeakerConfig.self, from: encoded)
        #expect(decoded == c)
        #expect(decoded.effectiveStyleModel == .omlx)
        #expect(decoded.effectiveOMLXURL == "http://127.0.0.1:8080/v1")
        #expect(decoded.effectiveOMLXModel == "Qwen4-14B-4bit")
    }

    @Test func settingsCatalogVisibilityAndSettingsActionsValidation() throws {
        var config = SpeakerConfig()
        config.announceClaudeCode = true
        config.announcementStyle = .verbatim
        config.styleModel = .omlx
        #expect(!SettingsCatalog.Key.omlxURL.shown(config: config), "hidden for verbatim")
        #expect(!SettingsCatalog.Key.omlxModel.shown(config: config), "hidden for verbatim")

        config.announcementStyle = .listening
        #expect(SettingsCatalog.Key.omlxURL.shown(config: config))
        #expect(SettingsCatalog.Key.omlxModel.shown(config: config))
        #expect(!config.showsStyleGeminiKey, "oMLX never asks for a Gemini key")

        config.styleModel = .apple
        #expect(!SettingsCatalog.Key.omlxURL.shown(config: config))
        #expect(!SettingsCatalog.Key.omlxModel.shown(config: config))

        // SettingsActions.applySet validates URL, trims strings, and clears blank values to nil.
        let urlRes = try SettingsActions.applySet(
            key: .omlxURL,
            value: .string("  http://mac-studio.local:8000/v1  "),
            to: &config
        )
        #expect(urlRes.appliedValue == .string("http://mac-studio.local:8000/v1"))
        #expect(config.omlxURL == "http://mac-studio.local:8000/v1")

        let modelRes = try SettingsActions.applySet(
            key: .omlxModel,
            value: .string("  Qwen4-8B  "),
            to: &config
        )
        #expect(modelRes.appliedValue == .string("Qwen4-8B"))
        #expect(config.omlxModel == "Qwen4-8B")

        // Clearing back to blank resets optional fields to nil (effective default / auto-discover).
        _ = try SettingsActions.applySet(key: .omlxURL, value: .string("   "), to: &config)
        _ = try SettingsActions.applySet(key: .omlxModel, value: .string(""), to: &config)
        #expect(config.omlxURL == nil)
        #expect(config.effectiveOMLXURL == SpeakerConfig.defaultOMLXURL)
        #expect(config.omlxModel == nil)
        #expect(config.effectiveOMLXModel == "")

        // Malformed omlx_url is refused without mutating config.
        let before = config
        #expect(throws: SettingsActions.Refusal.self) {
            _ = try SettingsActions.applySet(key: .omlxURL, value: .string("not-a-url"), to: &config)
        }
        #expect(config == before)
    }

    @Test func stateContractApplyAndStateRoundTripOMLXSettings() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("vitruvian-speaker-omlx-contract-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let seam = VitruvianSpeakerStateContract.Seam(
            program: .app,
            configFile: SpeakerConfigFile(url: dir.appendingPathComponent("settings.json")),
            secrets: SecretStore(fileURL: dir.appendingPathComponent("secrets.json")),
            history: BroadcastHistory(fileURL: dir.appendingPathComponent("history.json")),
            monitorStatusFile: ChatMonitorStatusFile(url: dir.appendingPathComponent("monitor.json")),
            doorFile: DoorFile(url: dir.appendingPathComponent("door.json")),
            otherInstalled: { _ in false },
            appRunning: { true },
            extensionRunning: { _ in false },
            agentHome: dir,
            hookExecutablePath: "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker"
        )

        let applyPayload = """
        {
          "contract_version": 1,
          "operations": [
            {"op": "set", "key": "announcement_style", "value": "listening"},
            {"op": "set", "key": "style_model", "value": "omlx"},
            {"op": "set", "key": "omlx_url", "value": "http://127.0.0.1:9090/v1"},
            {"op": "set", "key": "omlx_model", "value": "Qwen4-8B-4bit"}
          ]
        }
        """
        let applied = VitruvianSpeakerStateContract.applyOutput(applyPayload, seam: seam)
        #expect(applied.exitCode == 0, "apply failed: \(applied.stdout.joined())")

        let state = VitruvianSpeakerStateContract.stateObject(seam: seam)
        let settings = try #require(state["settings"] as? [[String: Any]])
        func entry(_ key: String) -> [String: Any]? {
            settings.first { ($0["key"] as? String) == key }
        }

        let styleModel = try #require(entry("style_model"))
        #expect(styleModel["value"] as? String == "omlx")
        #expect(styleModel["shown"] as? Bool == true)

        let omlxURL = try #require(entry("omlx_url"))
        #expect(omlxURL["value"] as? String == "http://127.0.0.1:9090/v1")
        #expect(omlxURL["shown"] as? Bool == true)

        let omlxModel = try #require(entry("omlx_model"))
        #expect(omlxModel["value"] as? String == "Qwen4-8B-4bit")
        #expect(omlxModel["shown"] as? Bool == true)

        // No Gemini key warning when using oMLX.
        let warnings = try #require(state["warnings"] as? [String])
        #expect(!warnings.contains("No Gemini API key saved."))

        // Invalid omlx_url fails transactionally and leaves disk unchanged.
        let badPayload = """
        {"contract_version":1,"operations":[{"op":"set","key":"omlx_url","value":"ftp://invalid"}]}
        """
        let badOut = VitruvianSpeakerStateContract.applyOutput(badPayload, seam: seam)
        #expect(badOut.exitCode != 0)
        guard case .loaded(let afterBad) = seam.configFile.read() else {
            Issue.record("expected saved config")
            return
        }
        #expect(afterBad.omlxURL == "http://127.0.0.1:9090/v1")
    }
}
