// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

// Checks, against the live internet, what the unit tests check against
// fixtures: the app's own update check (`UpdateService`) finds the newest
// release and the universal disk image, and every link on Settings > About
// opens. With --verify-download it also downloads that image and checks it
// the way the installer does before it swaps anything.
//
//   bazel run --config=macos-app //apps/desktop/vitruvian-atrium:release_feed_check
//   bazel run --config=macos-app //apps/desktop/vitruvian-atrium:release_feed_check -- --verify-download
//   bazel run --config=macos-app //apps/desktop/vitruvian-atrium:release_feed_check -- --beta --verify-download
//
// A bare binary reports its version as "dev", which every release is newer
// than, so the check always names the newest stable release.
//
// The update check must not depend on api.github.com, whose 60 unsigned
// requests an hour are shared by everything on the network. So this prints
// how many of them are left, answers any request the check makes there as
// "limit reached" (as if they were all spent, whatever the real count), and
// lists every request the check made.

import Foundation
import VitruvianAtriumCore
import VitruvianAtriumServices

let verifyDownload = CommandLine.arguments.contains("--verify-download")
let checkBeta = CommandLine.arguments.contains("--beta")
/// The newest stable release on the day this check was written.
let oldestAcceptable = "3.52.1"
var failures = 0

func report(_ passed: Bool, _ line: String) {
    print("\(passed ? "PASS" : "FAIL")  \(line)")
    if !passed { failures += 1 }
}

/// Waits on a background request without blocking the main queue's work.
func wait(until done: () -> Bool, seconds: TimeInterval) {
    let deadline = Date().addingTimeInterval(seconds)
    while !done(), Date() < deadline {
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
    }
}

func status(of url: URL) -> Int {
    var request = URLRequest(url: url)
    request.httpMethod = "HEAD"
    nonisolated(unsafe) var code = 0
    nonisolated(unsafe) var finished = false
    URLSession.shared.dataTask(with: request) { _, response, _ in
        code = (response as? HTTPURLResponse)?.statusCode ?? 0
        finished = true
    }.resume()
    wait(until: { finished }, seconds: 20)
    return code
}

@discardableResult
func run(_ tool: String, _ arguments: [String]) -> (status: Int32, output: String) {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: tool)
    process.arguments = arguments
    let pipe = Pipe()
    process.standardOutput = pipe
    process.standardError = pipe
    do { try process.run() } catch { return (-1, "\(error)") }
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    process.waitUntilExit()
    return (process.terminationStatus, String(decoding: data, as: UTF8.self))
}

/// Every request the update check makes, and what came back.
nonisolated final class RequestLog: @unchecked Sendable {
    private let lock = NSLock()
    private var lines: [(host: String, line: String)] = []
    func add(_ request: URLRequest, _ outcome: String) {
        let host = request.url?.host ?? "?"
        lock.withLock { lines.append((host, "\(request.httpMethod ?? "GET") \(request.url?.absoluteString ?? "?") -> \(outcome)")) }
    }
    var entries: [(host: String, line: String)] { lock.withLock { lines } }
}

/// What api.github.com says about this network's unsigned quota. Asking
/// does not spend any of it.
func apiQuota() -> String {
    var request = URLRequest(url: URL(string: "https://api.github.com/rate_limit")!)
    request.setValue("VitruvianAtrium-release-feed-check", forHTTPHeaderField: "User-Agent")
    nonisolated(unsafe) var text = "unknown"
    nonisolated(unsafe) var finished = false
    URLSession.shared.dataTask(with: request) { data, _, _ in
        if let data,
           let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let core = (json["resources"] as? [String: Any])?["core"] as? [String: Any],
           let remaining = core["remaining"] as? Int, let limit = core["limit"] as? Int,
           let reset = core["reset"] as? Double {
            let at = DateFormatter.localizedString(from: Date(timeIntervalSince1970: reset),
                                                   dateStyle: .none, timeStyle: .medium)
            text = "\(remaining) of \(limit) left, resets at \(at)"
        }
        finished = true
    }.resume()
    wait(until: { finished }, seconds: 20)
    return text
}

