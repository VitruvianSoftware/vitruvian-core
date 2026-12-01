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

// The AI voice library: saved custom voices in the profile's data folder,
// one folder each, `ai-voices/<id>/reference.wav` and `voice.json`. A voice
// is a short reference clip plus its exact transcript; the Base model
// copies the voice in the clip. Folders appear and disappear whole: a voice
// is written in a hidden folder and renamed into place, and removed by
// renaming it away first, so a reader never sees half a voice.

/// One saved voice, as `voice.json` holds it. The id is the folder's name.
public struct AIVoiceEntry: Codable, Equatable, Sendable, Identifiable {
    /// How the reference clip was made.
    public enum Source: String, Codable, Sendable {
        /// From a written description, by the VoiceDesign model.
        case designed
        /// From a recording or audio file of a person.
        case recorded
    }

    public var id: String
    public var name: String
    /// The exact words spoken in `reference.wav`.
    public var transcript: String
    public var source: Source
    /// The description a designed voice was made from.
    public var description: String?
    public var created: Date
    /// How fast the voice speaks, in words a second: `transcript`'s words
    /// over the length of the `reference.wav` that was saved with it, worked
    /// out when the voice was saved. Voices saved before this have none, and
    /// `AIVoiceSpeed` measures their clip instead.
    public var wordsPerSecond: Double?

    public init(id: String, name: String, transcript: String, source: Source, description: String? = nil,
                created: Date, wordsPerSecond: Double? = nil) {
        self.id = id
        self.name = name
        self.transcript = transcript
        self.source = source
        self.description = description
        self.created = created
        self.wordsPerSecond = wordsPerSecond
    }

    enum CodingKeys: String, CodingKey {
        case name, transcript, source, description, created, wordsPerSecond
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = ""
        name = try c.decode(String.self, forKey: .name)
        transcript = try c.decode(String.self, forKey: .transcript)
        source = try c.decode(Source.self, forKey: .source)
        description = try c.decodeIfPresent(String.self, forKey: .description)
        created = try c.decode(Date.self, forKey: .created)
        wordsPerSecond = try c.decodeIfPresent(Double.self, forKey: .wordsPerSecond)
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(name, forKey: .name)
        try c.encode(transcript, forKey: .transcript)
        try c.encode(source, forKey: .source)
        try c.encodeIfPresent(description, forKey: .description)
        try c.encode(created, forKey: .created)
        try c.encodeIfPresent(wordsPerSecond, forKey: .wordsPerSecond)
    }

    /// "Narrator (designed)", for the voice picker.
    public var pickerLabel: String {
        "\(name) (\(source == .designed ? "designed" : "cloned"))"
    }
}

public struct AIVoiceStore: Sendable {
    public static let referenceFileName = "reference.wav"
    public static let metadataFileName = "voice.json"

    /// `<data>/ai-voices`.
    public let root: URL

    public init(root: URL) {
        self.root = root
    }

    /// A library with no voices in it, for when there is none to read.
    public static let empty = AIVoiceStore(root: URL(fileURLWithPath: "/nonexistent/ai-voices"))

    public init(profile: VitruvianSpeakerProfile) {
        self.init(root: profile.aiVoiceLibraryURL)
    }

    public func folder(_ id: String) -> URL { root.appendingPathComponent(id, isDirectory: true) }
    public func referenceURL(_ id: String) -> URL { folder(id).appendingPathComponent(Self.referenceFileName) }

    /// Every whole voice, oldest first. A folder without both files, or
    /// with a `voice.json` that does not read, is skipped.
    public func list() -> [AIVoiceEntry] {
        let fm = FileManager.default
        guard let names = try? fm.contentsOfDirectory(atPath: root.path) else { return [] }
        return names.filter { !$0.hasPrefix(".") && Self.isValidID($0) }
            .compactMap(entry)
            .sorted { $0.created != $1.created ? $0.created < $1.created : $0.id < $1.id }
    }

    public func entry(_ id: String) -> AIVoiceEntry? {
        guard Self.isValidID(id),
              FileManager.default.fileExists(atPath: referenceURL(id).path),
              let data = try? Data(contentsOf: folder(id).appendingPathComponent(Self.metadataFileName)),
              var entry = try? Self.decoder.decode(AIVoiceEntry.self, from: data) else { return nil }
        entry.id = id
        return entry
    }

