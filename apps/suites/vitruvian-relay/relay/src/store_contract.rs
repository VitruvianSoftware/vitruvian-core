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

//! The rules every [`Store`] must keep, as one body of checks. The unit test
//! runs it against [`crate::store::MemStore`]; the Postgres test
//! (`tests/store_pg.rs`, a `service_test` over a real database) runs it
//! against [`crate::store::PgStore`]. Test support only: nothing in the server
//! calls it.
//!
//! It uses owners and ids of its own (random), but `purge` counts rows in the
//! whole table, so give it a database that nothing else is writing to.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::devices::NewDevice;
use crate::random_id;
use crate::store::{ActivityRow, Store, StoreError, MAX_DEVICES_PER_USER};

fn new_device(owner: &str, name: &str, key_byte: u8) -> NewDevice {
    NewDevice {
        device_id: random_id(),
        owner_sub: owner.to_string(),
        name: name.to_string(),
        public_key_ed25519: [key_byte; 32],
    }
}

/// A call row at `UNIX_EPOCH + secs` (far in the past, so `purge` can take
/// exactly these).
fn activity(owner: &str, device: &str, tool: &str, secs: u64) -> ActivityRow {
    ActivityRow {
        at: UNIX_EPOCH + Duration::from_secs(secs),
        owner_sub: owner.to_string(),
        device_id: device.to_string(),
        client_id: "claude".into(),
        tool: tool.to_string(),
        arg_bytes: Some(10),
        result_bytes: Some(20),
        duration_ms: Some(30),
        outcome: "ok".into(),
    }
}

