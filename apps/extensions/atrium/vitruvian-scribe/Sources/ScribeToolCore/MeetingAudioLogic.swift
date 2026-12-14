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

/// A piece of one track, cut at a pause, ready to transcribe.
public struct MeetingUtterance: Equatable, Sendable {
    public static let sampleRate: Int64 = 16_000

    /// Sample index from the start of the track.
    public let startSample: Int64
    public let samples: [Float]

    public init(startSample: Int64, samples: [Float]) {
        self.startSample = startSample
        self.samples = samples
    }

    public var endSample: Int64 { startSample + Int64(samples.count) }
    public var startMs: Int64 { startSample * 1_000 / Self.sampleRate }
    public var endMs: Int64 { endSample * 1_000 / Self.sampleRate }
}

/// Cuts a 16 kHz mono track into pieces at pauses, as Hex does: 20 ms frames, speech is
/// at least 12 dB above an adaptive noise floor and louder than -55 dBFS; a piece ends at a
/// 600 ms pause once it is 3 s long (480 ms once it is 8 s), and at 14 s it is cut at the
/// quietest 160 ms valley after 6 s, or hard at 14 s. Pieces with under 0.3 s of speech are
/// dropped, so silence never reaches the speech model.
public struct UtteranceSegmenter: Sendable {
    public static let frame = 320

    public var minChunkSamples = 3 * 16_000
    public var longChunkSamples = 8 * 16_000
    public var maxChunkSamples = 14 * 16_000
    public var valleySearchFromSamples = 6 * 16_000
    public var pauseFrames = 30
    public var longPauseFrames = 24
    public var valleyFrames = 8
    public var minSpeechSamples = 4_800
    public var speechAboveFloorDB: Float = 12
    public var speechMinDB: Float = -55
    public var floorRisePerFrameDB: Float = 0.06

    /// Sample index of `buffer[0]` in the track.
    public private(set) var startSample: Int64 = 0
    private var buffer: [Float] = []
    private var frameDB: [Float] = []
    private var frameSpeech: [Bool] = []
    private var speechFrames = 0
    private var trailingQuiet = 0
    private var floorDB: Float = -60

    public init() {}

    /// Feeds samples and answers the pieces they completed.
    public mutating func append(_ samples: [Float]) -> [MeetingUtterance] {
        guard !samples.isEmpty else { return [] }
        buffer.append(contentsOf: samples)
        var out: [MeetingUtterance] = []
        let frame = Self.frame
        while (frameDB.count + 1) * frame <= buffer.count {
            let i = frameDB.count
            let db = Self.levelDB(buffer, from: i * frame, count: frame)
            let speech = db > speechMinDB && db >= floorDB + speechAboveFloorDB
            if db < floorDB {
                floorDB = max(db, -100)
            } else {
                floorDB = min(floorDB + floorRisePerFrameDB, db)
            }
            frameDB.append(db)
            frameSpeech.append(speech)
            if speech {
                speechFrames += 1
                trailingQuiet = 0
            } else {
                trailingQuiet += 1
            }
            if let cut = cutFrame() {
                if let piece = emit(frames: cut) { out.append(piece) }
            }
        }
        return out
    }

    /// The last piece, if it holds speech. Leaves the segmenter empty.
    public mutating func flush() -> MeetingUtterance? {
        defer {
            startSample += Int64(buffer.count)
            buffer.removeAll()
            frameDB.removeAll()
            frameSpeech.removeAll()
            speechFrames = 0
            trailingQuiet = 0
        }
        guard speechFrames * Self.frame >= minSpeechSamples else { return nil }
        return MeetingUtterance(startSample: startSample, samples: buffer)
    }

    /// Where to cut, in frames from the start of the buffer, or nil to keep listening.
    private mutating func cutFrame() -> Int? {
        let frames = frameDB.count
        let length = frames * Self.frame
        if speechFrames == 0 {
            // Only quiet so far: let go of it, keeping 300 ms in front of the next word.
            if frames > 15 { drop(frames: frames - 15) }
            return nil
        }
        if length >= minChunkSamples && trailingQuiet >= pauseFrames {
            return frames - trailingQuiet / 2
        }
        if length >= longChunkSamples && trailingQuiet >= longPauseFrames {
            return frames - trailingQuiet / 2
        }
        if length >= maxChunkSamples {
            return valleyCut() ?? frames
        }
        return nil
    }

