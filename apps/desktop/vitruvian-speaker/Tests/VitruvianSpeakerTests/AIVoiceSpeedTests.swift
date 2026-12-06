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

// How long an announcement will be in a given AI voice (`AIVoiceSpeed`): the
// estimate the pacing sizes its cushion from. Measured on the dev Mac, Aiden
// speaks 3.04 words a second, Ryan 2.87 and Serena 2.54; a saved voice speaks
// about as fast as its reference clip; and the estimate is made 15% long.

private func scratchStore() throws -> AIVoiceStore {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("aivs-\(UUID().uuidString.prefix(8))", isDirectory: true)
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return AIVoiceStore(root: url.appendingPathComponent("ai-voices"))
}

/// A silent reference clip `seconds` long.
private func clip(seconds: Double) -> Data {
    AIVoiceClip.wav(int16: [Int16](repeating: 0, count: Int(seconds * Double(AIVoiceAudio.sampleRate))))
}

private func words(_ count: Int) -> String { Array(repeating: "word", count: count).joined(separator: " ") }

@Suite struct AIVoiceSpeedTests {
    @Test func theStockVoicesAreTheMeasuredSpeedsLessTheSafetyFactor() throws {
        let store = try scratchStore()
        for (voice, measured) in [(AIVoiceStock.aiden, 3.04), (.ryan, 2.87), (.serena, 2.54)] {
            let rate = AIVoiceSpeed.wordsPerSecond(for: .stock(voice), store: store)
            #expect(abs(rate - measured * 0.85) < 1e-9, "\(voice.id): \(rate)")
        }
        #expect(AIVoiceSpeed.safety == 0.85, "15% slower than measured")
        #expect(Set(AIVoiceSpeed.stockWordsPerSecond.keys) == Set(AIVoiceStock.all.map(\.id)), "every stock voice is measured")
    }

    @Test func aSavedVoiceSpeaksAtTheSpeedOfItsReferenceClip() throws {
        let store = try scratchStore()
        // Velvet: the reference sentence took 10.1 s.
        let entry = try store.save(name: "Velvet", transcript: AIVoiceCommand.referenceSentence, source: .designed, wav: clip(seconds: 10.1))
        let spoken = Double(AnnouncementTiming.spokenWords(in: AIVoiceCommand.referenceSentence))
        let measured = try #require(AIVoiceSpeed.measuredWordsPerSecond(of: .saved(entry), store: store))
        #expect(abs(measured - spoken / 10.1) < 0.001, "\(spoken) words in 10.1 s: \(measured)")
        #expect(abs(AIVoiceSpeed.wordsPerSecond(for: .saved(entry), store: store) - measured * 0.85) < 1e-9)
    }

    @Test func aSlowVoiceGetsASlowSpeed() throws {
        let store = try scratchStore()
        // 20 words in 10 s: 2.0 words a second, as "speaks slowly" may make.
        let entry = try store.save(name: "Fireside", transcript: words(20), source: .designed, wav: clip(seconds: 10))
        #expect(abs(AIVoiceSpeed.wordsPerSecond(for: .saved(entry), store: store) - 1.7) < 1e-9)
    }

    @Test func aClipThatIsMissingOrOddFallsBackToTheMacVoicesSpeed() throws {
        let store = try scratchStore()
        let fallback = LocalSpeaker.wordsPerSecond * 0.85
        // Missing: a voice the library has no clip for.
        let missing = AIVoiceEntry(id: "gone-0001", name: "Gone", transcript: words(20), source: .designed, created: Date())
        #expect(AIVoiceSpeed.measuredWordsPerSecond(of: .saved(missing), store: store) == nil)
        #expect(AIVoiceSpeed.wordsPerSecond(for: .saved(missing), store: store) == fallback)
        // Not a WAV file.
        let garbage = try store.save(name: "Garbage", transcript: words(20), source: .recorded, wav: Data("not audio".utf8))
        #expect(AIVoiceSpeed.measuredWordsPerSecond(of: .saved(garbage), store: store) == nil)
        #expect(AIVoiceSpeed.wordsPerSecond(for: .saved(garbage), store: store) == fallback)
        // Too short to be a reference clip.
        let short = try store.save(name: "Short", transcript: words(20), source: .recorded, wav: clip(seconds: 1))
        #expect(AIVoiceSpeed.measuredWordsPerSecond(of: .saved(short), store: store) == nil)
        #expect(AIVoiceSpeed.wordsPerSecond(for: .saved(short), store: store) == fallback)
        // A voice that is not in the library at all.
        #expect(AIVoiceSpeed.wordsPerSecond(for: .missing("nobody"), store: store) == fallback)
    }

