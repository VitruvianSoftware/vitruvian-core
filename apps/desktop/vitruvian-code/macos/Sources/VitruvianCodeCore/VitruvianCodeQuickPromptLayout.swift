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
//
// Shared by the standalone Vitruvian Code app and the Code feature of the
// Vitruvian desktop app. Written for Vitruvian and released under MIT by its
// copyright holder on 2026-10-08 (apps/desktop/vitruvian-atrium/UPSTREAM.md).

import CoreGraphics
import Foundation

/// What the Quick Prompt panel is showing.
public enum VitruvianCodeQuickPromptMode: Equatable, Sendable {
    /// The input pill on its own.
    case compact
    /// The pill with the recent-sessions drawer open under it.
    case sessions
    /// The streaming conversation.
    case chat
}

/// Every size and position of the Quick Prompt panel, in one place.
public enum VitruvianCodeQuickPromptLayout {
    public static let width: CGFloat = 680
    public static let compactHeight: CGFloat = 72
    public static let sessionsHeight: CGFloat = 340
    public static let chatHeight: CGFloat = 500
    public static let cornerRadius: CGFloat = 22
    /// Gap above the pill, as a share of the screen height (Spotlight's spot).
    public static let topInsetFraction: CGFloat = 0.18
    public static let chatMinimumSize = CGSize(width: 480, height: 300)
    public static let chatMaximumSize = CGSize(width: 900, height: 800)
    /// The spring the panel resizes with.
    public static let springStiffness: Double = 500
    public static let springDamping: Double = 24

    public static func size(for mode: VitruvianCodeQuickPromptMode) -> CGSize {
        switch mode {
        case .compact: return CGSize(width: width, height: compactHeight)
        case .sessions: return CGSize(width: width, height: sessionsHeight)
        case .chat: return CGSize(width: width, height: chatHeight)
        }
    }

    /// Only the conversation can be resized by the user.
    public static func isResizable(_ mode: VitruvianCodeQuickPromptMode) -> Bool { mode == .chat }

    /// Where the panel opens: centred, its top edge in the upper third.
    public static func initialFrame(for mode: VitruvianCodeQuickPromptMode, screen: CGRect) -> CGRect {
        let size = size(for: mode)
        let top = screen.maxY - screen.height * topInsetFraction
        return clamp(CGRect(x: screen.midX - size.width / 2, y: top - size.height,
                            width: size.width, height: size.height), to: screen)
    }

    /// The frame after switching to `mode`: the top edge and centre stay
    /// where the user left them, so the panel grows and shrinks downward.
    public static func frame(for mode: VitruvianCodeQuickPromptMode, from current: CGRect,
                              screen: CGRect) -> CGRect {
        let size = size(for: mode)
        return clamp(CGRect(x: current.midX - size.width / 2, y: current.maxY - size.height,
                            width: size.width, height: size.height), to: screen)
    }

    private static func clamp(_ frame: CGRect, to screen: CGRect) -> CGRect {
        var result = frame
        result.origin.x = max(screen.minX, min(result.minX, screen.maxX - result.width))
        result.origin.y = max(screen.minY, min(result.minY, screen.maxY - result.height))
        return result
    }
}

/// The arrow keys and Return in the sessions drawer, as the standalone
/// app's own chat handled them. Rows are numbered from the top, in the
/// order the drawer shows them; the selection is a row's number, or nil
/// when no row is selected. The view keeps the selection and calls these.
public enum VitruvianCodeSessionListKeys {
    public enum Arrow: Sendable {
        case up, down
    }

    /// The selection after an arrow key. With nothing selected, down takes
    /// the first row and up the last. From a row, each moves one row and
    /// stops at the end of the list: it does not wrap round. An empty list
    /// changes nothing.
    ///
    /// The filter can shorten the list under a selection, leaving a number
    /// past its end. That number is kept, as the standalone keeps it: down
    /// comes back to the last row, up steps one back, and Return
    /// (`rowToResume`) does not act on a row that is not there.
    public static func selection(after arrow: Arrow, from current: Int?, count: Int) -> Int? {
        guard count > 0 else { return current }
        switch arrow {
        case .down: return current.map { min($0 + 1, count - 1) } ?? 0
        case .up: return current.map { max($0 - 1, 0) } ?? count - 1
        }
    }

    /// The row Return resumes: the selected one, if the list still has it.
    /// Nil leaves Return to the prompt, which sends what is typed.
    public static func rowToResume(selection: Int?, count: Int) -> Int? {
        guard let selection, selection >= 0, selection < count else { return nil }
        return selection
    }

    /// The field the caret is in when a key is pressed beside the drawer.
    public enum Field: Equatable, Sendable {
        /// The pill's prompt, with the text it holds.
        case prompt(String)
        /// The drawer's own filter.
        case filter
    }

    /// Whether an arrow key pressed in `field` moves the selection. False
    /// leaves the key to the text field, which moves its caret with it.
    ///
    /// The filter gives the list its arrows always. The prompt gives them
    /// only while it is empty, the rule the follow-up bar has for its
    /// prompt history: someone who has typed a prompt and presses up or
    /// down means the caret, and a row selected under them would turn the
    /// Return that follows from "send this" into "open that conversation".
    ///
    /// This is not the standalone's rule, on purpose. There the pill's text
    /// IS the filter, so with the drawer open the arrows always belong to
    /// the list. In the shared view the pill's text is a prompt.
    ///
    /// A key held with Shift, Option, Command or Control is a caret or
    /// text-selection shortcut and is never the list's. Nor is any arrow
    /// when there is no row to select.
    public static func arrowMovesSelection(in field: Field, hasModifiers: Bool, count: Int) -> Bool {
        guard !hasModifiers, count > 0 else { return false }
        switch field {
        case .filter: return true
        case .prompt(let text): return text.isEmpty
        }
    }

    /// The row Return resumes when it is pressed in `field`. In the prompt
    /// that is the selected row only while the prompt is empty: with text,
    /// Return sends the text, whatever was selected before it was typed or
    /// from the other field. Nil leaves Return to the field.
    public static func rowToResume(from field: Field, selection: Int?, count: Int) -> Int? {
        if case .prompt(let text) = field, !text.isEmpty { return nil }
        return rowToResume(selection: selection, count: count)
    }
}

