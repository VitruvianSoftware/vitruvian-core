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

import AVFoundation
import Darwin
import Foundation
import Testing
@testable import VitruvianSpeakerCore

// The listen-back check (`AIVoiceListenBack`, `AIVoiceSpeaker.checked`): the
// score against real transcripts of the production model's audio, and how an
// announcement plays when a part passes, fails once, fails twice, or cannot
// be checked. Nothing plays or reaches a server: the server, the listener,
// the Mac voice and the player are fakes.

// MARK: - Real transcripts

/// A part the production model made (scratchpad replays of the flagged
/// clips, 2026-12-09), what Parakeet heard in it, and what the Python
/// prototype the limits were tuned with scored it.
struct ListenBackCase: Sendable {
    let text: String
    let seconds: Double
    let errorRate: Double
    let longestMiss: Int
    let unexplained: Double
    let heard: [AIVoiceListenBack.HeardWord]
}

private func w(_ text: String, _ start: Double, _ end: Double) -> AIVoiceListenBack.HeardWord {
    AIVoiceListenBack.HeardWord(text, start: start, end: end)
}

private typealias Case = ListenBackCase

private enum Heard {
    /// 832-r1-p1: 14.72 s; prototype: error rate 0.121, longest miss 3, unexplained 0.0 s.
    static let goodPart = Case(
        text: "Antigravity: Sent your heads-up reply to Greg (greg@constellationgrc.com, CC'ing louis@abrial.ai, with Nathan removed) and reset the background email watcher back to its 3-hour quiet cadence.",
        seconds: 14.72, errorRate: 0.121, longestMiss: 3, unexplained: 0.0,
        heard: [w("Anti-Gravity", 0.56, 1.68), w("Sent", 1.84, 2.16), w("your", 2.16, 2.32), w("heads", 2.32, 2.64), w("up", 2.72, 2.80), w("reply", 2.88, 3.12), w("to", 3.12, 3.36), w("Greg", 3.36, 3.60), w("Greg", 3.84, 4.08), w("ConstellationGRT.com,", 4.32, 6.40), w("ccing,", 6.40, 7.04), w("Louisabriel.ai", 7.12, 8.56), w("with", 8.88, 9.04), w("Nathan", 9.04, 9.52), w("removed,", 9.52, 10.16), w("and", 10.16, 10.40), w("reset", 10.40, 10.96), w("the", 10.96, 11.04), w("background", 11.04, 11.60), w("email", 11.60, 11.84), w("watcher", 12.00, 12.48), w("back", 12.48, 12.64), w("to", 12.64, 12.80), w("its", 12.80, 12.96), w("three", 12.96, 13.20), w("hour", 13.28, 13.60), w("quiet", 13.60, 14.00), w("cadence.", 14.00, 14.72)])

    /// 866-r1-p5: 33.28 s; prototype: error rate 0.372, longest miss 13, unexplained 20.98 s.
    static let ranOnPart = Case(
        text: "Save with Cmd + S (or File > Export as PDF... to flatten it into a final file). Once saved, just let me know the filename (or that it is in ~/Downloads) and I will verify it and send the full packet to Greg.",
        seconds: 33.28, errorRate: 0.372, longestMiss: 13, unexplained: 20.98,
        heard: [w("Save", 0.16, 0.64), w("with", 0.64, 0.88), w("command", 0.88, 1.36), w("plus", 1.52, 1.68), w("s", 2.00, 2.24), w("or", 2.40, 2.64), w("file", 2.64, 3.04), w("greater", 3.04, 3.44), w("than", 3.44, 3.68), w("export", 3.68, 4.16), w("as", 4.32, 4.56), w("PDF", 4.56, 5.12), w("to", 5.12, 5.28), w("flatten", 5.28, 5.68), w("it", 5.68, 5.84), w("into", 5.84, 6.08), w("a", 6.08, 6.24), w("final", 6.24, 6.56), w("file.", 6.56, 7.12), w("Once", 7.12, 7.60), w("saved,", 7.60, 8.16), w("just", 8.16, 8.40), w("let", 8.40, 8.56), w("me", 8.56, 8.72), w("know", 8.72, 8.88), w("the", 8.88, 9.12), w("file", 9.12, 9.44), w("name,", 9.44, 9.92), w("or", 9.92, 10.08), w("that", 10.08, 10.32), w("it", 10.32, 10.40), w("is", 10.40, 10.56), w("in", 10.56, 10.80), w("pure", 10.80, 11.20), w("bl", 11.20, 11.36), w("uh", 11.68, 11.76), w("wek.", 12.16, 12.96), w("Oh", 29.28, 29.36), w("you", 29.76, 29.84), w("wrap", 30.08, 30.40), w("up.", 31.60, 33.20)])

    /// rm-whole-sentence-r3-p5: 22.48 s; prototype: error rate 0.211, longest miss 8, unexplained 1.94 s.
    static let droppedEnding = Case(
        text: "Next step on your Mac: Open Vitruvian Atrium -> Settings -> Extensions and update Vitruvian Remote from 0.1.75 to 0.1.77; starting the updated extension will automatically install Send File via Vitruvian Remote.workflow into Services for Finder right-click sharing.",
        seconds: 22.48, errorRate: 0.211, longestMiss: 8, unexplained: 1.94,
        heard: [w("Next", 0.32, 0.80), w("step", 0.80, 1.12), w("on", 1.12, 1.36), w("your", 1.36, 1.60), w("Mac,", 1.60, 2.16), w("open", 2.16, 2.48), w("Vitruvian", 2.48, 3.44), w("Atrium", 3.44, 4.16), w("Settings", 4.16, 4.72), w("Extensions", 4.72, 5.60), w("and", 5.76, 5.92), w("update", 5.92, 6.32), w("Vitruvian", 6.32, 7.36), w("Remote", 7.36, 8.00), w("from", 8.00, 8.32), w("0.1.75", 8.32, 10.32), w("to", 10.64, 10.96), w("0.1.77.", 10.96, 13.52), w("Starting", 13.52, 14.00), w("the", 14.00, 14.16), w("updated", 14.16, 14.80), w("extension", 14.80, 15.36), w("will", 15.36, 15.60), w("automatically", 15.60, 16.16), w("install", 16.16, 16.64), w("send", 16.64, 17.04), w("file", 17.04, 17.36), w("via", 17.36, 17.60), w("Vitruvian", 17.60, 18.48), w("Remote.", 18.48, 19.04)])

    /// tok-8bit-raw-832-r3-p2: 26.16 s; prototype: error rate 0.688, longest miss 18, unexplained 18.2 s.
    static let droppedAndBabbled = Case(
        text: "Whenever you and/or Louis have signed Abrial_HRS1_Background_Check_Management_Representation_UNSIGNED.pdf, let me know and I will send the complete evidence packet as attachments on the thread.",
        seconds: 26.16, errorRate: 0.688, longestMiss: 18, unexplained: 18.2,
        heard: [w("Whenever", 0.40, 0.88), w("you", 0.88, 1.12), w("and", 1.12, 1.28), w("or", 1.36, 1.60), w("Louis", 1.60, 2.08), w("have", 2.08, 2.24), w("signed", 2.24, 2.48), w("Abreel", 2.56, 3.20), w("H", 3.36, 3.52), w("R", 3.68, 3.84), w("S", 3.84, 4.00), w("one", 4.16, 4.24), w("background", 4.48, 4.88), w("check", 4.96, 5.28), w("management", 5.28, 5.76), w("representation.", 5.84, 6.64)])

    /// 940-r1-p4: 48.16 s; prototype: error rate 0.541, longest miss 10, unexplained 10.76 s.
    static let garbledTable = Case(
        text: "5,301 build inputs | -53.9% wire transfer (-63.9% on JSON packs), -205 build inputs (dist/ on disk grows to 173.5 MB) | | Desktop Swift test helpers | #6294 (CI green, needs approval) | 6 duplicate copies (541 lines) across Code, Courier, Speaker | 1 shared MacTestSupport (192 shared + 193 wrapper lines; +162 new test lines) | -45% duplicated code (348 to 192...",
        seconds: 48.16, errorRate: 0.541, longestMiss: 10, unexplained: 10.76,
        heard: [w("5331", 0.32, 2.32), w("build", 2.32, 2.72), w("inputs.", 2.72, 3.28), w("The", 3.28, 3.44), w("vagolid", 3.44, 4.00), w("vagolid", 4.08, 4.56), w("vagulid", 4.64, 5.12), w("Viddy", 5.28, 5.60), w("53.9%", 5.84, 7.28), w("wire", 7.52, 8.00), w("transfer.", 8.00, 8.88), w("Minus", 8.88, 9.28), w("63.9%", 9.28, 10.64), w("on", 10.96, 11.20), w("JSON", 11.20, 11.76), w("packs.", 11.92, 12.72), w("Minus", 12.72, 13.20), w("205", 13.20, 13.92), w("build", 14.16, 14.56), w("inputs.", 14.56, 15.44), w("Dist", 15.44, 15.76), w("on", 16.08, 16.32), w("disc", 16.32, 16.48), w("grows", 16.88, 17.36), w("to", 17.36, 17.60), w("173.5", 17.60, 18.96), w("megabytes.", 19.12, 19.84), w("The", 19.84, 20.00), w("agolid", 20.00, 20.48), w("vagolet", 20.56, 20.96), w("vagolid", 21.04, 21.36), w("vagolet", 21.44, 21.76), w("vagolid", 21.84, 22.16), w("vagolid", 22.24, 22.56), w("vagolad", 22.64, 22.96), w("vag.", 23.04, 24.08), w("Let", 24.08, 24.24), w("it", 24.32, 24.40), w("vagolid", 24.56, 25.04), w("vagolit", 25.12, 25.52), w("vagol", 25.60, 25.92), w("vagad", 26.08, 26.40), w("vag.", 26.48, 27.04), w("Sick", 28.48, 28.72), w("duplicate", 28.88, 29.44), w("copies,", 29.44, 30.24), w("five", 30.24, 30.56), w("hundred", 30.56, 30.72), w("and", 30.80, 30.96), w("forty-one", 30.96, 31.36), w("lines,", 31.52, 32.16), w("across", 32.16, 32.48), w("code", 32.64, 32.88), w("courier", 32.96, 33.52), w("speaker,", 33.60, 33.92), w("one", 33.92, 34.00), w("shared", 34.16, 34.32), w("MAC", 34.40, 34.64), w("test", 34.72, 34.80), w("support,", 34.96, 35.20), w("minus", 35.20, 35.36), w("Monmar", 35.52, 35.92), w("92,", 36.08, 36.48), w("shared", 36.48, 36.72), w("plus", 36.80, 36.88), w("one", 37.04, 37.12), w("hundred", 37.20, 37.36), w("and", 37.36, 37.44), w("ninety-three", 37.44, 37.84), w("wrapper", 37.92, 38.40), w("lines,", 38.40, 39.20), w("mine", 39.20, 39.36), w("hundred", 39.52, 39.68), w("sixteen", 39.84, 40.16), w("do", 40.48, 40.64), w("new", 40.88, 41.20), w("test", 41.20, 41.44), w("lines,", 41.68, 42.48), w("minus", 42.48, 42.88), w("forty-five", 42.88, 43.44), w("percent", 43.44, 43.68), w("duplicated", 43.84, 44.56), w("code,", 44.56, 45.12), w("three", 45.12, 45.44), w("hundred", 45.44, 45.60), w("and", 45.68, 45.76), w("forty-eight", 45.76, 46.40), w("to", 46.56, 46.80), w("one", 46.80, 46.88), w("hundred", 46.96, 47.12), w("and", 47.20, 47.28), w("ninety-two.", 47.28, 48.16)])

}

/// Flagged clip 1679, part 3 (2026-12-15): the take that played, as the
/// listen-back model hears `received.wav` from 48.16 s on (replayed on a
/// private copy of the server). Its words are right until "to" at 25.76 s,
/// then 21 s of babble from ">= version 0.28 / >= 0.7" on.
private enum Clip1679 {
    static let part3 = Case(
        text: "Key exporter and version-floor tests: Updated configmap-key-exporter.yaml, deployment-key-exporter.yaml, and key exporter test.py for v0.28+'s global /api/v1/preauthkey endpoint, covering user-less tagged keys, and changed lib.rs plus BUILD from hardcoded \"version 0.26.1\" to >= version 0.28 / >= 0.7 floors so Renovate PRs pass CI cleanly.",
        seconds: 46.96, errorRate: 0.411, longestMiss: 10, unexplained: 19.7,
        heard: [
                w("Key", 0.24, 0.64), w("exporter", 0.80, 1.28), w("and", 1.36, 1.60), w("version", 1.60, 2.00), w("floor", 2.00, 2.56),
                w("tests,", 2.56, 3.20), w("updated", 3.20, 3.76), w("config", 3.76, 4.32), w("map", 4.32, 4.64), w("key", 4.64, 4.96),
                w("exporter.yaml,", 4.96, 6.48), w("deployment", 6.48, 7.12), w("key", 7.12, 7.44), w("exporter.yaml,", 7.52, 9.04), w("and", 9.04, 9.36),
                w("key", 9.36, 9.76), w("exporter", 9.76, 10.32), w("test.py", 10.40, 11.36), w("for", 11.36, 11.60), w("v0.28", 11.60, 12.80),
                w("plus", 12.88, 12.96), w("s", 13.28, 13.52), w("global", 13.52, 13.92), w("API,", 14.00, 14.88), w("V1", 14.88, 15.36),
                w("slash", 15.44, 15.68), w("preauth", 15.76, 16.32), w("key", 16.40, 16.72), w("endpoint,", 16.72, 17.44), w("covering", 17.44, 18.00),
                w("userless", 18.00, 18.64), w("tagged", 18.64, 19.12), w("keys,", 19.12, 19.68), w("and", 19.68, 19.84), w("changed", 19.84, 20.32),
                w("LibPur", 20.32, 20.88), w("S", 21.04, 21.20), w("Plus", 21.28, 21.44), w("build", 21.60, 22.00), w("from", 22.00, 22.16),
                w("hard-coded", 22.16, 22.96), w("version", 22.96, 23.28), w("0.26.1", 23.44, 25.20), w("to", 25.52, 25.76), w("greater", 25.76, 26.16),
                w("than", 26.16, 26.40), w("the", 26.40, 26.48), w("or", 26.64, 26.88), w("ver", 26.88, 27.04), w("greater", 27.28, 27.60),
                w("0.2ight", 28.08, 29.04), w("dot", 29.12, 29.20), w("viro", 29.44, 29.68), w("plash", 29.76, 30.08), w("glare", 30.16, 30.48),
                w("glare", 30.64, 30.88), w("rhythm", 30.96, 31.28), w("greater", 31.36, 31.60), w("the", 31.68, 31.76), w("glurbitr", 31.84, 33.92),
                w("lore", 33.92, 34.24), w("plash", 35.28, 35.76), w("bloat", 35.92, 36.40), w("like", 39.28, 39.52),
        ])
}