    @Test func theRateFromAClipAndATranscript() {
        #expect(AIVoiceSpeed.clipWordsPerSecond(transcript: words(25), clipSeconds: 10) == 2.5)
        #expect(AIVoiceSpeed.clipWordsPerSecond(transcript: words(25), clipSeconds: nil) == nil)
        #expect(AIVoiceSpeed.clipWordsPerSecond(transcript: words(25), clipSeconds: 0) == nil)
        #expect(AIVoiceSpeed.clipWordsPerSecond(transcript: words(25), clipSeconds: -4) == nil)
        #expect(AIVoiceSpeed.clipWordsPerSecond(transcript: words(25), clipSeconds: .nan) == nil)
        #expect(AIVoiceSpeed.clipWordsPerSecond(transcript: words(25), clipSeconds: .infinity) == nil)
        #expect(AIVoiceSpeed.clipWordsPerSecond(transcript: words(25), clipSeconds: 2.9) == nil, "under the 3 s a reference clip needs")
        #expect(AIVoiceSpeed.clipWordsPerSecond(transcript: "  \n ", clipSeconds: 10) == nil, "no words")
        #expect(AIVoiceSpeed.clipWordsPerSecond(transcript: "", clipSeconds: 10) == nil)
    }

    @Test func theSpeedIsKeptInSaneBounds() {
        #expect(AIVoiceSpeed.wordsPerSecond(measured: 9) == 3.5, "a clip that fast is an odd clip")
        #expect(AIVoiceSpeed.wordsPerSecond(measured: 0.2) == 1.2, "and so is one that slow")
        #expect(AIVoiceSpeed.wordsPerSecond(measured: 3.5) < 3.5)
        #expect(AIVoiceSpeed.wordsPerSecond(measured: nil) == LocalSpeaker.wordsPerSecond * 0.85)
        #expect(AIVoiceSpeed.wordsPerSecond(measured: -1) == LocalSpeaker.wordsPerSecond * 0.85)
        #expect(AIVoiceSpeed.wordsPerSecond(measured: .nan) == LocalSpeaker.wordsPerSecond * 0.85)
    }

    @Test func theEstimateAndItsTimeLimit() {
        #expect(AIVoiceSpeed.estimatedSeconds(for: words(30), wordsPerSecond: 2) == 15)
        #expect(AIVoiceSpeed.estimatedSeconds(for: "hi", wordsPerSecond: 2) == 1, "at least a second")
        #expect(AIVoiceSpeed.timeLimit(for: words(30), wordsPerSecond: 2) == 15 * 3 + 15)
        #expect(AIVoiceSpeed.timeLimit(for: words(3000), wordsPerSecond: 2) == 280, "never over 280 s")
        // The Mac voice's own estimate is unchanged.
        #expect(LocalSpeaker.estimatedSeconds(for: words(25)) == 10)
        #expect(LocalSpeaker.timeLimit(for: words(25)) == 45)
    }

    // MARK: Voices saved before the speed was kept, and long clips

