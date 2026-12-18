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

// vitruvian-phone-mirror: Vitruvian Remote's phone mirror window
// (docs/phone-mirror.md). PhoneMirror starts it, from the menu app or the
// Atrium extension:
//
//   vitruvian-phone-mirror --adb <path> --serial <serial> [--title <name>]
//                          [--server <scrcpy-server jar>] [--package <phone app id>]
//                          [--mode phone_screen|hidden_screen]
//
// It prints the phone server's log on stdout (PhoneMirror reads the active
// screen's id from it) and exits when the window closes or on SIGTERM.

import AppKit
import MirrorKit
import RemoteMenuCore

setvbuf(stdout, nil, _IOLBF, 0)
// If whoever started us goes away, writing our log to its closed pipe must
// not kill us before the session is torn down (tunnels removed, server ended).
signal(SIGPIPE, SIG_IGN)

func argument(_ name: String) -> String? {
    let args = CommandLine.arguments
    guard let i = args.firstIndex(of: name), i + 1 < args.count else { return nil }
    return args[i + 1]
}

func fail(_ message: String) -> Never {
    print("ERROR: \(message)")
    exit(2)
}

guard let adbPath = argument("--adb"), let serial = argument("--serial") else {
    fail("usage: vitruvian-phone-mirror --adb <path> --serial <serial> [--title <name>] [--server <jar>] [--package <id>] [--mode phone_screen|hidden_screen]")
}
let executableDirectory = URL(fileURLWithPath: CommandLine.arguments[0]).resolvingSymlinksInPath().deletingLastPathComponent()
let env = ProcessInfo.processInfo.environment
let jarPath = argument("--server") ?? env["VITRUVIAN_SCRCPY_SERVER"]
let jar = jarPath.map { URL(fileURLWithPath: $0) }
    ?? MirrorServer.jarCandidates(executableDirectory: executableDirectory).first { FileManager.default.fileExists(atPath: $0.path) }
guard let jar else { fail("the scrcpy-server \(MirrorServer.version) jar is missing beside \(executableDirectory.path)") }

let displayOverride = argument("--display") ?? env["VITRUVIAN_MIRROR_DISPLAY"] ?? ""
let mode = MirrorWindowPreferences.resolveDisplayMode(argument: argument("--mode"), env: env)
let options = WindowOptions(
    adb: URL(fileURLWithPath: adbPath),
    serial: serial,
    title: argument("--title") ?? "Phone",
    jar: jar,
    phonePackage: argument("--package") ?? PhoneMirrorPlan.phonePackage(env: env),
    display: displayOverride,
    mode: mode
)

let app = NSApplication.shared
app.setActivationPolicy(.regular)
let controller = MirrorWindowController(options: options)
app.delegate = controller

signal(SIGTERM, SIG_IGN)
let terminate = DispatchSource.makeSignalSource(signal: SIGTERM, queue: .main)
terminate.setEventHandler { NSApp.terminate(nil) }
terminate.resume()

app.run()