pub async fn store_contract(store: &dyn Store) {
    let alice = format!("alice-{}", random_id());
    let bob = format!("bob-{}", random_id());

    // --- insert, get, devices_of
    assert_eq!(store.device("nope").await, Ok(None));
    assert_eq!(store.devices_of(&alice).await, Ok(vec![]));
    let d1 = new_device(&alice, "Work Mac", 1);
    let r1 = store.insert_device(&d1).await.unwrap();
    assert_eq!(
        (
            r1.device_id.as_str(),
            r1.owner_sub.as_str(),
            r1.name.as_str(),
            r1.public_key_ed25519,
            r1.last_seen,
            r1.revoked
        ),
        (
            d1.device_id.as_str(),
            alice.as_str(),
            "Work Mac",
            [1; 32],
            None,
            false
        )
    );
    let recent = SystemTime::now() - Duration::from_secs(300);
    assert!(r1.created_at > recent, "created_at is set by the store");
    assert_eq!(store.device(&d1.device_id).await, Ok(Some(r1.clone())));
    let d2 = new_device(&alice, "Home Mac", 2);
    store.insert_device(&d2).await.unwrap();
    let mine = store.devices_of(&alice).await.unwrap();
    assert_eq!(
        mine.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
        ["Work Mac", "Home Mac"],
        "oldest first"
    );
    assert_eq!(store.devices_of(&bob).await, Ok(vec![]));
    // The same id twice is its own error, not "unavailable" and not a panic.
    assert_eq!(store.insert_device(&d1).await, Err(StoreError::DuplicateId));
    assert_eq!(
        store.devices_of(&alice).await.unwrap().len(),
        2,
        "the refused one added nothing"
    );

    // --- rename, only by the owner
    assert_eq!(
        store.rename(&d1.device_id, &alice, "Office").await,
        Ok(true)
    );
    assert_eq!(
        store.rename(&d1.device_id, &bob, "Mine now").await,
        Ok(false)
    );
    assert_eq!(store.rename("nope", &alice, "x").await, Ok(false));
    let renamed = store.device(&d1.device_id).await.unwrap().unwrap();
    assert_eq!(renamed.name, "Office");

    // --- replace_key, only by the owner
    assert_eq!(
        store.replace_key(&d1.device_id, &bob, [9; 32]).await,
        Ok(false),
        "someone else's device is not theirs to rekey"
    );
    assert_eq!(
        store
            .device(&d1.device_id)
            .await
            .unwrap()
            .unwrap()
            .public_key_ed25519,
        [1; 32]
    );
    assert_eq!(
        store.replace_key(&d1.device_id, &alice, [7; 32]).await,
        Ok(true)
    );
    assert_eq!(
        store
            .device(&d1.device_id)
            .await
            .unwrap()
            .unwrap()
            .public_key_ed25519,
        [7; 32]
    );
    assert_eq!(store.replace_key("nope", &alice, [7; 32]).await, Ok(false));

    // --- touch_seen
    let seen = SystemTime::now() - Duration::from_secs(60);
    store.touch_seen(&d1.device_id, seen).await.unwrap();
    let got = store
        .device(&d1.device_id)
        .await
        .unwrap()
        .unwrap()
        .last_seen;
    let got = got.expect("last_seen is set");
    // Postgres keeps microseconds.
    let off = got
        .duration_since(seen)
        .unwrap_or_else(|e| e.duration())
        .as_millis();
    assert!(off < 5, "last_seen is the time given ({off} ms off)");
    store.touch_seen("nope", seen).await.unwrap();
    // An older time arriving late (writes made at once land in any order)
    // does not move "last seen" back; a newer one does.
    store
        .touch_seen(&d1.device_id, seen - Duration::from_secs(600))
        .await
        .unwrap();
    let after_older = store
        .device(&d1.device_id)
        .await
        .unwrap()
        .unwrap()
        .last_seen
        .expect("still set");
    assert_eq!(after_older, got, "an older time moved last_seen back");
    let newer = seen + Duration::from_secs(30);
    store.touch_seen(&d1.device_id, newer).await.unwrap();
    let after_newer = store
        .device(&d1.device_id)
        .await
        .unwrap()
        .unwrap()
        .last_seen
        .unwrap();
    let off = after_newer
        .duration_since(newer)
        .unwrap_or_else(|e| e.duration())
        .as_millis();
    assert!(off < 5, "a newer time is taken ({off} ms off)");

    // --- revoke: only by the owner, and then invisible
    assert_eq!(store.revoke(&d2.device_id, &bob).await, Ok(false));
    assert_eq!(
        store
            .device(&d2.device_id)
            .await
            .unwrap()
            .map(|d| d.revoked),
        Some(false)
    );
    assert_eq!(
        store.revoked_device(&d2.device_id).await,
        Ok(None),
        "a registered device is not a revoked one"
    );
    assert_eq!(store.revoked_device("nope").await, Ok(None));
    assert_eq!(store.revoke(&d2.device_id, &alice).await, Ok(true));
    assert_eq!(store.device(&d2.device_id).await, Ok(None));
    let gone = store.revoked_device(&d2.device_id).await.unwrap().unwrap();
    assert_eq!(
        (gone.owner_sub.as_str(), gone.revoked),
        (alice.as_str(), true),
        "a revoked device can still be looked up, as revoked"
    );
    assert_eq!(
        store.devices_of(&alice).await.unwrap().len(),
        1,
        "a revoked device is not listed"
    );
    assert_eq!(
        store.revoke(&d2.device_id, &alice).await,
        Ok(false),
        "already revoked"
    );
    assert_eq!(
        store.insert_device(&d2).await,
        Err(StoreError::DuplicateId),
        "a revoked device keeps its id"
    );
    assert_eq!(store.rename(&d2.device_id, &alice, "x").await, Ok(false));
    assert_eq!(
        store.replace_key(&d2.device_id, &alice, [3; 32]).await,
        Ok(false)
    );

    // --- the sixth device: refused, and a revoked one does not count
    for i in 0..(MAX_DEVICES_PER_USER - 1) {
        store
            .insert_device(&new_device(&alice, &format!("extra {i}"), 4))
            .await
            .unwrap();
    }
    assert_eq!(
        store.devices_of(&alice).await.unwrap().len(),
        MAX_DEVICES_PER_USER
    );
    assert_eq!(
        store
            .insert_device(&new_device(&alice, "one too many", 5))
            .await,
        Err(StoreError::TooManyDevices)
    );
    // Someone else is not held to Alice's count.
    store
        .insert_device(&new_device(&bob, "Bob's Mac", 6))
        .await
        .unwrap();
    assert_eq!(store.revoke(&d1.device_id, &alice).await, Ok(true));
    store
        .insert_device(&new_device(&alice, "after a revoke", 5))
        .await
        .unwrap();

    // --- activity: newest first, limit, per device, per owner
    let dev_a = d1.device_id.as_str();
    let dev_b = d2.device_id.as_str();
    for (dev, tool, secs) in [
        (dev_a, "t1", 1000),
        (dev_b, "t2", 3000),
        (dev_a, "t3", 2000),
    ] {
        store
            .record_activity(&activity(&alice, dev, tool, secs))
            .await
            .unwrap();
    }
    store
        .record_activity(&activity(&bob, "bobs", "secret-free", 2500))
        .await
        .unwrap();
    let tools = |rows: &[ActivityRow]| rows.iter().map(|r| r.tool.clone()).collect::<Vec<_>>();
    assert_eq!(
        tools(&store.activity_of(&alice, None, 10).await.unwrap()),
        ["t2", "t3", "t1"]
    );
    assert_eq!(
        tools(&store.activity_of(&alice, None, 2).await.unwrap()),
        ["t2", "t3"],
        "limit"
    );
    assert_eq!(
        tools(&store.activity_of(&alice, Some(dev_a), 10).await.unwrap()),
        ["t3", "t1"],
        "one device"
    );
    assert_eq!(store.activity_of(&alice, None, 0).await, Ok(vec![]));
    assert_eq!(
        tools(&store.activity_of(&bob, None, 10).await.unwrap()),
        ["secret-free"],
        "nobody sees another person's calls"
    );
    let first = &store.activity_of(&alice, None, 1).await.unwrap()[0];
    assert_eq!(
        (
            first.arg_bytes,
            first.result_bytes,
            first.duration_ms,
            first.outcome.as_str()
        ),
        (Some(10), Some(20), Some(30), "ok")
    );
    assert_eq!(first.at, UNIX_EPOCH + Duration::from_secs(3000));
    // Sizes may be unknown.
    let mut unknown = activity(&alice, dev_a, "t4", 4000);
    unknown.arg_bytes = None;
    unknown.result_bytes = None;
    unknown.duration_ms = None;
    unknown.outcome = "store_unavailable".into();
    store.record_activity(&unknown).await.unwrap();
    assert_eq!(store.activity_of(&alice, None, 1).await, Ok(vec![unknown]));

    // --- count since: from the time given (inclusive), only the person's,
    // leaving out the tools and outcomes named
    let since = |secs| UNIX_EPOCH + Duration::from_secs(secs);
    let count = |who: String,
                 from: u64,
                 tools: &'static [&'static str],
                 outcomes: &'static [&'static str]| {
        async move {
            store
                .activity_count_since(&who, since(from), tools, outcomes)
                .await
        }
    };
    assert_eq!(
        count(alice.clone(), 0, &[], &[]).await,
        Ok(4),
        "t1, t2, t3, t4"
    );
    assert_eq!(
        count(alice.clone(), 2000, &[], &[]).await,
        Ok(3),
        "t3 (at exactly 2000), t2, t4"
    );
    assert_eq!(count(alice.clone(), 4001, &[], &[]).await, Ok(0));
    assert_eq!(
        count(alice.clone(), 0, &["t2", "t3", "nothing"], &[]).await,
        Ok(2),
        "t1, t4: the tools named are left out"
    );
    assert_eq!(
        count(alice.clone(), 0, &[], &["store_unavailable"]).await,
        Ok(3),
        "t4's outcome is left out"
    );
    assert_eq!(
        count(alice.clone(), 0, &["t1"], &["store_unavailable"]).await,
        Ok(2),
        "both at once"
    );
    assert_eq!(
        count(bob.clone(), 0, &[], &[]).await,
        Ok(1),
        "nobody counts another person's calls"
    );
    assert_eq!(
        count(format!("nobody-{}", random_id()), 0, &[], &[]).await,
        Ok(0)
    );

    // --- purge: takes what is older than the time given, says how many
    let purged = store
        .purge_activity_before(UNIX_EPOCH + Duration::from_secs(2500))
        .await
        .unwrap();
    assert_eq!(purged, 2, "t1 (1000) and t3 (2000)");
    assert_eq!(
        tools(&store.activity_of(&alice, None, 10).await.unwrap()),
        ["t4", "t2"]
    );
    assert_eq!(
        store
            .purge_activity_before(UNIX_EPOCH + Duration::from_secs(2500))
            .await,
        Ok(0)
    );
}