    /// Saves a new voice with `wav` as its reference clip and returns it.
    @discardableResult
    public func save(
        name: String, transcript: String, source: AIVoiceEntry.Source, description: String? = nil,
        wav: Data, now: Date = Date(), random: () -> UInt32 = { UInt32.random(in: 0...UInt32.max) }
    ) throws -> AIVoiceEntry {
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let transcript = transcript.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { throw AIVoiceError.emptyName }
        guard !transcript.isEmpty else { throw AIVoiceError.emptyTranscript }
        let fm = FileManager.default
        try fm.createDirectory(at: root, withIntermediateDirectories: true)
        let existing = Set(list().map(\.id))
        let id = Self.makeID(name: name, existing: existing, random: random)
        // The speed of the clip and transcript as they are saved here.
        let speed = AIVoiceSpeed.clipWordsPerSecond(transcript: transcript, clipSeconds: AIVoiceClip.duration(ofWAV: wav))
        let entry = AIVoiceEntry(id: id, name: name, transcript: transcript, source: source,
                                 description: description, created: now, wordsPerSecond: speed)
        let staging = root.appendingPathComponent(".incoming-\(UUID().uuidString)", isDirectory: true)
        try fm.createDirectory(at: staging, withIntermediateDirectories: true)
        do {
            try wav.write(to: staging.appendingPathComponent(Self.referenceFileName))
            try Self.encoder.encode(entry).write(to: staging.appendingPathComponent(Self.metadataFileName))
            // One rename: the voice appears whole or not at all.
            try fm.moveItem(at: staging, to: folder(id))
        } catch {
            try? fm.removeItem(at: staging)
            throw error
        }
        return entry
    }

    /// Removes the voice `id`. False when there was none.
    @discardableResult
    public func remove(_ id: String) throws -> Bool {
        guard Self.isValidID(id) else { return false }
        let fm = FileManager.default
        guard fm.fileExists(atPath: folder(id).path) else { return false }
        let leaving = root.appendingPathComponent(".removing-\(UUID().uuidString)", isDirectory: true)
        try fm.moveItem(at: folder(id), to: leaving)
        try? fm.removeItem(at: leaving)
        return true
    }

    // MARK: Pure rules (tested)

    /// A folder-safe id from `name`: lower-case letters, digits and dashes,
    /// then a short random suffix so two voices with one name never clash.
    /// Never a stock voice's id.
    public static func makeID(name: String, existing: Set<String>, random: () -> UInt32) -> String {
        let folded = name.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: nil).lowercased()
        var slug = ""
        for ch in folded.unicodeScalars {
            if CharacterSet.alphanumerics.contains(ch) && ch.isASCII {
                slug.unicodeScalars.append(ch)
            } else if !slug.isEmpty, !slug.hasSuffix("-") {
                slug += "-"
            }
        }
        while slug.hasSuffix("-") { slug.removeLast() }
        if slug.isEmpty { slug = "voice" }
        slug = String(slug.prefix(40))
        while true {
            let id = "\(slug)-\(String(format: "%04x", random() & 0xFFFF))"
            if !existing.contains(id), AIVoiceStock.named(id) == nil { return id }
        }
    }

    /// Ids are what `makeID` makes: no slashes, dots or spaces, so an id
    /// from the settings file or the command line never leaves `root`.
    public static func isValidID(_ id: String) -> Bool {
        guard (1...64).contains(id.count), let first = id.unicodeScalars.first,
              CharacterSet.lowercaseLetters.contains(first) || CharacterSet.decimalDigits.contains(first) else { return false }
        return id.unicodeScalars.allSatisfy {
            $0.isASCII && (CharacterSet.lowercaseLetters.contains($0) || CharacterSet.decimalDigits.contains($0) || $0 == "-")
        }
    }

    static let encoder: JSONEncoder = {
        let e = JSONEncoder()
        e.outputFormatting = [.prettyPrinted, .sortedKeys]
        e.dateEncodingStrategy = .iso8601
        return e
    }()

    static let decoder: JSONDecoder = {
        let d = JSONDecoder()
        d.dateDecodingStrategy = .iso8601
        return d
    }()
}