/// A part as the production voice said it, with no prototype score.
private func said(_ text: String, _ seconds: Double, _ heard: [AIVoiceListenBack.HeardWord]) -> ListenBackCase {
    ListenBackCase(text: text, seconds: seconds, errorRate: 0, longestMiss: 0, unexplained: 0, heard: heard)
}

/// Parts with a comparison sign the text's cleaning leaves as written,
/// made by the production voice (Narrator Velvet, Qwen3-TTS 1.7B Base
/// 4-bit, at the pinned revision) in a scratch folder and written down by
/// Parakeet as Speaker's server loads it, 2026-12-15: what was heard, word
/// by word. Of 59 such signs in 47 takes, the voice said 35 in words; it
/// left most of the rest out.
private enum SignHeard {
    static let lessOrEqualAndGreaterOrEqual = said("Use x<=5 and y>=3.", 6.24, [
        w("Use", 0.32, 0.80), w("x", 0.80, 1.04), w("less", 1.36, 1.76), w("than", 1.76, 2.00), w("or", 2.00, 2.32),
        w("equal", 2.32, 2.64), w("to", 2.64, 2.80), w("five", 2.80, 3.12), w("and", 3.20, 3.44), w("y", 3.44, 3.68),
        w("greater", 3.92, 4.40), w("than", 4.40, 4.64), w("or", 4.80, 5.04), w("equal", 5.04, 5.44), w("to", 5.44, 5.68),
        w("three.", 5.68, 6.24)])
    /// "less" misheard as "s", and an "it's" that is not in the text.
    static let lessOrEqualMisheard = said("Use x<=5 and y>=3.", 5.92, [
        w("Use", 0.56, 1.12), w("x", 1.12, 1.36), w("s", 1.52, 1.68), w("than", 1.84, 2.08), w("or", 2.24, 2.40),
        w("equal", 2.40, 2.80), w("to", 2.80, 2.96), w("5", 2.96, 3.28), w("and", 3.36, 3.60), w("y", 3.60, 3.84),
        w("it's", 4.00, 4.24), w("greater", 4.24, 4.56), w("than", 4.56, 4.80), w("or", 4.80, 4.96), w("equal", 4.96, 5.28),
        w("to", 5.28, 5.44), w("3.", 5.44, 5.92)])
    static let lessUnsaidAndLessOrEqual = said("Retry when count<10 and size<=64.", 5.68, [
        w("Retray", 0.80, 1.76), w("when", 1.76, 2.00), w("count", 2.00, 2.32), w("10", 2.32, 2.72), w("and", 2.72, 2.96),
        w("size", 2.96, 3.44), w("less", 3.44, 3.84), w("than", 3.84, 4.08), w("or", 4.08, 4.24), w("equal", 4.24, 4.56),
        w("to", 4.56, 4.80), w("64.", 4.80, 5.60)])
    static let greaterThan = said("Coverage is >90% now.", 3.52, [
        w("Coverage", 0.32, 1.20), w("is", 1.20, 1.44), w("greater", 1.44, 2.00), w("than", 2.00, 2.24), w("90%", 2.24, 2.96),
        w("now.", 3.20, 3.52)])
    static let lessThanTwice = said("Keep p95 latency <200 ms and errors <1%.", 7.2, [
        w("Keep", 0.24, 0.72), w("P95", 0.72, 1.68), w("latency", 1.68, 2.56), w("less", 2.56, 2.96), w("than", 2.96, 3.12),
        w("200", 3.12, 3.76), w("milliseconds", 3.76, 4.72), w("and", 4.72, 4.96), w("errors", 4.96, 5.68),
        w("less", 5.68, 6.00), w("than", 6.00, 6.32), w("1%.", 6.32, 7.20)])
    static let greaterThanTwice = said("CPU stayed >80% and memory >90%.", 4.8, [
        w("CPU", 0.32, 1.12), w("stayed", 1.12, 1.52), w("greater", 1.52, 1.76), w("than", 1.76, 2.00), w("80%", 2.00, 2.56),
        w("and", 2.88, 3.12), w("memory", 3.12, 3.52), w("greater", 3.52, 3.84), w("than", 3.84, 4.00), w("90%.", 4.00, 4.80)])
    /// The sign not said: "to 100 milliseconds", "is 90% now".
    static let lessUnsaid = said("Latency went from 300 milliseconds to <100 milliseconds.", 4.72, [
        w("Latency", 0.24, 1.12), w("went", 1.12, 1.28), w("from", 1.28, 1.52), w("300", 1.52, 2.08),
        w("milliseconds", 2.08, 2.88), w("to", 2.88, 3.04), w("100", 3.04, 3.52), w("milliseconds.", 3.52, 4.64)])
    static let greaterUnsaid = said("Coverage is >90% now.", 2.64, [
        w("Coverage", 0.32, 1.20), w("is", 1.20, 1.36), w("90%", 1.36, 2.00), w("now.", 2.24, 2.56)])
    /// "<" before a letter, which the voice skipped: still a mark.
    static let signBeforeALetter = said("It loops while i < n and j greater than 0.", 3.36, [
        w("It", 0.24, 0.48), w("loops", 0.48, 0.80), w("while", 0.96, 1.28), w("i", 1.28, 1.52), w("n", 1.68, 1.84),
        w("and", 1.92, 2.16), w("j", 2.16, 2.48), w("greater", 2.48, 2.80), w("than", 2.80, 2.96), w("zero.", 2.96, 3.28)])
    /// As the cleaning says ">=", "<=", "!=" and "==" before a value.
    static let atLeastAndAtMost = said("It needs Node at least 18 and Python at least 3.11, with at most 2 retries.", 7.2, [
        w("It", 0.16, 0.48), w("needs", 0.48, 0.88), w("node", 0.88, 1.36), w("at", 1.36, 1.52), w("least", 1.52, 1.84),
        w("18", 1.84, 2.32), w("and", 2.32, 2.56), w("Python", 2.56, 3.20), w("at", 3.20, 3.36), w("least", 3.36, 3.68),
        w("3.11,", 3.68, 5.36), w("with", 5.36, 5.60), w("at", 5.60, 5.84), w("most", 5.84, 6.08), w("two", 6.08, 6.40),
        w("retries.", 6.40, 7.12)])
    static let isNotAndEquals = said("The check fails when status is not 0 and passes when ready equals true.", 5.2, [
        w("The", 0.00, 0.32), w("check", 0.32, 0.72), w("fails", 0.72, 1.20), w("when", 1.20, 1.52), w("status", 1.52, 1.92),
        w("is", 1.92, 2.16), w("not", 2.16, 2.48), w("zero", 2.48, 2.88), w("and", 3.04, 3.28), w("passes", 3.28, 3.76),
        w("when", 3.76, 4.00), w("ready", 4.00, 4.40), w("equals", 4.40, 4.88), w("true.", 4.88, 5.20)])
    /// Babble: "We need P0 Bort Point zero five".
    static let babbleAfterASign = said("We need p<0.05.", 3.68, [
        w("We", 0.56, 0.88), w("need", 0.88, 1.20), w("P0", 1.20, 1.76), w("Bort", 2.00, 2.24), w("Point", 2.40, 2.64),
        w("zero", 2.88, 3.20), w("five.", 3.20, 3.68)])
}

@Suite struct AIVoiceListenBackScoreTests {
    /// Where a failed take's words stop matching (`cleanSeconds`), so the
    /// last resort can play it up to there and not the babble after.
    @Test func theScoreSaysWhereTheWordsStopMatching() {
        let part = Clip1679.part3
        let score = AIVoiceListenBack.score(text: part.text, heard: part.heard, seconds: part.seconds)
        #expect(!score.passed)
        #expect(score.cleanSeconds == 25.76, "right until \"to\"")
        #expect(Double(score.cleanWords) >= Double(score.words) / 2, "\(score.cleanWords) of \(score.words)")
        #expect(score.cleanWords < score.words)

        // A good part is clean to its last word.
        let good = Heard.goodPart
        let all = AIVoiceListenBack.score(text: good.text, heard: good.heard, seconds: good.seconds)
        #expect(all.cleanSeconds == 14.72)
        // One that ran on into 16 s of near-silence and babble stops before it.
        let ranOn = Heard.ranOnPart
        let stopped = AIVoiceListenBack.score(text: ranOn.text, heard: ranOn.heard, seconds: ranOn.seconds)
        #expect(stopped.cleanSeconds > 9 && stopped.cleanSeconds < 13, "\(stopped.cleanSeconds)")
        // Found in review: babble that happens to contain the next word asked
        // for ("foxtrot" amid "glare plash … lore") is not where the words
        // resume; the words are right only until "echo".
        let text = "alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo lima"
        let heard = [w("alpha", 0.2, 0.6), w("bravo", 0.7, 1.1), w("charlie", 1.2, 1.6), w("delta", 1.7, 2.1),
                     w("echo", 2.2, 2.6), w("glare", 2.7, 3.0), w("plash", 3.1, 3.4), w("foxtrot", 3.5, 3.9),
                     w("lore", 4.0, 4.3), w("bloat", 4.4, 4.7), w("glurb", 4.8, 5.1), w("rhythm", 5.2, 5.5)]
        let coincidence = AIVoiceListenBack.score(text: text, heard: heard, seconds: 6)
        #expect(coincidence.cleanSeconds == 2.6, "\(coincidence.cleanSeconds)")
        #expect(coincidence.cleanWords == 5)
        #expect(coincidence.nextHeardStart == 2.7, "the first word heard after the clean part starts here")
        // One wrong every other word has nothing clean: no two right in a row.
        let alternating = AIVoiceListenBack.score(
            text: "alpha bravo charlie delta echo foxtrot",
            heard: [w("alpha", 0.2, 0.6), w("glare", 0.7, 1.1), w("charlie", 1.2, 1.6), w("plash", 1.7, 2.1),
                    w("echo", 2.2, 2.6), w("lore", 2.7, 3.1)], seconds: 3.5)
        #expect(alternating.cleanWords <= 1, "\(alternating.cleanWords)")
        // One that is babble from the start has nothing clean.
        let babble = AIVoiceListenBack.score(text: "Merged the release and tagged it.",
                                             heard: [w("vagolid", 3.0, 3.5), w("mick", 3.6, 3.9)], seconds: 6)
        #expect(babble.cleanSeconds == 0 && babble.cleanWords == 0)
    }

