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

/// The pure parts of phone mirroring: where the tools are, what ADB and the mirror server
/// print, and the arguments we run them with. Kept free of processes so the
/// tests pin them (docs/phone-mirror.md explains the feature).
public enum PhoneMirrorPlan {
    /// The phone app's id. A side-by-side development build of the phone app
    /// (`:app_dev`, docs/phone-mirror.md) is reached by setting
    /// `VITRUVIAN_REMOTE_PHONE_PACKAGE`.
    public static let defaultPhonePackage = "dev.vitruvian.remote"

    public static func phonePackage(env: [String: String]) -> String {
        let configured = env["VITRUVIAN_REMOTE_PHONE_PACKAGE"]?.trimmingCharacters(in: .whitespaces) ?? ""
        return configured.isEmpty ? defaultPhonePackage : configured
    }

    /// The phone app's mirror home screen, started on the hidden display.
    /// Must match `MirrorHomeActivity.COMPONENT` in the Android app.
    public static let gridComponent = "dev.vitruvian.remote/.mirror.MirrorHomeActivity"

    /// The grid in the phone app `package` (its classes keep their names in
    /// a development build with another id).
    public static func gridComponent(package: String) -> String {
        package == defaultPhonePackage ? gridComponent : "\(package)/dev.vitruvian.remote.mirror.MirrorHomeActivity"
    }

    /// Remote's own mirror window, which replaced scrcpy's (docs/phone-mirror.md).
    public static let windowProgram = "vitruvian-phone-mirror"

    public static let installCommand = "brew install --cask android-platform-tools"

    /// Where the window program sits: beside the running program (the
    /// extension's `bin/`), in the app bundle's `Contents/Helpers`, or where
    /// `VITRUVIAN_PHONE_MIRROR` says (a development run).
    public static func windowCandidates(executableDirectory: URL?, bundleURL: URL?, env: [String: String]) -> [URL] {
        var out: [URL] = []
        if let configured = env["VITRUVIAN_PHONE_MIRROR"], !configured.isEmpty {
            out.append(URL(fileURLWithPath: configured))
        }
        if let dir = executableDirectory { out.append(dir.appendingPathComponent(windowProgram)) }
        if let bundle = bundleURL { out.append(bundle.appendingPathComponent("Contents/Helpers/\(windowProgram)")) }
        return out
    }

    /// The window's arguments.
    public static func windowArguments(adb: String, serial: String, title: String, package: String) -> [String] {
        ["--adb", adb, "--serial", serial, "--title", title, "--package", package]
    }

