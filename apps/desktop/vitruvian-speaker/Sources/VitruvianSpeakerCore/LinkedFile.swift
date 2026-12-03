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

import Foundation

/// Writes a file another tool, or the person, may have symlinked: a dotfiles
/// repo often links `~/.codex/AGENTS.md` and `~/.codex/hooks.json` to a
/// checked-in copy. A plain atomic write (`String.write(atomically:)`) swaps
/// the link for a regular file and leaves the real copy unchanged, so the
/// files this PR touches go through here: Codex's `hooks.json` and
/// `config.toml`, and every agent's instruction file (`AGENTS.md` and the
/// like). The other agents' settings files (`writeSettings` for Claude Code
/// and Antigravity) still replace a link; that is fixed separately in #5755.
enum LinkedFile {
    /// Where a write to `url` must go: the file a symlink points to, however
    /// many links deep, so the link itself is never replaced.
    static func target(_ url: URL) -> URL {
        var current = url
        for _ in 0..<16 {
            guard let destination = try? FileManager.default.destinationOfSymbolicLink(atPath: current.path) else { break }
            current = URL(fileURLWithPath: destination, relativeTo: current.deletingLastPathComponent()).standardizedFileURL
        }
        return current
    }

    /// Writes `text` through any symlink, atomically, keeping the file's
    /// permissions. Creates the folder when the file is new.
    static func write(_ text: String, to url: URL) throws {
        let target = target(url)
        let fileManager = FileManager.default
        try fileManager.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
        let permissions = (try? fileManager.attributesOfItem(atPath: target.path))?[.posixPermissions] as? NSNumber
        try Data(text.utf8).write(to: target, options: .atomic)
        if let permissions {
            try? fileManager.setAttributes([.posixPermissions: permissions], ofItemAtPath: target.path)
        }
    }
}