    @Test func numbersAreOneSpellingWhetherWrittenOrSaid() {
        func same(_ a: String, _ b: String) -> Bool {
            AIVoiceListenBack.normalize(text: a).map(\.word) == AIVoiceListenBack.normalize(text: b).map(\.word)
        }
        #expect(same("PR 6277", "PR sixty-two seventy-seven"))
        #expect(same("PR 6153", "PR six one five three"))
        #expect(same("Release 0.1.76", "release zero point one point seventy six"))
        #expect(same("Release 0.1.76", "release 0.176"), "Parakeet writes a version with its dots moved")
        #expect(same("19/19 checks", "nineteen of nineteen checks"))
        #expect(same("1,313 entries", "one thousand three hundred thirteen entries"))
        #expect(same("in 2026", "in twenty twenty six"))
        #expect(same("541 lines, 173.5 MB", "five hundred and forty-one lines, one hundred and seventy three point five megabytes"))
        #expect(same("rock and roll", "rock and roll"), "an and outside a number stays a word")
        #expect(same("took 94s, 105.3 MB", "took 94 seconds, 105.3 megabytes"))
        #expect(same("Louis's Worktrees, end-to-end", "louis worktree end to end"))
        #expect(same("SHA-256", "sha 256"))
        #expect(!same("PR 6277", "PR 6278"), "a different number is a different word")
        #expect(AIVoiceListenBack.normalize(text: "the one before").map(\.word) == ["the", "1", "before"],
                "the same on both sides, which is all the comparison needs")
    }

    @Test func fillersAndRunTogetherWordsCostNothing() {
        let score = AIVoiceListenBack.score(
            text: "PR #6153 cleaned the worktrees up",
            heard: [w("PR", 0, 0.3), w("number", 0.3, 0.6), w("6153", 0.6, 1.5), w("cleaned", 1.5, 2),
                    w("the", 2, 2.1), w("work", 2.1, 2.4), w("trees", 2.4, 2.8), w("up", 2.8, 3)],
            seconds: 3.2)
        #expect(score.errorRate == 0)
        #expect(score.passed)
    }

    /// A comparison sign the text's cleaning leaves as written ("<5%",
    /// "size<=64", ">90%") is said by the voice ("less than or equal to")
    /// most of the time. The check used to drop the sign as a mark, so those
    /// words were extra, and a short part said right failed: the Mac voice
    /// then said it for nothing. Real takes (`SignHeard`): each failed
    /// before the sign was a word of its own.
    @Test(arguments: [
        ("<= and >=, said", SignHeard.lessOrEqualAndGreaterOrEqual),
        ("< unsaid and <=, said", SignHeard.lessUnsaidAndLessOrEqual),
        (">, said", SignHeard.greaterThan),
        ("< twice, said", SignHeard.lessThanTwice),
        ("> twice, said", SignHeard.greaterThanTwice),
    ])
    fileprivate func aComparisonSignSaidInWordsPasses(name: String, part: ListenBackCase) {
        let score = AIVoiceListenBack.score(text: part.text, heard: part.heard, seconds: part.seconds)
        #expect(score.passed, "\(name): \(score.failure ?? "")")
        #expect(score.errorRate <= 1.0 / 7, "\(name): \(score.errorRate), heard \(score.heard)")
        #expect(score.cleanWords == score.words, "\(name): clean to the end")
    }

    /// The same, and how much each part said right counts against it.
    @Test func aComparisonSignCostsOnlyWhatWasSaidWrong() {
        // Not said at all ("latency went from 300 ms to 100 ms"): as before.
        for part in [SignHeard.lessUnsaid, SignHeard.greaterUnsaid] {
            let score = AIVoiceListenBack.score(text: part.text, heard: part.heard, seconds: part.seconds)
            #expect(score.passed && score.errorRate == 0, "\(score.heard)")
        }
        // Said with "less" misheard ("x s than or equal to 5"), and an extra
        // "it's": two words wrong, not six.
        let misheard = SignHeard.lessOrEqualMisheard
        let score = AIVoiceListenBack.score(text: misheard.text, heard: misheard.heard, seconds: misheard.seconds)
        #expect(score.words == 6, "the signs are not words asked for")
        #expect(score.errorRate == 2.0 / 6, "\(score.errorRate)")
        // As written, not counted: "it loops while i < n" ("<" before a
        // letter stays a mark, as before), and the words the cleaning
        // already says ("at least", "is not", "equals") pass as they did.
        for part in [SignHeard.signBeforeALetter, SignHeard.atLeastAndAtMost, SignHeard.isNotAndEquals] {
            let said = AIVoiceListenBack.score(text: part.text, heard: part.heard, seconds: part.seconds)
            #expect(said.passed && said.errorRate == 0, "\(part.text): \(said.heard)")
        }
    }

    /// Since 2026-12-16 the cleaning says these signs in words, so what the
    /// voice is given holds no sign: said, the words match as any words do;
    /// skipped, they are missing, as any words are. Before, "<50ms" stayed
    /// a sign, and "Latency 50 milliseconds", which says the opposite,
    /// passed with nothing missing.
    @Test func aSignTheCleaningSaysInWordsIsCheckedAsWords() {
        let text = GoogleHomeClient.cleanForSpeech("Latency <50ms.", length: .full)
        #expect(text == "Latency less than 50 milliseconds.")
        #expect(!AIVoiceListenBack.normalize(text: text).contains { AIVoiceListenBack.comparisons[$0.word] != nil },
                "no sign is left for the check to excuse")
        func heard(_ words: [String]) -> [AIVoiceListenBack.HeardWord] {
            words.enumerated().map { w($1, 0.3 + Double($0) * 0.3, 0.55 + Double($0) * 0.3) }
        }
        func score(_ words: [String]) -> AIVoiceListenBack.Score {
            AIVoiceListenBack.score(text: text, heard: heard(words), seconds: 0.6 + Double(words.count) * 0.3)
        }
        let said = score(["Latency", "less", "than", "50", "milliseconds."])
        #expect(said.passed && said.errorRate == 0 && said.words == 5, "\(said.heard)")
        // Once, not twice: the words are not also a sign's.
        #expect(!score(["Latency", "less", "than", "less", "than", "50", "milliseconds."]).passed)
        let skipped = score(["Latency", "50", "milliseconds."])
        #expect(!skipped.passed && skipped.errorRate == 2.0 / 5, "\(skipped.errorRate)")
        // The other forms, the same way.
        for (written, words) in [("Retry while count<10.", ["Retry", "while", "count", "less", "than", "10."]),
                                 ("Use x<=5 and y>=3.", ["Use", "x", "at", "most", "5", "and", "y", "at", "least", "3."]),
                                 ("Errors are <5%.", ["Errors", "are", "less", "than", "5", "percent."])] {
            let cleaned = GoogleHomeClient.cleanForSpeech(written, length: .full)
            let result = AIVoiceListenBack.score(text: cleaned, heard: heard(words), seconds: 0.6 + Double(words.count) * 0.3)
            #expect(result.passed && result.errorRate == 0, "\(cleaned): \(result.heard)")
        }
    }

    /// The sign is never a way for babble, or the wrong words, to pass.
    @Test func aComparisonSignExcusesNothingElse() {
        // Real babble on a part with a sign ("we need P0 Bort Point zero
        // five" for "We need p<0.05.") still fails.
        let babble = SignHeard.babbleAfterASign
        #expect(!AIVoiceListenBack.score(text: babble.text, heard: babble.heard, seconds: babble.seconds).passed)
        let text = "Coverage is >90% now."
        func heard(_ words: [String]) -> [AIVoiceListenBack.HeardWord] {
            words.enumerated().map { w($1, 0.3 + Double($0) * 0.3, 0.55 + Double($0) * 0.3) }
        }
        func score(_ words: [String]) -> AIVoiceListenBack.Score {
            AIVoiceListenBack.score(text: text, heard: heard(words), seconds: 0.6 + Double(words.count) * 0.3)
        }
        // The right way said: free.
        #expect(score(["Coverage", "is", "greater", "than", "90%", "now."]).errorRate == 0)
        // Said the wrong way round: "less" for "greater" is a word wrong, as
        // it is when the text says "greater than" in words.
        let backwards = score(["Coverage", "is", "less", "than", "90%", "now."])
        #expect(backwards.errorRate == 1.0 / 5, "\(backwards.errorRate)")
        let inWords = AIVoiceListenBack.score(text: "Coverage is greater than 90% now.",
                                              heard: heard(["Coverage", "is", "less", "than", "90%", "now."]), seconds: 2.4)
        #expect(inWords.errorRate == 1.0 / 7, "the same one word, of seven asked for")
        // Said twice: the second is extra, two words of five.
        let twice = score(["Coverage", "is", "greater", "than", "greater", "than", "90%", "now."])
        #expect(!twice.passed && twice.errorRate == 2.0 / 5, "\(twice.errorRate)")
        // Said, but the number it is about left out: still missing.
        let noNumber = score(["Coverage", "is", "greater", "than", "now."])
        #expect(!noNumber.passed && noNumber.errorRate == 2.0 / 5 && noNumber.missed == "90 percent", "\(noNumber.errorRate)")
        // Other words where the sign is: extra, as anywhere.
        #expect(!score(["Coverage", "is", "glurb", "plash", "90%", "now."]).passed)
        // A word of it misheard and drawn out is not the words: its time
        // is not accounted for.
        let drawnOut = AIVoiceListenBack.score(text: text, heard: [
            w("Coverage", 0.3, 1.0), w("is", 1.0, 1.3), w("greater", 1.3, 1.8), w("plash", 1.8, 6.8),
            w("90%", 6.8, 7.4), w("now.", 7.4, 7.8)], seconds: 8)
        #expect(drawnOut.unexplainedSeconds == 3.5, "\(drawnOut.unexplainedSeconds)")
        #expect(drawnOut.cleanSeconds == 1.3, "right until \"is\": \(drawnOut.cleanSeconds)")
        // Said right but slowly, it is still the words: the take is right to
        // its end, not cut before the sign's 3.6 s.
        let slow = AIVoiceListenBack.score(text: "Use x<=5 now.", heard: [
            w("Use", 0.3, 0.6), w("x", 0.6, 0.9), w("less", 1.0, 2.0), w("than", 2.0, 3.0), w("or", 3.0, 3.5),
            w("equal", 3.5, 4.2), w("to", 4.2, 4.6), w("5", 4.6, 5.0), w("now.", 5.0, 5.4)], seconds: 5.6)
        #expect(slow.passed && slow.cleanSeconds == 5.4 && slow.cleanWords == slow.words, "\(slow.cleanSeconds)")
    }

    /// A sign Parakeet writes as a sign (it wrote none in the takes
    /// measured, but may): it stands for the same sign or its words, and is
    /// a word extra anywhere else.
    @Test func aComparisonSignHeardAsASignIsCheckedToo() {
        func score(_ text: String, _ heard: [String]) -> AIVoiceListenBack.Score {
            AIVoiceListenBack.score(text: text, heard: heard.enumerated().map { w($1, 0.3 + Double($0) * 0.3, 0.55 + Double($0) * 0.3) },
                                    seconds: 0.6 + Double(heard.count) * 0.3)
        }
        #expect(score("Coverage is >90% now.", ["Coverage", "is", ">90%", "now."]).errorRate == 0)
        #expect(score("Coverage is greater than 90% now.", ["Coverage", "is", ">90%", "now."]).errorRate == 0)
        #expect(score("Coverage is at least 90% now.", ["Coverage", "is", "≥90%", "now."]).errorRate == 0)
        // The wrong sign, or one the text does not have: a word extra.
        #expect(score("Coverage is >90% now.", ["Coverage", "is", "<90%", "now."]).errorRate == 1.0 / 5)
        #expect(score("Coverage is 90% now.", ["Coverage", "is", ">90%", "now."]).errorRate == 1.0 / 5)
        // Not the sign's words in the text: the words are missing, the sign extra.
        #expect(score("Coverage is less than 90% now.", ["Coverage", "is", ">90%", "now."]).errorRate == 3.0 / 7)
    }

    @Test func aComparisonSignBeforeANumberIsOneWord() {
        func words(_ text: String) -> [String] { AIVoiceListenBack.normalize(text: text).map(\.word) }
        #expect(words("size<=64, <5% and >2x") == ["size", "cmle", "64", "cmlt", "5", "percent", "and", "cmgt", "2", "x"])
        #expect(words("≥ 8 GB, ≤v1.2, a!=0, b==1") == ["cmge", "8", "gb", "cmle", "v", "12", "a", "cmne", "0", "b", "cmeq", "1"])
        // Not before a number, or part of an arrow: a mark, as before.
        #expect(words("File > Export, i < n, a -> 5, b => 6, c <- 7") == ["file", "export", "i", "n", "a", "5", "b", "6", "c", "7"])
    }

    @Test func theAnswerIsReadIntoWordsWithTimes() throws {
        let line = #"{"text": " Anti Gravity sent", "sentences": [{"text": " Anti Gravity sent", "start": 0.24, "end": 1.6, "duration": 1.36, "tokens": [{"id": 1, "text": " An", "start": 0.24, "duration": 0.24, "end": 0.48}, {"id": 2, "text": "ti", "start": 0.48, "duration": 0.16, "end": 0.64}, {"id": 3, "text": " Grav", "start": 0.8, "duration": 0.2, "end": 1.0}, {"id": 4, "text": "ity", "start": 1.0, "duration": 0.1, "end": 1.1}, {"id": 5, "text": " sent", "start": 1.2, "duration": 0.4, "end": 1.6}]}]}"#
        let words = try #require(AIVoiceListenBack.heardWords(fromTranscription: Data("\n\(line)\n".utf8)))
        #expect(words == [w("Anti", 0.24, 0.64), w("Gravity", 0.8, 1.1), w("sent", 1.2, 1.6)])
        #expect(AIVoiceListenBack.heardWords(fromTranscription: Data("not json".utf8)) == nil)
        #expect(AIVoiceListenBack.heardWords(fromTranscription: Data(#"{"text": "hi"}"#.utf8)) == nil)
    }

    @Test func theRequestIsAWAVInAMultipartForm() throws {
        let pcm = Data(repeating: 1, count: 480)
        let request = AIVoiceListenBack.transcriptionRequest(base: URL(string: "http://localhost/")!, pcm: pcm,
                                                              timeout: 15, boundary: "B")
        #expect(request.url?.absoluteString == "http://localhost/v1/audio/transcriptions")
        #expect(request.httpMethod == "POST")
        #expect(request.value(forHTTPHeaderField: "Content-Type") == "multipart/form-data; boundary=B")
        let body = String(decoding: try #require(request.httpBody), as: UTF8.self)
        #expect(body.contains("name=\"model\"\r\n\r\nmlx-community/parakeet-tdt-0.6b-v3\r\n"))
        #expect(body.contains("name=\"response_format\"\r\n\r\nndjson\r\n"))
        #expect(body.contains("filename=\"part.wav\""))
        #expect(request.httpBody!.range(of: SpokenClipStore.wav(pcm)) != nil, "the audio, as a WAV")
        #expect(body.hasSuffix("\r\n--B--\r\n"))
    }

    /// The Swift score is the prototype's, on real parts, and each part is
    /// judged as it should be.
    @Test(arguments: [
        ("good part", Heard.goodPart, true),
        ("ran on", Heard.ranOnPart, false),
        ("dropped its ending", Heard.droppedEnding, false),
        ("dropped a phrase and babbled", Heard.droppedAndBabbled, false),
        ("garbled table", Heard.garbledTable, false),
    ])
    fileprivate func realPartsScoreAsThePrototypeDid(name: String, part: ListenBackCase, passes: Bool) {
        let score = AIVoiceListenBack.score(text: part.text, heard: part.heard, seconds: part.seconds)
        #expect(abs(score.errorRate - part.errorRate) < 0.001, "\(name): \(score)")
        #expect(score.longestMiss == part.longestMiss, "\(name): \(score)")
        #expect(abs(score.unexplainedSeconds - part.unexplained) < 0.011, "\(name): \(score)")
        #expect(score.passed == passes, "\(name): \(score.failure ?? "passed")")
    }

    @Test func eachLimitFailsAPartOnItsOwn() {
        let words = "one two three four five six seven eight nine ten eleven twelve".components(separatedBy: " ")
        let text = words.joined(separator: " ") + "."
        func heard(_ list: [String], gapAfter: Int? = nil, gap: Double = 0) -> [AIVoiceListenBack.HeardWord] {
            var at = 0.2
            return list.enumerated().map { i, word in
                defer { at += 0.4 + (i == gapAfter ? gap : 0) }
                return w(word, at, at + 0.3)
            }
        }
        // Words, not numbers: keep them apart.
        let letters = ["alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliet",
                       "kilo", "lima"]
        let textLetters = letters.joined(separator: " ")
        #expect(AIVoiceListenBack.score(text: textLetters, heard: heard(letters), seconds: 5.5).passed)
        let pause = AIVoiceListenBack.score(text: textLetters, heard: heard(letters, gapAfter: 5, gap: 6), seconds: 11.5)
        #expect(pause.unexplainedSeconds > AIVoiceListenBack.maximumUnexplainedSeconds)
        #expect(pause.failure?.contains("not the words") == true)
        let tail = AIVoiceListenBack.score(text: textLetters, heard: heard(letters), seconds: 11)
        #expect(!tail.passed, "babble after the last word: \(tail)")
        var dropped = letters
        dropped.removeSubrange(3..<9)
        let drop = AIVoiceListenBack.score(text: textLetters, heard: heard(dropped), seconds: 3)
        #expect(drop.longestMiss == 6)
        #expect(drop.failure?.contains("6 words in a row") == true)
        let five = letters.enumerated().filter { !(3..<8).contains($0.offset) }.map(\.element)
        #expect(AIVoiceListenBack.score(text: textLetters, heard: heard(five), seconds: 3).failure?.contains("%") == true,
                "five missing of twelve is under the run limit but over the error limit")
        let silence = AIVoiceListenBack.score(text: text, heard: [], seconds: 6)
        #expect(!silence.passed)
        #expect(silence.unexplainedSeconds == 6)
    }

    /// Re-runs the measurement in the pull request: every part of the
    /// labelled set (exported by the tuning scripts) scored by this code.
    /// Skipped unless `LISTEN_BACK_DATASET` names the export, as with
    /// `bazel test --test_env=LISTEN_BACK_DATASET=/path/dataset.json`.
    @Test func theLabelledSetScoresAsMeasured() throws {
        guard let path = ProcessInfo.processInfo.environment["LISTEN_BACK_DATASET"] else { return }
        let rows = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: path))) as? [[String: Any]])
        var counts: [String: (total: Int, failed: Int)] = [:]
        var disagreements: [String] = []
        for row in rows {
            let words = try #require(AIVoiceListenBack.heardWords(fromTranscription: Data((row["transcription"] as! String).utf8)))
            let score = AIVoiceListenBack.score(text: row["text"] as! String, heard: words, seconds: row["seconds"] as! Double)
            if abs(score.errorRate - (row["error_rate"] as! Double)) > 0.001 || score.longestMiss != row["longest_miss"] as! Int
                || abs(score.unexplainedSeconds - (row["unexplained"] as! Double)) > 0.011 {
                disagreements.append("\(row["id"]!): swift \(score.errorRate) \(score.longestMiss) \(score.unexplainedSeconds)"
                                     + " python \(row["error_rate"]!) \(row["longest_miss"]!) \(row["unexplained"]!)")
            }
            let label = row["label"] as! String
            counts[label, default: (0, 0)].total += 1
            if !score.passed { counts[label, default: (0, 0)].failed += 1 }
        }
        print("listen-back labelled set:", counts.sorted { $0.key < $1.key }.map { "\($0.key) \($0.value.failed)/\($0.value.total) failed" })
        #expect(disagreements.isEmpty, "\(disagreements.count) parts score differently: \(disagreements.prefix(5))")
    }
}

