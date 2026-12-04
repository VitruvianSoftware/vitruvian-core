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

/// One process, told apart from any later one given the same id.
///
/// macOS hands a process id out again once its process has ended and been
/// reaped, so an id alone can name a different program by the time it is
/// used. The id with the moment the kernel started the process cannot:
/// a new process at that id has a later start.
public struct ProcessIdentity: Equatable, Sendable {
    public let pid: Int32
    /// When the kernel started it, in seconds since 1970, to the
    /// microsecond (`kinfo_proc.p_starttime`).
    public let started: Double

    public init(pid: Int32, started: Double) {
        self.pid = pid
        self.started = started
    }

    /// The process at `pid` now; nil when there is none, when it has ended
    /// and only waits to be reaped (a zombie: it runs nothing), or when the
    /// id is not a real one.
    public static func of(_ pid: Int32) -> ProcessIdentity? {
        guard pid > 0 else { return nil }
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.stride
        var mib: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, pid]
        guard sysctl(&mib, u_int(mib.count), &info, &size, nil, 0) == 0, size > 0,
              info.kp_proc.p_pid == pid, info.kp_proc.p_stat != SZOMB else { return nil }
        let start = info.kp_proc.p_un.__p_starttime
        return ProcessIdentity(pid: pid, started: Double(start.tv_sec) + Double(start.tv_usec) / 1_000_000)
    }

    /// Whether this same process is still there: the id is in use, and by
    /// a process started at the same moment.
    public var isRunning: Bool { Self.of(pid) == self }
}