    /// Where adb usually lives. A GUI app doesn't get the shell's
    /// PATH, so we look in the known places instead of relying on it.
    public static func candidates(tool: String, home: String, env: [String: String]) -> [String] {
        var dirs = ["/opt/homebrew/bin", "/usr/local/bin", "\(home)/.local/bin"]
        if tool == "adb" {
            for key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
                if let root = env[key], !root.isEmpty { dirs.append("\(root)/platform-tools") }
            }
            dirs.append("\(home)/Library/Android/sdk/platform-tools")
        }
        return dirs.map { "\($0)/\(tool)" }
    }

    public static func locate(tool: String, home: String, env: [String: String], isExecutable: (String) -> Bool) -> URL? {
        candidates(tool: tool, home: home, env: env).first(where: isExecutable).map { URL(fileURLWithPath: $0) }
    }

    /// The devices in `adb devices -l` output, in order.
    public static func parseDevices(_ output: String) -> [AdbDevice] {
        output.split(whereSeparator: \.isNewline).compactMap { raw in
            let line = raw.trimmingCharacters(in: .whitespaces)
            if line.isEmpty || line.hasPrefix("List of devices") || line.hasPrefix("*") { return nil }
            let fields = line.split(whereSeparator: { $0 == " " || $0 == "\t" }).map(String.init)
            guard fields.count >= 2 else { return nil }
            let model = fields.dropFirst(2).first { $0.hasPrefix("model:") }.map { String($0.dropFirst("model:".count)) }
            return AdbDevice(serial: fields[0], state: fields[1], model: model)
        }
    }

    /// The `host:port` of each phone advertising Wireless debugging
    /// (`_adb-tls-connect._tcp`) in `adb mdns services` output.
    public static func parseConnectTargets(_ output: String) -> [String] {
        output.split(whereSeparator: \.isNewline).compactMap { line in
            guard line.contains("_adb-tls-connect._tcp") else { return nil }
            let last = line.split(whereSeparator: { $0 == " " || $0 == "\t" }).last.map(String.init)
            guard let target = last, target.contains(":") else { return nil }
            return target
        }
    }

    public enum Pick: Equatable {
        case device(AdbDevice)
        case none
        /// Several ready devices and none is the paired phone: the models, for the message.
        case ambiguous([String])
    }

    /// Which device to mirror: the paired phone when ADB sees it, otherwise the
    /// only ready device. Never a guess between several.
    public static func pick(_ devices: [AdbDevice], pairedModel: String?) -> Pick {
        let ready = devices.filter { $0.state == "device" }
        if let paired = pairedModel.map(normalizedModel), !paired.isEmpty,
           let match = ready.first(where: { $0.model.map(normalizedModel) == paired }) {
            return .device(match)
        }
        switch ready.count {
        case 0: return .none
        case 1: return .device(ready[0])
        default: return .ambiguous(ready.map { $0.model.map(displayModel) ?? $0.serial })
        }
    }

    /// `adb` reports "Pixel_11_Pro_Fold"; the phone app reports "Pixel 11 Pro Fold".
    static func normalizedModel(_ model: String) -> String {
        model.replacingOccurrences(of: " ", with: "_").lowercased()
    }

    static func displayModel(_ model: String) -> String {
        model.replacingOccurrences(of: "_", with: " ")
    }

    /// The hidden display's id from the mirror server's log line
    /// `[server] INFO: New display: 1080x2342/390 (id=12)`.
    public static func displayID(inLog line: String) -> Int? {
        guard let range = line.range(of: "New display:") else { return nil }
        let rest = line[range.upperBound...]
        guard let idRange = rest.range(of: "(id=") else { return nil }
        let digits = rest[idRange.upperBound...].prefix { $0.isNumber }
        return Int(digits)
    }

    public static func showAppsArguments(serial: String, displayID: Int) -> [String] {
        ["-s", serial, "shell", "am", "start", "--display", String(displayID), "-n", gridComponent]
    }

    /// `am start` exits 0 even when the activity doesn't exist; it says so on its output.
    public static func showAppsSucceeded(_ output: String) -> Bool {
        !output.contains("Error") && !output.contains("does not exist")
    }

    /// The app whose activity is on top of display `displayID`, from
    /// `adb shell dumpsys activity activities`: the first
    /// `topResumedActivity=ActivityRecord{… u0 <package>/…}` in that
    /// display's section. Nil when the display is missing or shows nothing.
    public static func topPackage(onDisplay displayID: Int, inActivities output: String) -> String? {
        var inSection = false
        for raw in output.split(whereSeparator: \.isNewline) {
            let line = raw.trimmingCharacters(in: .whitespaces)
            if line.hasPrefix("Display #") {
                if inSection { return nil }
                inSection = line.hasPrefix("Display #\(displayID) ")
                continue
            }
            guard inSection, line.hasPrefix("topResumedActivity=") || line.hasPrefix("ResumedActivity:") else { continue }
            return packageOfActivityRecord(line)
        }
        return nil
    }

    /// `ActivityRecord{61997277 u0 com.android.settings/.Settings t5318}` → `com.android.settings`.
    static func packageOfActivityRecord(_ line: String) -> String? {
        guard let open = line.range(of: "ActivityRecord{") else { return nil }
        let fields = line[open.upperBound...].split(separator: " ")
        guard fields.count >= 3, let slash = fields[2].firstIndex(of: "/") else { return nil }
        let package = String(fields[2][..<slash])
        return package.isEmpty ? nil : package
    }

    /// The launcher activity of a package, from
    /// `cmd package resolve-activity --brief -a MAIN -c LAUNCHER <package>`:
    /// its last line, `com.android.settings/.Settings`. Nil for "No activity found".
    public static func launcherComponent(fromResolve output: String) -> String? {
        let last = output.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }
            .last { !$0.isEmpty }
        guard let component = last, component.contains("/"), !component.contains(" ") else { return nil }
        return component
    }

    public static func resolveLauncherArguments(serial: String, package: String) -> [String] {
        ["-s", serial, "shell", "cmd", "package", "resolve-activity", "--brief",
         "-a", "android.intent.action.MAIN", "-c", "android.intent.category.LAUNCHER", package]
    }

    public static func startOnDisplayArguments(serial: String, displayID: Int, component: String) -> [String] {
        ["-s", serial, "shell", "am", "start", "--display", String(displayID), "-n", component]
    }

    /// "192.168.1.5:37123 123456" (the phone's *Pair device with pairing code*
    /// screen shows both) into the address and the code.
    public static func parsePairing(_ text: String) -> (hostPort: String, code: String)? {
        let parts = text.split(whereSeparator: { $0 == " " || $0 == "\t" || $0 == "," }).map(String.init)
        guard let hostPort = parts.first(where: { $0.contains(":") }),
              let code = parts.first(where: { $0.count == 6 && $0.allSatisfy(\.isNumber) })
        else { return nil }
        return (hostPort, code)
    }
}

