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

// How long an announcement will be in the AI voice, which the pacing
// (`AIVoicePacer`) needs before any audio has come: the cushion it holds back
// is sized from the speech still to come. Words a second differs a lot
// between voices (measured on the dev Mac, with Qwen3-TTS: Aiden 3.04, Ryan
// 2.87, Serena 2.54; the saved Velvet voice about 2.9; a designed voice told
// to speak slowly can be slower than any of them), and at half speed a long
// text stutters if the estimate is only 10% short. So the estimate is made
// from the voice itself, and made to err long: a long estimate only costs a
// longer start wait, which `AIVoicePacing.maxStartWait` bounds, where a short
// one costs gaps.

public enum AIVoiceSpeed {
    /// The stock voices' speed, in words a second: one 28-word text, spoken
    /// by each on an M4 Max (2026-11-30).
    public static let stockWordsPerSecond: [String: Double] = [
        "aiden": 3.04,
        "ryan": 2.87,
        "serena": 2.54,
    ]

    /// The speed taken for a voice that cannot be measured: the one the Mac
    /// voice's estimate uses (`LocalSpeaker.estimatedSeconds`).
    public static let unmeasuredWordsPerSecond = LocalSpeaker.wordsPerSecond

    /// What the measured speed is multiplied by: the voice is taken to speak
    /// 15% slower than measured, since a text is not the one measured and
    /// load changes the voice's pace a little. It is the safe range: a voice
    /// up to 15% slower than measured gets no gaps from the estimate. A
    /// voice 20% slower than measured stutters on long texts at half speed.
    public static let safety = 0.85

    /// The speeds ever used, after `safety`: 1.2 to 3.5 words a second. A
    /// clip that says a voice speaks faster or slower than that is more
    /// likely an odd clip than an odd voice.
    public static let bounds: ClosedRange<Double> = 1.2...3.5

    /// The speed `choice` speaks at, in words a second, as measured; nil when
    /// it cannot be told. A stock voice has a measured speed. A saved voice
    /// has the speed worked out when it was saved, from the audio and
    /// transcript that were saved. One saved before that was recorded has its
    /// `reference.wav` measured instead, unless the clip is as long as a clip
    /// can be: older versions cut longer clips to that length and kept the
    /// whole transcript, so the two do not match and the speed would be far
    /// too high.
    public static func measuredWordsPerSecond(of choice: AIVoiceChoice, store: AIVoiceStore) -> Double? {
        switch choice {
        case .stock(let stock):
            return stockWordsPerSecond[stock.id]
        case .saved(let entry):
            if let stored = entry.wordsPerSecond, stored.isFinite, stored > 0 { return stored }
            let clip = (try? Data(contentsOf: store.referenceURL(entry.id))).flatMap(AIVoiceClip.duration(ofWAV:))
            if let clip, clip >= AIVoiceClip.maximumSeconds - possiblyCutSeconds { return nil }
            return clipWordsPerSecond(transcript: entry.transcript, clipSeconds: clip)
        case .missing:
            return nil
        }
    }

    /// A clip this close to the longest a clip can be may have been cut to it.
    static let possiblyCutSeconds = 0.05

    /// `transcript`'s words over `clipSeconds`; nil for no transcript, or a
    /// clip that is missing, unreadable, or shorter or longer than a
    /// reference clip may be (`AIVoiceClip.minimumSeconds` to `maximumSeconds`).
    public static func clipWordsPerSecond(transcript: String, clipSeconds: Double?) -> Double? {
        guard let clipSeconds, clipSeconds.isFinite,
              clipSeconds >= AIVoiceClip.minimumSeconds, clipSeconds <= AIVoiceClip.maximumSeconds else { return nil }
        let words = AnnouncementTiming.spokenWords(in: transcript)
        guard words > 0 else { return nil }
        return Double(words) / clipSeconds
    }

    /// The speed to size the wait from: `measured` less the safety, kept in
    /// `bounds`; the Mac voice's speed less the safety when there is none.
    public static func wordsPerSecond(measured: Double?) -> Double {
        let base = measured.flatMap { $0.isFinite && $0 > 0 ? $0 : nil } ?? unmeasuredWordsPerSecond
        return min(bounds.upperBound, max(bounds.lowerBound, base * safety))
    }

    public static func wordsPerSecond(for choice: AIVoiceChoice, store: AIVoiceStore) -> Double {
        wordsPerSecond(measured: measuredWordsPerSecond(of: choice, store: store))
    }

    /// The same for the voice `id` (an `ai_voice` setting), looked up in `store`.
    public static func wordsPerSecond(voiceID id: String, store: AIVoiceStore) -> Double {
        wordsPerSecond(for: AIVoiceChoice.resolve(id, saved: store.list()), store: store)
    }

