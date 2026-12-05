// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! How long vrelay may take to stop, as one budget.
//!
//! launchd sends SIGTERM and, `ExitTimeOut` seconds later, SIGKILL (the plist
//! in `scripts/` sets it). Everything vrelay does between the two has to fit,
//! or the agent is killed in the middle of it: waiting for running calls,
//! sending their results, closing dialogs, stopping desktop-commander. Each of
//! those has its own bound; this module holds the numbers side by side so a
//! test can add them up, and a watchdog that ends the process at the budget
//! whatever any one of them does.

use std::time::Duration;

/// The whole stop, from SIGTERM to exit. Past it the watchdog ends the process.
pub const STOP_SECS: u64 = 22;
/// How long the watchdog gives the kill of desktop-commander before it exits
/// anyway.
pub const WATCHDOG_KILL_SECS: u64 = 1;
/// What launchd allows after SIGTERM: the `ExitTimeOut` the shipped plist sets; the
/// budget is shorter than this, so vrelay is never killed in the middle of its
/// own stop.
pub const EXIT_TIMEOUT_SECS: u64 = 30;
/// Waiting for running calls and for the relay to acknowledge their results
/// ([`crate::link::Timing::drain_wait`]).
pub const DRAIN_SECS: u64 = 10;
/// Sending whatever is still queued once the wait is over
/// ([`crate::link::Timing::flush_wait`]).
pub const FLUSH_SECS: u64 = 2;
/// Open dialogs and call tasks, after the link is down (`main.rs`).
pub const RUNTIME_SHUTDOWN_SECS: u64 = 2;
/// desktop-commander: asked to quit, then SIGTERM, then SIGKILL
/// ([`crate::bridge::Bridge::stop`] blocks for up to about this long).
pub const BRIDGE_STOP_SECS: u64 = 6;

// The steps of a stop fit the budget, and the budget fits launchd's limit with
// room to spare. Checked when this is compiled: change one number without the
// others and vrelay does not build.
const _: () =
    assert!(DRAIN_SECS + FLUSH_SECS + RUNTIME_SHUTDOWN_SECS + BRIDGE_STOP_SECS <= STOP_SECS);
const _: () = assert!(STOP_SECS + WATCHDOG_KILL_SECS + 5 <= EXIT_TIMEOUT_SECS);

/// For tests of the real binary only: the stop budget in milliseconds, in the
/// environment. A test that wants to see the deadline enforced does not wait
/// 22 seconds for it.
pub const BUDGET_ENV: &str = "VRELAY_STOP_BUDGET_MS";

/// The stop budget: [`STOP_SECS`], or what [`BUDGET_ENV`] says if that is
/// shorter (whole milliseconds, at least 1; anything else is ignored). It can
/// only lower the budget: an inherited variable never pushes a stop past
/// launchd's `ExitTimeOut`.
pub fn budget(env: Option<&str>) -> Duration {
    let most = Duration::from_secs(STOP_SECS);
    env.and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|ms| *ms >= 1)
        .map(Duration::from_millis)
        .map_or(most, |asked| asked.min(most))
}

/// The steps of a stop, in the order they run, added up.
pub fn steps_total() -> Duration {
    Duration::from_secs(DRAIN_SECS + FLUSH_SECS + RUNTIME_SHUTDOWN_SECS + BRIDGE_STOP_SECS)
}

/// Runs `at_expiry` once `budget` has passed, on a thread of its own (so a
/// stuck runtime or a blocked call cannot hold it up). `vrelay run` arms it at
/// SIGTERM, with an `at_expiry` that exits the process.
pub fn watchdog(budget: Duration, at_expiry: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new()
        .name("vrelay-stop-watchdog".into())
        .spawn(move || {
            std::thread::sleep(budget);
            at_expiry();
        });
}

/// What the watchdog does when the budget is spent: `kill` (stop
/// desktop-commander's process group) on a thread of its own, given at most
/// `bound`, and then `exit`, whatever `kill` did: finished, hung, or panicked
/// (a poisoned lock, say). The process always ends.
pub fn kill_then_exit(kill: impl FnOnce() + Send + 'static, bound: Duration, exit: impl FnOnce()) {
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let spawned = std::thread::Builder::new()
        .name("vrelay-stop-kill".into())
        .spawn(move || {
            kill();
            let _ = done.send(());
        });
    if spawned.is_ok() {
        // Done, hung past the bound, or panicked (the sender is dropped, which
        // ends the wait at once): all three go on to exit.
        let _ = wait.recv_timeout(bound);
    }
    exit();
}