// MARK: - Against a real server

@Suite struct AIVoiceListenBackServerTests {
    /// The request as sent to a real server: a private copy of the AI voice
    /// server (the launcher's own script) with the check loaded, on its own
    /// socket. Skipped unless `LISTEN_BACK_SOCKET_FOLDER` names its socket
    /// folder, `LISTEN_BACK_WAV` a 16-bit mono 24 kHz WAV of a part and
    /// `LISTEN_BACK_TEXT` the part's words; run it with
    /// `--strategy=TestRunner=local` so the test may reach the socket.
    @Test func aRealServerHearsAPart() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let folder = env["LISTEN_BACK_SOCKET_FOLDER"], let wav = env["LISTEN_BACK_WAV"],
              let text = env["LISTEN_BACK_TEXT"] else { return }
        let listener = ServerListening(http: UnixSocketHTTP(folder: URL(fileURLWithPath: folder, isDirectory: true)))
        #expect(await listener.isReady(base: AIVoiceServerRecord.baseURL))
        let pcm = Data(try Data(contentsOf: URL(fileURLWithPath: wav)).dropFirst(44))
        let began = Date()
        let words = try await listener.transcribe(pcm, base: AIVoiceServerRecord.baseURL)
        let took = Date().timeIntervalSince(began)
        let score = AIVoiceListenBack.score(text: text, heard: words, seconds: AIVoiceAudio.seconds(ofPCMBytes: pcm.count))
        print(String(format: "listen-back against the real server: %d words heard in %.2f s; %@", words.count, took,
                     score.failure ?? "passed"))
        #expect(!words.isEmpty)
        #expect(score.passed, "\(score)")
    }
}

extension AIVoiceListenBackServerTests {
    /// Measures the checked stream end to end against a real server (as
    /// above, with the voice model loaded too): each announcement in the
    /// JSON array of strings at `LISTEN_BACK_TEXTS`, spoken in the saved
    /// voice at `LISTEN_BACK_VOICE` (its folder), with nothing played. It
    /// prints when the first audio was ready, what became of each part, and
    /// how late any piece came against a clock that plays the audio as soon
    /// as it may (a gap a listener would hear).
    @Test func aRealServerSpeaksCheckedParts() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let folder = env["LISTEN_BACK_SOCKET_FOLDER"], let textsPath = env["LISTEN_BACK_TEXTS"],
              let voicePath = env["LISTEN_BACK_VOICE"] else { return }
        let http = UnixSocketHTTP(folder: URL(fileURLWithPath: folder, isDirectory: true))
        let base = AIVoiceServerRecord.baseURL
        let voice = URL(fileURLWithPath: voicePath, isDirectory: true)
        let transcript = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: voice.appendingPathComponent("voice.json"))) as? [String: Any])["transcript"] as! String
        let texts = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: textsPath))) as? [String])
        let setup = AIVoiceListenBackSetup(listener: ServerListening(http: http), base: base, renderer: SystemMacVoiceRenderer(),
                                           macVoice: "", wordsPerSecond: 2.58 * AIVoiceSpeed.safety)
        for (n, text) in texts.enumerated() {
            let pieces = AIVoiceTextParts.checkedParts(of: text)
            let parts = try pieces.map { piece in
                let allowance = AIVoiceSpeed.allowance(for: piece, measuredWordsPerSecond: 2.58)
                let body = AIVoiceRequest.clone(piece, referenceAudio: voice.appendingPathComponent("reference.wav"),
                                                referenceText: transcript, maxTokens: allowance.tokens)
                return AIVoiceSpeechPart(request: try AIVoiceRequest.urlRequest(base: base, body: body, timeout: 300),
                                         allowance: allowance.seconds)
            }
            let root = FileManager.default.temporaryDirectory.appendingPathComponent("lb-real-\(UUID().uuidString.prefix(6))")
            let recorder = SpokenClipStore(root: root, log: { _ in }).begin(text: text, voiceID: "real", source: nil)
            let began = Date()
            var first: Double?
            var playedUntil = 0.0  // when what was handed on so far ends, playing as soon as it may
            var worstGap = 0.0
            for try await piece in AIVoiceSpeaker.checked(parts, texts: pieces, setup: setup, streamer: http,
                                                          progress: AudioProgress(), clock: .system, log: { print("    \($0)") },
                                                          recorder: recorder) {
                let now = Date().timeIntervalSince(began)
                if first == nil { first = now; playedUntil = now }
                if now > playedUntil { worstGap = max(worstGap, now - playedUntil); playedUntil = now }
                playedUntil += AIVoiceAudio.seconds(ofPCMBytes: piece.count)
            }
            recorder.finish(.finished)
            let clip = try #require(SpokenClipStore(root: root, log: { _ in }).list().first)
            let outcomes = (clip.listenBack ?? []).map { "\($0.part):\($0.outcome.rawValue)" }.joined(separator: " ")
            print(String(format: "announcement %d: %d parts (first %d chars); first audio after %.2f s; worst gap %.2f s; %@",
                         n + 1, pieces.count, pieces[0].count, first ?? -1, worstGap, outcomes))
        }
    }
}

extension AIVoiceListenBackServerTests {
    /// Measures how the voice reads texts, to choose a sayable form
    /// (`SayableStrings`) or to read back a flagged clip, against a private
    /// copy of the server as above. `LISTEN_BACK_MEASURE` names a JSON array
    /// of `{"text", "runs"}` (the text spoken `runs` times in the saved voice
    /// at `LISTEN_BACK_VOICE`) or `{"text", "wav"}` (a 16-bit mono 24 kHz WAV
    /// heard as it is). One JSON line per run goes to `LISTEN_BACK_OUT`: the
    /// audio's length, whether it reached its allowance, the words heard with
    /// their times, and the score. Nothing is played.
    @Test func aRealServerMeasuresTexts() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let folder = env["LISTEN_BACK_SOCKET_FOLDER"], let itemsPath = env["LISTEN_BACK_MEASURE"],
              let outPath = env["LISTEN_BACK_OUT"] else { return }
        let http = UnixSocketHTTP(folder: URL(fileURLWithPath: folder, isDirectory: true))
        let base = AIVoiceServerRecord.baseURL
        let listener = ServerListening(http: http)
        let items = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: itemsPath))) as? [[String: Any]])
        var lines: [String] = []
        for item in items {
            let text = try #require(item["text"] as? String)
            var takes: [(pcm: Data, allowance: Double?)] = []
            if let wav = item["wav"] as? String {
                takes = [(Data(try Data(contentsOf: URL(fileURLWithPath: wav)).dropFirst(44)), nil)]
            } else {
                let voice = URL(fileURLWithPath: try #require(env["LISTEN_BACK_VOICE"]), isDirectory: true)
                let transcript = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: voice.appendingPathComponent("voice.json"))) as? [String: Any])["transcript"] as! String
                let allowance = AIVoiceSpeed.allowance(for: text, measuredWordsPerSecond: 2.58)
                for _ in 0..<(item["runs"] as? Int ?? 3) {
                    let body = AIVoiceRequest.clone(text, referenceAudio: voice.appendingPathComponent("reference.wav"),
                                                    referenceText: transcript, maxTokens: allowance.tokens)
                    var pcm = Data()
                    for try await chunk in http.stream(try AIVoiceRequest.urlRequest(base: base, body: body, timeout: 300)) {
                        pcm.append(chunk)
                    }
                    takes.append((pcm, allowance.seconds))
                }
            }
            for (run, take) in takes.enumerated() {
                let seconds = AIVoiceAudio.seconds(ofPCMBytes: take.pcm.count)
                let words = try await listener.transcribe(take.pcm, base: base)
                let score = AIVoiceListenBack.score(text: text, heard: words, seconds: seconds)
                let line: [String: Any] = [
                    "text": text, "run": run + 1, "seconds": seconds,
                    "reached_allowance": take.allowance.map { seconds >= $0 - 0.5 } ?? false,
                    "heard": score.heard, "words": words.map { [$0.text, $0.start, $0.end] as [Any] },
                    "error_rate": score.errorRate, "longest_miss": score.longestMiss,
                    "unexplained_seconds": score.unexplainedSeconds, "failure": score.failure ?? "",
                ]
                lines.append(String(decoding: try JSONSerialization.data(withJSONObject: line, options: [.sortedKeys]), as: UTF8.self))
                print(String(format: "%@ run %d: %.1f s, %@: %@", String(text.prefix(60)), run + 1, seconds,
                             score.failure ?? "passed", score.heard))
            }
        }
        try lines.joined(separator: "\n").write(toFile: outPath, atomically: true, encoding: .utf8)
    }
}