let log = RequestLog()
let transport: VitruvianAtriumReleases.Transport = { request in
    if request.url?.host == "api.github.com" {
        log.add(request, "refused here: 403, no requests left")
        return VitruvianAtriumReleases.Reply(status: 403, headers: ["x-ratelimit-remaining": "0"])
    }
    do {
        let reply = try await VitruvianAtriumReleases.live(request)
        let length = reply.header("Content-Length").map { ", Content-Length \($0)" } ?? ""
        log.add(request, "HTTP \(reply.status), \(reply.body.count) bytes\(length)")
        return reply
    } catch {
        log.add(request, "error: \(error.localizedDescription)")
        throw error
    }
}

MainActor.assumeIsolated {
    print("api.github.com unsigned quota for this network: \(apiQuota())")
    print("\nUpdate check (\(checkBeta ? "rolling beta" : "UpdateService"), live, with api.github.com answered as limit reached)")
    var offered: (version: String, url: URL, expectedCommit: String?, expectedChannel: String?)?
    let started = Date()
    if checkBeta {
        nonisolated(unsafe) var result: Result<VitruvianAtriumReleases.Found, VitruvianAtriumReleases.Failure>?
        nonisolated(unsafe) var notes: String?
        Task {
            let found = await VitruvianAtriumReleases.findNewest(includeBetas: true, transport: transport)
            if case let .success(release) = found {
                notes = await VitruvianAtriumReleases.releaseNotes(for: release, transport: transport)
            }
            result = found
        }
        wait(until: { result != nil }, seconds: 45)
        print(String(format: "  the check took %.1f s", Date().timeIntervalSince(started)))
        for entry in log.entries { print("  \(entry.line)") }
        report(!log.entries.isEmpty && !log.entries.contains { $0.host == "api.github.com" },
               "the check made no request to api.github.com")
        report(log.entries.first?.host == "github.com"
               && log.entries.first?.line.hasPrefix("POST \(VitruvianAtriumReleases.tagListURL.absoluteString)") == true,
               "its first request lists the tags from git")
        switch result {
        case let .success(found):
            report(found.tag == VitruvianAtriumReleases.betaTag,
                   "rolling beta tag is \(found.tag) (version \(found.version))")
            report(found.commit != nil && !(found.commit?.isEmpty ?? true),
                   "rolling beta resolves commit \(found.commit ?? "none")")
            if let url = found.diskImageURL, let bundleVersion = found.bundleVersion {
                report(url == VitruvianAtriumReleases.betaDiskImageURL,
                       "it would download \(url.absoluteString)")
                offered = (bundleVersion, url, found.commit, "beta")
            } else {
                report(false, "it found no rolling beta disk image or bundle version")
            }
            let text = notes ?? ""
            report(!text.isEmpty,
                   "it has the release notes: \(text.split(separator: "\n").first.map(String.init) ?? "none")")
        case let .failure(failure):
            report(false, "the beta check failed with \(failure)")
        case nil:
            report(false, "the beta check timed out")
        }
    } else {
        let service = UpdateService(transport: transport)
        service.check(manual: true)
        wait(until: { service.state != .checking }, seconds: 45)
        print(String(format: "  the check took %.1f s", Date().timeIntervalSince(started)))
        for entry in log.entries { print("  \(entry.line)") }
        report(!log.entries.isEmpty && !log.entries.contains { $0.host == "api.github.com" },
               "the check made no request to api.github.com")
        report(log.entries.first?.host == "github.com"
               && log.entries.first?.line.hasPrefix("POST \(VitruvianAtriumReleases.tagListURL.absoluteString)") == true,
               "its first request lists the tags from git")
        switch service.state {
        case let .available(version):
            report(!UpdateServiceSupport.isNewer(oldestAcceptable, than: version),
                   "newest stable release is \(version) (\(oldestAcceptable) or newer expected)")
            if let url = service.downloadURL {
                report(url.lastPathComponent == VitruvianAtriumReleases.diskImageName(version: version),
                       "it would download \(url.absoluteString)")
                offered = (version, url, nil, nil)
            } else {
                report(false, "it found no disk image to download")
            }
            let notes = service.availableNotes ?? ""
            report(!notes.isEmpty,
                   "it has the release notes: \(notes.split(separator: "\n").first.map(String.init) ?? "none")")
        default:
            report(false, "the check ended as \(service.state)")
        }
    }

    print("\nSettings > About links")
    for (name, url) in [("View on GitHub", AppInfo.repositoryURL), ("Website", AppInfo.websiteURL),
                        ("Price list", AgentPriceSource.remote)] {
        let code = status(of: url)
        report(code == 200, "\(name): HTTP \(code)  \(url.absoluteString)")
    }

    guard verifyDownload, let offered else { return }
    print("\nThe download, checked as the installer checks it")
    let folder = FileManager.default.temporaryDirectory
        .appendingPathComponent("release-feed-check-\(UUID().uuidString)", isDirectory: true)
    try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    let image = folder.appendingPathComponent(offered.url.lastPathComponent)
    nonisolated(unsafe) var saved = false
    URLSession.shared.downloadTask(with: offered.url) { location, _, _ in
        if let location { saved = (try? FileManager.default.moveItem(at: location, to: image)) != nil }
    }.resume()
    wait(until: { saved }, seconds: 600)
    report(saved, "downloaded \(image.lastPathComponent)")
    guard saved else { return }
    let received = ((try? FileManager.default.attributesOfItem(atPath: image.path))?[.size] as? NSNumber)?.int64Value
    let advertised = log.entries.first { $0.line.hasPrefix("HEAD ") }?.line
        .components(separatedBy: "Content-Length ").last.flatMap { Int64($0) }
    report(received != nil && received == advertised,
           "it is \(received.map(String.init) ?? "?") bytes, the size the HEAD request gave (\(advertised.map(String.init) ?? "none"))")

    let imageCheck = run("/usr/bin/codesign",
                         ["-v", "--strict", "-R=\(UpdateInstallerSupport.diskImageRequirement)", image.path])
    report(imageCheck.status == 0,
           "the disk image is signed by Vitruvian Atrium's team (installer step fail-dmg-verify) \(imageCheck.output.trimmingCharacters(in: .whitespacesAndNewlines))")

    let mount = folder.appendingPathComponent("mount", isDirectory: true)
    try? FileManager.default.createDirectory(at: mount, withIntermediateDirectories: true)
    let attach = run("/usr/bin/hdiutil", ["attach", image.path, "-nobrowse", "-readonly", "-quiet",
                                          "-mountpoint", mount.path])
    report(attach.status == 0, "the disk image mounts")
    guard attach.status == 0 else { return }
    defer { run("/usr/bin/hdiutil", ["detach", mount.path, "-quiet", "-force"]) }
    let app = mount.appendingPathComponent("Vitruvian Atrium.app")
    let plist = NSDictionary(contentsOf: app.appendingPathComponent("Contents/Info.plist"))
    let bundleVersion = plist?["CFBundleShortVersionString"] as? String
    report(bundleVersion == offered.version,
           "the app inside is version \(bundleVersion ?? "none") (installer step fail-version)")
    if let expectedCommit = offered.expectedCommit {
        let bundleCommit = plist?["VitruvianAtriumReleaseCommit"] as? String
        report(bundleCommit == expectedCommit,
               "the app inside stamps commit \(bundleCommit ?? "none") (expected \(expectedCommit))")
    }
    if let expectedChannel = offered.expectedChannel {
        let bundleChannel = plist?["VitruvianAtriumReleaseChannel"] as? String
        report(bundleChannel == expectedChannel,
               "the app inside stamps channel \(bundleChannel ?? "none") (expected \(expectedChannel))")
    }
    let appCheck = run("/usr/bin/codesign",
                       ["-v", "--deep", "--strict", "-R=\(UpdateInstallerSupport.appRequirement)", app.path])
    report(appCheck.status == 0,
           "the app is signed by Vitruvian Atrium's team (installer step fail-verify) \(appCheck.output.trimmingCharacters(in: .whitespacesAndNewlines))")
    let gatekeeper = run("/usr/sbin/spctl", ["-a", "-t", "exec", "-vv", app.path])
    report(gatekeeper.status == 0,
           "Gatekeeper accepts the app (installer step fail-verify): \(gatekeeper.output.trimmingCharacters(in: .whitespacesAndNewlines))")
    let universal = run("/usr/bin/lipo", ["-archs", app.appendingPathComponent("Contents/MacOS/VitruvianAtrium").path])
    report(universal.output.contains("x86_64") && universal.output.contains("arm64"),
           "the app is universal: \(universal.output.trimmingCharacters(in: .whitespacesAndNewlines))")
}

print(failures == 0 ? "\nRELEASE FEED CHECK OK" : "\nRELEASE FEED CHECK FAILED (\(failures))")
exit(failures == 0 ? 0 : 1)