/// The two clicks of Clear All. The first turns the button into a question;
/// a second within `window` seconds of it deletes. The answer is worked out
/// from the time of the first click and the time now, and from nothing else:
/// no timer has to fire, and no task has to run to its end, for a first
/// click that was not followed up to stop counting. The view keeps the time
/// of the first click and calls these.
public enum VitruvianCodeClearAllGuard {
    /// How long the question stands, in seconds, as in the standalone app.
    public static let window: TimeInterval = 2

    /// What a click does.
    public enum Click: Equatable, Sendable {
        /// It is the first click: nothing is deleted, and the view keeps
        /// this time as the first click's.
        case arm(Date)
        /// It answers the question in time: delete, and forget the first click.
        case delete
    }

    /// Whether the button is asking its question at `now`: there was a
    /// first click, and `window` seconds have not passed since. A first
    /// click that is somehow later than `now` (the clock was set back) does
    /// not count either.
    public static func isArmed(firstClick: Date?, now: Date) -> Bool {
        guard let firstClick else { return false }
        let waited = now.timeIntervalSince(firstClick)
        return waited >= 0 && waited < window
    }

    /// What a click at `now` does. Only a click while the question stands
    /// deletes; any other, a late one included, is a first click again.
    public static func click(firstClick: Date?, now: Date) -> Click {
        isArmed(firstClick: firstClick, now: now) ? .delete : .arm(now)
    }
}

/// What Esc does in a window that shows the chat. The window watches for
/// the key itself, ahead of the chat's views, which is how it can close on
/// Esc wherever the caret is. So a view cannot keep the key for a use of
/// its own: the window asks here what the key means, and does that.
public enum VitruvianCodeEscapeKey {
    /// What one press does. A press does one of these and no more.
    public enum Action: Equatable, Sendable {
        /// Something is being edited in place in the chat (the model's
        /// name): the press closes that editor, and the window stays.
        case closeInlineEditor
        /// A panel is open over the chat (the MCP servers): it closes.
        case closePanel
        /// The `/` command or `@` file list is showing: it hides, and what
        /// was typed stays.
        case closeSuggestions
        /// The recent-sessions drawer is open: it closes, back to the chat.
        case closeSessions
        /// A reply is arriving, in a window whose Esc stops one: it stops,
        /// and the window stays.
        case stopReply
        /// Nothing of the chat's is in the way: the key is the window's,
        /// which closes.
        case dismiss
    }

    /// What a press does. An open editor comes first: someone typing a
    /// model's name who presses Esc means that name, not the reply behind
    /// it and not the window. `replyToStop` is whether a reply is in flight
    /// that this window's Esc stops; a window whose Esc never stops one
    /// passes false.
    ///
    /// Then the innermost thing on show closes before anything under it: a
    /// panel over the chat, the `/` or `@` list, the sessions drawer. A press used
    /// to close the whole window from any of them, losing the place.
    public static func action(inlineEditorOpen: Bool, replyToStop: Bool, panelOpen: Bool = false,
                              suggestionsOpen: Bool = false, sessionsOpen: Bool = false) -> Action {
        if inlineEditorOpen { return .closeInlineEditor }
        if panelOpen { return .closePanel }
        if suggestionsOpen { return .closeSuggestions }
        if sessionsOpen { return .closeSessions }
        if replyToStop { return .stopReply }
        return .dismiss
    }
}

/// One past agy conversation, as the sessions drawer lists it.
public struct VitruvianCodeSessionSummary: Identifiable, Equatable, Sendable {
    public let id: String
    public let title: String
    public let preview: String
    public let steps: Int
    public let modified: Date?
    public let isArchived: Bool
    /// The folder the session ran in, when the transcript says.
    public var workspace: String
    public var isPinned: Bool
    /// The transcript changed in the last few seconds: something is writing it.
    public var isLive: Bool

    public init(id: String, title: String, preview: String = "", steps: Int, modified: Date?, isArchived: Bool = false,
                workspace: String = "", isPinned: Bool = false, isLive: Bool = false) {
        self.id = id
        self.title = title
        self.preview = preview
        self.steps = steps
        self.modified = modified
        self.isArchived = isArchived
        self.workspace = workspace
        self.isPinned = isPinned
        self.isLive = isLive
    }

    /// How recently a transcript must have changed for its session to show
    /// as live: something (another window, a terminal) is still writing it.
    public static let liveThreshold: TimeInterval = 15

    /// True when `modified` is within `liveThreshold` of `now`.
    public static func isLive(modified: Date?, now: Date = Date()) -> Bool {
        guard let modified else { return false }
        let age = now.timeIntervalSince(modified)
        return age >= -liveThreshold && age < liveThreshold
    }

    /// The SQL the drawer runs against agy's `conversation_summaries.db`.
    public static let query = """
    SELECT conversation_id, title, preview, step_count, last_modified_time, workspace_uris \
    FROM conversation_summaries WHERE nesting_depth = 0 \
    ORDER BY last_modified_time DESC LIMIT 200;
    """

