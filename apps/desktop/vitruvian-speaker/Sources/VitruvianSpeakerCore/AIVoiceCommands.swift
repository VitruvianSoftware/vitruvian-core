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

// The AI voice's command-line flags: making a custom voice from a
// description (`--ai-voice-design`) or a recording (`--ai-voice-clone`),
// listing and removing saved voices, preparing the voice ahead of time, and
// the hidden `--ai-voice-serve` that `AIVoiceRuntime` starts.

public enum AIVoiceCommand: Equatable, Sendable {
    case design(name: String, description: String)
    case clone(name: String, file: String, transcript: String)
    case list
    case remove(String)
    case prepare
    case serve(AIVoiceSupervisor.Options)
    /// `--sounded-wrong`: flags the last AI-voice announcement's clip.
    case soundedWrong

    public static let designFlag = "--ai-voice-design"
    public static let cloneFlag = "--ai-voice-clone"
    public static let listFlag = "--ai-voice-list"
    public static let removeFlag = "--ai-voice-remove"
    public static let prepareFlag = "--ai-voice-prepare"
    public static let soundedWrongFlag = "--sounded-wrong"

    /// A neutral sentence of about eight seconds read by a designed voice:
    /// the reference clip and its exact transcript.
    public static let referenceSentence =
        "Good evening. The weather today was calm and clear, and tonight we have a few short stories from around the world, told slowly and simply."

    /// The flag's command when `arguments` starts with an AI voice flag;
    /// nil when it does not.
    public static func parse(_ arguments: [String]) -> Result<AIVoiceCommand, UsageError>? {
        guard let flag = arguments.first else { return nil }
        let rest = Array(arguments.dropFirst())
        switch flag {
        case designFlag:
            guard rest.count == 2, !rest[0].isBlank, !rest[1].isBlank else {
                return .failure(UsageError("\(designFlag) takes a name and a description: \(designFlag) \"<name>\" \"<description>\""))
            }
            return .success(.design(name: rest[0], description: rest[1]))
        case cloneFlag:
            guard rest.count == 3, !rest[0].isBlank, !rest[1].isBlank, !rest[2].isBlank else {
                return .failure(UsageError("\(cloneFlag) takes a name, an audio file and its exact transcript: \(cloneFlag) \"<name>\" <file> \"<transcript>\""))
            }
            return .success(.clone(name: rest[0], file: rest[1], transcript: rest[2]))
        case listFlag:
            guard rest.isEmpty else { return .failure(UsageError("\(listFlag) takes no arguments")) }
            return .success(.list)
        case removeFlag:
            guard rest.count == 1, AIVoiceStore.isValidID(rest[0]) else {
                return .failure(UsageError("\(removeFlag) takes a saved voice's id, as \(listFlag) shows it"))
            }
            return .success(.remove(rest[0]))
        case prepareFlag:
            guard rest.isEmpty else { return .failure(UsageError("\(prepareFlag) takes no arguments")) }
            return .success(.prepare)
        case soundedWrongFlag:
            guard rest.isEmpty else { return .failure(UsageError("\(soundedWrongFlag) takes no arguments")) }
            return .success(.soundedWrong)
        case AIVoiceRuntime.serveFlag:
            guard let options = AIVoiceSupervisor.Options.parse(rest) else {
                return .failure(UsageError("\(AIVoiceRuntime.serveFlag) is started by Vitruvian Speaker itself"))
            }
            return .success(.serve(options))
        default:
            return nil
        }
    }

    /// The `--help` lines.
    public static let usageLines = """
      --ai-voice-design "<name>" "<description>"
                           make an AI voice from a written description
      --ai-voice-clone "<name>" <audio file> "<exact transcript>"
                           make an AI voice from 3-20 s of someone speaking
                           (only with their consent)
      --ai-voice-list      list the stock and saved AI voices
      --ai-voice-remove <id>
                           remove a saved AI voice
      --ai-voice-prepare   install and load the AI voice now, and wait
      --sounded-wrong      keep the last AI-voice announcement's audio and
                           details for a look (in spoken-clips/flagged)
    """

