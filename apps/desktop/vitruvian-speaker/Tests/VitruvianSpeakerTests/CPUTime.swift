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
import Testing

/// How much processor time `work` took on this thread: the work the code
/// did, not how long a busy Mac took to get round to it. A speed test that
/// read the wall clock failed when other processes had the cores (a 0.5 s
/// limit read 0.55 s with the suite run five times at once beside 16 busy
/// loops); time spent waiting for a core is not counted here. `work` must
/// run on this thread, as synchronous code does.
func cpuTime(_ work: () -> Void) -> Duration {
    let start = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
    work()
    let end = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
    return .nanoseconds(Int64(end - start))
}

@Suite struct CPUTimeTests {
    /// Waiting is not working: a thread that sleeps uses no processor time,
    /// which is what a busy Mac's waiting for a core looks like too.
    @Test func timeSpentWaitingIsNotCounted() {
        let took = cpuTime { usleep(300_000) }
        #expect(took < .milliseconds(100), "\(took) counted for a 0.3 s sleep")
    }

    /// Work is counted.
    @Test func workIsCounted() {
        var sum = 0.0
        let took = cpuTime {
            for i in 0..<200_000 { sum += sin(Double(i)) }
        }
        #expect(sum.isFinite)
        #expect(took > .zero)
    }
}