/// The waitlist's rules, one check per function so each failure names itself.
/// Every check uses subjects of its own and removes them again, and gives the
/// store its own clock (whole seconds, which Postgres keeps exactly), so they
/// can run one after another against one store (`run_all`) or each on a fresh
/// one.
pub mod waitlist {
    use super::*;
    use crate::store::{purge_expired_waitlist, WaitlistEntry, WAITLIST_KEEP};

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    /// A time `base_days` days and `secs` seconds after the epoch, in whole
    /// seconds; each check has a base of its own, so they do not meet each
    /// other's rows.
    fn at(base_days: u64, secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(base_days * 86_400 + secs)
    }

    fn who(name: &str) -> String {
        format!("{name}-{}", random_id())
    }

    async fn entry(store: &dyn Store, subject: &str) -> Option<WaitlistEntry> {
        store
            .waitlist_entries()
            .await
            .unwrap()
            .into_iter()
            .find(|e| e.subject == subject)
    }

    pub async fn run_all(store: &dyn Store) {
        join_is_idempotent(store).await;
        rejoin_extends_retention(store).await;
        answers_update_updated_at(store).await;
        leave_removes_only_that_subject(store).await;
        one_entry_is_read_without_touching_it(store).await;
        entries_newest_first(store).await;
        has_device_ignores_revoked_devices(store).await;
        purge_keeps_recently_updated_entries(store).await;
        purge_removes_untouched_entries(store).await;
    }