    /// Rows from `sqlite3 -json`, keeping the top-level conversations for
    /// `directory` and those with no recorded folder, newest first.
    /// An empty `directory` keeps all workspaces. `archivedIds` are the
    /// conversations agy's annotations mark archived; the index's `killed`
    /// column means an aborted run, not an archived one.
    public static func parse(_ data: Data, directory: String,
                              archivedIds: Set<String> = [], now: Date = Date()) -> [VitruvianCodeSessionSummary] {
        guard let rows = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]] else { return [] }
        let trimmedDir = directory.trimmingCharacters(in: .whitespacesAndNewlines)
        let wanted = trimmedDir.isEmpty ? nil : normalizePath(trimmedDir)
        let dates = ISO8601DateFormatter()
        dates.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        let plainDates = ISO8601DateFormatter()
        return rows.compactMap { row in
            guard let id = row["conversation_id"] as? String, !id.isEmpty else { return nil }
            var folders: [String] = []
            if let text = row["workspace_uris"] as? String, let raw = text.data(using: .utf8),
               let listed = try? JSONSerialization.jsonObject(with: raw) as? [String] {
                folders = listed.filter { !$0.isEmpty }.map(normalizePath)
            }
            if let wanted, !folders.isEmpty, !folders.contains(where: { folderMatches($0, target: wanted) }) {
                return nil
            }
            let preview = (row["preview"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            let title = [row["title"] as? String, preview]
                .compactMap { $0?.split(separator: "\n").first.map(String.init) }
                .first { !$0.trimmingCharacters(in: .whitespaces).isEmpty } ?? ""
            let stamp = row["last_modified_time"] as? String ?? ""
            let modified = dates.date(from: stamp) ?? plainDates.date(from: stamp)
            return VitruvianCodeSessionSummary(id: id, title: String(title.prefix(100)),
                                            preview: preview,
                                            steps: (row["step_count"] as? NSNumber)?.intValue ?? 0,
                                            modified: modified,
                                            isArchived: archivedIds.contains(id),
                                            workspace: folders.first ?? "",
                                            isLive: isLive(modified: modified, now: now))
        }
    }

    /// Where agy keeps its data under the home folder: the desktop app's
    /// folder, then the CLI's own. Each holds `conversations/` and, beside
    /// it, `annotations/<id>.pbtxt` with what the user did to a conversation.
    public static let antigravityDataDirectories = [".gemini/antigravity", ".gemini/antigravity-cli"]

    /// The first of agy's data folders that holds a conversation index.
    public static func antigravitySummariesDatabase(home: String) -> String? {
        antigravityDataDirectories
            .map { (home as NSString).appendingPathComponent($0 + "/conversation_summaries.db") }
            .first { FileManager.default.fileExists(atPath: $0) }
    }

    // MARK: Deleting

    /// `value` as a string in SQL: in single quotes, with every single
    /// quote inside it doubled. That is the whole of SQL's quoting rule, so
    /// whatever the value holds, it stays one string and cannot end the
    /// statement it is put in.
    public static func sqlQuoted(_ value: String) -> String {
        "'" + value.replacingOccurrences(of: "'", with: "''") + "'"
    }

    /// The statement that takes one conversation out of agy's index.
    public static func deleteStatement(id: String) -> String {
        "DELETE FROM conversation_summaries WHERE conversation_id = \(sqlQuoted(id));"
    }

    /// Whether `id` can safely name a conversation's files: one name with
    /// no folder in it and no control character (a NUL cuts a path short in
    /// C, and a new line or a tab has no place in a file name). A deletion
    /// is not acted on for any other id, since the files removed are found
    /// by putting the id into a path.
    public static func isPlainName(_ id: String) -> Bool {
        !id.isEmpty && id != "." && id != ".." && !id.contains("/") && id == (id as NSString).lastPathComponent
            && !id.unicodeScalars.contains { $0.properties.generalCategory == .control }
    }

    /// The SQL "delete all" reads the index with, which is the standalone
    /// app's own list: top-level conversations that were not aborted, the
    /// two hundred most recent.
    public static let deleteAllQuery = """
    SELECT conversation_id, title, preview, step_count, last_modified_time, workspace_uris
    FROM conversation_summaries
    WHERE nesting_depth = 0 AND killed = 0
    ORDER BY last_modified_time DESC LIMIT 200;
    """

    /// The conversations "delete all" removes for `directory`, from the
    /// rows `deleteAllQuery` gave (`sqlite3 -json`), in their order. As
    /// the standalone app has it: the ones recorded for exactly that folder
    /// (not one inside or above it), and the ones with no folder recorded
    /// at all; never an archived one.
    public static func idsToDeleteAll(_ data: Data, directory: String,
                                      archivedIds: Set<String>) -> [String] {
        guard let rows = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]] else { return [] }
        let wanted = "file://" + URL(fileURLWithPath: directory).standardizedFileURL.path
        return rows.compactMap { row in
            guard let id = row["conversation_id"] as? String, !id.isEmpty, !archivedIds.contains(id) else { return nil }
            var folders: [String] = []
            if let text = row["workspace_uris"] as? String, let raw = text.data(using: .utf8),
               let listed = try? JSONSerialization.jsonObject(with: raw) as? [String] {
                folders = listed
            }
            return folders.isEmpty || folders.contains(wanted) ? id : nil
        }
    }

    /// A quoted string, or one of the two archive fields with the blank
    /// space after it. Strings are matched so a title cannot pass for a field.
    private static let antigravityAnnotationFields = try? NSRegularExpression(
        pattern: #""(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'"#
            + #"|\barchived\s*:\s*(true|false)\b\s*"#
            + #"|\barchival_status_timestamp\s*:?\s*\{[^}]*\}\s*"#)

    /// The archive fields of one annotation, in order, with `archived`'s value.
    private static func antigravityArchiveFields(_ text: String) -> [(range: Range<String.Index>, value: String?)] {
        guard let fields = antigravityAnnotationFields else { return [] }
        return fields.matches(in: text, range: NSRange(text.startIndex..., in: text)).compactMap { match in
            guard let range = Range(match.range, in: text),
                  !text[range].hasPrefix("\""), !text[range].hasPrefix("'") else { return nil }
            return (range, Range(match.range(at: 1), in: text).map { String(text[$0]) })
        }
    }

    /// Whether an annotation (protobuf text, `archived:true` or
    /// `archived: true`) marks its conversation archived.
    public static func antigravityAnnotationIsArchived(_ text: String) -> Bool {
        antigravityArchiveFields(text).compactMap(\.value).last == "true"
    }

    /// `text` with its archive state replaced and every other field kept.
    /// Archiving stamps `archival_status_timestamp` as agy does; unarchiving
    /// drops both fields, which is how agy writes a never-archived one.
    public static func antigravityAnnotation(_ text: String, archived: Bool, now: Date) -> String {
        var rest = text
        for field in antigravityArchiveFields(text).reversed() { rest.removeSubrange(field.range) }
        rest = rest.trimmingCharacters(in: .whitespacesAndNewlines)
        guard archived else { return rest }
        let stamp = now.timeIntervalSince1970
        let seconds = Int(stamp.rounded(.down))
        let nanos = Int((stamp - Double(seconds)) * 1_000_000) * 1000
        let fields = "archived:true archival_status_timestamp:{seconds:\(seconds) nanos:\(nanos)}"
        return rest.isEmpty ? fields : fields + " " + rest
    }

    /// The conversations agy's annotations mark archived, across its data folders.
    public static func antigravityArchivedSessionIds(home: String) -> Set<String> {
        var archived = Set<String>()
        for directory in antigravityDataDirectories {
            let annotations = (home as NSString).appendingPathComponent(directory + "/annotations")
            for name in (try? FileManager.default.contentsOfDirectory(atPath: annotations)) ?? []
            where name.hasSuffix(".pbtxt") {
                let path = (annotations as NSString).appendingPathComponent(name)
                guard let text = try? String(contentsOfFile: path, encoding: .utf8),
                      antigravityAnnotationIsArchived(text) else { continue }
                archived.insert(String(name.dropLast(".pbtxt".count)))
            }
        }
        return archived
    }

    /// The Claude sessions to show as archived: the ones the user archived
    /// in this app (`appHidden`, which the app keeps and hands in) and the
    /// ones VS Code's Claude extension has hidden.
    public static func claudeHiddenSessionIds(home: String, appHidden: [String]) -> Set<String> {
        var hiddenIds = Set<String>()
        hiddenIds.formUnion(appHidden)
        let appSupport = (home as NSString).appendingPathComponent("Library/Application Support")
        let dbPaths = [
            (appSupport as NSString).appendingPathComponent("Code/User/globalStorage/state.vscdb"),
            (appSupport as NSString).appendingPathComponent("Code - Insiders/User/globalStorage/state.vscdb"),
        ]
        for dbPath in dbPaths where FileManager.default.fileExists(atPath: dbPath) {
            let process = Process()
            process.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
            process.arguments = [
                "-json",
                dbPath,
                "SELECT value FROM ItemTable WHERE key = 'Anthropic.claude-code';"
            ]
            let pipe = Pipe()
            process.standardOutput = pipe
            process.standardError = FileHandle.nullDevice
            guard (try? process.run()) != nil else { continue }
            let data = pipe.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            guard process.terminationStatus == 0,
                  let rows = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]],
                  let first = rows.first,
                  let valueStr = first["value"] as? String,
                  let valueData = valueStr.data(using: .utf8),
                  let stateObj = try? JSONSerialization.jsonObject(with: valueData) as? [String: Any],
                  let ids = stateObj["hiddenSessionIds"] as? [String] else { continue }
            hiddenIds.formUnion(ids)
        }
        return hiddenIds
    }

    /// Converts a filesystem path to Claude Code's project directory slug by
    /// replacing every non-alphanumeric character with `-`.
    public static func projectSlug(for path: String) -> String {
        let chars = path.map { char -> Character in
            if char.isASCII && (char.isLetter || char.isNumber) {
                return char
            } else {
                return "-"
            }
        }
        return String(chars)
    }

    /// Discovers and parses Claude Code session JSONL files in `~/.claude/projects/`.
    /// When `directory` is provided (and not home), checks `~/.claude/projects/<slug>`.
    /// Otherwise scans all project directories under `~/.claude/projects/`.
    /// `appHidden` is the app's own list of archived sessions.
    public static func parseClaudeSessions(home: String, directory: String,
                                           appHidden: [String]) -> [VitruvianCodeSessionSummary] {
        let fileManager = FileManager.default
        let claudeProjectsDir = (home as NSString).appendingPathComponent(".claude/projects")
        guard fileManager.fileExists(atPath: claudeProjectsDir) else { return [] }
        let hiddenIds = claudeHiddenSessionIds(home: home, appHidden: appHidden)

        var targetDirs: [String] = []
        let trimmedDir = directory.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedDir.isEmpty && trimmedDir != home {
            let slug = projectSlug(for: normalizePath(trimmedDir))
            let specificDir = (claudeProjectsDir as NSString).appendingPathComponent(slug)
            if fileManager.fileExists(atPath: specificDir) {
                targetDirs.append(specificDir)
            }
        }
        if targetDirs.isEmpty {
            if let subdirs = try? fileManager.contentsOfDirectory(atPath: claudeProjectsDir) {
                targetDirs = subdirs.map { (claudeProjectsDir as NSString).appendingPathComponent($0) }
            }
        }

        var candidateFiles: [(path: String, modDate: Date)] = []
        for dir in targetDirs {
            guard let files = try? fileManager.contentsOfDirectory(atPath: dir) else { continue }
            for file in files where file.hasSuffix(".jsonl") {
                let fullPath = (dir as NSString).appendingPathComponent(file)
                let attrs = try? fileManager.attributesOfItem(atPath: fullPath)
                let modDate = (attrs?[.modificationDate] as? Date) ?? Date.distantPast
                candidateFiles.append((path: fullPath, modDate: modDate))
            }
        }

        candidateFiles.sort { $0.modDate > $1.modDate }
        let topCandidates = candidateFiles.prefix(100)

        var summaries: [VitruvianCodeSessionSummary] = []
        for candidate in topCandidates {
            let fileURL = URL(fileURLWithPath: candidate.path)
            let sessionID = fileURL.deletingPathExtension().lastPathComponent

            var title = ""
            var preview = ""
            var steps = 0
            var scheduledTaskTitle: String?
            var workspace = ""

            // 1. Check companion custom-title.json: ~/.claude/projects/<slug>/<sessionID>/custom-title.json
            let companionPath = (candidate.path as NSString).deletingPathExtension.appending("/custom-title.json")
            if fileManager.fileExists(atPath: companionPath),
               let data = try? Data(contentsOf: URL(fileURLWithPath: companionPath)),
               let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
               let ct = (json["customTitle"] ?? json["title"]) as? String {
                let trimmedCT = ct.trimmingCharacters(in: .whitespacesAndNewlines)
                if !trimmedCT.isEmpty {
                    title = trimmedCT
                }
            }

            guard let content = try? String(contentsOfFile: candidate.path, encoding: .utf8) else { continue }
            let lines = content.components(separatedBy: "\n").prefix(100)

            for line in lines {
                let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !trimmed.isEmpty,
                      let data = trimmed.data(using: .utf8),
                      let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                      let type = json["type"] as? String else { continue }
                if workspace.isEmpty, let cwd = json["cwd"] as? String, !cwd.isEmpty { workspace = cwd }

                if type == "custom-title",
                   let ct = (json["customTitle"] ?? json["title"]) as? String {
                    let trimmedCT = ct.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !trimmedCT.isEmpty {
                        title = trimmedCT
                    }
                } else if type == "agent-name",
                          let agentName = (json["agentName"] ?? json["name"]) as? String {
                    let trimmedName = agentName.trimmingCharacters(in: .whitespacesAndNewlines)
                    if title.isEmpty && !trimmedName.isEmpty {
                        title = trimmedName
                    }
                } else if type == "ai-title",
                          let aiTitle = json["aiTitle"] as? String {
                    let trimmedAI = aiTitle.trimmingCharacters(in: .whitespacesAndNewlines)
                    if title.isEmpty && !trimmedAI.isEmpty {
                        title = trimmedAI
                    }
                } else if type == "queue-operation",
                          let op = json["operation"] as? String, op == "enqueue",
                          let opContent = json["content"] as? String, !opContent.isEmpty {
                    if scheduledTaskTitle == nil {
                        scheduledTaskTitle = extractScheduledTaskName(opContent)
                    }
                    if preview.isEmpty {
                        preview = extractUserPrompt(opContent)
                    }
                } else if type == "user" {
                    steps += 1
                    // Records Claude Code writes itself (a note, the summary /compact leaves) and a
                    // subagent's prompt are not what the user typed (T3 Code hides them the same way).
                    let isHidden = (json["isMeta"] as? Bool) == true || (json["isCompactSummary"] as? Bool) == true
                        || (json["isSidechain"] as? Bool) == true
                    if isHidden { continue }
                    var userPromptText = ""
                    if let msg = json["message"] as? [String: Any] {
                        if let text = msg["content"] as? String, !text.isEmpty {
                            userPromptText = text
                        } else if let blocks = msg["content"] as? [[String: Any]] {
                            let texts = blocks.compactMap { $0["text"] as? String }
                            if !texts.isEmpty { userPromptText = texts.joined(separator: "\n") }
                        }
                    } else if let text = json["content"] as? String, !text.isEmpty {
                        userPromptText = text
                    }
                    if scheduledTaskTitle == nil && !userPromptText.isEmpty {
                        scheduledTaskTitle = extractScheduledTaskName(userPromptText)
                    }
                    if preview.isEmpty && !userPromptText.isEmpty {
                        preview = extractUserPrompt(userPromptText)
                    }
                } else if type == "assistant" {
                    steps += 1
                }
            }

            if title.isEmpty {
                if let taskTitle = scheduledTaskTitle, !taskTitle.isEmpty {
                    title = String(taskTitle.prefix(100))
                } else {
                    let firstLine = preview.split(separator: "\n").first.map(String.init) ?? ""
                    let trimmedFirstLine = firstLine.trimmingCharacters(in: .whitespaces)
                    if !trimmedFirstLine.isEmpty {
                        title = String(trimmedFirstLine.prefix(100))
                    } else {
                        title = "Untitled Claude Session"
                    }
                }
            }

            let isArchived = hiddenIds.contains(sessionID)
            let modified = candidate.modDate == Date.distantPast ? nil : candidate.modDate
            summaries.append(VitruvianCodeSessionSummary(
                id: sessionID,
                title: title,
                preview: preview,
                steps: steps,
                modified: modified,
                isArchived: isArchived,
                workspace: workspace,
                isLive: isLive(modified: modified)
            ))
        }

        summaries.sort { ($0.modified ?? Date.distantPast) > ($1.modified ?? Date.distantPast) }
        return summaries
    }

    // MARK: OpenCode

    /// Where OpenCode keeps its sessions under the home folder.
    public static func opencodeDatabasePath(home: String) -> String {
        (home as NSString).appendingPathComponent(".local/share/opencode/opencode.db")
    }

    /// OpenCode's top-level sessions, newest first. 2.x writes `session_v2`
    /// with its messages in `session_message`; 1.x wrote `session`,
    /// `message` and `part`, which 2.x leaves in place. Each query is run on
    /// its own, so a database with only one layout still gives its sessions.
    public static let opencodeSessionQueries = [
        """
        SELECT s.id, s.title, s.directory, s.time_updated, s.time_archived,
        (SELECT count(*) FROM session_message m WHERE m.session_id = s.id AND m.type IN ('user', 'assistant')) AS steps,
        (SELECT json_extract(m.data, '$.text') FROM session_message m
         WHERE m.session_id = s.id AND m.type = 'user' ORDER BY m.seq LIMIT 1) AS preview
        FROM session_v2 s WHERE s.parent_id IS NULL ORDER BY s.time_updated DESC LIMIT 100;
        """,
        """
        SELECT s.id, s.title, s.directory, s.time_updated, s.time_archived,
        (SELECT count(*) FROM message m WHERE m.session_id = s.id) AS steps,
        (SELECT json_extract(p.data, '$.text') FROM message m JOIN part p ON p.message_id = m.id
         WHERE m.session_id = s.id AND json_extract(m.data, '$.role') = 'user'
         AND json_extract(p.data, '$.type') = 'text' ORDER BY m.time_created, p.id LIMIT 1) AS preview
        FROM session s WHERE s.parent_id IS NULL ORDER BY s.time_updated DESC LIMIT 100;
        """,
    ]

    /// Reads OpenCode's sessions through `sqlite3 -json`, read-only. Nothing
    /// is run when the database is not there, since SQLite would create it.
    public static func parseOpenCodeSessions(home: String, directory: String) -> [VitruvianCodeSessionSummary] {
        let database = opencodeDatabasePath(home: home)
        guard FileManager.default.fileExists(atPath: database) else { return [] }
        let filterDirectory = (directory.isEmpty || directory == home) ? "" : directory
        let rows = opencodeSessionQueries.flatMap { sql -> [[String: Any]] in
            let process = Process()
            process.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
            process.arguments = ["-cmd", ".timeout 2000", "-json", "-readonly", database, sql]
            let output = Pipe()
            process.standardOutput = output
            process.standardError = FileHandle.nullDevice
            guard (try? process.run()) != nil else { return [] }
            let data = output.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            guard process.terminationStatus == 0 else { return [] }
            return (try? JSONSerialization.jsonObject(with: data) as? [[String: Any]]) ?? []
        }
        return parseOpenCodeSessions(rows, directory: filterDirectory)
    }

    /// The sessions in rows the queries above gave, for `directory` and the
    /// folders inside or above it (all of them when it is empty), newest
    /// first and each once: a session in both layouts is taken as the first
    /// rows have it, which is 2.x's.
    public static func parseOpenCodeSessions(_ rows: [[String: Any]], directory: String,
                                             now: Date = Date()) -> [VitruvianCodeSessionSummary] {
        let trimmedDir = directory.trimmingCharacters(in: .whitespacesAndNewlines)
        let wanted = trimmedDir.isEmpty ? nil : normalizePath(trimmedDir)
        var seen = Set<String>()
        var summaries: [VitruvianCodeSessionSummary] = []
        for row in rows {
            guard let id = row["id"] as? String, !id.isEmpty, seen.insert(id).inserted else { continue }
            if let wanted, let folder = row["directory"] as? String, !folder.isEmpty,
               !folderMatches(normalizePath(folder), target: wanted) {
                continue
            }
            let preview = extractUserPrompt(row["preview"] as? String ?? "")
            let title = [row["title"] as? String, preview]
                .compactMap { $0?.split(separator: "\n").first.map(String.init) }
                .first { !$0.trimmingCharacters(in: .whitespaces).isEmpty } ?? ""
            let archived = (row["time_archived"] as? NSNumber).map { $0.int64Value > 0 } ?? false
            let modified = (row["time_updated"] as? NSNumber).map(opencodeDate)
            summaries.append(VitruvianCodeSessionSummary(
                id: id, title: String(title.prefix(100)), preview: preview,
                steps: (row["steps"] as? NSNumber)?.intValue ?? 0,
                modified: modified,
                isArchived: archived,
                workspace: row["directory"] as? String ?? "",
                isLive: isLive(modified: modified, now: now)))
        }
        summaries.sort { ($0.modified ?? .distantPast) > ($1.modified ?? .distantPast) }
        return Array(summaries.prefix(100))
    }

    /// OpenCode's times are milliseconds since 1970; a value too small to
    /// be that is taken as seconds.
    public static func opencodeDate(_ stamp: NSNumber) -> Date {
        let value = stamp.doubleValue
        return Date(timeIntervalSince1970: value > 10_000_000_000 ? value / 1000 : value)
    }

    /// Formats a raw scheduled task name (e.g. `track-zitadel-login-2fa-fix`) into a human-readable title
    /// (e.g. `Track zitadel login 2fa fix`).
    public static func formatTaskName(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let replaced = trimmed.replacingOccurrences(of: "-", with: " ")
                              .replacingOccurrences(of: "_", with: " ")
                              .trimmingCharacters(in: .whitespacesAndNewlines)
        guard let first = replaced.first else { return trimmed }
        return String(first).uppercased() + String(replaced.dropFirst())
    }

    /// Extracts a scheduled task name attribute from XML prompt strings.
    public static func extractScheduledTaskName(_ raw: String) -> String? {
        guard let taskRange = raw.range(of: "<scheduled-task") else { return nil }
        guard let closeTag = raw.range(of: ">", range: taskRange.lowerBound..<raw.endIndex) else { return nil }
        let tag = String(raw[taskRange.lowerBound..<closeTag.upperBound])
        if let nameRange = tag.range(of: "name=\""),
           let nameEnd = tag.range(of: "\"", range: nameRange.upperBound..<tag.endIndex) {
            return formatTaskName(String(tag[nameRange.upperBound..<nameEnd.lowerBound]))
        }
        if let singleNameRange = tag.range(of: "name='"),
           let singleNameEnd = tag.range(of: "'", range: singleNameRange.upperBound..<tag.endIndex) {
            return formatTaskName(String(tag[singleNameRange.upperBound..<singleNameEnd.lowerBound]))
        }
        return nil
    }

    /// Strips XML wrappers such as <USER_REQUEST>, <system-reminder>, and <scheduled-task> from user prompts.
    public static func extractUserPrompt(_ raw: String) -> String {
        var text = raw
        if let start = text.range(of: "<USER_REQUEST>"),
           let end = text.range(of: "</USER_REQUEST>", range: start.upperBound..<text.endIndex) {
            text = String(text[start.upperBound..<end.lowerBound])
        }

        while let start = text.range(of: "<system-reminder"),
              let end = text.range(of: "</system-reminder>", range: start.lowerBound..<text.endIndex) {
            text.removeSubrange(start.lowerBound..<end.upperBound)
        }

        if let start = text.range(of: "<scheduled-task") {
            if let closeTag = text.range(of: ">", range: start.lowerBound..<text.endIndex) {
                let afterOpen = closeTag.upperBound
                if let end = text.range(of: "</scheduled-task>", range: afterOpen..<text.endIndex) {
                    text = String(text[afterOpen..<end.lowerBound])
                } else {
                    text = String(text[afterOpen...])
                }
            }
        }

        // A prompt that carried another agent's context shows as what the user typed. agy keeps
        // a line break inside its <USER_REQUEST> tags, so the history starts after it.
        text = AgentContextHandoff.userText(fromPrompt: text.trimmingCharacters(in: .whitespacesAndNewlines))

        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return isClaudeInternalRecord(trimmed) ? "" : trimmed
    }

    /// The opening tags of the records Claude Code writes into its transcript
    /// for its own interface: the caveat before a slash command, the command
    /// itself (`/model sonnet`), its output, `!` shell output, and a
    /// background-task notice. They are not something the user typed or the
    /// agent said (T3 Code's session scanner drops them the same way).
    private static let claudeInternalRecordTags = [
        "<local-command-caveat>", "<local-command-stdout>", "<local-command-stderr>",
        "<command-name>", "<command-message>", "<command-args>",
        "<bash-stdout>", "<bash-stderr>", "<task-notification>",
    ]

    static func isClaudeInternalRecord(_ text: String) -> Bool {
        claudeInternalRecordTags.contains { text.hasPrefix($0) }
    }

    static func normalizePath(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.hasPrefix("file://") {
            if let url = URL(string: trimmed) {
                let path = url.standardizedFileURL.path
                return (path.hasSuffix("/") && path.count > 1) ? String(path.dropLast()) : path
            }
            let stripped = String(trimmed.dropFirst("file://".count))
            let path = URL(fileURLWithPath: stripped).standardizedFileURL.path
            return (path.hasSuffix("/") && path.count > 1) ? String(path.dropLast()) : path
        }
        let path = URL(fileURLWithPath: trimmed).standardizedFileURL.path
        return (path.hasSuffix("/") && path.count > 1) ? String(path.dropLast()) : path
    }

    static func folderMatches(_ folderPath: String, target targetPath: String) -> Bool {
        folderPath == targetPath
            || folderPath.hasPrefix(targetPath + "/")
            || targetPath.hasPrefix(folderPath + "/")
    }

    /// Sessions that hold every word of `filter` in their title, preview
    /// or workspace folder, ignoring case. A word may be found in any one.
    public static func filter(_ sessions: [VitruvianCodeSessionSummary], by filter: String) -> [VitruvianCodeSessionSummary] {
        let words = filter.lowercased().split(whereSeparator: \.isWhitespace)
        guard !words.isEmpty else { return sessions }
        return sessions.filter { session in
            let haystack = [session.title, session.preview, session.workspace].joined(separator: "\n").lowercased()
            return words.allSatisfy { haystack.contains($0) }
        }
    }

    /// The same session with another title, everything else kept.
    public func retitled(_ newTitle: String) -> VitruvianCodeSessionSummary {
        VitruvianCodeSessionSummary(id: id, title: newTitle, preview: preview, steps: steps, modified: modified,
                                 isArchived: isArchived, workspace: workspace, isPinned: isPinned, isLive: isLive)
    }
}

