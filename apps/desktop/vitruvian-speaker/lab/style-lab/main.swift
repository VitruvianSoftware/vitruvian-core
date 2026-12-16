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

// The style lab: how well "Written for listening" keeps real replies' facts,
// and how long each model takes, before anyone hears it. It rewrites replies
// with the shipped instruction, models and fidelity check, times each, and
// writes one JSON line per rewrite. It never speaks and changes no settings.
//
//   bazel run --config=macos-app //apps/desktop/vitruvian-speaker:style-lab -- \
//     --data "<Speaker's data folder>" [--texts <file.jsonl>] [--recent 20] \
//     [--models apple,gemini] [--runs 1] [--length full] [--prompt <file>] [--out <file.jsonl>]
//   bazel run --config=macos-app //apps/desktop/vitruvian-speaker:style-lab -- \
//     --rescore <earlier.jsonl> [--out <file.jsonl>]
//
// The replies are the kept spoken clips' texts (<data>/spoken-clips, the
// flagged ones and the newest `--recent` coding-agent ones), or `--texts`,
// a JSON line per reply: {"id": "...", "text": "..."}. The Gemini key is
// read from <data>/secrets.json, as Speaker reads it, and never printed.
//
// `--rescore` asks no model: it runs today's fidelity check over the rewrites
// an earlier run wrote, so one set of rewrites can be scored by two versions
// of the check. Each line keeps the first run's verdict as "was_passes", also
// when a rescored file is rescored again.

import Foundation
import VitruvianSpeakerCore

struct Options {
    var data: URL?
    var texts: URL?
    var recent = 20
    var models = ["apple", "gemini"]
    var runs = 1
    var length = SpeechLength.full
    var prompt: URL?
    var out: URL?
    var rescore: URL?
}

func usage(_ why: String) -> Never {
    FileHandle.standardError.write(Data("style-lab: \(why)\n".utf8))
    exit(2)
}

func parse(_ args: [String]) -> Options {
    var o = Options()
    var i = 0
    func value() -> String {
        i += 1
        guard i < args.count else { usage("\(args[i - 1]) needs a value") }
        return args[i]
    }
    while i < args.count {
        switch args[i] {
        case "--data": o.data = URL(fileURLWithPath: value())
        case "--texts": o.texts = URL(fileURLWithPath: value())
        case "--recent": o.recent = Int(value()) ?? 20
        case "--models": o.models = value().split(separator: ",").map(String.init)
        case "--runs": o.runs = max(1, Int(value()) ?? 1)
        case "--length": o.length = SpeechLength(rawValue: value()) ?? .full
        case "--prompt": o.prompt = URL(fileURLWithPath: value())
        case "--out": o.out = URL(fileURLWithPath: value())
        case "--rescore": o.rescore = URL(fileURLWithPath: value())
        default: usage("unknown argument \(args[i])")
        }
        i += 1
    }
    return o
}

struct Reply { let id: String; let text: String }

/// "Claude: …" or "Antigravity, Session: …": the label Speaker said first.
func withoutLead(_ text: String) -> String {
    guard let colon = text.range(of: ": "), text.distance(from: text.startIndex, to: colon.lowerBound) <= 80 else { return text }
    let lead = text[..<colon.lowerBound]
    let agents = ["Claude", "Antigravity", "Codex", "OpenCode"]
    guard agents.contains(where: { lead.hasPrefix($0) }) else { return text }
    return String(text[colon.upperBound...])
}