    /// `voice.json` as an older version wrote it: without the speed.
    private func withoutStoredSpeed(_ entry: AIVoiceEntry, in store: AIVoiceStore) throws -> AIVoiceEntry {
        let url = store.folder(entry.id).appendingPathComponent(AIVoiceStore.metadataFileName)
        var json = try #require(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        #expect(json.removeValue(forKey: "wordsPerSecond") != nil, "it was stored")
        try JSONSerialization.data(withJSONObject: json).write(to: url)
        let old = try #require(store.entry(entry.id))
        #expect(old.wordsPerSecond == nil)
        return old
    }

    @Test func theSpeedIsStoredWhenTheVoiceIsSavedAndIsReadBack() throws {
        let store = try scratchStore()
        let saved = try store.save(name: "Tone", transcript: words(30), source: .recorded, wav: clip(seconds: 12))
        #expect(saved.wordsPerSecond == 2.5)
        #expect(store.entry(saved.id)?.wordsPerSecond == 2.5, "in voice.json")
        // As long as a clip can be, it is not cut, so its speed is real.
        let full = try store.save(name: "Full", transcript: words(80), source: .recorded, wav: clip(seconds: 20))
        #expect(full.wordsPerSecond == 4.0)
        // A clip that is not a reference clip has no speed to keep.
        let tiny = try store.save(name: "Tiny", transcript: words(30), source: .recorded, wav: clip(seconds: 1))
        #expect(tiny.wordsPerSecond == nil)
        #expect(AIVoiceSpeed.clipWordsPerSecond(transcript: words(80), clipSeconds: 35) == nil, "a clip over 20 s has been cut")
    }

    @Test func theStoredSpeedIsUsedBeforeTheClipIsMeasured() throws {
        let store = try scratchStore()
        let saved = try store.save(name: "Tone", transcript: words(30), source: .recorded, wav: clip(seconds: 12))
        let url = store.folder(saved.id).appendingPathComponent(AIVoiceStore.metadataFileName)
        var json = try #require(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        json["wordsPerSecond"] = 2.0
        try JSONSerialization.data(withJSONObject: json).write(to: url)
        let entry = try #require(store.entry(saved.id))
        #expect(AIVoiceSpeed.measuredWordsPerSecond(of: .saved(entry), store: store) == 2.0)
        // A stored value that is not a speed is ignored, and the clip measured.
        var bad = entry
        bad.wordsPerSecond = .nan
        #expect(AIVoiceSpeed.measuredWordsPerSecond(of: .saved(bad), store: store) == 2.5)
        bad.wordsPerSecond = -3
        #expect(AIVoiceSpeed.measuredWordsPerSecond(of: .saved(bad), store: store) == 2.5)
    }

    @Test func aVoiceSavedBeforeHasItsClipMeasuredInstead() throws {
        let store = try scratchStore()
        let saved = try store.save(name: "Old", transcript: words(30), source: .recorded, wav: clip(seconds: 12))
        let old = try withoutStoredSpeed(saved, in: store)
        #expect(AIVoiceSpeed.measuredWordsPerSecond(of: .saved(old), store: store) == 2.5)
        #expect(abs(AIVoiceSpeed.wordsPerSecond(for: .saved(old), store: store) - 2.5 * 0.85) < 1e-9)
    }

    /// Older versions cut a longer clip to 20 s and kept the whole transcript:
    /// 35 s of speech, 80 words, a 20 s clip. Measured, that is 4.0 words a
    /// second (3.4 after the safety) when the voice says 2.3, an estimate 1.5
    /// times too short. A clip as long as a clip can be may be one of those,
    /// so it is not trusted: the Mac voice's speed less the safety is used.
    @Test func aVoiceSavedBeforeWhoseClipWasCutToTwentySecondsIsNotTrusted() throws {
        let store = try scratchStore()
        let saved = try store.save(name: "Cut", transcript: words(80), source: .recorded, wav: clip(seconds: 20))
        let old = try withoutStoredSpeed(saved, in: store)
        #expect(AIVoiceSpeed.measuredWordsPerSecond(of: .saved(old), store: store) == nil)
        #expect(AIVoiceSpeed.wordsPerSecond(for: .saved(old), store: store) == LocalSpeaker.wordsPerSecond * 0.85)
        // A clip just under that is believed.
        let shorter = try store.save(name: "Just under", transcript: words(76), source: .recorded, wav: clip(seconds: 19.5))
        let old2 = try withoutStoredSpeed(shorter, in: store)
        #expect(abs((AIVoiceSpeed.measuredWordsPerSecond(of: .saved(old2), store: store) ?? 0) - 76 / 19.5) < 0.001)
    }