/// What the user did to sessions in the drawer that no CLI stores: which
/// are pinned and what they were renamed. The app keeps it between launches
/// (`VitruvianCodeHost.sessionPreferences`); `stored` and `init(stored:)` are a
/// property-list form of it under `pinnedKey` and `renamedKey`.
public struct VitruvianCodeSessionPreferences: Codable, Equatable, Sendable {
    public static let pinnedKey = "vitruvianCode.pinnedSessionIDs"
    public static let renamedKey = "vitruvianCode.renamedSessionTitles"

    public var pinnedSessionIDs: Set<String>
    public var renamedSessionTitles: [String: String]

    public init(pinnedSessionIDs: Set<String> = [], renamedSessionTitles: [String: String] = [:]) {
        self.pinnedSessionIDs = pinnedSessionIDs
        self.renamedSessionTitles = renamedSessionTitles
    }

    /// Read back from `stored`'s form; empty for anything it does not hold.
    public init(stored: [String: Any]) {
        self.init(pinnedSessionIDs: Set(stored[Self.pinnedKey] as? [String] ?? []),
                  renamedSessionTitles: stored[Self.renamedKey] as? [String: String] ?? [:])
    }

    /// Property-list values, by key, for an app to save as they are.
    public var stored: [String: Any] {
        [Self.pinnedKey: pinnedSessionIDs.sorted(), Self.renamedKey: renamedSessionTitles]
    }