    pub async fn join_is_idempotent(store: &dyn Store) {
        let s = who("join");
        let first = store.join_waitlist(&s, at(1000, 10)).await.unwrap();
        assert_eq!(
            first,
            WaitlistEntry {
                subject: s.clone(),
                joined_at: at(1000, 10),
                updated_at: at(1000, 10),
                ai_app: None,
                use_case: None,
                has_device: false,
            }
        );
        store
            .save_waitlist_answers(&s, Some("claude"), Some("notes"), at(1000, 20))
            .await
            .unwrap();
        let again = store.join_waitlist(&s, at(1000, 99)).await.unwrap();
        assert_eq!(
            again.joined_at,
            at(1000, 10),
            "the second join keeps joined_at"
        );
        assert_eq!(again.ai_app.as_deref(), Some("claude"), "and the answers");
        assert_eq!(again.use_case.as_deref(), Some("notes"));
        assert_eq!(
            again.updated_at,
            at(1000, 99),
            "but signing in again counts as activity"
        );
        assert_eq!(
            store
                .waitlist_entries()
                .await
                .unwrap()
                .iter()
                .filter(|e| e.subject == s)
                .count(),
            1
        );
        assert_eq!(store.leave_waitlist(&s).await, Ok(true));
    }

    pub async fn rejoin_extends_retention(store: &dyn Store) {
        let now = at(5000, 0);
        let s = who("rejoin");
        // Joined and left alone 400 days ago, then signed in again 10 days ago.
        store.join_waitlist(&s, now - DAY * 400).await.unwrap();
        let again = store.join_waitlist(&s, now - DAY * 10).await.unwrap();
        assert_eq!(again.joined_at, now - DAY * 400);
        assert_eq!(again.updated_at, now - DAY * 10);
        assert_eq!(purge_expired_waitlist(store, now).await, Ok(0));
        assert!(entry(store, &s).await.is_some(), "kept: signed in lately");
        assert_eq!(store.leave_waitlist(&s).await, Ok(true));
    }