// MARK: - Playing checked parts

/// What happened, in order.
private final class Log: @unchecked Sendable {
    private let lock = NSLock()
    private var _all: [String] = []
    var all: [String] { lock.withLock { _all } }
    func add(_ event: String) { lock.withLock { _all.append(event) } }
}

/// A fake server: answers request `n` with `seconds(n)` seconds of audio
/// (4 unless told otherwise, so each part's deadline leaves seconds to spare
/// on a busy machine), every byte `n`, so what played can be traced to the
/// request it came from.
private final class MarkedServer: AIVoiceStreaming, @unchecked Sendable {
    private let lock = NSLock()
    private var _inputs: [String] = []
    let log: Log
    let seconds: @Sendable (Int) -> Double
    /// How long each 0.2 s piece of request `n` takes to come (0: at once).
    let pieceDelay: @Sendable (Int) -> TimeInterval
    init(log: Log, seconds: @escaping @Sendable (Int) -> Double = { _ in 4 },
         pieceDelay: @escaping @Sendable (Int) -> TimeInterval = { _ in 0 }, hold: Set<Int> = []) {
        self.log = log
        self.seconds = seconds
        self.pieceDelay = pieceDelay
        _held = hold
    }
    private var _closedEarly: Set<Int> = []
    /// Requests that send their first piece and then wait for `release`.
    private var _held: Set<Int>
    private var _sentFirst: Set<Int> = []
    func release(_ number: Int) { lock.withLock { _ = _held.remove(number) } }
    fileprivate func isHeld(_ number: Int) -> Bool { lock.withLock { _held.contains(number) } }
    /// Requests whose first piece has been sent.
    var sentFirst: Set<Int> { lock.withLock { _sentFirst } }
    fileprivate func markSentFirst(_ number: Int) { lock.withLock { _ = _sentFirst.insert(number) } }
    var inputs: [String] { lock.withLock { _inputs } }
    func input(_ number: Int) -> String { lock.withLock { _inputs[number - 1] } }
    /// Requests whose audio was hung up on before it all came.
    var closedEarly: Set<Int> { lock.withLock { _closedEarly } }
    fileprivate func closeEarly(_ number: Int) { lock.withLock { _ = _closedEarly.insert(number) } }

    func stream(_ request: URLRequest) -> AIVoiceAudioStream {
        let body = (try? JSONSerialization.jsonObject(with: request.httpBody ?? Data())) as? [String: Any] ?? [:]
        let number: Int = lock.withLock {
            _inputs.append(body["input"] as? String ?? "")
            return _inputs.count
        }
        log.add("request \(number)")
        let bytes = Int(seconds(number) * Double(AIVoiceAudio.sampleRate)) * AIVoiceAudio.bytesPerSample
        let audio = Data(repeating: UInt8(number), count: bytes)
        let delay = pieceDelay(number)
        guard delay > 0 || isHeld(number) else {
            return AIVoiceAudioStream(AsyncThrowingStream { c in
                var at = 0
                while at < audio.count {
                    c.yield(audio.subdata(in: at..<min(audio.count, at + 9_600)))
                    at += 9_600
                }
                c.finish()
            })
        }
        let done = StillOpen()
        return AIVoiceAudioStream.make { c in
            let open = StillOpen()
            c.onTermination = { [self] _ in
                open.lower()
                if done.raised { closeEarly(number) }
            }
            Thread { [self] in
                var at = 0
                while at < audio.count, open.raised {
                    if delay > 0 { usleep(useconds_t(delay * 1_000_000)) }
                    c.yield(audio.subdata(in: at..<min(audio.count, at + 9_600)))
                    at += 9_600
                    if at == 9_600 {
                        markSentFirst(number)
                        while open.raised, isHeld(number) { usleep(1_000) }
                    }
                }
                done.lower()
                c.finish()
            }.start()
        }
    }
}

private final class StillOpen: @unchecked Sendable {
    private let lock = NSLock()
    private var up = true
    var raised: Bool { lock.withLock { up } }
    func lower() { lock.withLock { up = false } }
}

/// Hears request `n`'s audio (its bytes are `n`) as that request's words,
/// spaced to fill the audio, or as junk for the requests in `junk`; throws
/// for the requests in `broken`.
private final class FakeListener: AIVoiceListening, @unchecked Sendable {
    let server: MarkedServer
    let ready: Bool
    let junk: Set<Int>
    let broken: Set<Int>
    let delay: TimeInterval
    /// Requests heard right for this share of their words, spread over the
    /// first half of the audio, then as babble to the end.
    let rightUntil: [Int: Double]
    private let lock = NSLock()
    private var _heard: [Int] = []
    init(server: MarkedServer, ready: Bool = true, junk: Set<Int> = [], broken: Set<Int> = [], delay: TimeInterval = 0,
         rightUntil: [Int: Double] = [:]) {
        self.server = server
        self.ready = ready
        self.junk = junk
        self.broken = broken
        self.delay = delay
        self.rightUntil = rightUntil
    }
    var heard: [Int] { lock.withLock { _heard } }

    func isReady(base: URL) async -> Bool { ready }

    func transcribe(_ pcm: Data, base: URL) async throws -> [AIVoiceListenBack.HeardWord] {
        let number = Int(pcm.first ?? 0)
        lock.withLock { _heard.append(number) }
        if delay > 0 { try await Task.sleep(for: .seconds(delay)) }
        server.log.add("checked \(number)")
        if broken.contains(number) { throw AIVoiceError.server("the listen-back check answered HTTP 500") }
        let seconds = AIVoiceAudio.seconds(ofPCMBytes: pcm.count)
        if let share = rightUntil[number] {
            let all = server.input(number).split(separator: " ").map(String.init)
            let right = Array(all.prefix(Int((Double(all.count) * share).rounded())))
            let step = seconds / 2 / Double(max(1, right.count))
            let babble = ["glurbitr", "lore", "plash", "bloat", "glare", "glare", "rhythm", "plash"]
            let babbleStep = seconds / 2 / Double(babble.count)
            return right.enumerated().map { i, word in
                AIVoiceListenBack.HeardWord(word, start: Double(i) * step, end: Double(i) * step + step * 0.8)
            } + babble.enumerated().map { i, word in
                AIVoiceListenBack.HeardWord(word, start: seconds / 2 + Double(i) * babbleStep,
                                            end: seconds / 2 + Double(i) * babbleStep + babbleStep * 0.8)
            }
        }
        let words = junk.contains(number)
            ? ["vagolid", "vagolid", "mick", "mick", "look"]
            : server.input(number).split(separator: " ").map(String.init)
        let step = seconds / Double(max(1, words.count))
        return words.enumerated().map { i, word in
            AIVoiceListenBack.HeardWord(word, start: Double(i) * step, end: Double(i) * step + step * 0.8)
        }
    }
}

/// The Mac voice: `seconds` of 0xEE bytes, starting after `delay` (never,
/// for `.infinity`) and made at `pace` wall seconds a second of audio (0: at
/// once), or a failure at once.
private final class FakeRenderer: MacVoiceRendering, @unchecked Sendable {
    private let lock = NSLock()
    private var _said: [(String, String)] = []
    private var _cancelled = false
    let fails: Bool
    let delay: TimeInterval
    let seconds: Double
    let pace: Double
    /// After its first piece, it makes no more until this says so.
    let resumeWhen: (@Sendable () -> Bool)?
    /// Fails after this many pieces.
    let failsAfter: Int?
    init(fails: Bool = false, delay: TimeInterval = 0, seconds: Double = 4, pace: Double = 0,
         resumeWhen: (@Sendable () -> Bool)? = nil, failsAfter: Int? = nil) {
        self.failsAfter = failsAfter
        self.fails = fails
        self.delay = delay
        self.seconds = seconds
        self.pace = pace
        self.resumeWhen = resumeWhen
    }
    var said: [(text: String, voice: String)] { lock.withLock { _said.map { (text: $0.0, voice: $0.1) } } }
    /// Whether a rendering was given up on before it finished.
    var cancelled: Bool { lock.withLock { _cancelled } }
    func stream(_ text: String, voiceID: String) -> AIVoiceAudioStream {
        lock.withLock { _said.append((text, voiceID)) }
        let audio = Data(repeating: 0xEE, count: Int(seconds * Double(oneSecond)))
        let (fails, delay, pace, resumeWhen, failsAfter) = (self.fails, self.delay, self.pace, self.resumeWhen, self.failsAfter)
        return AIVoiceAudioStream.make { c in
            let open = StillOpen()
            let making = StillOpen()
            c.onTermination = { [self] _ in
                open.lower()
                if making.raised { lock.withLock { _cancelled = true } }
            }
            Thread {
                if fails {
                    making.lower()
                    c.finish(throwing: MacVoiceError.noAudio)
                    return
                }
                let start = Date()
                while open.raised, Date().timeIntervalSince(start) < delay { usleep(10_000) }
                let piece = oneSecond / 5
                var at = 0
                while at < audio.count, open.raised {
                    if pace > 0 { usleep(useconds_t(pace * 0.2 * 1_000_000)) }
                    c.yield(audio.subdata(in: at..<min(audio.count, at + piece)))
                    at += piece
                    if at == piece, let resumeWhen {
                        while open.raised, !resumeWhen() { usleep(10_000) }
                    }
                    if let failsAfter, at >= failsAfter * piece {
                        making.lower()
                        c.finish(throwing: MacVoiceError.noAudio)
                        return
                    }
                }
                making.lower()
                c.finish()
            }.start()
        }
    }
}

private let oneSecond = AIVoiceAudio.sampleRate * AIVoiceAudio.bytesPerSample

/// Takes the audio at once and keeps it, in order.
private final class KeepingPlayer: PCMStreamPlaying, @unchecked Sendable {
    private let lock = NSLock()
    private var _audio = Data()
    private var _worstGap = 0.0
    private var _firstAt: Date?
    private var playedUntil: Date?
    let log: Log
    let fails: Bool
    init(log: Log, fails: Bool = false) {
        self.log = log
        self.fails = fails
    }
    /// The longest a listener would have heard nothing, the audio played as
    /// soon as it was handed over (a piece that came late starts then).
    var worstGap: Double { lock.withLock { _worstGap } }
    var audio: Data { lock.withLock { _audio } }
    /// When the first audio was handed over.
    var firstAt: Date? { lock.withLock { _firstAt } }
    private var _macHeard = false
    /// Whether any of the Mac voice (0xEE) has been handed over.
    var macHeard: Bool { lock.withLock { _macHeard } }
    /// Which request (or 0xEE, the Mac voice) each second of what played came from.
    var sources: [UInt8] {
        let audio = self.audio
        var out: [UInt8] = []
        for byte in audio where out.last != byte { out.append(byte) }
        return out
    }
    func enqueue(_ pcm: Data) throws {
        if fails { throw AIVoiceError.noAudio }
        let now = Date()
        lock.withLock {
            let until = playedUntil ?? now
            if now > until { _worstGap = max(_worstGap, now.timeIntervalSince(until)) }
            if _firstAt == nil { _firstAt = now }
            if pcm.first == 0xEE { _macHeard = true }
            playedUntil = max(until, now).addingTimeInterval(AIVoiceAudio.seconds(ofPCMBytes: pcm.count))
            _audio.append(pcm)
        }
    }
    func finish() async throws { log.add("heard") }
    func stop() {}
}

private struct ServerWithModel: AIVoiceHTTP {
    func send(_ request: URLRequest) async throws -> (Data, Int) {
        (try JSONSerialization.data(withJSONObject: ["object": "list", "data": [["id": AIVoiceModel.stock.id]]]), 200)
    }
}

private final class NeverLaunches: AIVoiceLaunching, @unchecked Sendable {
    func launchSupervisor(arguments: [String]) throws {}
}

/// Five sentences: as checked parts, a short first part and more after it.
private let fiveSentences = [
    "Merged pull request 6050 for Vitruvian Remote.",
    "The package now ships as version 0.1.77, the build whose digest plutil checked this morning.",
    "All 17 of 17 post-merge checks passed on main, and the release workflow published the signed bundle.",
    "Worktree hygiene removed three stale branches that had already landed, and kept the two still open.",
    "Nothing needs your attention right now; the overnight sweep will report anything that turns red.",
].joined(separator: " ")

/// The speaker's clock in these tests: its time stands still unless a test
/// moves it, so no deadline passes because a busy Mac ran slowly. The
/// stream's short polls (`PartFeed.poll`) still pass in real time; a longer
/// wait (a part's deadline, the speaker's backstops) ends only once the
/// test has moved the clock past it. A test about a deadline passing waits
/// for the step it is about (a request started, a check asked for), then
/// moves the clock.
private final class TestClock: @unchecked Sendable {
    private let lock = NSLock()
    private var offset: TimeInterval = 0
    private let base = Date()
    var now: Date { lock.withLock { base.addingTimeInterval(offset) } }
    func advance(_ seconds: TimeInterval) { lock.withLock { offset += seconds } }
    var clock: AIVoiceClock {
        AIVoiceClock(now: { self.now }, sleep: { seconds in
            if seconds <= 0.1 {
                try await Task.sleep(for: .seconds(max(0, seconds)))
                return
            }
            let until = self.now.addingTimeInterval(seconds)
            while self.now < until { try await Task.sleep(for: .milliseconds(5)) }
        })
    }
}