    public func isPinned(_ id: String) -> Bool { pinnedSessionIDs.contains(id) }

    /// Pins the session, or unpins it if it was pinned.
    public mutating func togglePin(_ id: String) {
        if pinnedSessionIDs.remove(id) == nil { pinnedSessionIDs.insert(id) }
    }

    /// Gives the session `title`; an empty one puts back the CLI's own.
    public mutating func rename(id: String, to title: String) {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            renamedSessionTitles.removeValue(forKey: id)
        } else {
            renamedSessionTitles[id] = trimmed
        }
    }

    /// The sessions with their pins and new titles, pinned ones first and
    /// each group in the order it came.
    public func apply(to sessions: [VitruvianCodeSessionSummary]) -> [VitruvianCodeSessionSummary] {
        let marked = sessions.map { session -> VitruvianCodeSessionSummary in
            var result = renamedSessionTitles[session.id].map(session.retitled) ?? session
            result.isPinned = pinnedSessionIDs.contains(session.id)
            return result
        }
        return marked.filter(\.isPinned) + marked.filter { !$0.isPinned }
    }
}

/// A reply split into prose and fenced code, the way the chat draws it.
public enum VitruvianCodeReplyBlock: Equatable, Sendable {
    /// Markdown prose, drawn with inline formatting.
    case text(String)
    /// A fenced code block; `language` is the word after the fence, if any.
    case code(language: String?, body: String)