    pub async fn answers_update_updated_at(store: &dyn Store) {
        let s = who("answers");
        assert_eq!(
            store
                .save_waitlist_answers(&s, Some("claude"), None, at(1001, 5))
                .await,
            Ok(false),
            "no row, nothing saved"
        );
        assert!(entry(store, &s).await.is_none(), "and none is made");
        store.join_waitlist(&s, at(1001, 0)).await.unwrap();
        assert_eq!(
            store
                .save_waitlist_answers(&s, Some("gemini"), Some("code review"), at(1001, 50))
                .await,
            Ok(true)
        );
        let e = entry(store, &s).await.unwrap();
        assert_eq!(e.joined_at, at(1001, 0));
        assert_eq!(e.updated_at, at(1001, 50));
        assert_eq!(e.ai_app.as_deref(), Some("gemini"));
        assert_eq!(e.use_case.as_deref(), Some("code review"));
        // Saving again replaces both, and None clears one.
        store
            .save_waitlist_answers(&s, None, Some("more"), at(1001, 80))
            .await
            .unwrap();
        let e = entry(store, &s).await.unwrap();
        assert_eq!((e.ai_app, e.use_case), (None, Some("more".to_string())));
        assert_eq!(e.updated_at, at(1001, 80));
        assert_eq!(store.leave_waitlist(&s).await, Ok(true));
    }

    pub async fn leave_removes_only_that_subject(store: &dyn Store) {
        let (a, b) = (who("leave-a"), who("leave-b"));
        store.join_waitlist(&a, at(1002, 1)).await.unwrap();
        store.join_waitlist(&b, at(1002, 2)).await.unwrap();
        assert_eq!(store.leave_waitlist(&a).await, Ok(true));
        assert_eq!(store.leave_waitlist(&a).await, Ok(false), "already gone");
        assert!(entry(store, &a).await.is_none());
        assert!(entry(store, &b).await.is_some());
        // Signing in again later is a fresh entry.
        store
            .save_waitlist_answers(&b, Some("other"), Some("x"), at(1002, 5))
            .await
            .unwrap();
        assert_eq!(store.leave_waitlist(&b).await, Ok(true));
        let fresh = store.join_waitlist(&b, at(1002, 9)).await.unwrap();
        assert_eq!(
            (fresh.joined_at, fresh.ai_app, fresh.use_case),
            (at(1002, 9), None, None)
        );
        assert_eq!(store.leave_waitlist(&b).await, Ok(true));
    }

    pub async fn one_entry_is_read_without_touching_it(store: &dyn Store) {
        let (a, b) = (who("one-a"), who("one-b"));
        assert_eq!(store.waitlist_entry(&a).await, Ok(None), "never joined");
        store.join_waitlist(&a, at(1005, 1)).await.unwrap();
        store.join_waitlist(&b, at(1005, 2)).await.unwrap();
        store
            .save_waitlist_answers(&a, Some("gemini"), Some("notes"), at(1005, 7))
            .await
            .unwrap();
        let got = store
            .waitlist_entry(&a)
            .await
            .unwrap()
            .expect("on the list");
        assert_eq!(
            got,
            WaitlistEntry {
                subject: a.clone(),
                joined_at: at(1005, 1),
                updated_at: at(1005, 7),
                ai_app: Some("gemini".into()),
                use_case: Some("notes".into()),
                has_device: false,
            }
        );
        // Reading twice changes nothing, and finds the same one as the list.
        assert_eq!(store.waitlist_entry(&a).await, Ok(Some(got.clone())));
        assert_eq!(entry(store, &a).await, Some(got));
        assert_eq!(store.leave_waitlist(&a).await, Ok(true));
        assert_eq!(store.waitlist_entry(&a).await, Ok(None), "left");
        assert!(store.waitlist_entry(&b).await.unwrap().is_some());
        assert_eq!(store.leave_waitlist(&b).await, Ok(true));
    }

