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

import AppKit
import Foundation

/// Running a shell snippet from a reply in Terminal.
public enum VitruvianCodeShellSnippet {
    /// The commands a block holds. A console transcript, where commands
    /// follow a `$ ` or `% ` prompt among the lines they printed, is its
    /// prompted lines without the prompt; any other block is run as written.
    public static func runnableScript(from code: String) -> String {
        let lines = code.components(separatedBy: "\n")
        let prompts = ["$ ", "% "]
        let prompted = lines.compactMap { line -> String? in
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            guard let prompt = prompts.first(where: { trimmed.hasPrefix($0) }) else { return nil }
            return String(trimmed.dropFirst(prompt.count))
        }
        return prompted.isEmpty ? code : prompted.joined(separator: "\n")
    }

    /// The `.command` file Terminal runs: a login shell, so the person's
    /// PATH is set, in `directory` when there is one. The file deletes
    /// itself as it starts.
    public static func commandFile(script: String, directory: String?) -> String {
        var text = "#!/bin/zsh -l\nrm -f -- \"$0\"\n"
        if let directory, !directory.isEmpty {
            text += "cd -- '\(directory.replacingOccurrences(of: "'", with: "'\\''"))' || exit 1\n"
        }
        text += "clear\n"
        text += script
        if !script.hasSuffix("\n") { text += "\n" }
        return text
    }

    /// Writes the snippet to a private `.command` file in the temporary
    /// folder and opens it, which runs it in Terminal.
    @MainActor
    @discardableResult
    public static func runInTerminal(_ code: String, directory: String?) -> Bool {
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("vitruvian-code-snippet-\(UUID().uuidString).command")
        let contents = commandFile(script: runnableScript(from: code), directory: directory)
        guard FileManager.default.createFile(
            atPath: url.path,
            contents: Data(contents.utf8),
            attributes: [.posixPermissions: NSNumber(value: Int16(0o700))]
        ) else { return false }
        return NSWorkspace.shared.open(url)
    }
}

/// The two clicks of Run, as Clear All's (`VitruvianCodeClearAllGuard`): the
/// first turns the button into a question, a second within `window`
/// seconds runs the snippet.
public enum VitruvianCodeRunSnippetGuard {
    public static let window: TimeInterval = 3

    public static func isArmed(firstClick: Date?, now: Date) -> Bool {
        guard let firstClick else { return false }
        let waited = now.timeIntervalSince(firstClick)
        return waited >= 0 && waited < window
    }

    /// True when a click at `now` runs; otherwise it is a first click.
    public static func clickRuns(firstClick: Date?, now: Date) -> Bool {
        isArmed(firstClick: firstClick, now: now)
    }
}
