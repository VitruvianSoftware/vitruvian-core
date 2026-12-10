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

/// One row of the Style picker: how a coding agent's reply is worded and,
/// for a style that rewords, which model rewords it ("Written for listening
/// — Gemini").
///
/// It is a way of drawing two settings, not a setting of its own: the file
/// still holds `announcement_style` and `style_model`, read and written as
/// before, so versions before and after this picker read each other's
/// settings, and the phone and the Mac helper keep both keys.
///
/// The rows are every rewording style once per `StyleModel`, model by model:
/// a new model case adds its group of rows (and says whether it needs the
/// Gemini key) with no change to the pickers. It still needs a backend in
/// `AnnouncementStylist` to do the rewording.
public struct StyleChoice: Hashable, Sendable, CustomStringConvertible {
    public let style: AnnouncementStyle
    /// The model that rewords; nil for As written, which uses none.
    public let model: StyleModel?

    /// As written never has a model; a rewording style always has one
    /// (Apple's when none is given, as an unset `style_model` reads).
    public init(style: AnnouncementStyle, model: StyleModel?) {
        self.style = style
        self.model = style == .verbatim ? nil : (model ?? .apple)
    }

    /// The row the settings hold: an unset model reads as Apple's, and As
    /// written ignores whatever model is saved.
    public init(config: SpeakerConfig) {
        self.init(style: config.effectiveAnnouncementStyle, model: config.effectiveStyleModel)
    }

    /// Separates the style from the model in `value`. A well-formed name
    /// character, so the value is also a valid row id in the extension.
    static let separator: Character = "."

    /// "verbatim", or the style and the model: "listening.gemini".
    public var value: String {
        guard let model else { return style.rawValue }
        return "\(style.rawValue)\(Self.separator)\(model.rawValue)"
    }

    /// The row a `value` names; nil for anything that is not exactly one.
    public init?(value: String) {
        let parts = value.split(separator: Self.separator, omittingEmptySubsequences: false)
        switch parts.count {
        case 1:
            guard parts[0] == AnnouncementStyle.verbatim.rawValue else { return nil }
            self.init(style: .verbatim, model: nil)
        case 2:
            guard let style = AnnouncementStyle(rawValue: String(parts[0])), style != .verbatim,
                  let model = StyleModel(rawValue: String(parts[1])) else { return nil }
            self.init(style: style, model: model)
        default:
            return nil
        }
    }

    /// "As written", "Written for listening — on this Mac", "Custom — Gemini…".
    /// Custom keeps its "…" at the end: it asks for an instruction next.
    public var label: String {
        guard let model else { return style.label }
        let name = style.label.hasSuffix("…") ? String(style.label.dropLast()) : style.label
        let more = style.label.hasSuffix("…") ? "…" : ""
        return "\(name) — \(model.pickerName)\(more)"
    }

    public var description: String { value }

    /// Whether this row rewords with a model that needs the Gemini API key.
    public var needsGeminiKey: Bool { model?.needsGeminiKey ?? false }

    /// As written, then one group per model holding every rewording style.
    public static var groups: [[StyleChoice]] {
        let rewording = AnnouncementStyle.allCases.filter { $0 != .verbatim }
        return [[StyleChoice(style: .verbatim, model: nil)]]
            + StyleModel.allCases.map { model in rewording.map { StyleChoice(style: $0, model: model) } }
    }

    /// Every row, in the order the picker lists them.
    public static var all: [StyleChoice] { groups.flatMap { $0 } }

    /// The rows for a picker that cannot take a Gemini key (the menu bar):
    /// a row whose model needs the key only once one is saved. `current`
    /// always stays, so the picker shows what is set.
    public static func offered(hasGeminiKey: Bool, current: StyleChoice) -> [StyleChoice] {
        all.filter { hasGeminiKey || !$0.needsGeminiKey || $0 == current }
    }

    /// `offered`, kept in its groups, for a picker that draws separators.
    public static func offeredGroups(hasGeminiKey: Bool, current: StyleChoice) -> [[StyleChoice]] {
        groups.map { $0.filter { hasGeminiKey || !$0.needsGeminiKey || $0 == current } }.filter { !$0.isEmpty }
    }
}