    pub async fn entries_newest_first(store: &dyn Store) {
        let names: Vec<String> = (0..3).map(|i| who(&format!("order{i}"))).collect();
        // Joined out of order; the answer to the oldest does not move it.
        store.join_waitlist(&names[1], at(1003, 20)).await.unwrap();
        store.join_waitlist(&names[0], at(1003, 10)).await.unwrap();
        store.join_waitlist(&names[2], at(1003, 30)).await.unwrap();
        store
            .save_waitlist_answers(&names[0], Some("claude"), None, at(1003, 99))
            .await
            .unwrap();
        let mine: Vec<String> = store
            .waitlist_entries()
            .await
            .unwrap()
            .into_iter()
            .filter(|e| names.contains(&e.subject))
            .map(|e| e.subject)
            .collect();
        assert_eq!(mine, [&names[2], &names[1], &names[0]].map(String::clone));
        for n in &names {
            store.leave_waitlist(n).await.unwrap();
        }
    }

    pub async fn has_device_ignores_revoked_devices(store: &dyn Store) {
        let (with, revoked, without) = (who("with"), who("revoked"), who("without"));
        for s in [&with, &revoked, &without] {
            store.join_waitlist(s, at(1004, 1)).await.unwrap();
        }
        store
            .insert_device(&new_device(&with, "Mac", 1))
            .await
            .unwrap();
        let gone = new_device(&revoked, "Old Mac", 2);
        store.insert_device(&gone).await.unwrap();
        assert!(entry(store, &revoked).await.unwrap().has_device);
        assert_eq!(store.revoke(&gone.device_id, &revoked).await, Ok(true));
        assert!(entry(store, &with).await.unwrap().has_device);
        assert!(
            !entry(store, &revoked).await.unwrap().has_device,
            "a revoked device is not a Mac added"
        );
        assert!(!entry(store, &without).await.unwrap().has_device);
        // The same answer when joining as when listing.
        assert!(
            store
                .join_waitlist(&with, at(1004, 2))
                .await
                .unwrap()
                .has_device
        );
        assert!(
            !store
                .join_waitlist(&revoked, at(1004, 2))
                .await
                .unwrap()
                .has_device
        );
        for s in [&with, &revoked, &without] {
            store.leave_waitlist(s).await.unwrap();
        }
    }

    pub async fn purge_keeps_recently_updated_entries(store: &dyn Store) {
        assert_eq!(WAITLIST_KEEP, DAY * 365);
        let now = at(3000, 0);
        let (answered, untouched) = (who("answered"), who("untouched"));
        // Both joined 400 days ago; one was answered 10 days ago.
        for s in [&answered, &untouched] {
            store.join_waitlist(s, now - DAY * 400).await.unwrap();
        }
        store
            .save_waitlist_answers(&answered, Some("claude"), None, now - DAY * 10)
            .await
            .unwrap();
        assert_eq!(purge_expired_waitlist(store, now).await, Ok(1));
        assert!(
            entry(store, &answered).await.is_some(),
            "kept: updated lately"
        );
        assert!(entry(store, &untouched).await.is_none());
        assert_eq!(purge_expired_waitlist(store, now).await, Ok(0));
        store.leave_waitlist(&answered).await.unwrap();
    }

    pub async fn purge_removes_untouched_entries(store: &dyn Store) {
        let now = at(4000, 0);
        let (old, edge, fresh) = (who("old"), who("edge"), who("fresh"));
        store.join_waitlist(&old, now - DAY * 366).await.unwrap();
        store.join_waitlist(&edge, now - DAY * 364).await.unwrap();
        store.join_waitlist(&fresh, now).await.unwrap();
        // The cut-off itself is by `updated_at`, strictly before.
        assert_eq!(
            store.purge_waitlist_before(now - DAY * 365).await,
            Ok(1),
            "only the 366-day-old entry"
        );
        assert!(entry(store, &old).await.is_none());
        assert!(entry(store, &edge).await.is_some());
        assert!(entry(store, &fresh).await.is_some());
        assert_eq!(purge_expired_waitlist(store, now).await, Ok(0));
        for s in [&edge, &fresh] {
            store.leave_waitlist(s).await.unwrap();
        }
    }
}