    // MARK: Malformed WAV headers

    private func le32(_ v: UInt32) -> Data { withUnsafeBytes(of: v.littleEndian) { Data($0) } }

    /// RIFF, WAVE, then `chunks`.
    private func riff(_ chunks: Data...) -> Data {
        var d = Data("RIFF".utf8) + le32(0) + Data("WAVE".utf8)
        for c in chunks { d += c }
        return d
    }
    private func chunk(_ id: String, size: UInt32, body: Data) -> Data { Data(id.utf8) + le32(size) + body }
    private func fmt(byteRate: UInt32) -> Data {
        // format 1, 1 channel, 24 kHz, byte rate, block align 2, 16 bits
        chunk("fmt ", size: 16, body: Data([1, 0, 1, 0]) + le32(24_000) + le32(byteRate) + Data([2, 0, 16, 0]))
    }

    /// A header that does not say what it should must be taken for no
    /// clip, not crash the speaker: the speed path reads `reference.wav`
    /// of every saved voice, and a file can be damaged or put there by hand.
    @Test func malformedWAVHeadersFallBackSafely() throws {
        let cases: [(String, Data)] = [
            ("empty", Data()),
            ("RIFF alone", Data("RIFF".utf8)),
            ("RIFF header only", riff()),
            ("not RIFF", Data(repeating: 0x41, count: 64)),
            // The fmt chunk's id and size, and a body that ends before, or in the
            // middle of, the byte rate (which begins 8 bytes in): reading it
            // used to run past the end of the file.
            ("fmt cut before its byte rate", riff(chunk("fmt ", size: 16, body: Data([1, 0, 1, 0])))),
            ("fmt cut where its byte rate begins", riff(chunk("fmt ", size: 16, body: Data([1, 0, 1, 0]) + le32(24_000)))),
            ("fmt cut inside its byte rate", riff(chunk("fmt ", size: 16, body: Data([1, 0, 1, 0]) + le32(24_000) + Data([0, 0, 1])))),
            ("fmt cut after its size", Data("RIFF".utf8) + le32(0) + Data("WAVE".utf8) + Data("fmt ".utf8) + le32(16)),
            ("fmt cut after its id", Data("RIFF".utf8) + le32(0) + Data("WAVE".utf8) + Data("fmt ".utf8)),
            ("zero byte rate", riff(fmt(byteRate: 0), chunk("data", size: 480_000, body: Data(count: 480_000)))),
            ("data before fmt", riff(chunk("data", size: 480_000, body: Data(count: 480_000)), fmt(byteRate: 48_000))),
            ("no data chunk", riff(fmt(byteRate: 48_000))),
            ("a chunk that claims 4 GB", riff(fmt(byteRate: 48_000), chunk("junk", size: 0xFFFF_FFFF, body: Data(count: 8)))),
            ("data that claims 4 GB, with 1 s", riff(fmt(byteRate: 48_000), chunk("data", size: 0xFFFF_FFFF, body: Data(count: 48_000)))),
            ("odd chunk sizes", riff(chunk("odd ", size: 3, body: Data(count: 3)), chunk("odd ", size: 1, body: Data(count: 1)))),
        ]
        for (label, wav) in cases {
            let seconds = AIVoiceClip.duration(ofWAV: wav)
            #expect(seconds == nil || seconds!.isFinite, "\(label)")
            // As a saved voice's reference clip, through the whole speed path.
            let store = try scratchStore()
            let entry = try store.save(name: "Damaged", transcript: words(30), source: .recorded, wav: wav)
            #expect(entry.wordsPerSecond == nil, "\(label): nothing to keep")
            #expect(AIVoiceSpeed.measuredWordsPerSecond(of: .saved(entry), store: store) == nil, "\(label)")
            #expect(AIVoiceSpeed.wordsPerSecond(for: .saved(entry), store: store) == LocalSpeaker.wordsPerSecond * 0.85, "\(label)")
        }
    }