@Suite struct AIVoiceCheckedPlaybackTests {
    fileprivate struct Rig {
        let root: URL
        let held: LiveLock
        let log = Log()
        let clips: SpokenClipStore
        let player: KeepingPlayer
        let server: MarkedServer
        let listener: FakeListener
        let renderer: FakeRenderer
        let speaker: AIVoiceSpeaker
        let time = TestClock()

        init(ready: Bool = true, junk: Set<Int> = [], broken: Set<Int> = [], rightUntil: [Int: Double] = [:],
             renderFails: Bool = false, renderDelay: TimeInterval = 0, renderSeconds: Double = 4, renderPace: Double = 0,
             renderWaitsToBeHeard: Bool = false, renderFailsAfter: Int? = nil,
             macVoice: MacVoiceRendering? = nil, playerFails: Bool = false,
             seconds: @escaping @Sendable (Int) -> Double = { _ in 4 },
             pieceDelay: @escaping @Sendable (Int) -> TimeInterval = { _ in 0 }, hold: Set<Int> = [],
             listenDelay: TimeInterval = 0, firstPartWait: TimeInterval = AIVoiceListenBack.firstPartWait,
             realClock: Bool = false) throws {
            root = FileManager.default.temporaryDirectory.appendingPathComponent("listen-\(UUID().uuidString.prefix(8))", isDirectory: true)
            let layout = AIVoiceLayout(root: root.appendingPathComponent("rt"))
            try FileManager.default.createDirectory(at: layout.root, withIntermediateDirectories: true)
            held = try LiveLock.hold(at: layout.supervisorLock)
            try AIVoiceRuntime.encoder.encode(AIVoiceServerRecord(supervisorPID: getpid(), pythonPID: getpid(), started: Date()))
                .write(to: layout.serverFile)
            let runtime = AIVoiceRuntime(layout: layout, supported: true, http: ServerWithModel(),
                                         launcher: NeverLaunches(), home: root, environment: [:])
            clips = SpokenClipStore(root: root.appendingPathComponent("spoken-clips"), log: { _ in })
            let player = KeepingPlayer(log: log, fails: playerFails)
            self.player = player
            server = MarkedServer(log: log, seconds: seconds, pieceDelay: pieceDelay, hold: hold)
            listener = FakeListener(server: server, ready: ready, junk: junk, broken: broken, delay: listenDelay,
                                    rightUntil: rightUntil)
            var heard: (@Sendable () -> Bool)?
            if renderWaitsToBeHeard {
                heard = { player.macHeard }
            }
            renderer = FakeRenderer(fails: renderFails, delay: renderDelay, seconds: renderSeconds, pace: renderPace,
                                    resumeWhen: heard, failsAfter: renderFailsAfter)
            speaker = AIVoiceSpeaker(
                runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
                streamer: server, makePlayer: { player }, clock: realClock ? .system : time.clock,
                pacing: .fixedPrebuffer, log: { _ in }, clips: clips,
                listener: listener, renderer: macVoice ?? renderer, firstPartWait: firstPartWait)
        }

        /// Speaks `text`; a speech still going after two real minutes (a
        /// wait nothing will end) fails the test instead of hanging it.
        func speak(_ text: String = fiveSentences) async throws {
            let speaker = self.speaker
            try await withThrowingTaskGroup(of: Void.self) { group in
                group.addTask {
                    try await SpokenClipContext.$keep.withValue(true) {
                        try await AIVoiceFallbackContext.$macVoice.withValue("com.apple.voice.premium.en-US.Ava") {
                            try await speaker.speak(text, voiceID: "aiden") { _ in }
                        }
                    }
                }
                group.addTask {
                    try await Task.sleep(for: .seconds(120))
                    throw StillSpeaking()
                }
                defer { group.cancelAll() }
                try await group.next()
            }
        }

        /// Speaks in the background, for a test that moves the clock meanwhile.
        func speakInBackground(_ text: String = fiveSentences) -> Task<Void, Error> {
            let rig = self
            return Task { try await rig.speak(text) }
        }

        var clip: SpokenClipRecord? { clips.list().first }
    }

    private struct StillSpeaking: Error {}

    @Test func checkedPartsStartShortAndEveryPartIsCheckedBeforeItPlays() async throws {
        let rig = try Rig()
        defer { rig.held.release() }
        try await rig.speak()
        let parts = AIVoiceTextParts.checkedParts(of: fiveSentences)
        #expect(parts.count >= 3)
        #expect(parts[0] == "Merged pull request 6050 for Vitruvian Remote.", "the first part is the opening sentence")
        #expect(rig.server.inputs == parts, "one request per part, none made again")
        #expect(rig.listener.heard == Array(1...parts.count), "each part checked once")
        #expect(rig.player.sources == (1...parts.count).map { UInt8($0) }, "every part played, in order")
        // Each part is checked before the next is asked for, and all before
        // any of it is heard: the next part is made while the one before plays.
        #expect(rig.log.all == (1...parts.count).flatMap { ["request \($0)", "checked \($0)"] } + ["heard"], "\(rig.log.all)")
        let clip = try #require(rig.clip)
        #expect(clip.outcome == .finished)
        let checks = try #require(clip.listenBack)
        #expect(checks.map(\.outcome) == Array(repeating: .passed, count: parts.count))
        #expect(checks.map(\.part) == Array(1...parts.count))
        #expect(checks.allSatisfy { $0.attempts.count == 1 && $0.attempts[0].errorRate == 0 && $0.attempts[0].failure == nil })
        #expect(rig.renderer.said.isEmpty)
    }

    @Test func aPartThatFailsIsMadeAgainAndTheSecondTakePlays() async throws {
        let rig = try Rig(junk: [2])
        defer { rig.held.release() }
        try await rig.speak()
        let parts = AIVoiceTextParts.checkedParts(of: fiveSentences)
        #expect(rig.server.inputs == [parts[0], parts[1], parts[1]] + parts.dropFirst(2), "part 2 asked for twice")
        #expect(!rig.player.sources.contains(2), "the failed take never played")
        #expect(rig.player.sources == [1] + (3...parts.count + 1).map { UInt8($0) })
        let checks = try #require(rig.clip?.listenBack)
        #expect(checks[1].outcome == .retried)
        #expect(checks[1].attempts.count == 2)
        #expect(checks[1].attempts[0].failure != nil)
        #expect(checks[1].attempts[0].heard == "vagolid vagolid mick mick look")
        #expect(checks[1].attempts[1].failure == nil)
        #expect(rig.clip?.outcome == .finished)
    }