    /// Seconds `text` takes at `wordsPerSecond`, at least one.
    public static func estimatedSeconds(for text: String, wordsPerSecond: Double) -> Double {
        max(1, Double(AnnouncementTiming.spokenWords(in: text)) / wordsPerSecond)
    }

    // MARK: - How much audio a text may take

    /// Qwen3-TTS makes 12.5 audio frames ("tokens") a second: its 8,192-frame
    /// ceiling is exactly the 655.36 s a voice that ran on sent on 2026-12-06.
    public static let tokensPerSecond = 12.5

    /// How much longer than its estimate a text's audio may be. The estimate
    /// already takes the voice as 15% slower than measured (`safety`); on the
    /// dev Mac (19 kept clips, Narrator Velvet, measured 2.58 words a second)
    /// this left the slowest real speech 1.51x the room it needed, slack
    /// included.
    public static let runOnMargin = 1.3

    /// Seconds added on top: the silence before and after the words, and
    /// short texts, where that silence is most of the audio (17 spoken words
    /// took 8.6 s).
    public static let runOnSlack: TimeInterval = 6

    /// The speed the allowance takes for a voice with no measurement, or one
    /// whose measurement says it is slower than `bounds` allows (the estimate
    /// would clamp it up, and cut it short): 1 word a second. Every voice
    /// measured so far speaks at 2.30 to 3.04 (saved voices' clips, stock
    /// voices), and the slowest real announcement kept was 1.99; this is
    /// half that, and under the slowest speed the estimate ever takes (1.2).
    public static let allowanceFloorWordsPerSecond = 1.0

    /// Never fewer frames than 10 s: a one-word announcement is never cut.
    public static let minimumTokens = 125

    /// Never more than the model's own ceiling (`max_new_tokens`).
    public static let maximumTokens = 8192

    /// The speed the allowance is sized from: `measured` less the safety, not
    /// clamped up. A voice measured slower than `bounds` is taken at no more
    /// than `allowanceFloorWordsPerSecond`, and one with no measurement at
    /// that floor, where the estimate would take 1.2 or the Mac voice's 2.5
    /// and cut a slow voice mid-sentence. Clamping down is kept: a slower
    /// speed only allows more.
    public static func allowanceWordsPerSecond(measured: Double?) -> Double {
        guard let measured, measured.isFinite, measured > 0 else { return allowanceFloorWordsPerSecond }
        let speed = measured * safety
        if speed < bounds.lowerBound { return min(speed, allowanceFloorWordsPerSecond) }
        return min(speed, bounds.upperBound)
    }

    /// The most audio the server is asked to make for `text`, as frames to
    /// send it (`max_tokens`) and the seconds they come to, for a voice
    /// measured at `measuredWordsPerSecond` (nil: not measured). Qwen3-TTS now
    /// and then never says it is done and runs on past the text until its own
    /// ceiling: 655 s for a 95 s text. Past this it stops instead, and the
    /// player cuts there if a server does not.
    public static func allowance(for text: String, measuredWordsPerSecond: Double?) -> (tokens: Int, seconds: TimeInterval) {
        let speed = allowanceWordsPerSecond(measured: measuredWordsPerSecond)
        let seconds = estimatedSeconds(for: text, wordsPerSecond: speed) * runOnMargin + runOnSlack
        let tokens = min(maximumTokens, max(minimumTokens, Int((seconds * tokensPerSecond).rounded(.up))))
        return (tokens, Double(tokens) / tokensPerSecond)
    }

    /// The same for `choice`, measured as `measuredWordsPerSecond(of:store:)` has it.
    public static func allowance(for text: String, choice: AIVoiceChoice, store: AIVoiceStore) -> (tokens: Int, seconds: TimeInterval) {
        allowance(for: text, measuredWordsPerSecond: measuredWordsPerSecond(of: choice, store: store))
    }

    /// The longest speech in `text` is allowed to take: as `LocalSpeaker.timeLimit`,
    /// from this voice's estimate.
    public static func timeLimit(for text: String, wordsPerSecond: Double) -> TimeInterval {
        min(estimatedSeconds(for: text, wordsPerSecond: wordsPerSecond) * 3 + 15, 280)
    }

    /// The same, but never shorter than `allowance` plus `runOnSlack` (time
    /// for the first audio), up to the same 280: a voice slower than the
    /// estimate takes it (its allowance is sized from the unclamped speed) is
    /// not cut by the time limit before its allowance. For a measured voice
    /// the plain limit is always the longer, so nothing changes for it.
    public static func timeLimit(for text: String, wordsPerSecond: Double, allowance: TimeInterval) -> TimeInterval {
        max(timeLimit(for: text, wordsPerSecond: wordsPerSecond), min(allowance + runOnSlack, 280))
    }
}