func clipReplies(_ data: URL, recent: Int) -> [Reply] {
    let root = data.appendingPathComponent("spoken-clips")
    func read(_ folder: URL, flagged: Bool) -> [(id: String, source: String, text: String)] {
        let names = ((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []).sorted()
        return names.compactMap { name in
            let file = folder.appendingPathComponent(name).appendingPathComponent("clip.json")
            guard let d = try? Data(contentsOf: file),
                  let j = try? JSONSerialization.jsonObject(with: d) as? [String: Any],
                  let text = j["text"] as? String else { return nil }
            return ((flagged ? "f" : "") + name, (j["source"] as? String) ?? "", text)
        }
    }
    let agentSources: Set<String> = ["Claude Code", "Antigravity", "Codex", "OpenCode"]
    let flagged = read(root.appendingPathComponent("flagged"), flagged: true)
    let newest = read(root, flagged: false).filter { agentSources.contains($0.source) }.suffix(recent)
    return (flagged + newest).map { Reply(id: $0.id, text: withoutLead($0.text)) }
}

func textReplies(_ file: URL) -> [Reply] {
    guard let s = try? String(contentsOf: file, encoding: .utf8) else { usage("cannot read \(file.path)") }
    return s.split(separator: "\n").compactMap { line in
        guard let j = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any],
              let id = j["id"] as? String, let text = j["text"] as? String else { return nil }
        return Reply(id: id, text: text)
    }
}

func voiceParts(_ text: String) -> [[String: Any]] {
    AIVoiceTextParts.parts(of: text).map { ["text": $0, "words": AnnouncementTiming.spokenWords(in: $0)] }
}

func json(_ object: [String: Any]) -> String {
    let d = (try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])) ?? Data()
    return String(decoding: d, as: UTF8.self)
}

/// Today's check over an earlier run's rewrites: no model is asked.
func rescore(_ file: URL, out: URL?) -> Never {
    guard let s = try? String(contentsOf: file, encoding: .utf8) else { usage("cannot read \(file.path)") }
    if let out { FileManager.default.createFile(atPath: out.path, contents: nil) }
    let sink = out.flatMap { try? FileHandle(forWritingTo: $0) }
    var total = 0, was = 0, now = 0
    for (number, line) in s.split(separator: "\n").enumerated() {
        guard var j = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any],
              j["ok"] as? Bool == true, let input = j["input"] as? String, let raw = j["raw"] as? String else { continue }
        // The first run's verdict, kept through any number of rescores.
        guard let before = (j["was_passes"] ?? j["passes"]) as? Bool else {
            usage("line \(number + 1) of \(file.path) has no verdict (\"passes\")")
        }
        let report = ListeningFidelity.check(original: input, rewrite: raw)
        total += 1
        was += before ? 1 : 0
        now += report.passes ? 1 : 0
        j["was_passes"] = before
        j["passes"] = report.passes
        j["dropped"] = report.dropped
        j["invented"] = report.invented
        sink?.write(Data((json(j) + "\n").utf8))
        let id = j["id"] as? String ?? "?", model = j["model"] as? String ?? "?", run = j["run"] as? Int ?? 0
        let verdict = before == report.passes ? (report.passes ? "PASS" : "FAIL") : (report.passes ? "FAIL->PASS" : "PASS->FAIL")
        print("\(id) \(model) run \(run)  \(verdict)  dropped \(report.dropped)  invented \(report.invented)")
    }
    print("\nrewrites \(total)  passed before \(was)  passed now \(now)")
    try? sink?.close()
    exit(0)
}

let options = parse(Array(CommandLine.arguments.dropFirst()))
if let file = options.rescore { rescore(file, out: options.out) }
guard let data = options.data else { usage("--data <Speaker's data folder> is required") }
let replies = options.texts.map(textReplies) ?? clipReplies(data, recent: options.recent)
guard !replies.isEmpty else { usage("no replies to rewrite") }
let key = SecretStore(fileURL: data.appendingPathComponent("secrets.json")).load().geminiApiKey?
    .trimmingCharacters(in: .whitespacesAndNewlines)
