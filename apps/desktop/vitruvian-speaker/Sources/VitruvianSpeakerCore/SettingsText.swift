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

/// Edits a JSON settings file as text, so what a person wrote stays as they
/// wrote it. Installing or removing our hook changes a few members; the rest
/// of the file keeps its key order, indentation, slashes and spacing. (Reading
/// the file and writing it back whole sorted every key and escaped every
/// `/`.)
///
/// `patch` works out what differs between the object the file held and the
/// object it should hold, and makes just those changes in the text. It checks
/// its own result and returns nil when it cannot be sure of it, and the caller
/// then writes the whole object instead.
enum SettingsText {
    // MARK: Reading the text

    private struct Member {
        var key: String
        var keyStart: Int
        var value: Node
    }

    private indirect enum Node {
        case object(start: Int, end: Int, members: [Member])
        case array(start: Int, end: Int, items: [Node])
        case scalar(start: Int, end: Int)

        var start: Int {
            switch self {
            case .object(let start, _, _), .array(let start, _, _), .scalar(let start, _): return start
            }
        }

        var end: Int {
            switch self {
            case .object(_, let end, _), .array(_, let end, _), .scalar(_, let end): return end
            }
        }
    }

    private static func isSpace(_ byte: UInt8) -> Bool { byte == 0x20 || byte == 0x09 || byte == 0x0A || byte == 0x0D }

    private static func skipSpace(_ b: [UInt8], _ i: inout Int) {
        while i < b.count, isSpace(b[i]) { i += 1 }
    }

    /// The whole document: one value, then only whitespace.
    private static func parse(_ b: [UInt8]) -> Node? {
        var i = 0
        skipSpace(b, &i)
        guard let node = parseValue(b, &i, depth: 0) else { return nil }
        skipSpace(b, &i)
        return i == b.count ? node : nil
    }

    private static func parseValue(_ b: [UInt8], _ i: inout Int, depth: Int) -> Node? {
        guard i < b.count, depth < 128 else { return nil }
        let start = i
        switch b[i] {
        case UInt8(ascii: "{"):
            i += 1
            var members: [Member] = []
            skipSpace(b, &i)
            if i < b.count, b[i] == UInt8(ascii: "}") { i += 1; return .object(start: start, end: i, members: []) }
            while true {
                skipSpace(b, &i)
                guard i < b.count, b[i] == UInt8(ascii: "\""), let keyEnd = stringEnd(b, i),
                      let key = decodeString(Array(b[i..<keyEnd])) else { return nil }
                let keyStart = i
                i = keyEnd
                skipSpace(b, &i)
                guard i < b.count, b[i] == UInt8(ascii: ":") else { return nil }
                i += 1
                skipSpace(b, &i)
                guard let value = parseValue(b, &i, depth: depth + 1) else { return nil }
                members.append(Member(key: key, keyStart: keyStart, value: value))
                skipSpace(b, &i)
                guard i < b.count else { return nil }
                if b[i] == UInt8(ascii: ",") { i += 1; continue }
                if b[i] == UInt8(ascii: "}") { i += 1; return .object(start: start, end: i, members: members) }
                return nil
            }
        case UInt8(ascii: "["):
            i += 1
            var items: [Node] = []
            skipSpace(b, &i)
            if i < b.count, b[i] == UInt8(ascii: "]") { i += 1; return .array(start: start, end: i, items: []) }
            while true {
                skipSpace(b, &i)
                guard let item = parseValue(b, &i, depth: depth + 1) else { return nil }
                items.append(item)
                skipSpace(b, &i)
                guard i < b.count else { return nil }
                if b[i] == UInt8(ascii: ",") { i += 1; continue }
                if b[i] == UInt8(ascii: "]") { i += 1; return .array(start: start, end: i, items: items) }
                return nil
            }
        case UInt8(ascii: "\""):
            guard let end = stringEnd(b, i) else { return nil }
            i = end
            return .scalar(start: start, end: end)
        default:
            while i < b.count, !isSpace(b[i]), b[i] != UInt8(ascii: ","), b[i] != UInt8(ascii: "]"), b[i] != UInt8(ascii: "}") {
                i += 1
            }
            return i > start ? .scalar(start: start, end: i) : nil
        }
    }

    /// The offset just past the string that starts at `i`.
    private static func stringEnd(_ b: [UInt8], _ i: Int) -> Int? {
        var j = i + 1
        while j < b.count {
            if b[j] == UInt8(ascii: "\\") { j += 2; continue }
            if b[j] == UInt8(ascii: "\"") { return j + 1 }
            j += 1
        }
        return nil
    }

    private static func decodeString(_ bytes: [UInt8]) -> String? {
        (try? JSONSerialization.jsonObject(with: Data(bytes), options: .fragmentsAllowed)) as? String
    }

    // MARK: Writing values

