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

/// "This Vitruvian Speaker's long-lived process is alive": an exclusive BSD
/// `flock` on a file of its own (the extension's `<data>/running.lock`),
/// held for as long as that process runs.
///
/// The kernel lets go of a `flock` when the process ends, however it ends,
/// so a crash or a kill never leaves the lock looking held. Another process
/// (a Stop hook, `--say`) asks `isHeld(at:)` before raising a speaker's
/// volume that only the live process would put back.
///
/// A `flock` belongs to an open file description, so a check in the same
/// process as the holder still sees it held.
public final class LiveLock: @unchecked Sendable {
    public let url: URL
    private let lock = NSLock()
    private var fd: Int32

    private init(url: URL, fd: Int32) {
        self.url = url
        self.fd = fd
    }

    deinit { release() }

    /// How many more times `hold` tries, and how long it waits between.
    /// `isHeld` takes the lock for a moment to look; a process starting in
    /// that moment would otherwise be refused. A real holder keeps it, so
    /// it is still refused, about a quarter of a second later.
    static let retries = 10
    static let retryWait: useconds_t = 25_000

    /// Takes the lock at `url`, creating its folder and the file (0600) if
    /// need be. Throws `EWOULDBLOCK` when another holder has it: there is
    /// one live process per side. A lock taken only for a look is waited
    /// out (`retries`).
    public static func hold(at url: URL) throws -> LiveLock {
        try hold(at: url, retries: retries, wait: retryWait, onBusy: { _ in })
    }

    /// `hold` with its wait made visible, for tests. `onBusy(n)` is called
    /// each time the lock is found taken, as try number `n` (1, 2, ...),
    /// just before the wait. A test lets go of its own lock there, so the
    /// retry is exercised without a timer.
    static func hold(
        at url: URL, retries: Int, wait: useconds_t, onBusy: (Int) -> Void
    ) throws -> LiveLock {
        try FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let fd = open(url.path, O_RDWR | O_CREAT | O_CLOEXEC, 0o600)
        guard fd >= 0 else { throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO) }
        var tries = 0
        while !tryLock(fd) {
            let code = errno
            guard code == EWOULDBLOCK, tries < retries else {
                close(fd)
                throw POSIXError(POSIXErrorCode(rawValue: code) ?? .EWOULDBLOCK)
            }
            tries += 1
            onBusy(tries)
            usleep(wait)
        }
        return LiveLock(url: url, fd: fd)
    }

    /// Lets go. The process ending does the same.
    public func release() {
        lock.lock()
        defer { lock.unlock() }
        guard fd >= 0 else { return }
        flock(fd, LOCK_UN)
        close(fd)
        fd = -1
    }

    /// Whether some process holds the lock at `url`. Takes a shared lock
    /// without waiting, and lets go at once if it could: a holder's
    /// exclusive lock refuses it, while two lookers at the same moment do
    /// not refuse each other, so neither mistakes the other for a holder.
    /// No file means no holder; the file is never created here.
    public static func isHeld(at url: URL) -> Bool {
        let fd = open(url.path, O_RDONLY | O_CLOEXEC)
        guard fd >= 0 else { return false }
        defer { close(fd) }
        while flock(fd, LOCK_SH | LOCK_NB) != 0 {
            if errno == EINTR { continue }
            return errno == EWOULDBLOCK
        }
        flock(fd, LOCK_UN)
        return false
    }

    /// A non-blocking exclusive lock, retried on a signal.
    private static func tryLock(_ fd: Int32) -> Bool {
        while flock(fd, LOCK_EX | LOCK_NB) != 0 {
            guard errno == EINTR else { return false }
        }
        return true
    }
}

/// The live lock for a process that may start while the old one is still
/// exiting (#3357). It tries at start, waiting out a look (`LiveLock.hold`);
/// a process refused then tries again, without waiting, each time it is
/// asked (`holds()`, on the five-second role tick). So once the old process
/// has gone, this one takes the lock and reads chat, with no restart.
///
/// `onTaken` runs once, on the call that first takes the lock: what only
/// the live process does (listening for the hook's runs).
public final class LiveLockKeeper: @unchecked Sendable {
    public let url: URL
    private let lock = NSLock()
    private var held: LiveLock?
    private let onTaken: () -> Void

    /// Tries once now (`LiveLock.hold`, with its short wait), and runs
    /// `onTaken` if that takes the lock.
    public convenience init(url: URL, onTaken: @escaping () -> Void) {
        self.init(url: url, first: { try? LiveLock.hold(at: url) }, onTaken: onTaken)
    }

    /// `init(url:onTaken:)` with the first try given, for tests: they
    /// cannot wait out a holder in another process.
    init(url: URL, first: () -> LiveLock?, onTaken: @escaping () -> Void) {
        self.url = url
        self.onTaken = onTaken
        held = first()
        if held != nil { onTaken() }
    }

    /// Whether this process holds the lock, trying once more, without
    /// waiting, if it does not.
    public func holds() -> Bool {
        lock.lock()
        if held != nil {
            lock.unlock()
            return true
        }
        held = try? LiveLock.hold(at: url, retries: 0, wait: 0, onBusy: { _ in })
        let taken = held != nil
        lock.unlock()
        if taken { onTaken() }
        return taken
    }
}