    /// Well-formed, so it counts: the same headers with enough audio.
    @Test func theSameHeadersWithEnoughAudioAreRead() throws {
        let wav = riff(fmt(byteRate: 48_000), chunk("data", size: 480_000, body: Data(count: 480_000)))
        #expect(AIVoiceClip.duration(ofWAV: wav) == 10)
        let streamed = riff(fmt(byteRate: 48_000), chunk("data", size: 0xFFFF_FFFF, body: Data(count: 480_000)))
        #expect(AIVoiceClip.duration(ofWAV: streamed) == 10, "a streamed WAV counts what is there")
        let store = try scratchStore()
        let entry = try store.save(name: "Fine", transcript: words(25), source: .recorded, wav: wav)
        #expect(entry.wordsPerSecond == 2.5)
    }
}

// How much audio the server may make for a text (`AIVoiceSpeed.allowance`):
// the text's estimate made 30% long, plus 6 s, in the model's 12.5 frames a
// second, never under 10 s nor over the model's own 8,192 frames. The speed is
// the voice's measured one less the 15% safety, never clamped up: a voice
// with no measurement, or one measured slower than the estimate allows, is
// taken at 1 word a second. Without a limit, a voice that never said it was
// done ran on for 655 s on 2026-12-06.
@Suite struct AIVoiceAllowanceTests {
    @Test func theAllowanceIsTheEstimateMadeLongPlusSlackInFrames() {
        // Measured at 2 words a second: 1.7 after the safety, 100 words take
        // 58.8 s, and 58.8 x 1.3 + 6 = 82.5 s.
        let allowance = AIVoiceSpeed.allowance(for: words(100), measuredWordsPerSecond: 2)
        #expect(allowance.tokens == 1031, "82.5 s at 12.5 frames a second, rounded up")
        #expect(abs(allowance.seconds - 82.48) < 1e-9, "what 1031 frames sound like")
        #expect(AIVoiceSpeed.tokensPerSecond == 12.5)
        #expect(AIVoiceSpeed.runOnMargin == 1.3)
        #expect(AIVoiceSpeed.runOnSlack == 6)
    }

    @Test func aShortTextIsAllowedTenSeconds() {
        let allowance = AIVoiceSpeed.allowance(for: "Done.", measuredWordsPerSecond: 4)
        #expect(allowance.tokens == AIVoiceSpeed.minimumTokens)
        #expect(AIVoiceSpeed.minimumTokens == 125)
        #expect(allowance.seconds == 10)
    }

    @Test func aHugeTextIsAllowedNoMoreThanTheModelWould() {
        let allowance = AIVoiceSpeed.allowance(for: words(10_000), measuredWordsPerSecond: nil)
        #expect(allowance.tokens == 8192)
        #expect(AIVoiceSpeed.maximumTokens == 8192)
        #expect(abs(allowance.seconds - 655.36) < 1e-9)
    }

    /// Narrator Velvet's reference clip measures 2.58 words a second. The
    /// text that ran on (307 spoken words) is now stopped at 188 s, not 655.
    @Test func theTextThatRanOnIsCutNearThreeMinutes() {
        let allowance = AIVoiceSpeed.allowance(for: words(307), measuredWordsPerSecond: 2.58)
        #expect(allowance.tokens == 2350)
        #expect(abs(allowance.seconds - 188) < 1e-9, "\(allowance.seconds)")
    }