public struct AdbDevice: Equatable, Sendable {
    public var serial: String
    public var state: String
    public var model: String?

    public init(serial: String, state: String, model: String?) {
        self.serial = serial
        self.state = state
        self.model = model
    }
}

/// Runs one phone-mirroring session at a time: finds adb and the phone,
/// starts Remote's mirror window, and opens the phone app's grid on the
/// hidden screen.
///
/// Every call blocks (each ADB step is bounded by `Runner.runSync`), so the
/// menu app calls it off the main thread; the extension's loop calls it directly.
public final class PhoneMirror: @unchecked Sendable {
    public enum Outcome: Equatable {
        case started(String)
        case alreadyRunning
        case failed(String)

        public var message: String {
            switch self {
            case .started(let m): return m
            case .alreadyRunning: return "Phone mirroring is already open."
            case .failed(let m): return m
            }
        }
    }

    private let logURL: URL
    private let home: String
    private let env: [String: String]
    private let lock = NSLock()
    private var process: Process?
    private var serial: String?
    private var displayID: Int?
    private var adbURL: URL?
    private var lastLogLines: [String] = []
    private let findTool: (@Sendable (String) -> URL?)?

    /// `findTool` replaces the search for adb and the mirror window; tests
    /// pass one that finds nothing, so nothing they press reaches a real phone.
    public init(logURL: URL, home: String = NSHomeDirectory(), env: [String: String] = ProcessInfo.processInfo.environment,
                findTool: (@Sendable (String) -> URL?)? = nil) {
        self.logURL = logURL
        self.home = home
        self.env = env
        self.findTool = findTool
    }

    public var isRunning: Bool {
        lock.lock(); defer { lock.unlock() }
        return process?.isRunning ?? false
    }

    private func tool(_ name: String) -> URL? {
        if let findTool { return findTool(name) }
        if name == PhoneMirrorPlan.windowProgram {
            return PhoneMirrorPlan.windowCandidates(
                executableDirectory: Bundle.main.executableURL?.resolvingSymlinksInPath().deletingLastPathComponent(),
                bundleURL: Bundle.main.bundleURL, env: env
            ).first { FileManager.default.isExecutableFile(atPath: $0.path) }
        }
        return PhoneMirrorPlan.locate(tool: name, home: home, env: env) { FileManager.default.isExecutableFile(atPath: $0) }
    }