var config = SpeakerConfig()
config.announcementStyle = .listening
config.speechLength = options.length
let instructions: String = {
    if let file = options.prompt, let s = try? String(contentsOf: file, encoding: .utf8) { return s }
    return AnnouncementStylist.instructions(for: config) ?? ""
}()
let models: [(String, StyleRewriting)] = options.models.compactMap {
    switch $0 {
    case "apple": return ("apple", AppleStyleRewriter())
    case "omlx": return ("omlx", OMLXStyleRewriter())
    case "gemini": return ("gemini", GeminiStyleRewriter())
    default: usage("unknown model \($0)")
    }
}
if options.models.contains("gemini"), (key ?? "").isEmpty { usage("no Gemini key in \(data.path)/secrets.json") }

FileManager.default.createFile(atPath: options.out?.path ?? "/dev/null", contents: nil)
let sink = options.out.flatMap { try? FileHandle(forWritingTo: $0) }
var rows: [String: [(seconds: Double, ok: Bool, passes: Bool, dropped: Int, invented: Int)]] = [:]

for reply in replies {
    let input = AnnouncementStylist.listeningInput(reply.text, length: options.length)
    let short = AnnouncementStylist.isAlreadyShort(reply.text)
    for (name, model) in models {
        for run in 1...options.runs {
            var record: [String: Any] = ["id": reply.id, "model": name, "run": run, "input": input,
                                         "input_chars": input.count, "short": short]
            let started = Date()
            do {
                let raw = try await model.rewrite(
                    input, instructions: instructions, apiKey: name == "gemini" ? key : nil,
                    maxOutputTokens: AnnouncementStylist.listeningOutputTokens)
                let seconds = Date().timeIntervalSince(started)
                let report = ListeningFidelity.check(original: input, rewrite: raw)
                let spoken = GoogleHomeClient.cleanForSpeech(
                    raw, length: options.length, maxCharacters: AnnouncementStylist.listeningCap(options.length))
                let asWritten = GoogleHomeClient.cleanForSpeech(reply.text, length: options.length)
                record.merge([
                    "ok": true, "seconds": seconds, "raw": raw, "output_chars": raw.count,
                    "spoken": spoken, "as_written": asWritten,
                    // What the AI voice is sent, part by part, with each part's
                    // spoken words (its time allowance is sized from them).
                    "parts_spoken": voiceParts(spoken), "parts_as_written": voiceParts(asWritten),
                    "passes": report.passes, "dropped": report.dropped, "invented": report.invented,
                ]) { $1 }
                rows[name, default: []].append((seconds, true, report.passes, report.dropped.count, report.invented.count))
                print(String(format: "%@ %-6@ run %d  %5.1f s  %@  dropped %@  invented %@", reply.id, name, run, seconds,
                             report.passes ? "PASS" : "FAIL", report.dropped.description, report.invented.description))
            } catch {
                let seconds = Date().timeIntervalSince(started)
                record.merge(["ok": false, "seconds": seconds, "error": "\(error.localizedDescription)"]) { $1 }
                rows[name, default: []].append((seconds, false, false, 0, 0))
                print(String(format: "%@ %-6@ run %d  %5.1f s  ERROR %@", reply.id, name, run, seconds, error.localizedDescription))
            }
            sink?.write(Data((json(record) + "\n").utf8))
        }
    }
}

print("\nmodel   rewrites  answered  passed  dropped  invented  median s  p90 s  max s")
for (name, r) in rows.sorted(by: { $0.key < $1.key }) {
    let times = r.filter(\.ok).map(\.seconds).sorted()
    func at(_ q: Double) -> Double { times.isEmpty ? 0 : times[min(times.count - 1, Int(Double(times.count - 1) * q + 0.5))] }
    print(String(format: "%-6@  %8d  %8d  %6d  %7d  %8d  %8.1f  %5.1f  %5.1f", name, r.count, r.filter(\.ok).count,
                 r.filter(\.passes).count, r.map(\.dropped).reduce(0, +), r.map(\.invented).reduce(0, +),
                 at(0.5), at(0.9), times.last ?? 0))
}