    /// The slowest real speech kept on the dev Mac, in that same voice
    /// (measured 2.58), was 17 spoken words in 8.6 s: it has more than 30%
    /// room.
    @Test func theSlowestRealSpeechHasRoom() {
        let allowance = AIVoiceSpeed.allowance(for: words(17), measuredWordsPerSecond: 2.58)
        #expect(allowance.seconds >= 8.6 * 1.3, "\(allowance.seconds)")
    }

    /// No measurement: 1 word a second, not the 2.5 the estimate assumes.
    /// A voice that really speaks at 1 word a second says 60 words in 60 s,
    /// and has 30% room over that.
    @Test func anUnmeasuredVoiceIsTakenAtOneWordASecond() {
        #expect(AIVoiceSpeed.allowanceFloorWordsPerSecond == 1)
        #expect(AIVoiceSpeed.allowanceWordsPerSecond(measured: nil) == 1)
        #expect(AIVoiceSpeed.allowanceWordsPerSecond(measured: .nan) == 1)
        let allowance = AIVoiceSpeed.allowance(for: words(60), measuredWordsPerSecond: nil)
        #expect(allowance.tokens == 1050)
        #expect(allowance.seconds >= 60 * 1.3, "\(allowance.seconds)")
    }

    /// A voice measured slower than the estimate's 1.2 floor is taken at its
    /// own speed, not clamped up to 1.2, which would cut it mid-sentence.
    @Test func aSlowVoiceIsTakenAtItsOwnSpeed() {
        #expect(abs(AIVoiceSpeed.allowanceWordsPerSecond(measured: 1.1) - 0.935) < 1e-9)
        let allowance = AIVoiceSpeed.allowance(for: words(60), measuredWordsPerSecond: 1.1)
        #expect(allowance.tokens == 1118)
        // It really says 60 words in 60 / 0.935 = 64 s.
        #expect(allowance.seconds >= 60 / 0.935 * 1.3, "\(allowance.seconds)")
    }

    /// One the estimate would clamp up to 1.2 (1.3 x 0.85 = 1.1) is taken
    /// at the 1 word a second floor instead.
    @Test func aVoiceTheEstimateClampsUpIsTakenAtTheFloor() {
        #expect(AIVoiceSpeed.wordsPerSecond(measured: 1.3) == 1.2, "the estimate clamps it up")
        #expect(AIVoiceSpeed.allowanceWordsPerSecond(measured: 1.3) == 1)
        let allowance = AIVoiceSpeed.allowance(for: words(60), measuredWordsPerSecond: 1.3)
        #expect(allowance.tokens == 1050)
        #expect(allowance.seconds >= 60 / 1.105 * 1.3, "\(allowance.seconds)")
    }

    /// Clamping down is kept: a slower speed only allows more.
    @Test func aVeryFastVoiceIsTakenAtTheUpperBound() {
        #expect(AIVoiceSpeed.allowanceWordsPerSecond(measured: 5) == 3.5)
    }

    /// The speech's time limit never ends a voice before its allowance and
    /// 6 s more (up to the 280 s cap): a slow voice's allowance can pass the
    /// estimate's limit. A one-word text keeps its 18 s.
    @Test func theTimeLimitLeavesRoomForTheAllowance() {
        #expect(abs(AIVoiceSpeed.timeLimit(for: words(100), wordsPerSecond: 1.2) - 265) < 1e-9)
        #expect(abs(AIVoiceSpeed.timeLimit(for: words(100), wordsPerSecond: 1.2, allowance: 100) - 265) < 1e-9)
        #expect(AIVoiceSpeed.timeLimit(for: words(100), wordsPerSecond: 1.2, allowance: 265) == 271)
        #expect(AIVoiceSpeed.timeLimit(for: words(100), wordsPerSecond: 1.2, allowance: 600) == 280)
        #expect(AIVoiceSpeed.timeLimit(for: "x", wordsPerSecond: 2.584, allowance: 10) == 18)
    }
}