    private static func scalarText(_ value: Any) -> String {
        let options: JSONSerialization.WritingOptions = [.fragmentsAllowed, .withoutEscapingSlashes]
        guard let data = try? JSONSerialization.data(withJSONObject: value, options: options),
              let text = String(data: data, encoding: .utf8) else { return "null" }
        return text
    }

    /// `value` as JSON text, laid out the way `JSONSerialization` lays out
    /// pretty text but with this file's own indentation and no escaped
    /// slashes. `indent` is the indentation of the line it starts on.
    static func render(_ value: Any, indent: String, unit: String) -> String {
        let inner = indent + unit
        if let dict = value as? [String: Any] {
            if dict.isEmpty { return "{}" }
            let rows = dict.keys.sorted().map { inner + scalarText($0) + ": " + render(dict[$0]!, indent: inner, unit: unit) }
            return "{\n" + rows.joined(separator: ",\n") + "\n" + indent + "}"
        }
        if let array = value as? [Any] {
            if array.isEmpty { return "[]" }
            let rows = array.map { inner + render($0, indent: inner, unit: unit) }
            return "[\n" + rows.joined(separator: ",\n") + "\n" + indent + "]"
        }
        return scalarText(value)
    }

    // MARK: What differs

    private enum Step { case key(String), index(Int) }

    private enum Op {
        case replace([Step], Any)
        case removeMember([Step], String)
        case removeElement([Step], Int)
        case insertMember([Step], String, Any)
        case insertElement([Step], Int, Any)
    }

    static func equal(_ a: Any, _ b: Any) -> Bool {
        if let a = a as? [String: Any], let b = b as? [String: Any] {
            return a.count == b.count && a.allSatisfy { key, value in b[key].map { equal(value, $0) } ?? false }
        }
        if let a = a as? [Any], let b = b as? [Any] {
            return a.count == b.count && zip(a, b).allSatisfy { equal($0, $1) }
        }
        if a is NSNull, b is NSNull { return true }
        if let a = a as? String, let b = b as? String { return a == b }
        if let a = a as? NSNumber, let b = b as? NSNumber { return a == b }
        return false
    }

    private static func diff(_ old: Any, _ new: Any, path: [Step], into ops: inout [Op]) {
        if let old = old as? [String: Any], let new = new as? [String: Any] {
            for key in new.keys.sorted() {
                if let before = old[key], !equal(before, new[key]!) { diff(before, new[key]!, path: path + [.key(key)], into: &ops) }
            }
            for key in old.keys.sorted() where new[key] == nil { ops.append(.removeMember(path, key)) }
            for key in new.keys.sorted() where old[key] == nil { ops.append(.insertMember(path, key, new[key]!)) }
        } else if let old = old as? [Any], let new = new as? [Any] {
            diffArrays(old, new, path: path, into: &ops)
        } else {
            ops.append(.replace(path, new))
        }
    }

    /// Elements that are the same stay; the ones between them are changed
    /// in place, removed or added. The later gaps come first, so earlier
    /// positions are still right when they are reached.
    private static func diffArrays(_ old: [Any], _ new: [Any], path: [Step], into ops: inout [Op]) {
        let n = old.count, m = new.count
        var table = [[Int]](repeating: [Int](repeating: 0, count: m + 1), count: n + 1)
        for i in stride(from: n - 1, through: 0, by: -1) {
            for j in stride(from: m - 1, through: 0, by: -1) {
                table[i][j] = equal(old[i], new[j]) ? table[i + 1][j + 1] + 1 : max(table[i + 1][j], table[i][j + 1])
            }
        }
        var matches: [(Int, Int)] = []
        var i = 0, j = 0
        while i < n, j < m {
            if equal(old[i], new[j]) { matches.append((i, j)); i += 1; j += 1 }
            else if table[i + 1][j] >= table[i][j + 1] { i += 1 } else { j += 1 }
        }
        let bounds = [(-1, -1)] + matches + [(n, m)]
        for gap in stride(from: bounds.count - 2, through: 0, by: -1) {
            let oldStart = bounds[gap].0 + 1, oldEnd = bounds[gap + 1].0
            let newStart = bounds[gap].1 + 1, newEnd = bounds[gap + 1].1
            let paired = min(oldEnd - oldStart, newEnd - newStart)
            for t in 0..<paired {
                diff(old[oldStart + t], new[newStart + t], path: path + [.index(oldStart + t)], into: &ops)
            }
            for index in stride(from: oldEnd - 1, through: oldStart + paired, by: -1) {
                ops.append(.removeElement(path, index))
            }
            for t in 0..<max(0, newEnd - newStart - paired) {
                ops.append(.insertElement(path, oldStart + paired + t, new[newStart + paired + t]))
            }
        }
    }

    // MARK: Making the changes

