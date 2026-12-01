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
    /// The least time playback may be held back for, from the first audio
    /// (or from the moment it ran dry): after that it plays whatever there
    /// is, because a stutter is better than minutes of silence. A longer text
    /// is held back for longer, `waitPerSpeechSecond` for each second of
    /// speech it should make, up to `maxWaitCeiling`.
    public var maxWait: TimeInterval
    /// How much longer than `maxWait` a long text may be held back: 1.5 s
    /// for each second of speech, enough for a server half as fast as speech
    /// to get a cushion for all of it.
    public var waitPerSpeechSecond: Double
    /// The longest playback is ever held back after it ran dry, however long
    /// the text.
    public var maxWaitCeiling: TimeInterval
    /// The longest the first word is waited for, counted from the start of
    /// the speech, however long the text. A long text on a slow Mac starts
    /// by then with the cushion it has and, if that runs out, takes one
    /// well-cushioned pause later, rather than a minute of silence first.
    public var maxStartWait: TimeInterval
    /// Playback must start with time left to be heard before the speech
    /// time limit (`LocalSpeaker.timeLimit`) ends it: the speech still to be
    /// heard (all of it for the first word; what is left after the audio ran
    /// dry), times this, plus `limitReserve` seconds. The speech is not
    /// given more than its own length: playing is gap-free only if what has
    /// been held covers what is still to come, which takes until the cut, and
    /// a longer reserve (it was 1.25) moved the cut so early for a long text
    /// that each piece after it played as it landed, a stutter of dozens of
    /// gaps. The estimate runs high for real speech (words / 2.5 against 2.96
    /// words a second measured), so a reserve of exactly the speech is not
    /// short of it.
    public var speechReserve: Double
    public var limitReserve: TimeInterval
    /// A piece that lands this long after the audio ran out is a gap.
    public var dryTolerance: TimeInterval
    /// Whether the speed is measured at all. Off, playback starts after
    /// `prebuffer` and is never held back: the fixed wait of before the
    /// speed was measured, for tests of something else.
    public var adaptive: Bool

    public init(prebuffer: Double = AIVoiceAudio.seconds(ofPCMBytes: AIVoiceSpeaker.prebufferBytes),
                margin: Double = 1.2, slack: Double = 0.3, rebufferFloor: Double = 0.6,
                minimumMeasured: Double = 0.25, window: TimeInterval = 3, maxWait: TimeInterval = 15,
                waitPerSpeechSecond: Double = 1.5, maxWaitCeiling: TimeInterval = 120,
                maxStartWait: TimeInterval = 30,
                speechReserve: Double = 1.0, limitReserve: TimeInterval = 5,
                dryTolerance: TimeInterval = 0.02, adaptive: Bool = true) {
        self.prebuffer = prebuffer
        self.margin = margin
        self.slack = slack
        self.rebufferFloor = rebufferFloor
        self.minimumMeasured = minimumMeasured
        self.window = window
        self.maxWait = maxWait
        self.waitPerSpeechSecond = waitPerSpeechSecond
        self.maxWaitCeiling = maxWaitCeiling
        self.maxStartWait = maxStartWait
        self.speechReserve = speechReserve
        self.limitReserve = limitReserve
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
    /// When the speech began, and how long it may take in all
    /// (`LocalSpeaker.timeLimit`); nil for no limit.
    let began: Date
    let timeLimit: TimeInterval?

    private var arrivals: [(at: Date, total: Double)] = []
    private var waitingSince: Date?
    private var playsUntil: Date?
    /// Seconds of audio handed to the player so far.
    private var handed: Double = 0

    init(pacing: AIVoicePacing = .standard, estimate: Double, began: Date = Date(), timeLimit: TimeInterval? = nil) {
        self.pacing = pacing
        self.estimate = estimate
        self.began = began
        self.timeLimit = timeLimit
    }

    /// How long audio may be held back, for a text of this length. The first
    /// word is not waited for beyond `maxStartWait` from the start.
    func holdLimit(starting: Bool) -> TimeInterval {
        min(starting ? pacing.maxStartWait : pacing.maxWaitCeiling,
            max(pacing.maxWait, pacing.waitPerSpeechSecond * estimate))
    }

    /// When audio held back must be played whatever the speed: the hold limit
    /// after the wait began (for the first word, after the speech began), and
    /// never so late that the speech could not finish before the time limit
    /// ends it. Nil before any audio.
    ///
    /// It moves as audio arrives, because the speech is taken to be at least
    /// as long as what has come, so a timer set for it has to be set again.
    /// It can be already past, when more audio has come than was estimated:
    /// then the speech cannot be heard in full before the time limit even if
    /// it is played now, and holding more back would only cut more of it off,
    /// so nothing is held back and each piece plays as it lands. A stutter
    /// that is heard is better than a pause that ends in being cut off.
    var deadline: Date? {
        guard let since = waitingSince else { return nil }
        let starting = playsUntil == nil
        var due = since.addingTimeInterval(holdLimit(starting: starting))
        if starting { due = min(due, began.addingTimeInterval(pacing.maxStartWait)) }
        if let timeLimit {
            // What is still to be heard: not what has been played already.
            let toCome = max(estimate, arrived) - handed
            let speech = toCome * pacing.speechReserve + pacing.limitReserve
            due = min(due, began.addingTimeInterval(timeLimit - speech))
        }
        return due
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
        handed += seconds
        playsUntil = max(playsUntil ?? now, now).addingTimeInterval(seconds)
    }

    /// Whether what was handed to the player had all been played by `now`,
    /// so a piece arriving now comes after a gap.
    func ranDry(at now: Date) -> Bool {
        guard pacing.adaptive, let playsUntil else { return false }
        return now.timeIntervalSince(playsUntil) > pacing.dryTolerance
    }

    /// Seconds of audio still to come: the estimate less what has arrived,
    /// but at least half a second (the estimate is a guess, so some is
    /// always taken to be coming); once that is used up, half as much again as has come so far (the
    /// estimate was too low, so say it is two thirds done), so a text that
    /// runs long is not mistaken for one that is finished.
    var remaining: Double {
        let got = arrived
        return estimate > got ? max(0.5, estimate - got) : max(0.5, got / 2)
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
        if let due = deadline, now >= due { return true }
        guard pacing.adaptive else { return held >= pacing.prebuffer }
        guard let cushion = cushion(at: now) else { return false }
        return held >= max(resuming ? pacing.rebufferFloor : pacing.prebuffer, cushion)
    }
}