    @Test func aPartThatFailsTwiceIsSaidInTheMacVoice() async throws {
        let rig = try Rig(junk: [2, 3])
        defer { rig.held.release() }
        try await rig.speak()
        let parts = AIVoiceTextParts.checkedParts(of: fiveSentences)
        #expect(rig.server.inputs == [parts[0], parts[1], parts[1]] + parts.dropFirst(2))
        #expect(rig.renderer.said.map(\.text) == [parts[1]])
        #expect(rig.renderer.said.map(\.voice) == ["com.apple.voice.premium.en-US.Ava"], "the person's Mac voice")
        #expect(rig.player.sources == [1, 0xEE] + (4...parts.count + 1).map { UInt8($0) },
                "the Mac voice in part 2's place; the rest in the AI voice")
        let checks = try #require(rig.clip?.listenBack)
        #expect(checks[1].outcome == .macVoice)
        #expect(checks[1].attempts.count == 2)
        #expect(checks[1].attempts.allSatisfy { $0.failure != nil })
        #expect(rig.clip?.receivedSeconds == Double(parts.count) * 4, "what played, the Mac voice's included")
    }

    /// Found in flagged clip 1679 (2026-12-15): the Mac voice was given up
    /// on after 10 s because it was waited for whole, and it makes a part
    /// only about twice as fast as it is spoken. A Mac voice still being
    /// made when the time left runs out plays as it is made, all of it:
    /// here it makes the rest of its 12 s only once its first piece has
    /// been handed on, so waiting for it whole would never end.
    @Test func aMacVoiceSlowerThanTheTimeLeftPlaysAsItIsMade() async throws {
        let rig = try Rig(junk: [2, 3], renderSeconds: 12, renderWaitsToBeHeard: true)
        defer { rig.held.release() }
        try await rig.speak()
        let parts = AIVoiceTextParts.checkedParts(of: fiveSentences)
        #expect(rig.player.sources == [1, 0xEE] + (4...parts.count + 1).map { UInt8($0) })
        #expect(rig.player.audio.filter { $0 == 0xEE }.count == 12 * oneSecond, "all of the Mac voice played")
        #expect(!rig.renderer.cancelled)
        let checks = try #require(rig.clip?.listenBack)
        #expect(checks[1].outcome == .macVoice)
        #expect(checks[1].macVoiceError == nil)
    }

    /// The same with the system's own Mac voice, rendering to memory
    /// (nothing is played): the part it says plays as it is made, in full.
    /// Each part is 20 s, so a busy Mac has long enough to start it. It
    /// renders a whole part, which on the CI runner slowed every other test
    /// enough to fail ones with tight waits, so it runs only when
    /// `MAC_VOICE_LIVE=1` (`--test_env=MAC_VOICE_LIVE=1`);
    /// `theSystemMacVoiceFinishesASentence` always runs.
    @Test(.enabled(if: ProcessInfo.processInfo.environment["MAC_VOICE_LIVE"] == "1"
                       && !AVSpeechSynthesisVoice.speechVoices().isEmpty, "set MAC_VOICE_LIVE=1, with a Mac voice installed"))
    func theSystemMacVoiceSaysAFailedPart() async throws {
        let rig = try Rig(junk: [2, 3], macVoice: SystemMacVoiceRenderer(), seconds: { _ in 20 }, realClock: true)
        defer { rig.held.release() }
        try await rig.speak()
        let parts = AIVoiceTextParts.checkedParts(of: fiveSentences)
        let checks = try #require(rig.clip?.listenBack)
        #expect(checks[1].outcome == .macVoice, "\(checks[1].macVoiceError ?? "")")
        // What played between part 1 and part 4 is the Mac voice: about 2.5
        // words a second.
        // (Each AI part plays as long as its record says: no more than its
        // allowance.)
        let others = checks.filter { $0.outcome == .passed }.compactMap { $0.attempts.last?.seconds }.reduce(0, +)
        let mac = AIVoiceAudio.seconds(ofPCMBytes: rig.player.audio.count) - others
        let words = Double(parts[1].split(separator: " ").count)
        #expect(mac > words / 5 && mac < words, "\(mac) s of the Mac voice for \(words) words")
    }

    /// Found in review: a retake not made in time to be checked played as
    /// it arrived, unchecked, after the first take had been judged babble.
    /// Here part 2's retake (request 3) has started but is not done when
    /// its deadline passes: it is hung up on, never played, and the Mac
    /// voice says the part.
    @Test func aRetakeNotMadeInTimeIsNeverPlayedUnchecked() async throws {
        let rig = try Rig(junk: [2], hold: [3])
        defer { rig.held.release() }
        let spoken = rig.speakInBackground()
        await until { rig.server.sentFirst.contains(3) }
        rig.time.advance(10)
        try await spoken.value
        let parts = AIVoiceTextParts.checkedParts(of: fiveSentences)
        #expect(rig.player.sources == [1, 0xEE] + (4...parts.count + 1).map { UInt8($0) })
        let checks = try #require(rig.clip?.listenBack)
        #expect(checks[1].outcome == .macVoice)
        #expect(checks[1].attempts.last?.error == "not made in time to check")
        await until { rig.server.closedEarly.contains(3) }
    }

    /// Found in review: a part left out plays nothing, so the time the audio
    /// before it ran out, the next part's deadline, had already passed, and
    /// the next part played unchecked. After a part left out the next has
    /// the first part's wait again, and is checked.
    @Test func thePartAfterOneLeftOutIsStillChecked() async throws {
        let rig = try Rig(junk: [2, 3], renderDelay: .infinity)
        defer { rig.held.release() }
        let spoken = rig.speakInBackground()
        await until { !rig.renderer.said.isEmpty }
        rig.time.advance(10)
        try await spoken.value
        let checks = try #require(rig.clip?.listenBack)
        #expect(checks[1].outcome == .skipped)
        #expect(checks[2].outcome == .passed, "\(checks[2].outcome) \(checks[2].attempts)")
        #expect(rig.listener.heard.contains(4))
    }

    /// Found in review: the Mac voice was waited for whole until the part's
    /// deadline even when nothing played before it. For the first part
    /// that was seconds of silence. It plays as soon as it has audio: here
    /// the Mac voice makes the rest only once its first piece is played,
    /// and the clock stands still, so a wait for the deadline would never end.
    @Test func theMacVoicePlaysAsSoonAsItHasAudio() async throws {
        let rig = try Rig(junk: [1, 2], renderWaitsToBeHeard: true)
        defer { rig.held.release() }
        try await rig.speak()
        #expect(rig.player.audio.filter { $0 == 0xEE }.count == 4 * oneSecond, "all of the Mac voice played")
        #expect(rig.player.sources.first == 0xEE)
        #expect(rig.clip?.listenBack?.first?.outcome == .macVoice)
    }

    /// Found in review: once the Mac voice plays as it arrives, a failure
    /// part way through it threw out of the whole announcement. It ends
    /// that part, with what it said, and the rest goes on.
    @Test func aMacVoiceThatFailsPartWayEndsOnlyItsPart() async throws {
        let rig = try Rig(junk: [2, 3], renderFailsAfter: 3)
        defer { rig.held.release() }
        try await rig.speak()
        let parts = AIVoiceTextParts.checkedParts(of: fiveSentences)
        #expect(rig.player.sources == [1, 0xEE] + (4...parts.count + 1).map { UInt8($0) })
        #expect(rig.player.audio.filter { $0 == 0xEE }.count == 3 * oneSecond / 5)
        #expect(rig.clip?.outcome == .finished)
        // The record says the part was cut short, and why (found in re-review).
        let checks = try #require(rig.clip?.listenBack)
        #expect(checks.count == parts.count, "one record per part")
        #expect(checks[1].outcome == .macVoice)
        #expect(checks[1].macVoiceError == "stopped part way: The Mac voice made no audio.")
    }

    /// A Mac voice that never starts is given up on at the part's deadline,
    /// and the record says why, as the Mac voice's failure (it said "The AI
    /// voice did not finish in time." before).
    @Test func aMacVoiceThatNeverStartsIsGivenUpOnAndSaysWhy() async throws {
        let rig = try Rig(junk: [2, 3], renderDelay: .infinity, seconds: { _ in 6 })
        defer { rig.held.release() }
        let spoken = rig.speakInBackground()
        await until { !rig.renderer.said.isEmpty }
        rig.time.advance(10)
        try await spoken.value
        await until { rig.renderer.cancelled }
        #expect(!rig.player.sources.contains(0xEE))
        let checks = try #require(rig.clip?.listenBack)
        #expect(checks[1].outcome == .skipped)
        let why = try #require(checks[1].macVoiceError)
        #expect(why.hasPrefix("The Mac voice made no audio within"), "\(why)")
        #expect(!why.contains("AI voice"))
    }

    /// When the Mac voice cannot say it either, the take that said more of
    /// the part right plays, but only up to where its words stopped
    /// matching: never the babble after. Take 1 is right for 60% of its
    /// words, take 2 for 80%; take 2 plays, cut just after its last right
    /// word.
    @Test func whenTheMacVoiceFailsATakePlaysOnlyUpToTheBabble() async throws {
        let rig = try Rig(rightUntil: [2: 0.6, 3: 0.8], renderFails: true)
        defer { rig.held.release() }
        try await rig.speak()
        let parts = AIVoiceTextParts.checkedParts(of: fiveSentences)
        let checks = try #require(rig.clip?.listenBack)
        #expect(checks[1].attempts.count == 2 && checks[1].attempts.allSatisfy { $0.failure != nil }, "both takes failed")
        #expect(checks[1].outcome == .cutAttempt)
        #expect(checks[1].playedAttempt == 2)
        #expect(checks[1].macVoiceError == "The Mac voice made no audio.")
        // Take 2's last right word ends just before 2 s of its 4, where its
        // babble starts.
        let words = parts[1].split(separator: " ").count
        let right = Int((Double(words) * 0.8).rounded())
        let step = 2.0 / Double(right)
        let lastEnd = Double(right - 1) * step + step * 0.8
        let cut = try #require(checks[1].cutAtSeconds)
        // Just after it, but never into the babble, which starts at 2 s.
        #expect(abs(cut - min(lastEnd + AIVoiceSpeaker.cutPad, 2)) < 0.01, "cut at \(cut)")
        let played = rig.player.audio.count - 4 * oneSecond * (parts.count - 1)
        #expect(abs(AIVoiceAudio.seconds(ofPCMBytes: played) - cut) < 0.01, "played \(played) bytes of part 2")
        // Take 2 (request 3) played, all but its faded last 30 ms unchanged;
        // take 1 (request 2) did not.
        let fade = Int(AIVoiceSpeaker.cutFade * Double(AIVoiceAudio.sampleRate)) * AIVoiceAudio.bytesPerSample
        #expect(rig.player.audio[(4 * oneSecond)..<(4 * oneSecond + played - fade)].allSatisfy { $0 == 3 })
    }

    /// Found in flagged clip 1679 (2026-12-15): part 3 failed twice, the
    /// Mac voice could not say it, and 47 s of the take the check had just
    /// judged babble played. A take judged babble all through never plays.
    @Test func aTakeThatIsBabbleAllThroughNeverPlays() async throws {
        let rig = try Rig(junk: [2, 3], renderFails: true)
        defer { rig.held.release() }
        try await rig.speak()
        #expect(!rig.player.sources.contains(2) && !rig.player.sources.contains(3), "\(rig.player.sources)")
        let checks = try #require(rig.clip?.listenBack)
        #expect(checks[1].outcome.rawValue == "skipped")
    }

    /// A player that fails hangs up on the part being read: the server
    /// stops making audio nobody will hear.
    @Test func aFailingPlayerHangsUpOnTheServer() async throws {
        let rig = try Rig(playerFails: true, hold: [1])
        defer { rig.held.release() }
        let spoken = rig.speakInBackground()
        await until { rig.server.sentFirst.contains(1) }
        rig.time.advance(AIVoiceListenBack.firstPartWait + 1)
        await #expect(throws: (any Error).self) { try await spoken.value }
        await until { rig.server.closedEarly.contains(1) }
        #expect(rig.server.closedEarly.contains(1), "request 1 was still being made")
        #expect(rig.server.inputs.count == 1, "no part after it was asked for")
    }

    @Test func whenTheCheckCannotRunThePartPlaysUnchecked() async throws {
        let rig = try Rig(broken: [2])
        defer { rig.held.release() }
        try await rig.speak()
        let parts = AIVoiceTextParts.checkedParts(of: fiveSentences)
        #expect(rig.server.inputs == parts, "nothing made again for a check that could not run")
        #expect(rig.player.sources == (1...parts.count).map { UInt8($0) })
        let checks = try #require(rig.clip?.listenBack)
        #expect(checks[1].outcome == .unchecked)
        #expect(checks[1].attempts.first?.error?.contains("HTTP 500") == true)
        #expect(checks[1].attempts.first?.errorRate == nil)
    }

    /// A first part not made within the first part's wait (here it has
    /// started but is held when the wait runs out) is not waited for: it
    /// plays as it arrives, unchecked, as it would have without the check,
    /// and the parts after it, made while it plays, are still checked.
    @Test func aFirstPartNotMadeInTimePlaysAsItArrives() async throws {
        let rig = try Rig(seconds: { $0 == 1 ? 3 : 4 }, hold: [1])
        defer { rig.held.release() }
        let spoken = rig.speakInBackground()
        await until { rig.server.sentFirst.contains(1) }
        rig.time.advance(AIVoiceListenBack.firstPartWait + 1)
        // Once it plays as it arrives, the rest of it comes.
        await until { rig.player.firstAt != nil }
        rig.server.release(1)
        try await spoken.value
        let parts = AIVoiceTextParts.checkedParts(of: fiveSentences)
        #expect(rig.server.inputs == parts, "nothing made again")
        #expect(!rig.listener.heard.contains(1), "the first part was not checked")
        #expect(rig.listener.heard == Array(2...parts.count), "the rest were")
        #expect(rig.player.sources == (1...parts.count).map { UInt8($0) })
        #expect(rig.player.audio.count == (3 + 4 * (parts.count - 1)) * oneSecond, "all of the first part played")
        let checks = try #require(rig.clip?.listenBack)
        #expect(checks[0].outcome == .notInTime)
        #expect(checks[0].attempts.first?.error == "not made in time to check")
        #expect(checks.dropFirst().allSatisfy { $0.outcome == .passed })
    }

    /// A check slower than the part's deadline is not waited for either:
    /// the part plays as made, unchecked. Here the check never answers, and
    /// the first part's wait runs out once it has been asked for.
    @Test func aCheckThatIsNotInTimeLetsThePartPlay() async throws {
        let rig = try Rig(listenDelay: 600)
        defer { rig.held.release() }
        let spoken = rig.speakInBackground("Done. All green.")
        await until { rig.listener.heard.contains(1) }
        rig.time.advance(AIVoiceListenBack.firstPartWait + 1)
        try await spoken.value
        let checks = try #require(rig.clip?.listenBack)
        #expect(checks.first?.outcome == .notInTime)
        #expect(checks.first?.attempts.first?.error == "not checked in time")
        #expect(rig.player.sources.first == 1, "the first part played as made")
    }

    /// Without the check loaded, an announcement plays exactly as before:
    /// the usual parts, streamed, no check, no clip record of one.
    @Test func withoutTheCheckNothingChanges() async throws {
        let rig = try Rig(ready: false)
        defer { rig.held.release() }
        try await rig.speak()
        #expect(rig.server.inputs == AIVoiceTextParts.parts(of: fiveSentences))
        #expect(rig.listener.heard.isEmpty)
        #expect(rig.clip?.listenBack == nil)
        #expect(rig.clip?.outcome == .finished)
    }

    /// A take that ran on past its allowance and failed is not what played:
    /// the clip is not marked as having run on.
    @Test func aRunOnTakeThatWasReplacedDoesNotMarkTheClip() async throws {
        let rig = try Rig(junk: [2], seconds: { $0 == 2 ? 400 : 4 })
        defer { rig.held.release() }
        try await rig.speak()
        let checks = try #require(rig.clip?.listenBack)
        #expect(checks[1].attempts[0].ranOn)
        #expect(checks[1].outcome == .retried)
        #expect(rig.clip?.outcome == .finished)
    }

    /// The same, when the take that ran on is the one that played (here the
    /// check cannot run on it): the clip says so.
    @Test func aRunOnTakeThatPlayedMarksTheClip() async throws {
        let rig = try Rig(broken: [2], seconds: { $0 == 2 ? 400 : 4 })
        defer { rig.held.release() }
        try await rig.speak()
        #expect(rig.clip?.outcome == .ranOn)
    }

    @Test func theRecordSavesUnderSnakeCaseKeys() throws {
        let part = SpokenClipRecord.ListenBackPart(
            part: 2, text: "Hi.", attempts: [.init(seconds: 1, ranOn: false, errorRate: 0.5, longestMiss: 6,
                                                    unexplainedSeconds: 0, heard: "x", failure: "f", checkSeconds: 0.2, error: nil)],
            outcome: .cutAttempt, macVoiceError: "The Mac voice made no audio.", playedAttempt: 2, cutAtSeconds: 25.91)
        let json = String(decoding: try JSONEncoder().encode(part), as: UTF8.self)
        for key in ["\"outcome\":\"cut_attempt\"", "\"error_rate\":0.5", "\"longest_miss\":6", "\"unexplained_seconds\":0",
                    "\"check_seconds\":0.2", "\"ran_on\":false", "\"mac_voice_error\":\"The Mac voice made no audio.\"",
                    "\"played_attempt\":2", "\"cut_at_seconds\":25.91"] {
            #expect(json.contains(key), "\(key) in \(json)")
        }
        #expect(try JSONDecoder().decode(SpokenClipRecord.ListenBackPart.self, from: Data(json.utf8)) == part)
        // A clip saved by Speaker 1.55 still reads.
        let old = #"{"part":3,"text":"Hi.","attempts":[],"outcome":"closest_attempt"}"#
        #expect(try JSONDecoder().decode(SpokenClipRecord.ListenBackPart.self, from: Data(old.utf8)).outcome == .closestAttempt)
    }
}

// MARK: - Shorter parts first

@Suite struct AIVoiceCheckedTextPartsTests {
    @Test func theFirstPartIsShortTheSecondMediumAndNothingIsLost() {
        let parts = AIVoiceTextParts.checkedParts(of: longAnnouncement)
        #expect(parts.joined(separator: " ") == longAnnouncement)
        // Its first sentence is just over the first part's size: it is the
        // first part alone, whole.
        #expect(parts[0] == "Merged pull request 6050 for Vitruvian Remote, which adds the Hub WebView module, a cast notification and a LAN fallback.")
        let short = AIVoiceTextParts.checkedParts(of: fiveSentences)
        #expect(short[0].count <= AIVoiceTextParts.firstCheckedCharacters)
        #expect(short[1].count <= AIVoiceTextParts.secondCheckedCharacters)
        #expect(parts[1].count <= AIVoiceTextParts.secondCheckedCharacters)
        #expect(parts.dropFirst(2).allSatisfy { $0.count <= AIVoiceTextParts.maximumCharacters })
        #expect(parts.count > AIVoiceTextParts.parts(of: longAnnouncement).count)
    }

    @Test func aLongFirstSentenceStaysWholeAndOneSentenceIsSentAsBefore() {
        let long = String(repeating: "word ", count: 40).trimmingCharacters(in: .whitespaces) + "."
        #expect(long.count > AIVoiceTextParts.firstCheckedCharacters)
        let parts = AIVoiceTextParts.checkedParts(of: long + " Then a short one. And another.")
        #expect(parts.first == long, "never started mid-sentence")
        #expect(AIVoiceTextParts.checkedParts(of: "Done.") == ["Done."])
        #expect(AIVoiceTextParts.checkedParts(of: "  Hello there.\n") == ["  Hello there.\n"])
    }
}