    /// How long each may run. Design and prepare may install the runtime
    /// and download a model of about 2.3 GB the first time.
    public var timeLimit: TimeInterval? {
        switch self {
        case .design, .prepare: return 60 * 60
        case .clone: return 60
        case .serve: return 7 * 24 * 60 * 60
        case .list, .remove, .soundedWrong: return nil
        }
    }
}

extension String {
    fileprivate var isBlank: Bool { trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
}

// MARK: - What each does

public enum AIVoiceCommands {
    /// The command the clone and design commands print for choosing the new
    /// voice from a script. `--apply` refuses a payload without
    /// `contract_version`, so the hint carries it; a test feeds this very
    /// text to `--apply`.
    public static func applyHint(voiceID: String) -> String {
        "VitruvianSpeaker --apply --json '{\"contract_version\":\(VitruvianSpeakerStateContract.contractVersion),"
            + "\"operations\":[{\"op\":\"set\",\"key\":\"ai_voice\",\"value\":\"\(voiceID)\"}]}'"
    }

    /// `--ai-voice-list`: stock voices, then saved ones.
    public static func list(store: AIVoiceStore) -> CLIOutput {
        var lines = ["Stock voices:"]
        lines += AIVoiceStock.all.map { "  \($0.id.padding(toLength: 22, withPad: " ", startingAt: 0)) \($0.label)" }
        let saved = store.list()
        lines.append(saved.isEmpty ? "Saved voices: none yet (make one with --ai-voice-design or --ai-voice-clone)" : "Saved voices:")
        lines += saved.map { "  \($0.id.padding(toLength: 22, withPad: " ", startingAt: 0)) \($0.pickerLabel)" }
        return CLIOutput(stdout: lines)
    }

    /// `--sounded-wrong`: the newest kept clip, flagged.
    public static func soundedWrong(clips: SpokenClipStore, now: Date = Date()) -> CLIOutput {
        do {
            let result = try clips.flagNewest(now: now)
            let line = SpokenClipStore.message(for: result)
            return result.flagsSomething ? CLIOutput(stdout: [line]) : .failure(line)
        } catch {
            return .failure("could not flag the last announcement: \(error.localizedDescription)")
        }
    }

    /// `--ai-voice-remove <id>`.
    public static func remove(_ id: String, store: AIVoiceStore) -> CLIOutput {
        do {
            guard try store.remove(id) else { return .failure("no saved AI voice \"\(id)\"") }
            return CLIOutput(stdout: ["Removed the AI voice \(id). If it was chosen, the Mac voice speaks until you pick another."])
        } catch {
            return .failure("could not remove \(id): \(error.localizedDescription)")
        }
    }

    /// `--ai-voice-clone`: the clip, converted (a clip over 20 s is refused, not cut), saved with its
    /// transcript. Needs no server.
    public static func clone(name: String, file: String, transcript: String, store: AIVoiceStore,
                             now: Date = Date()) -> CLIOutput {
        do {
            let wav = try AIVoiceClip.referenceWAV(from: URL(fileURLWithPath: (file as NSString).expandingTildeInPath))
            let entry = try store.save(name: name, transcript: transcript, source: .recorded, wav: wav, now: now)
            let seconds = AIVoiceClip.duration(ofWAV: wav) ?? 0
            return CLIOutput(stdout: [
                String(format: "Saved the AI voice \"%@\" as %@ (%.1f s reference clip).", entry.name, entry.id, seconds),
                "Choose it in Settings, or: \(applyHint(voiceID: entry.id))",
            ])
        } catch {
            return .failure(error.localizedDescription)
        }
    }