    /// The middle of the quietest `valleyFrames` run after `valleySearchFromSamples` (a breath:
    /// every frame of it at least 10 dB below the piece's active level), or nil when there is none.
    private func valleyCut() -> Int? {
        let firstStart = valleySearchFromSamples / Self.frame
        let lastStart = frameDB.count - valleyFrames
        guard lastStart > firstStart else { return nil }
        var bestStart = firstStart
        var bestPeak = Float.greatestFiniteMagnitude
        for start in firstStart...lastStart {
            let peak = frameDB[start..<(start + valleyFrames)].max() ?? 0
            if peak < bestPeak {
                bestPeak = peak
                bestStart = start
            }
        }
        let active = zip(frameDB, frameSpeech).filter { $0.1 }.map { $0.0 }.sorted()
        guard !active.isEmpty else { return nil }
        let level = active[min(active.count - 1, Int(Double(active.count) * 0.9))]
        guard bestPeak <= level - 10 else { return nil }
        return bestStart + valleyFrames / 2
    }

    private mutating func emit(frames k: Int) -> MeetingUtterance? {
        let cutSample = k * Self.frame
        let speech = frameSpeech[0..<k].filter { $0 }.count
        let piece = MeetingUtterance(startSample: startSample, samples: Array(buffer[0..<cutSample]))
        drop(frames: k)
        return speech * Self.frame >= minSpeechSamples ? piece : nil
    }

    private mutating func drop(frames k: Int) {
        guard k > 0 else { return }
        let samples = min(buffer.count, k * Self.frame)
        buffer.removeFirst(samples)
        let removedSpeech = frameSpeech[0..<k].filter { $0 }.count
        frameDB.removeFirst(k)
        frameSpeech.removeFirst(k)
        speechFrames -= removedSpeech
        trailingQuiet = min(trailingQuiet, frameDB.count)
        startSample += Int64(samples)
    }

    static func levelDB(_ samples: [Float], from start: Int, count: Int) -> Float {
        var sum: Float = 0
        var i = start
        let end = start + count
        while i < end {
            let v = samples[i]
            sum += v * v
            i += 1
        }
        let rms = (sum / Float(max(1, count))).squareRoot()
        return 20 * log10(max(rms, 1e-7))
    }
}

/// Hides microphone lines that only repeat the call heard through the speakers. Hex's text
/// rule: a microphone utterance within 2.5 s of the call's speech is an echo when it copies 3
/// of its words in order, is the last words of one of its turns, or (5 words or more) shares
/// 60% of its words with it.
public enum EchoFilter {
    public static let windowMs: Int64 = 2_500
    public static let similarity = 0.6

    public struct Span: Equatable, Sendable {
        public let startMs: Int64
        public let endMs: Int64
        public let text: String

        public init(startMs: Int64, endMs: Int64, text: String) {
            self.startMs = startMs
            self.endMs = endMs
            self.text = text
        }
    }

    public static func words(_ text: String) -> [String] {
        text.lowercased()
            .components(separatedBy: CharacterSet.alphanumerics.inverted)
            .filter { !$0.isEmpty }
    }

    public static func isEcho(_ mic: Span, heard system: [Span]) -> Bool {
        let spoken = words(mic.text)
        guard spoken.count >= 2 else { return false }
        let nearby = system
            .filter { $0.endMs >= mic.startMs - windowMs && $0.startMs <= mic.endMs + windowMs }
            .sorted { $0.startMs < $1.startMs }
        guard !nearby.isEmpty else { return false }
        let heard = nearby.flatMap { words($0.text) }

        if spoken.count >= 3 && heard.count >= 3 {
            var trigrams = Set<String>()
            for i in 0...(heard.count - 3) {
                trigrams.insert(heard[i..<(i + 3)].joined(separator: " "))
            }
            for i in 0...(spoken.count - 3) where trigrams.contains(spoken[i..<(i + 3)].joined(separator: " ")) {
                return true
            }
        }
        if spoken.count <= 3 {
            for turn in nearby {
                let theirs = words(turn.text)
                if theirs.count >= spoken.count && Array(theirs.suffix(spoken.count)) == spoken {
                    return true
                }
            }
        }
        guard spoken.count >= 5 else { return false }
        let distinct = Set(spoken)
        let heardSet = Set(heard)
        let shared = distinct.filter { heardSet.contains($0) }.count
        return Double(shared) / Double(distinct.count) >= similarity
    }
}

