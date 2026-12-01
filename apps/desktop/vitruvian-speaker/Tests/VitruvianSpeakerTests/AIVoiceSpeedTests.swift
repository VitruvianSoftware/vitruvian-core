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
}