    /// Splits on ``` fences. An unclosed fence (a reply still streaming)
    /// is code up to the end.
    public static func parse(_ reply: String) -> [VitruvianCodeReplyBlock] {
        var blocks: [VitruvianCodeReplyBlock] = []
        var prose: [String] = []
        var code: [String]?
        var language: String?
        func flushProse() {
            let text = prose.joined(separator: "\n").trimmingCharacters(in: .newlines)
            if !text.isEmpty { blocks.append(.text(text)) }
            prose = []
        }
        for line in reply.components(separatedBy: "\n") {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") {
                if let open = code {
                    blocks.append(.code(language: language, body: open.joined(separator: "\n")))
                    code = nil
                    language = nil
                } else {
                    flushProse()
                    let tag = trimmed.dropFirst(3).trimmingCharacters(in: .whitespaces)
                    language = tag.isEmpty ? nil : tag
                    code = []
                }
            } else if code != nil {
                code?.append(line)
            } else {
                prose.append(line)
            }
        }
        if let open = code { blocks.append(.code(language: language, body: open.joined(separator: "\n"))) }
        flushProse()
        return blocks
    }
}

/// Structured Markdown block elements parsed from prose.
public enum VitruvianCodeMarkdownBlock: Equatable, Sendable {
    case heading(level: Int, text: String)
    case bulletItem(text: String)
    case numberedItem(number: String, text: String)
    case blockquote(text: String)
    case divider
    case paragraph(text: String)
    /// A GitHub-style pipe table.
    case table(headers: [String], rows: [[String]])

