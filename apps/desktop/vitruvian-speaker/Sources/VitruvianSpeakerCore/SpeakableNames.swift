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

/// Agents' replies name things the way code does: packages with pinned
/// versions, scoped npm packages, file paths, model tags, kebab- and
/// snake-case identifiers. Read as written, the AI voice mangles them
/// ("vitruvian-slack-mcp@1.27.0" came out as "Vitruvian Slack MixP at one
/// twenty seven. zero"), and the Mac and home speakers stumble too. This says
/// them the way a person reading the reply aloud would; ordinary writing
/// ("and/or", "10:45", "10-20", a date, an email address) is left alone.
public enum SpeakableNames {
    public static func rewrite(_ text: String) -> String {
        var s = text
        // "live & set up": the voice drops a bare ampersand.
        s = replace(s, " & ", " and ")
        // "GHCR / GitHub" is read as "divide"; between words it is a list.
        // Between numbers it may really be division, so that stays.
        s = replace(s, "(?<=[A-Za-z]) / (?=[A-Za-z])", ", ")
        // "@vitruviansoftware/opencode-vitruvian-orchestrator" is the package
        // "opencode-…". Only a package-shaped name: "@platform/infra" may be a
        // team handle and "@types/node" reads well enough as it is.
        s = replace(s, "(?<![\\w.])@[A-Za-z0-9][\\w.-]*/([A-Za-z0-9]+(?:[-.][A-Za-z0-9]+)+)", "$1")
        // A file path is said by its last part: "…/.claude-plugin/marketplace.json"
        // is "marketplace.json". Only what is surely a path: it starts at the
        // root, home or a dot folder (.claude), or has two or more slashes ending in a file name, or
        // with a dot folder or a lowercase dashed folder in it. One slash between
        // words ("yes/no", "$1.50/month", "Node.js/TypeScript", "owner/repo")
        // is writing, not a path, and stays.
        s = map(s, "(?<![\\w./~@:+$-])[~.]?/{0,2}[\\w.@+:~-]*(?:/+[\\w.@+:~-]*)+") { token in
            let parts = token.split(separator: "/").map(String.init)
            let rooted = token.hasPrefix("/") || token.hasPrefix("~/") || token.hasPrefix("./") || token.hasPrefix("../")
                || token.range(of: "^\\.[A-Za-z]", options: .regularExpression) != nil
            let slashes = token.filter { $0 == "/" }.count
            let fileName = parts.last.map {
                $0.range(of: "^[^.]+\\.[A-Za-z][A-Za-z0-9]{0,5}$", options: .regularExpression) != nil
            } ?? false
            let pathy = fileName || parts.contains { part in
                part.hasPrefix(".") || part.range(of: "^[a-z0-9]+(?:[-_][a-z0-9]+)+$", options: .regularExpression) != nil
            }
            guard rooted || (slashes >= 2 && pathy),
                  let last = parts.last(where: { !$0.isEmpty && $0.contains(where: \.isLetter) })
            else { return token }
            let named = String(last.drop(while: { $0 == "." }))
            return named.isEmpty ? token : named
        }
        // "name@1.27.0" and "v1.48.5": a version. Not an email address
        // ("dev@42.works"): the number must not run on into a name.
        s = replace(s, "(?<![\\w.-])([A-Za-z0-9][\\w.-]*)@v?(\\d+(?:\\.\\d+)*)(?!\\w|\\.\\w)", "$1 version $2")
        s = replace(s, "(?<![\\w.])v(\\d+(?:\\.\\d+)+)(?!\\w|\\.\\w)", "version $1")
        // "gemma4:e4b" and "git:push": a tag after a name, not a time.
        s = replace(s, "(?<![\\w.-])([A-Za-z][\\w.-]*):(?=\\w)", "$1 ")
        // "vitruvian-slack-mcp", "web_search", "q4_K_M": separate words. Only
        // code-shaped names: an underscore, three or more parts, or a part
        // mixing letters and digits. "well-known", "Mon-Fri", "COVID-19" and
        // dates stay as written.
        s = map(s, "(?<![\\w-])[A-Za-z0-9]+(?:[-_][A-Za-z0-9]+)+(?![\\w-])") { token in
            let parts = token.split(whereSeparator: { $0 == "-" || $0 == "_" })
            let mixed = parts.contains { $0.contains(where: \.isLetter) && $0.contains(where: \.isNumber) }
            guard token.contains(where: \.isLetter),
                  token.contains("_") || parts.count >= 3 || mixed else { return token }
            return parts.joined(separator: " ")
        }
        // Lowercase acronyms are read as words ("mcp" as "MixP"); capitals
        // are spelled out.
        s = map(s, "\\b(?:mcp|cli|sdk|api)\\b") { $0.uppercased() }
        return s
    }

    private static func replace(_ s: String, _ pattern: String, _ template: String) -> String {
        s.replacingOccurrences(of: pattern, with: template, options: .regularExpression)
    }

    private static func map(_ s: String, _ pattern: String, _ transform: (String) -> String) -> String {
        guard let regex = try? NSRegularExpression(pattern: pattern) else { return s }
        var result = s
        for match in regex.matches(in: s, range: NSRange(s.startIndex..., in: s)).reversed() {
            guard let range = Range(match.range, in: result) else { continue }
            result.replaceSubrange(range, with: transform(String(result[range])))
        }
        return result
    }
}