    /// Start mirroring, or bring the open window forward.
    public func start(pairedModel: String?) -> Outcome {
        if let pid = runningPID() {
            NSRunningApplication(processIdentifier: pid)?.activate()
            return .alreadyRunning
        }
        guard let adb = tool("adb") else {
            return .failed("Phone mirroring needs adb. Install it in Terminal: \(PhoneMirrorPlan.installCommand)")
        }
        guard let window = tool(PhoneMirrorPlan.windowProgram) else {
            return .failed("This copy of Vitruvian Remote is missing its phone mirror window. Reinstall it to mirror the phone.")
        }

        let device: AdbDevice
        switch findPhone(adb: adb, pairedModel: pairedModel) {
        case .device(let d): device = d
        case .none:
            return .failed("No phone found. On the phone, turn on Settings → System → Developer options → Wireless debugging. The first time on this Mac, use Pair Phone for Mirroring.")
        case .ambiguous(let models):
            return .failed("Several Android devices are connected (\(models.joined(separator: ", "))) and none is the paired phone. Disconnect the others and try again.")
        }

        let title = device.model.map(PhoneMirrorPlan.displayModel) ?? "Phone"
        let p = Process()
        p.executableURL = window
        p.arguments = PhoneMirrorPlan.windowArguments(adb: adb.path, serial: device.serial, title: title,
                                                      package: PhoneMirrorPlan.phonePackage(env: env))
        p.environment = env
        let pipe = Pipe()
        p.standardOutput = pipe
        p.standardError = pipe
        let log = openLog()
        pipe.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let data = handle.availableData
            guard !data.isEmpty else { handle.readabilityHandler = nil; return }
            log?.write(data)
            self?.consume(String(decoding: data, as: UTF8.self))
        }
        p.terminationHandler = { [weak self] _ in
            try? log?.close()
            self?.clearSession()
        }

        lock.lock()
        serial = device.serial
        displayID = nil
        adbURL = adb
        lastLogLines = []
        lock.unlock()
        do {
            try p.run()
        } catch {
            return .failed("Could not open the mirror window: \(error.localizedDescription)")
        }
        lock.lock(); process = p; lock.unlock()