/// What `vrelay run` does on SIGTERM or Ctrl-C: starts the budget, then tells
/// the link to stop. The budget is armed first, so nothing the stop does can
/// delay it.
pub fn begin_stop(
    stop: &tokio::sync::watch::Sender<bool>,
    budget: Duration,
    at_expiry: impl FnOnce() + Send + 'static,
) {
    watchdog(budget, at_expiry);
    let _ = stop.send(true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::Instant;

    #[test]
    fn the_budget_is_the_documented_one_unless_a_test_says_otherwise() {
        assert_eq!(budget(None), Duration::from_secs(STOP_SECS));
        assert_eq!(budget(Some("750")), Duration::from_millis(750));
        assert_eq!(budget(Some(" 40 ")), Duration::from_millis(40));
        // It only ever lowers the budget.
        let most = Duration::from_secs(STOP_SECS);
        assert_eq!(budget(Some("22000")), most);
        assert_eq!(budget(Some("22001")), most);
        assert_eq!(budget(Some("999999999")), most);
        assert_eq!(budget(Some("18446744073709551615")), most);
        for bad in ["", "0", "-5", "soon", "1.5", "99999999999999999999999"] {
            assert_eq!(budget(Some(bad)), Duration::from_secs(STOP_SECS), "{bad:?}");
        }
    }

    #[test]
    fn the_watchdog_kills_then_exits() {
        let order = Arc::new(Mutex::new(Vec::new()));
        let (o1, o2) = (order.clone(), order.clone());
        kill_then_exit(
            move || o1.lock().unwrap().push("kill"),
            Duration::from_secs(5),
            move || o2.lock().unwrap().push("exit"),
        );
        assert_eq!(*order.lock().unwrap(), ["kill", "exit"]);
    }

    #[test]
    fn the_watchdog_exits_even_if_the_kill_panics() {
        let exited = Arc::new(AtomicBool::new(false));
        let e = exited.clone();
        let began = Instant::now();
        kill_then_exit(
            || {
                // What a poisoned lock does to `unwrap`.
                let m = Arc::new(Mutex::new(0));
                let m2 = m.clone();
                let _ = std::thread::spawn(move || {
                    let _g = m2.lock().unwrap();
                    panic!("poisoned on purpose");
                })
                .join();
                let _ = *m.lock().unwrap();
            },
            Duration::from_secs(30),
            move || e.store(true, Ordering::SeqCst),
        );
        assert!(exited.load(Ordering::SeqCst), "the process did not exit");
        // At once, not after the 30 s bound.
        assert!(
            began.elapsed() < Duration::from_secs(10),
            "{:?}",
            began.elapsed()
        );
    }

    #[test]
    fn the_watchdog_exits_when_the_kill_hangs_and_waits_no_longer_than_its_bound() {
        let exited = Arc::new(AtomicBool::new(false));
        let e = exited.clone();
        let began = Instant::now();
        kill_then_exit(
            || std::thread::sleep(Duration::from_secs(60)),
            Duration::from_millis(300),
            move || e.store(true, Ordering::SeqCst),
        );
        assert!(exited.load(Ordering::SeqCst));
        let took = began.elapsed();
        assert!(took >= Duration::from_millis(250), "{took:?}");
        assert!(
            took < Duration::from_secs(10),
            "{took:?}: it waited for the hung kill"
        );
    }

    #[test]
    fn begin_stop_tells_the_link_to_stop_and_starts_the_budget() {
        let (tx, rx) = tokio::sync::watch::channel(false);
        let (done_tx, done_rx) = mpsc::channel();
        begin_stop(&tx, Duration::from_millis(100), move || {
            let _ = done_tx.send(());
        });
        assert!(*rx.borrow(), "the link was not told to stop");
        done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the budget was not started");
    }

    #[test]
    fn the_watchdog_fires_at_its_budget_while_the_stop_is_stuck() {
        let (tx, rx) = mpsc::channel();
        let began = Instant::now();
        watchdog(Duration::from_millis(150), move || {
            let _ = tx.send(Instant::now());
        });
        // The "stop" is blocked far longer than the budget.
        let stuck = std::thread::spawn(|| std::thread::sleep(Duration::from_secs(20)));
        let fired = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the watchdog did not fire");
        assert!(
            fired - began >= Duration::from_millis(140),
            "{:?}",
            fired - began
        );
        assert!(!stuck.is_finished(), "the stuck step finished by itself");
    }
}