    /// Parses a markdown text string into structured blocks.
    public static func parse(_ text: String) -> [VitruvianCodeMarkdownBlock] {
        var blocks: [VitruvianCodeMarkdownBlock] = []
        var paragraphLines: [String] = []
        var quoteLines: [String] = []

        func flushQuote() {
            guard !quoteLines.isEmpty else { return }
            let joined = quoteLines.joined(separator: "\n").trimmingCharacters(in: .newlines)
            if !joined.isEmpty {
                blocks.append(.blockquote(text: joined))
            }
            quoteLines = []
        }

        func flushParagraph() {
            guard !paragraphLines.isEmpty else { return }
            let joined = paragraphLines.joined(separator: "\n").trimmingCharacters(in: .newlines)
            if !joined.isEmpty {
                blocks.append(.paragraph(text: joined))
            }
            paragraphLines = []
        }

        func flushAll() {
            flushQuote()
            flushParagraph()
        }

        let lines = text.components(separatedBy: "\n")
        var index = 0
        while index < lines.count {
            let line = lines[index]
            index += 1
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            // A table is a header row, a delimiter row with as many cells,
            // then every following row that still has a pipe in it.
            if index < lines.count, let headers = tableCells(trimmed),
                let delimiter = tableCells(lines[index].trimmingCharacters(in: .whitespaces)),
                delimiter.count == headers.count, delimiter.allSatisfy(isDelimiterCell)
            {
                flushAll()
                index += 1
                var rows: [[String]] = []
                while index < lines.count {
                    let rowLine = lines[index].trimmingCharacters(in: .whitespaces)
                    guard !rowLine.isEmpty, let cells = tableCells(rowLine) else { break }
                    var row = Array(cells.prefix(headers.count))
                    while row.count < headers.count { row.append("") }
                    rows.append(row)
                    index += 1
                }
                blocks.append(.table(headers: headers, rows: rows))
                continue
            }
            if trimmed.isEmpty {
                flushAll()
            } else if isDivider(trimmed) {
                flushAll()
                blocks.append(.divider)
            } else if let (level, headingText) = parseHeading(trimmed) {
                flushAll()
                blocks.append(.heading(level: level, text: headingText))
            } else if let bullet = parseBullet(trimmed) {
                flushAll()
                blocks.append(.bulletItem(text: bullet))
            } else if let (num, itemText) = parseNumbered(trimmed) {
                flushAll()
                blocks.append(.numberedItem(number: num, text: itemText))
            } else if isBlockquote(trimmed) {
                flushParagraph()
                quoteLines.append(blockquoteContent(trimmed))
            } else {
                flushQuote()
                paragraphLines.append(trimmed)
            }
        }
        flushAll()
        return blocks
    }