        // Wait for the hidden screen (or an early exit) so the result is honest.
        let deadline = Date().addingTimeInterval(20)
        while Date() < deadline {
            if let id = currentDisplayID() {
                switch showApps(displayID: id) {
                case .failed(let m): return .started("Mirroring \(title). \(m)")
                default: return .started("Mirroring \(title) while it stays locked.")
                }
            }
            if !p.isRunning { break }
            usleep(100_000)
        }
        if !p.isRunning {
            return .failed("The mirror window closed: \(lastError() ?? "see \(logURL.path)")")
        }
        return .started("Mirroring \(title).")
    }

    /// Bring the phone app's grid back on the hidden screen (Home there shows
    /// only wallpaper).
    public func showApps() -> Outcome {
        guard let id = currentDisplayID() else { return .failed("Phone mirroring isn't open.") }
        return showApps(displayID: id)
    }

    private func showApps(displayID: Int) -> Outcome {
        lock.lock()
        let adb = adbURL, serial = serial
        lock.unlock()
        guard let adb, let serial else { return .failed("Phone mirroring isn't open.") }
        let res = Runner.runSync(adb, PhoneMirrorPlan.startOnDisplayArguments(
            serial: serial, displayID: displayID,
            component: PhoneMirrorPlan.gridComponent(package: PhoneMirrorPlan.phonePackage(env: env))))
        if res.succeeded, PhoneMirrorPlan.showAppsSucceeded(res.output) {
            return .started("Showing the phone's apps.")
        }
        return .failed("The phone's app grid needs the latest Vitruvian Remote on the phone; update it there.")
    }

    public func stop() {
        lock.lock(); let p = process; lock.unlock()
        p?.terminate()
    }

    /// Opens `package` on the mirror's hidden screen, starting the mirror
    /// first when it isn't open: how a clicked phone notification opens.
    ///
    /// `exact` gets the hidden screen's id and asks the phone to open the
    /// notification itself there (the conversation it is about, as a tap
    /// would). Android can refuse that silently, so the Mac then checks which
    /// app is on top of the hidden screen, and when it is not `package` it
    /// opens the app's main screen there instead.
    public func openApp(package: String, appName: String, pairedModel: String?,
                        exact: ((Int) -> Bool)?) -> Outcome {
        let name = appName.isEmpty ? package : appName
        if !isRunning {
            if case .failed(let why) = start(pairedModel: pairedModel) { return .failed(why) }
        } else if let pid = runningPID() {
            NSRunningApplication(processIdentifier: pid)?.activate()
        }
        guard let id = currentDisplayID() else { return .failed("Phone mirroring isn't open.") }
        lock.lock()
        let adb = adbURL, serial = serial
        lock.unlock()
        guard let adb, let serial else { return .failed("Phone mirroring isn't open.") }

        if let exact, exact(id) {
            for _ in 0..<12 {
                let top = PhoneMirrorPlan.topPackage(onDisplay: id,
                                                     inActivities: Runner.runSync(adb, ["-s", serial, "shell", "dumpsys", "activity", "activities"]).output)
                if top == package { return .started("Opened \(name) on the phone mirror.") }
                usleep(250_000)
            }
        }
        let resolved = Runner.runSync(adb, PhoneMirrorPlan.resolveLauncherArguments(serial: serial, package: package))
        guard let component = PhoneMirrorPlan.launcherComponent(fromResolve: resolved.output) else {
            return .failed("\(name) has no screen to open on the phone mirror.")
        }
        let started = Runner.runSync(adb, PhoneMirrorPlan.startOnDisplayArguments(serial: serial, displayID: id, component: component))
        guard started.succeeded, PhoneMirrorPlan.showAppsSucceeded(started.output) else {
            return .failed("Couldn't open \(name) on the phone mirror.")
        }
        return .started("Opened \(name) on the phone mirror.")
    }

    /// Pair this Mac's ADB with the phone, once (Wireless debugging → Pair
    /// device with pairing code).
    public func pair(hostPort: String, code: String) -> Outcome {
        guard let adb = tool("adb") else {
            return .failed("Pairing needs adb. Install it in Terminal: \(PhoneMirrorPlan.installCommand)")
        }
        let res = Runner.runSync(adb, ["pair", hostPort, code])
        if res.succeeded, res.output.contains("Successfully paired") {
            return .started("Paired. Choose Mirror Phone to start.")
        }
        let reason = res.output.split(whereSeparator: \.isNewline).last.map(String.init) ?? "no answer from the phone"
        return .failed("Pairing failed: \(reason)")
    }

    private func findPhone(adb: URL, pairedModel: String?) -> PhoneMirrorPlan.Pick {
        let first = PhoneMirrorPlan.pick(PhoneMirrorPlan.parseDevices(Runner.runSync(adb, ["devices", "-l"]).output), pairedModel: pairedModel)
        if case .none = first {
            // Nothing connected yet: connect to any phone advertising Wireless
            // debugging on the network, then look again.
            for target in PhoneMirrorPlan.parseConnectTargets(Runner.runSync(adb, ["mdns", "services"]).output) {
                _ = Runner.runSync(adb, ["connect", target])
            }
            return PhoneMirrorPlan.pick(PhoneMirrorPlan.parseDevices(Runner.runSync(adb, ["devices", "-l"]).output), pairedModel: pairedModel)
        }
        return first
    }

    private func consume(_ chunk: String) {
        lock.lock(); defer { lock.unlock() }
        for line in chunk.split(whereSeparator: \.isNewline) {
            let s = String(line)
            if displayID == nil, let id = PhoneMirrorPlan.displayID(inLog: s) { displayID = id }
            lastLogLines.append(s)
        }
        if lastLogLines.count > 40 { lastLogLines.removeFirst(lastLogLines.count - 40) }
    }

    private func lastError() -> String? {
        lock.lock(); defer { lock.unlock() }
        return lastLogLines.last { $0.contains("ERROR") } ?? lastLogLines.last
    }

    private func currentDisplayID() -> Int? {
        lock.lock(); defer { lock.unlock() }
        return (process?.isRunning ?? true) ? displayID : nil
    }

    private func runningPID() -> pid_t? {
        lock.lock(); defer { lock.unlock() }
        guard let p = process, p.isRunning else { return nil }
        return p.processIdentifier
    }

    private func clearSession() {
        lock.lock(); defer { lock.unlock() }
        process = nil
        displayID = nil
    }

    private func openLog() -> FileHandle? {
        let fm = FileManager.default
        try? fm.createDirectory(at: logURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        if !fm.fileExists(atPath: logURL.path) { fm.createFile(atPath: logURL.path, contents: nil) }
        let h = try? FileHandle(forWritingTo: logURL)
        _ = try? h?.seekToEnd()
        h?.write(Data("--- \(Date()) mirror session\n".utf8))
        return h
    }
}
