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

import ApplicationServices
import Foundation

/// The Automation (Apple Events) permission for one target app. Kept apart
/// from the checks because the same call can also make macOS ask.
enum AppleEventsPermission {
    /// `AEDeterminePermissionToAutomateTarget` for any event to the app with
    /// `bundleID`. It can block, so never call it on the main actor. With
    /// `askUserIfNeeded` false it never prompts.
    static func status(bundleID: String, askUserIfNeeded: Bool) -> PermissionStatus {
        var target = AEAddressDesc()
        let bytes = Array(bundleID.utf8)
        let created = bytes.withUnsafeBytes { buffer in
            AECreateDesc(DescType(typeApplicationBundleID), buffer.baseAddress, buffer.count, &target)
        }
        guard created == noErr else { return .unknown }
        defer { AEDisposeDesc(&target) }
        let result = AEDeterminePermissionToAutomateTarget(
            &target, AEEventClass(typeWildCard), AEEventID(typeWildCard), askUserIfNeeded)
        return PermissionStatus(appleEventResult: result)
    }
}

extension PermissionStatus {
    /// Maps an `AEDeterminePermissionToAutomateTarget` result. A target that
    /// isn't running (`procNotFound`) and any other error read as unknown.
    init(appleEventResult result: OSStatus) {
        switch Int(result) {
        case Int(noErr): self = .granted
        case errAEEventNotPermitted: self = .denied
        case errAEEventWouldRequireUserConsent: self = .notDetermined
        default: self = .unknown
        }
    }
}