    /// The cells of a pipe-table row, trimmed, or nil when the line has no
    /// unescaped pipe. The leading and trailing pipes are optional, and
    /// `\|` is a pipe inside a cell.
    static func tableCells(_ trimmed: String) -> [String]? {
        var cells: [String] = []
        var current = ""
        var sawPipe = false
        var escaped = false
        for character in trimmed {
            if escaped {
                // Only `\|` is unescaped here; any other escape is left for
                // the inline Markdown to read.
                current.append(character == "|" ? "|" : "\\\(character)")
                escaped = false
            } else if character == "\\" {
                escaped = true
            } else if character == "|" {
                sawPipe = true
                cells.append(current)
                current = ""
            } else {
                current.append(character)
            }
        }
        if escaped { current.append("\\") }
        guard sawPipe else { return nil }
        cells.append(current)
        if trimmed.hasPrefix("|") { cells.removeFirst() }
        if trimmed.hasSuffix("|") && !trimmed.hasSuffix("\\|") && !cells.isEmpty { cells.removeLast() }
        guard !cells.isEmpty else { return nil }
        return cells.map { $0.trimmingCharacters(in: .whitespaces) }
    }

    /// A delimiter-row cell: dashes, with a colon at either end for alignment.
    private static func isDelimiterCell(_ cell: String) -> Bool {
        var body = Substring(cell)
        if body.hasPrefix(":") { body = body.dropFirst() }
        if body.hasSuffix(":") { body = body.dropLast() }
        return !body.isEmpty && body.allSatisfy { $0 == "-" }
    }

    private static func isDivider(_ trimmed: String) -> Bool {
        let stripped = trimmed.filter { !$0.isWhitespace }
        guard stripped.count >= 3 else { return false }
        return stripped.allSatisfy { $0 == "-" }
            || stripped.allSatisfy { $0 == "*" }
            || stripped.allSatisfy { $0 == "_" }
    }

    private static func parseHeading(_ trimmed: String) -> (level: Int, text: String)? {
        guard trimmed.hasPrefix("#") else { return nil }
        var level = 0
        var index = trimmed.startIndex
        while index < trimmed.endIndex && trimmed[index] == "#" {
            level += 1
            index = trimmed.index(after: index)
        }
        guard level >= 1 && level <= 6, index < trimmed.endIndex, trimmed[index] == " " || trimmed[index] == "\t" else {
            return nil
        }
        let headingText = String(trimmed[index...]).trimmingCharacters(in: .whitespaces)
        return (level, headingText)
    }

    private static func parseBullet(_ trimmed: String) -> String? {
        if trimmed.hasPrefix("- ") || trimmed.hasPrefix("* ") || trimmed.hasPrefix("+ ") {
            return String(trimmed.dropFirst(2)).trimmingCharacters(in: .whitespaces)
        }
        return nil
    }

    private static func parseNumbered(_ trimmed: String) -> (number: String, text: String)? {
        var digits = ""
        var index = trimmed.startIndex
        while index < trimmed.endIndex && trimmed[index].isNumber {
            digits.append(trimmed[index])
            index = trimmed.index(after: index)
        }
        guard !digits.isEmpty, index < trimmed.endIndex else { return nil }
        let delimiter = trimmed[index]
        guard delimiter == "." || delimiter == ")" else { return nil }
        index = trimmed.index(after: index)
        guard index < trimmed.endIndex, trimmed[index] == " " || trimmed[index] == "\t" else { return nil }
        while index < trimmed.endIndex && (trimmed[index] == " " || trimmed[index] == "\t") {
            index = trimmed.index(after: index)
        }
        let itemText = String(trimmed[index...]).trimmingCharacters(in: .whitespaces)
        return (digits, itemText)
    }

    private static func isBlockquote(_ trimmed: String) -> Bool {
        trimmed.hasPrefix("> ") || trimmed == ">"
    }

    private static func blockquoteContent(_ trimmed: String) -> String {
        if trimmed.hasPrefix("> ") {
            return String(trimmed.dropFirst(2)).trimmingCharacters(in: .whitespaces)
        } else if trimmed == ">" {
            return ""
        }
        return trimmed
    }
}

