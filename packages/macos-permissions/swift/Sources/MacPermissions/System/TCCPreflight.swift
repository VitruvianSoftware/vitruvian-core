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

import Darwin
import Foundation

/// Reads macOS privacy status through the private TCC framework, without ever
/// showing a prompt, and finds the process macOS holds responsible for this one.
///
/// Both lookups are optional: if the framework or symbol is missing on some
/// future macOS, the answer is `.unknown` / `nil`, never a crash.
public enum TCCPreflight {
    private typealias PreflightFunction = @convention(c) (CFString, CFDictionary?) -> Int32
    private typealias ResponsibleFunction = @convention(c) (pid_t) -> pid_t

    // Static lets are initialised once, lazily and thread-safely.
    private static let preflight: PreflightFunction? = {
        guard let handle = dlopen("/System/Library/PrivateFrameworks/TCC.framework/TCC", RTLD_NOW),
            let symbol = dlsym(handle, "TCCAccessPreflight")
        else { return nil }
        return unsafeBitCast(symbol, to: PreflightFunction.self)
    }()

    private static let responsible: ResponsibleFunction? = {
        // (void *)-2 is Darwin's RTLD_DEFAULT; Swift doesn't export it, and the value isn't portable.
        guard let symbol = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "responsibility_get_pid_responsible_for_pid")
        else { return nil }
        return unsafeBitCast(symbol, to: ResponsibleFunction.self)
    }()

    /// The status of a TCC service such as `kTCCServiceSystemPolicyAllFiles`.
    /// Never prompts. macOS answers "denied" for a service name it does not know.
    public static func status(service: String) -> PermissionStatus {
        guard let preflight else { return .unknown }
        return PermissionStatus(preflightValue: preflight(service as CFString, nil))
    }

    /// The executable path of the process macOS counts as responsible for `pid`:
    /// the app whose name appears in System Settings. Nil if it can't be found.
    public static func responsibleProcessPath(for pid: pid_t = getpid()) -> String? {
        guard let responsible else { return nil }
        let responsiblePID = responsible(pid)
        guard responsiblePID > 0 else { return nil }
        var buffer = [CChar](repeating: 0, count: 4 * Int(MAXPATHLEN))
        let length = proc_pidpath(responsiblePID, &buffer, UInt32(buffer.count))
        guard length > 0 else { return nil }
        return String(decoding: buffer[..<Int(length)].map { UInt8(bitPattern: $0) }, as: UTF8.self)
    }
}
