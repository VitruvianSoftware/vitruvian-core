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

// When the AI voice's audio should start playing, and start again after it
// ran dry. The local server makes the audio while it is sent: on an idle Mac
// faster than it is spoken, on a busy one slower. Playing each piece as it
// lands is fine in the first case and stutters in the second, so this
// measures how fast the audio is arriving and holds playback back until what
// is already here covers what is still to come. No clock of its own: every
// method is told the time, so a test drives it with a made-up one.

/// The numbers that decide when audio plays. `standard` is what the app uses.
public struct AIVoicePacing: Sendable, Equatable {
    /// Seconds of audio held before playback may start when generation is
    /// comfortably faster than real time (the old fixed 0.15 s prebuffer).
    public var prebuffer: Double
    /// How much slower than the measured speed the server is assumed to
    /// get: 1.2 asks for a fifth more cushion than the measurement alone.
    public var margin: Double
    /// Seconds added to a cushion that is needed at all: audio comes in
    /// pieces of about a third of a second, so the last one can be late.
    public var slack: Double
    /// The least audio to hold before playing again after it ran dry, so
    /// one late piece is not followed by playing each tiny piece as it lands.
    public var rebufferFloor: Double
    /// Seconds of audio that must have arrived after the first piece before
    /// the speed is trusted.
    public var minimumMeasured: Double
    /// The recent speed is measured over this many seconds, as well as over
    /// the whole stream; the slower of the two is used.
    public var window: TimeInterval
    /// The longest to hold playback back, from the first audio (or from the
    /// moment it ran dry): after that it plays whatever there is, because a
    /// stutter is better than minutes of silence.
    public var maxWait: TimeInterval
    /// A piece that lands this long after the audio ran out is a gap.
    public var dryTolerance: TimeInterval
    /// Whether the speed is measured at all. Off, playback starts after
    /// `prebuffer` and is never held back: the fixed wait of before the
    /// speed was measured, for tests of something else.
    public var adaptive: Bool

    public init(prebuffer: Double = AIVoiceAudio.seconds(ofPCMBytes: AIVoiceSpeaker.prebufferBytes),
                margin: Double = 1.2, slack: Double = 0.3, rebufferFloor: Double = 0.6,
                minimumMeasured: Double = 0.25, window: TimeInterval = 3, maxWait: TimeInterval = 15,
                dryTolerance: TimeInterval = 0.02, adaptive: Bool = true) {
        self.prebuffer = prebuffer
        self.margin = margin
        self.slack = slack
        self.rebufferFloor = rebufferFloor
        self.minimumMeasured = minimumMeasured
        self.window = window
        self.maxWait = maxWait
        self.dryTolerance = dryTolerance
        self.adaptive = adaptive
    }

    public static let standard = AIVoicePacing()
    /// Plays after `prebuffer` whatever the speed.
    public static let fixedPrebuffer = AIVoicePacing(adaptive: false)
}

/// Tracks the audio as it arrives and as it is handed to the player, and
/// says when playing may start or resume.
struct AIVoicePacer {
    let pacing: AIVoicePacing
    /// Seconds of audio the text should make (`LocalSpeaker.estimatedSeconds`);
    /// raised once more audio than that has arrived.
    let estimate: Double

    private var arrivals: [(at: Date, total: Double)] = []
    private var waitingSince: Date?
    private var playsUntil: Date?

    init(pacing: AIVoicePacing = .standard, estimate: Double) {
        self.pacing = pacing
        self.estimate = estimate
    }

    /// Seconds of audio that have arrived in all.
    var arrived: Double { arrivals.last?.total ?? 0 }

    /// `seconds` more audio arrived at `now`.
    mutating func arrive(_ seconds: Double, at now: Date) {
        if arrivals.isEmpty { waitingSince = now }
        arrivals.append((now, arrived + seconds))
    }

    /// Audio has stopped playing and is being held until there is enough.
    mutating func beginWaiting(at now: Date) { waitingSince = now }

    /// `seconds` of audio went to the player at `now`.
    mutating func scheduled(_ seconds: Double, at now: Date) {
        playsUntil = max(playsUntil ?? now, now).addingTimeInterval(seconds)
    }

    /// Whether what was handed to the player had all been played by `now`,
    /// so a piece arriving now comes after a gap.
    func ranDry(at now: Date) -> Bool {
        guard pacing.adaptive, let playsUntil else { return false }
        return now.timeIntervalSince(playsUntil) > pacing.dryTolerance
    }

    /// Seconds of audio still to come: the estimate less what has arrived;
    /// once that is used up, a third more than has come so far, so a text
    /// that runs long is not mistaken for one that is finished.
    var remaining: Double {
        let got = arrived
        return estimate > got ? estimate - got : max(0.5, got / 3)
    }

    /// Audio seconds per second of waiting, over the whole stream and over
    /// the last `window` seconds, whichever is slower. Nil until enough has
    /// arrived to say; infinite when it all came at once.
    func rate(at now: Date) -> Double? {
        guard let first = arrivals.first, arrivals.count >= 2,
              arrived - first.total >= pacing.minimumMeasured else { return nil }
        var slowest = Self.speed(from: first, to: (now, arrived))
        let recent = arrivals.first { now.timeIntervalSince($0.at) <= pacing.window } ?? first
        if arrived - recent.total >= pacing.minimumMeasured {
            slowest = min(slowest, Self.speed(from: recent, to: (now, arrived)))
        }
        return slowest
    }

    private static func speed(from: (at: Date, total: Double), to: (at: Date, total: Double)) -> Double {
        let seconds = to.at.timeIntervalSince(from.at)
        return seconds > 0 ? (to.total - from.total) / seconds : .infinity
    }

    /// The audio to hold, in seconds, so that playing it while the rest is
    /// still being made never runs dry: what the rest takes to make, less
    /// what it takes to play. Nil while the speed is not known.
    func cushion(at now: Date) -> Double? {
        guard let rate = rate(at: now) else { return nil }
        let short = remaining * (pacing.margin / rate - 1)
        return short > 0 ? short + pacing.slack : 0
    }

    /// Whether `held` seconds of audio, not yet playing, are enough to play
    /// now. `resuming` is after the audio ran dry.
    func mayPlay(held: Double, resuming: Bool, at now: Date) -> Bool {
        if let since = waitingSince, now.timeIntervalSince(since) >= pacing.maxWait { return true }
        guard pacing.adaptive else { return held >= pacing.prebuffer }
        guard let cushion = cushion(at: now) else { return false }
        return held >= max(resuming ? pacing.rebufferFloor : pacing.prebuffer, cushion)
    }
}