    /// `text` changed so that it holds `new` instead of `old`, or nil.
    static func patch(_ text: String, from old: [String: Any], to new: [String: Any]) -> String? {
        var ops: [Op] = []
        diff(old, new, path: [], into: &ops)
        var bytes = Array(text.utf8)
        guard let top = parse(bytes), case .object = top else { return nil }
        let unit = indentUnit(bytes, top)
        for op in ops {
            guard let changed = apply(op, to: bytes, unit: unit) else { return nil }
            bytes = changed
        }
        // Whatever was done, the file must now say exactly what was asked.
        guard let result = try? JSONSerialization.jsonObject(with: Data(bytes)), equal(result, new) else { return nil }
        return String(decoding: bytes, as: UTF8.self)
    }

    private static func lineIndent(_ b: [UInt8], at offset: Int) -> String {
        var start = offset
        while start > 0, b[start - 1] != 0x0A { start -= 1 }
        var end = start
        while end < b.count, b[end] == 0x20 || b[end] == 0x09 { end += 1 }
        return String(decoding: b[start..<end], as: UTF8.self)
    }

    /// The file's own step of indentation: how far its first member sits in.
    private static func indentUnit(_ b: [UInt8], _ top: Node) -> String {
        guard case .object(_, _, let members) = top, let first = members.first else { return "  " }
        let indent = lineIndent(b, at: first.keyStart)
        return indent.isEmpty ? "  " : indent
    }

    private static func node(_ top: Node, _ path: [Step]) -> Node? {
        var current = top
        for step in path {
            switch (step, current) {
            case (.key(let key), .object(_, _, let members)):
                guard let member = members.first(where: { $0.key == key }) else { return nil }
                current = member.value
            case (.index(let index), .array(_, _, let items)):
                guard items.indices.contains(index) else { return nil }
                current = items[index]
            default:
                return nil
            }
        }
        return current
    }

    private static func splice(_ b: [UInt8], _ range: Range<Int>, _ text: String) -> [UInt8] {
        Array(b[..<range.lowerBound]) + Array(text.utf8) + Array(b[range.upperBound...])
    }

    private static func hasNewline(_ b: [UInt8], _ from: Int, _ to: Int) -> Bool {
        b[from..<to].contains(0x0A)
    }

    private static func apply(_ op: Op, to b: [UInt8], unit: String) -> [UInt8]? {
        guard let top = parse(b) else { return nil }
        switch op {
        case .replace(let path, let value):
            guard let target = node(top, path) else { return nil }
            return splice(b, target.start..<target.end, render(value, indent: lineIndent(b, at: target.start), unit: unit))

        case .removeMember(let path, let key):
            guard case .object(let start, let end, let members)? = node(top, path),
                  let at = members.firstIndex(where: { $0.key == key }) else { return nil }
            return splice(b, removal(
                starts: members.map(\.keyStart), ends: members.map(\.value.end), at: at, open: start, close: end), "")

        case .removeElement(let path, let index):
            guard case .array(let start, let end, let items)? = node(top, path), items.indices.contains(index) else { return nil }
            return splice(b, removal(starts: items.map(\.start), ends: items.map(\.end), at: index, open: start, close: end), "")

        case .insertMember(let path, let key, let value):
            guard case .object(let start, let end, let members)? = node(top, path) else { return nil }
            let parent = lineIndent(b, at: start)
            if let first = members.first, let last = members.last {
                let multiline = hasNewline(b, start, first.keyStart)
                let indent = multiline ? lineIndent(b, at: first.keyStart) : ""
                let row = scalarText(key) + ": " + render(value, indent: indent, unit: unit)
                let separator = multiline ? ",\n" + indent : ", "
                return splice(b, last.value.end..<last.value.end, separator + row)
            }
            let indent = parent + unit
            let row = scalarText(key) + ": " + render(value, indent: indent, unit: unit)
            return splice(b, (start + 1)..<(end - 1), "\n" + indent + row + "\n" + parent)

        case .insertElement(let path, let index, let value):
            guard case .array(let start, let end, let items)? = node(top, path), index <= items.count else { return nil }
            let parent = lineIndent(b, at: start)
            guard let first = items.first, let last = items.last else {
                let indent = parent + unit
                return splice(b, (start + 1)..<(end - 1), "\n" + indent + render(value, indent: indent, unit: unit) + "\n" + parent)
            }
            let multiline = hasNewline(b, start, first.start)
            let indent = multiline ? lineIndent(b, at: first.start) : ""
            let text = render(value, indent: indent, unit: unit)
            if index == items.count {
                return splice(b, last.end..<last.end, (multiline ? ",\n" + indent : ", ") + text)
            }
            return splice(b, items[index].start..<items[index].start, text + (multiline ? ",\n" + indent : ", "))
        }
    }

    /// The bytes to cut to take out one member or element: it with the comma
    /// and space after it, or the last one with the comma and space before.
    private static func removal(starts: [Int], ends: [Int], at index: Int, open: Int, close: Int) -> Range<Int> {
        if starts.count == 1 { return (open + 1)..<(close - 1) }
        if index + 1 < starts.count { return starts[index]..<starts[index + 1] }
        return ends[index - 1]..<ends[index]
    }
}
