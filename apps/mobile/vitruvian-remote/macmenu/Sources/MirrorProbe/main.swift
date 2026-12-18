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

// mirror-probe: one live phone-mirroring session from the command line, for
// checking PhoneMirror against a real phone without installing the menu app
// or the extension (docs/phone-mirror.md).
//
//   bazel run --config=macos-app //apps/mobile/vitruvian-remote/macmenu:mirror-probe -- [seconds] [paired model]
//
// It opens the mirror window, tries to show the phone's app grid, keeps the
// window open for `seconds` (default 10), then closes it and reports each step.

import Foundation
import RemoteMenuCore

let args = Array(CommandLine.arguments.dropFirst())
let seconds = args.first.flatMap(UInt32.init) ?? 10
let model = args.count > 1 ? args[1] : nil
let log = URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Library/Logs/vitruvian-remote-mirror.log")
// Under `bazel run` the window and the jar are this probe's runfiles.
var env = ProcessInfo.processInfo.environment
func runfile(_ name: String) -> String? {
    let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath).deletingLastPathComponent()
    let walker = FileManager.default.enumerator(at: root, includingPropertiesForKeys: nil)
    while let url = walker?.nextObject() as? URL {
        if url.lastPathComponent == name { return url.resolvingSymlinksInPath().path }
    }
    return nil
}
if env["VITRUVIAN_PHONE_MIRROR"] == nil, let window = runfile("vitruvian-phone-mirror") { env["VITRUVIAN_PHONE_MIRROR"] = window }
if env["VITRUVIAN_SCRCPY_SERVER"] == nil, let jar = runfile("scrcpy-server") { env["VITRUVIAN_SCRCPY_SERVER"] = jar }
let mirror = PhoneMirror(logURL: log, env: env)

let began = Date()
let started = mirror.start(pairedModel: model)
print("start: \(started.message) [\(String(format: "%.1f", Date().timeIntervalSince(began)))s]")
guard case .started = started else { exit(1) }
print("start again: \(mirror.start(pairedModel: model).message)")
print("show apps: \(mirror.showApps().message)")
sleep(seconds)
mirror.stop()
sleep(2)
print("stopped: \(mirror.isRunning ? "still running" : "closed")")
print("log: \(log.path)")
exit(mirror.isRunning ? 1 : 0)
