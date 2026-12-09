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

/// The Finder right-click "Send File via Vitruvian Remote" service.
///
/// The standalone app declares it through `NSServices` in its `Info.plist` and answers
/// it with a Cocoa services provider. The Vitruvian extension has no app bundle of its
/// own, so `vitruvian-remote-agent install-finder-service` writes an Automator
/// `.workflow` into `~/Library/Services` instead. Only one of the two may exist at a
/// time or Finder shows the item twice: the standalone app removes the workflow on launch.
public enum FinderService: Sendable {
    public static let workflowName = "Send File via Vitruvian Remote.workflow"
    /// Marker file in the config dir: its presence means "do not auto-install the workflow".
    public static let optOutFileName = "finder-service-disabled"
    /// Set to `1` to keep the extension from touching `~/Library/Services` at all.
    public static let skipEnvironmentKey = "VITRUVIAN_REMOTE_SKIP_FINDER_SERVICE"

    private static let scratchPrefixes = [
        "/tmp", "/private/tmp", "/var/folders", "/private/var/folders", "/private/var/tmp",
    ]

    public static func defaultServicesDirectory(
        home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> URL {
        home.appendingPathComponent("Library/Services", isDirectory: true)
    }

    public static func workflowURL(servicesDir: URL = defaultServicesDirectory()) -> URL {
        servicesDir.appendingPathComponent(workflowName, isDirectory: true)
    }

    public static func isInstalled(servicesDir: URL = defaultServicesDirectory()) -> Bool {
        FileManager.default.fileExists(atPath: workflowURL(servicesDir: servicesDir).path)
    }

    public static func isOptedOut(configDir: URL) -> Bool {
        FileManager.default.fileExists(atPath: configDir.appendingPathComponent(optOutFileName).path)
    }

    /// True when a `VitruvianRemote.app` bundle exists on disk (which registers `NSServices`
    /// in Finder). An agent-only standalone install (`~/.local/bin/vitruvian-remote-agent`
    /// without `.app`) does not provide `NSServices`, so the extension still needs `.workflow`.
    public static func isStandaloneAppBundleInstalled(
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        fileExists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }
    ) -> Bool {
        RemoteCoexistence.defaultAppBundlePaths(home: home).contains(where: fileExists)
    }

    /// Resolves which `RemoteProfile` owns the running agent for Finder Services:
    /// when `remote_door.json` picks `.extension` and the extension is installed, returns
    /// the extension profile so `send-file` uses its `configDir` and `token`; otherwise
    /// falls back to `appProfile`.
    public static func resolveActiveProfile(
        appProfile: RemoteProfile,
        choice: RemoteChoice? = nil,
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        extensionInstalled: ((RemoteChoice) -> Bool)? = nil
    ) -> RemoteProfile {
        let resolvedChoice = choice ?? RemoteChoiceFile.read(at: appProfile.choiceFileURL)
        let isExtInstalled = extensionInstalled ?? { RemoteCoexistence.isExtensionInstalled(choice: $0) }
        guard resolvedChoice.chosen == .extension,
              isExtInstalled(resolvedChoice),
              let ext = RemoteCoexistence.extensionProfile(
                  from: resolvedChoice,
                  home: home,
                  choiceFileURL: appProfile.choiceFileURL
              )
        else {
            return appProfile
        }
        return ext
    }

    /// True only for the extension door, with no standalone app installed, no opt-out,
    /// and a real (non-scratch) home directory.
    public static func shouldAutoInstallWorkflow(
        door: RemoteProfile.Door,
        standaloneAppInstalled: Bool,
        optedOut: Bool,
        environment: [String: String] = ProcessInfo.processInfo.environment
    ) -> Bool {
        guard door == .extension, !standaloneAppInstalled, !optedOut else { return false }
        if environment[skipEnvironmentKey] == "1" { return false }
        let home = environment["HOME"] ?? FileManager.default.homeDirectoryForCurrentUser.path
        if isScratchPath(home) { return false }
        if let toolHome = environment["REMOTETOOL_HOME"], isScratchPath(toolHome) { return false }
        return true
    }

    static func isScratchPath(_ path: String) -> Bool {
        var prefixes = scratchPrefixes
        let tmp = NSTemporaryDirectory()
        if !tmp.isEmpty { prefixes.append(tmp) }
        let normalized = normalize(path)
        for raw in prefixes {
            let prefix = normalize(raw)
            if normalized == prefix || normalized.hasPrefix(prefix + "/") { return true }
        }
        return false
    }

    /// Textual only (no filesystem lookups, so it behaves the same whether or not the
    /// path exists): collapses `.`/`..`, drops trailing slashes and the `/private` alias.
    private static func normalize(_ path: String) -> String {
        var out = (path as NSString).standardizingPath
        while out.count > 1, out.hasSuffix("/") { out.removeLast() }
        if out.hasPrefix("/private/") { out.removeFirst("/private".count) }
        return out
    }

    /// Local file paths on `pasteboard`, in order and without duplicates: file URLs first,
    /// then `NSFilenamesPboardType`, then plain text that names a file that exists.
    public static func extractFilePaths(from pasteboard: NSPasteboard) -> [String] {
        var seen = Set<String>()
        var paths: [String] = []
        func add(_ path: String) {
            if seen.insert(path).inserted { paths.append(path) }
        }

        let urls = pasteboard.readObjects(
            forClasses: [NSURL.self],
            options: [.urlReadingFileURLsOnly: true]
        ) as? [URL] ?? []
        for url in urls { add(url.path) }

        let filenamesType = NSPasteboard.PasteboardType("NSFilenamesPboardType")
        if let names = pasteboard.propertyList(forType: filenamesType) as? [String] {
            for name in names { add(name) }
        }

        let textTypes: [NSPasteboard.PasteboardType] = [
            .string, NSPasteboard.PasteboardType("public.plain-text"), .fileURL,
        ]
        for type in textTypes {
            guard let text = pasteboard.string(forType: type) else { continue }
            for line in text.split(whereSeparator: \.isNewline) {
                if let path = filePath(fromText: String(line)) { add(path) }
            }
        }
        return paths
    }

    private static func filePath(fromText raw: String) -> String? {
        let text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.hasPrefix("file://") {
            guard let url = URL(string: text), url.isFileURL else { return nil }
            return url.path
        }
        guard text.hasPrefix("/"), FileManager.default.fileExists(atPath: text) else { return nil }
        return text
    }
}