/// Gives transcript segments the speakers a diarization model found.
public enum SpeakerAssigner {
    /// For each span, the diarizer's speaker it overlaps longest, or the nearest one within
    /// `nearMs`, or nil.
    public static func assign(_ spans: [(startMs: Int64, endMs: Int64)], turns: [WorkerSpeakerSegment],
                              nearMs: Int64 = 1_000) -> [Int?] {
        spans.map { span in
            var overlapBySpeaker: [Int: Int64] = [:]
            for turn in turns {
                let overlap = min(span.endMs, turn.endMs) - max(span.startMs, turn.startMs)
                if overlap > 0 { overlapBySpeaker[turn.speaker, default: 0] += overlap }
            }
            if let best = overlapBySpeaker.max(by: { ($0.value, -$0.key) < ($1.value, -$1.key) }) {
                return best.key
            }
            var nearest: (speaker: Int, distance: Int64)?
            for turn in turns {
                let distance = turn.endMs < span.startMs ? span.startMs - turn.endMs : turn.startMs - span.endMs
                if distance >= 0, distance <= nearMs, distance < (nearest?.distance ?? .max) {
                    nearest = (turn.speaker, distance)
                }
            }
            return nearest?.speaker
        }
    }

    /// Renumbers speakers 1, 2, … in the order they first speak, and counts them.
    public static func renumber(_ assignment: [Int?]) -> (labels: [Int?], count: Int) {
        var order: [Int: Int] = [:]
        let labels: [Int?] = assignment.map { speaker in
            guard let speaker else { return nil }
            if let n = order[speaker] { return n }
            let n = order.count + 1
            order[speaker] = n
            return n
        }
        return (labels, order.count)
    }
}

/// Speaker numbers for a call while it records. The diarizer runs on the last few minutes of
/// call audio again and again, and numbers the voices of each window from scratch; this keeps
/// one set of numbers for the whole call. A window's voice takes the number of the earlier
/// voice it overlaps most in the stretch the windows share, or the next new number.
public struct LiveSpeakerTracker: Sendable {
    /// Speaking turns on the meeting's clock, with call-wide numbers from 1, oldest first.
    public private(set) var turns: [WorkerSpeakerSegment] = []
    /// Voices heard so far.
    public private(set) var speakerCount = 0
    /// Two voices sharing less than this are not taken for the same person.
    public static let minimumSharedMs: Int64 = 500

    public init() {}

    /// Folds in one window's turns (`windowTurns` count from the window's start).
    public mutating func merge(windowTurns: [WorkerSpeakerSegment], windowStartMs: Int64, windowEndMs: Int64) {
        let shifted = windowTurns.map {
            WorkerSpeakerSegment(startMs: $0.startMs + windowStartMs, endMs: $0.endMs + windowStartMs,
                                 speaker: $0.speaker)
        }
        // How long each of the window's voices speaks over each earlier voice.
        var shared: [Int: [Int: Int64]] = [:]
        for new in shifted {
            for old in turns where old.endMs > windowStartMs && old.startMs < windowEndMs {
                let overlap = min(new.endMs, old.endMs) - max(new.startMs, old.startMs)
                if overlap > 0 { shared[new.speaker, default: [:]][old.speaker, default: 0] += overlap }
            }
        }
        var pairs: [(local: Int, global: Int, ms: Int64)] = []
        for (local, byGlobal) in shared {
            for (global, ms) in byGlobal where ms >= Self.minimumSharedMs {
                pairs.append((local, global, ms))
            }
        }
        pairs.sort { ($0.ms, -$0.local, -$0.global) > ($1.ms, -$1.local, -$1.global) }
        var mapping: [Int: Int] = [:]
        var taken = Set<Int>()
        for pair in pairs where mapping[pair.local] == nil && !taken.contains(pair.global) {
            mapping[pair.local] = pair.global
            taken.insert(pair.global)
        }
        // Voices new to the call get the next numbers, in the order they first speak.
        for turn in shifted.sorted(by: { ($0.startMs, $0.speaker) < ($1.startMs, $1.speaker) })
            where mapping[turn.speaker] == nil {
            speakerCount += 1
            mapping[turn.speaker] = speakerCount
        }

        var kept: [WorkerSpeakerSegment] = []
        for turn in turns where turn.startMs < windowStartMs {
            kept.append(WorkerSpeakerSegment(startMs: turn.startMs, endMs: min(turn.endMs, windowStartMs),
                                             speaker: turn.speaker))
        }
        for turn in shifted {
            if let number = mapping[turn.speaker] {
                kept.append(WorkerSpeakerSegment(startMs: turn.startMs, endMs: turn.endMs, speaker: number))
            }
        }
        turns = kept.sorted { ($0.startMs, $0.endMs) < ($1.startMs, $1.endMs) }
    }
}