    /// `--ai-voice-design`: the VoiceDesign model reads the reference
    /// sentence in the described voice; that clip and sentence are saved
    /// as a voice the Base model can then copy.
    public static func design(
        name: String, description: String, runtime: AIVoiceRuntime, store: AIVoiceStore,
        http: AIVoiceHTTP? = nil, progress: @escaping @Sendable (String) -> Void,
        now: @escaping @Sendable () -> Date = { Date() }
    ) async -> CLIOutput {
        guard runtime.supported else { return .failure(AIVoicePlatform.unsupportedNote) }
        let began = now()
        // The claim on the design model is held until the clip is made, so
        // a stock announcement meanwhile cannot have it swapped out.
        let claim = runtime.hold(.design)
        defer { claim.release() }
        do {
            let base = try await runtime.waitUntilReady(model: .design, force: true, holding: claim, progress: progress)
            progress("Designing the voice")
            let designStarted = now()
            let request = try AIVoiceRequest.urlRequest(
                base: base, body: AIVoiceRequest.design(AIVoiceCommand.referenceSentence, description: description), timeout: 300)
            runtime.touch()
            let (data, code) = try await (http ?? UnixSocketHTTP(layout: runtime.layout)).send(request)
            guard code == 200 else {
                throw AIVoiceError.server("HTTP \(code): \(String(decoding: data.prefix(300), as: UTF8.self))")
            }
            let generated = now().timeIntervalSince(designStarted)
            claim.release()
            let wav = try normalized(designedWAV: data)
            let entry = try store.save(name: name, transcript: AIVoiceCommand.referenceSentence, source: .designed,
                                       description: description, wav: wav, now: now())
            // The design model is not needed to speak: the supervisor swaps it
            // for the one that speaks saved voices (one model at a time).
            try? runtime.start(model: .clone)
            return CLIOutput(stdout: [
                String(format: "Saved the AI voice \"%@\" as %@ (%.1f s reference clip; designed in %.1f s, %.1f s in all).",
                       entry.name, entry.id, AIVoiceClip.duration(ofWAV: wav) ?? 0, generated, now().timeIntervalSince(began)),
                "Choose it in Settings, or: \(applyHint(voiceID: entry.id))",
            ])
        } catch {
            return .failure(error.localizedDescription)
        }
    }

    /// `--ai-voice-prepare`: installs and loads the voice `voiceID` needs,
    /// and waits until it is ready. It starts at once, even during the
    /// back-off after a failure.
    public static func prepare(voiceID: String, runtime: AIVoiceRuntime, store: AIVoiceStore,
                               progress: @escaping @Sendable (String) -> Void) async -> CLIOutput {
        guard runtime.supported else { return .failure(AIVoicePlatform.unsupportedNote) }
        let choice = AIVoiceChoice.resolve(voiceID, saved: store.list())
        let model = choice.model ?? .stock
        do {
            _ = try await runtime.waitUntilReady(model: model, force: true, progress: progress)
            return CLIOutput(stdout: ["The AI voice is ready (\(choice.displayName))."])
        } catch {
            return .failure(error.localizedDescription)
        }
    }

    /// The designed clip as a reference clip: 24 kHz mono, at most 20 s,
    /// and refused, in the design's own words, when too short or too long (a design of the fixed, short reference
    /// sentence only runs over when the description asks for very slow speech).
    static func normalized(designedWAV data: Data) throws -> Data {
        guard AIVoiceClip.duration(ofWAV: data) != nil else { throw AIVoiceError.noAudio }
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("ai-voice-\(UUID().uuidString).wav")
        try data.write(to: scratch)
        defer { try? FileManager.default.removeItem(at: scratch) }
        do {
            return try AIVoiceClip.referenceWAV(from: scratch)
        } catch AIVoiceError.clipTooLong(let seconds) {
            // Nobody gave a clip here: it is the design that came out long.
            throw AIVoiceError.designedClipTooLong(seconds)
        } catch AIVoiceError.clipTooShort(let seconds) {
            throw AIVoiceError.designedClipTooShort(seconds)
        }
    }
}