// MARK: - The Mac voice, rendered

/// A stand-in synthesizer: hands over `buffers` on a thread of its own, as
/// the system's come on the main run loop, then ends as `end` says, and
/// records whether it was asked to start or stop.
private final class StandInSynthesizer: @unchecked Sendable {
    enum End {
        /// An empty last buffer, as `write` did before macOS 27.
        case emptyBuffer
        /// Only "finished", as the delegate says it on macOS 27.
        case finished
        /// "Finished", then one more buffer straight after.
        case finishedThenBuffer
        /// "Finished", then buffers every 0.5 s for 3 s: longer than the
        /// grace after "finished" (2 s in its test), never near it between
        /// two, with room for a busy CI Mac.
        case finishedThenTrickle
        /// Nothing more.
        case nothing
    }

    private let lock = NSLock()
    private var _started = false
    private var _stopped = false
    let buffers: [AVAudioPCMBuffer]
    let holdBeforeEnd: Bool
    let end: End
    init(buffers: [AVAudioPCMBuffer], holdBeforeEnd: Bool = false, end: End = .emptyBuffer) {
        self.buffers = buffers
        self.holdBeforeEnd = holdBeforeEnd
        self.end = end
    }
    var started: Bool { lock.withLock { _started } }
    var stopped: Bool { lock.withLock { _stopped } }

    func job(quietLimit: TimeInterval = RenderJob.quietLimit, finishGrace: TimeInterval = RenderJob.finishGrace) -> RenderJob {
        RenderJob(synthesize: { [self] _, _, onBuffer, onFinish in
            lock.withLock { _started = true }
            Thread {
                for buffer in self.buffers { onBuffer(buffer) }
                if self.holdBeforeEnd { while !self.stopped { usleep(1_000) } }
                // More after a stop is dropped; the end comes regardless.
                for buffer in self.buffers { onBuffer(buffer) }
                switch self.end {
                case .emptyBuffer: onBuffer(AVAudioPCMBuffer(pcmFormat: self.buffers[0].format, frameCapacity: 1)!)
                case .finished: onFinish()
                case .finishedThenBuffer:
                    onFinish()
                    onBuffer(floatBuffer([0.9]))
                case .finishedThenTrickle:
                    onFinish()
                    for _ in 0..<6 {
                        usleep(500_000)
                        onBuffer(floatBuffer([0.9]))
                    }
                case .nothing: break
                }
            }.start()
        }, stop: { [self] in lock.withLock { _stopped = true } }, quietLimit: quietLimit, finishGrace: finishGrace,
           finishCap: 30)
    }
}

private func floatBuffer(_ values: [Float], rate: Double = 22_050) -> AVAudioPCMBuffer {
    let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: rate, channels: 1, interleaved: false)!
    let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(values.count))!
    buffer.frameLength = AVAudioFrameCount(values.count)
    for (i, v) in values.enumerated() { buffer.floatChannelData![0][i] = v }
    return buffer
}

private func int16Buffer(_ values: [Int16], rate: Double = 16_000) -> AVAudioPCMBuffer {
    let format = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: rate, channels: 1, interleaved: false)!
    let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(values.count))!
    buffer.frameLength = AVAudioFrameCount(values.count)
    for (i, v) in values.enumerated() { buffer.int16ChannelData![0][i] = v }
    return buffer
}

@Suite struct RenderJobTests {
    @Test func theBuffersAreCollectedUntilTheEmptyLastOne() async throws {
        let synth = StandInSynthesizer(buffers: [floatBuffer([0.1, 0.2]), floatBuffer([0.3])])
        let (samples, rate) = try await synth.job().run(text: "Hi.", voiceID: nil)
        // The stand-in hands its buffers over twice; the second time is the
        // same sound again, all of it before the empty last buffer.
        #expect(samples == [0.1, 0.2, 0.3, 0.1, 0.2, 0.3])
        #expect(rate == 22_050)
    }

    /// Found 2026-12-15 on macOS 27.3: `write` no longer ends with an empty
    /// buffer; only the delegate's "finished" says it is done.
    @Test func theRenderingEndsWhenTheSynthesizerSaysItHasFinished() async throws {
        let synth = StandInSynthesizer(buffers: [floatBuffer([0.1, 0.2])], end: .finished)
        let (samples, _) = try await synth.job().run(text: "Hi.", voiceID: nil)
        #expect(samples == [0.1, 0.2, 0.1, 0.2])
    }

    /// Found in review: nothing promises the last buffers come before
    /// "finished". One that comes just after it is kept.
    @Test func aBufferJustAfterFinishedIsKept() async throws {
        let synth = StandInSynthesizer(buffers: [floatBuffer([0.1])], end: .finishedThenBuffer)
        let (samples, _) = try await synth.job().run(text: "Hi.", voiceID: nil)
        #expect(samples == [0.1, 0.1, 0.9])
        // Found in re-review: a fixed grace after "finished" still dropped
        // the buffers that came later. It waits until they stop.
        let trickle = StandInSynthesizer(buffers: [floatBuffer([0.1])], end: .finishedThenTrickle)
        let (all, _) = try await trickle.job(finishGrace: 2).run(text: "Hi.", voiceID: nil)
        #expect(all == [0.1, 0.1, 0.9, 0.9, 0.9, 0.9, 0.9, 0.9])
    }

    /// Found in review: the synthesizer kept the rendering's callbacks
    /// ("finished" through its delegate), which held the rendering, which
    /// held the synthesizer, so every Mac-voice part leaked both. A stand-in
    /// that keeps the callbacks as the system's does, for as long as the
    /// rendering keeps it: the rendering is still freed when it ends.
    @Test func aRenderingIsFreedWhenItEnds() async throws {
        final class Kept: @unchecked Sendable {
            var callbacks: [Any] = []
        }
        weak var weakJob: RenderJob?
        do {
            let kept = Kept()
            let job = RenderJob(synthesize: { _, _, onBuffer, onFinish in
                kept.callbacks = [onBuffer, onFinish]
                Thread {
                    onBuffer(floatBuffer([0.1]))
                    onFinish()
                }.start()
            }, stop: { _ = kept })
            weakJob = job
            _ = try await job.run(text: "Hi.", voiceID: nil)
        }
        await until({ weakJob == nil }, within: .seconds(10))
        #expect(weakJob == nil)
    }

    /// The same with the system's synthesizer (`RenderJob.system()`), opt-in
    /// like the other heavy real-voice test (`MAC_VOICE_LIVE=1`).
    @Test(.enabled(if: ProcessInfo.processInfo.environment["MAC_VOICE_LIVE"] == "1"
                       && !AVSpeechSynthesisVoice.speechVoices().isEmpty, "set MAC_VOICE_LIVE=1, with a Mac voice installed"))
    func aSystemRenderingIsFreedWhenItEnds() async throws {
        weak var weakJob: RenderJob?
        do {
            let job = RenderJob.system()
            weakJob = job
            _ = try await job.run(text: "Hi.", voiceID: nil)
        }
        await until({ weakJob == nil }, within: .seconds(30))
        #expect(weakJob == nil)
    }

    /// A synthesizer that never says it is done ends after going quiet,
    /// with what it made; one that made nothing fails, as the Mac voice's.
    @Test func aSynthesizerThatGoesQuietEndsTheRendering() async throws {
        let synth = StandInSynthesizer(buffers: [floatBuffer([0.5])], end: .nothing)
        let (samples, _) = try await synth.job(quietLimit: 2).run(text: "Hi.", voiceID: nil)
        #expect(samples == [0.5, 0.5])
        #expect(synth.stopped, "the synthesizer was told to stop")
        let silent = RenderJob(synthesize: { _, _, _, _ in }, stop: {}, quietLimit: 0.3, firstAudioLimit: 0.3)
        await #expect(throws: MacVoiceError.noAudio) { _ = try await silent.run(text: "Hi.", voiceID: nil) }
    }

    /// The Mac voice is handed on as it is made, not when it is done.
    @Test func theMacVoiceIsHandedOnAsItIsMade() async throws {
        let synth = StandInSynthesizer(buffers: [floatBuffer((0..<22_050).map { Float($0 % 100) / 200 })],
                                       holdBeforeEnd: true, end: .finished)
        let stream = SystemMacVoiceRenderer.stream(synth.job(), text: "Hi.", voiceID: nil)
        var iterator = stream.makeAsyncIterator()
        let first = try #require(try await iterator.next(), "audio came before the synthesizer finished")
        #expect(!synth.stopped)
        #expect(first.count > AIVoiceAudio.sampleRate, "most of the first second, at the AI voice's rate")
        stream.cancel()
        await until { synth.stopped }
        #expect(synth.stopped, "cancelling the stream stops the synthesizer")
    }

    @Test func sixteenBitBuffersAreReadToo() async throws {
        let synth = StandInSynthesizer(buffers: [int16Buffer([16_384, -16_384])])
        let (samples, rate) = try await synth.job().run(text: "Hi.", voiceID: nil)
        #expect(samples.prefix(2) == [0.5, -0.5])
        #expect(rate == 16_000)
    }

    @Test func aCancelBeforeItStartsSynthesizesNothing() async throws {
        let synth = StandInSynthesizer(buffers: [floatBuffer([0.1])])
        let job = synth.job()
        let task = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return try await job.run(text: "Hi.", voiceID: nil)
        }
        await #expect(throws: CancellationError.self) { _ = try await task.value }
        #expect(!synth.started)
    }

    @Test func aCancelWhileItSpeaksStopsItAndResumesOnce() async throws {
        let synth = StandInSynthesizer(buffers: [floatBuffer([0.1])], holdBeforeEnd: true)
        let job = synth.job()
        let task = Task { try await job.run(text: "Hi.", voiceID: nil) }
        await until { synth.started }
        task.cancel()
        await #expect(throws: CancellationError.self) { _ = try await task.value }
        await until { synth.stopped }
        #expect(synth.stopped, "the synthesizer was told to stop")
        // The buffers and the end that come after the stop resume nothing again.
        try await Task.sleep(for: .milliseconds(50))
    }
}

@Suite struct MacVoiceRenderingTests {
    /// Converted a buffer at a time, as the synthesizer hands them over,
    /// it comes to the same length as converted whole.
    @Test func samplesConvertedPieceByPieceComeToTheSameAudio() throws {
        let rate = 22_050.0
        let samples = (0..<Int(rate) * 2).map { Float(sin(Double($0) * 2 * .pi * 440 / rate)) * 0.5 }
        let whole = try SystemMacVoiceRenderer.pcm16(samples, rate: rate)
        let resampler = PCM16Resampler()
        var pieces = Data()
        for start in stride(from: 0, to: samples.count, by: 512) {
            pieces += try resampler.convert(Array(samples[start..<min(samples.count, start + 512)]), rate: rate)
        }
        pieces += try resampler.flush()
        #expect(abs(pieces.count - whole.count) <= 4 * AIVoiceAudio.bytesPerSample, "\(pieces.count) vs \(whole.count)")
        #expect(abs(whole.count / AIVoiceAudio.bytesPerSample - 2 * AIVoiceAudio.sampleRate) < 600)
    }

    @Test func samplesAreConvertedToTheVoicesFormat() throws {
        let rate = 22_050.0
        let samples = (0..<Int(rate)).map { Float(sin(Double($0) * 2 * .pi * 440 / rate)) * 0.5 }
        let pcm = try SystemMacVoiceRenderer.pcm16(samples, rate: rate)
        let frames = pcm.count / AIVoiceAudio.bytesPerSample
        #expect(abs(frames - AIVoiceAudio.sampleRate) < 600, "one second at 24 kHz: \(frames)")
        let peak = pcm.withUnsafeBytes { raw in
            (0..<frames).map { abs(Int(Int16(littleEndian: raw.loadUnaligned(fromByteOffset: $0 * 2, as: Int16.self)))) }.max() ?? 0
        }
        #expect(peak > 14_000 && peak < 18_000, "half scale, kept: \(peak)")
    }
}

// MARK: - The system's Mac voice

@Suite struct SystemMacVoiceTests {
    /// Found 2026-12-15 on macOS 27.3: `AVSpeechSynthesizer.write` never
    /// hands over the empty last buffer the rendering waited for, so every
    /// rendering ran until it was given up on, and the Mac voice could not
    /// say a single failed part (6 of 6 on James's Mac). The real
    /// synthesizer, rendering to memory: nothing is played.
    @Test(.enabled(if: !AVSpeechSynthesisVoice.speechVoices().isEmpty, "needs an installed Mac voice"))
    func theSystemMacVoiceFinishesASentence() async throws {
        let renderer = SystemMacVoiceRenderer()
        let pcm = try await withThrowingTaskGroup(of: Data?.self) { group in
            group.addTask {
                var pcm = Data()
                for try await piece in renderer.stream("Hello there, this is a short test.", voiceID: "") { pcm += piece }
                return pcm
            }
            group.addTask {
                // Generous: a Mac under heavy load (other builds) was seen
                // taking 27 s for this sentence.
                try await Task.sleep(for: .seconds(120))
                return nil
            }
            defer { group.cancelAll() }
            return try await group.next()!
        }
        let audio = try #require(pcm, "the Mac voice did not finish a short sentence in 120 s")
        #expect(AIVoiceAudio.seconds(ofPCMBytes: audio.count) > 1)
    }
}
