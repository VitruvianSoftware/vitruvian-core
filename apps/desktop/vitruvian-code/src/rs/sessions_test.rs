// Copyright (c) 2026 VitruvianSoftware
// SPDX-License-Identifier: MIT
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

//! Native Rust port of `apps/desktop/vitruvian-code/src/sessions.test.js`.
//!
//! The tests use a `Sessions` store of their own, the type behind the
//! module-level functions, with a private set of variables naming its folder,
//! instead of setting `GEMINI_WORKING_DIR` for real. Rust runs these tests as
//! threads of one process, so setting the real variable in one test would
//! change it under the others.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use vitruvian_code_src_lib::sessions::{
    resolve_sessions_file_path_with_env, SessionStore, Sessions,
};

/// A fresh scratch folder.
fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = env::temp_dir().join(format!(
        "vitruvian-code-sessions-{}-{}-{}",
        name,
        std::process::id(),
        nanos
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Variables a test can change between calls, as the real ones can change
/// between a bot's calls.
#[derive(Clone, Default)]
struct TestVars(Arc<Mutex<HashMap<String, String>>>);

impl TestVars {
    fn set(&self, key: &str, value: &Path) {
        self.0
            .lock()
            .unwrap()
            .insert(key.to_string(), value.to_string_lossy().to_string());
    }

    fn sessions(&self) -> Sessions {
        let vars = self.clone();
        Sessions::with_env(move |key| vars.0.lock().unwrap().get(key).cloned())
    }
}

/// A store whose folder is a fresh scratch folder, named by `GEMINI_WORKING_DIR`
/// as the JavaScript test names it.
fn temp_sessions(name: &str) -> (PathBuf, Sessions) {
    let dir = temp_dir(name);
    let vars = TestVars::default();
    vars.set("GEMINI_WORKING_DIR", &dir);
    (dir, vars.sessions())
}

#[test]
fn sessions_file_is_in_agy_working_dir_then_gemini_working_dir() {
    let lookup = |vars: HashMap<&'static str, &'static str>| {
        move |key: &str| vars.get(key).map(|v| v.to_string())
    };

    let both = lookup(HashMap::from([
        ("AGY_WORKING_DIR", "/agy"),
        ("GEMINI_WORKING_DIR", "/gemini"),
    ]));
    assert_eq!(
        resolve_sessions_file_path_with_env(&both),
        PathBuf::from("/agy/.bot-sessions.json")
    );

    let gemini_only = lookup(HashMap::from([("GEMINI_WORKING_DIR", "/gemini")]));
    assert_eq!(
        resolve_sessions_file_path_with_env(&gemini_only),
        PathBuf::from("/gemini/.bot-sessions.json")
    );

    // An empty AGY_WORKING_DIR counts as unset.
    let agy_empty = lookup(HashMap::from([
        ("AGY_WORKING_DIR", ""),
        ("GEMINI_WORKING_DIR", "/gemini"),
    ]));
    assert_eq!(
        resolve_sessions_file_path_with_env(&agy_empty),
        PathBuf::from("/gemini/.bot-sessions.json")
    );

    // Neither: the working directory.
    let neither = lookup(HashMap::new());
    assert_eq!(
        resolve_sessions_file_path_with_env(&neither),
        env::current_dir().unwrap().join(".bot-sessions.json")
    );
}

#[test]
fn session_ids_round_trip_and_chat_id_is_coerced_to_string() {
    let (dir, s) = temp_sessions("round-trip");

    // Stored under the number, found under its text, and the other way round.
    s.set_persisted_session(123, "sess-abc");
    assert_eq!(s.get_persisted_session("123").as_deref(), Some("sess-abc"));
    assert!(s.has_persisted_session(123));
    s.set_session_name("456", "named");
    assert_eq!(s.get_session_name(456).as_deref(), Some("named"));

    // On disk the key is the text "123".
    let raw = fs::read_to_string(dir.join(".bot-sessions.json")).unwrap();
    let on_disk = SessionStore::from_json_str(&raw).unwrap();
    assert_eq!(
        on_disk.sessions.get("123").map(|s| s.as_str()),
        Some("sess-abc")
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn deleting_a_session_also_clears_its_name() {
    let (dir, s) = temp_sessions("delete");

    s.set_persisted_session(5, "s");
    s.set_session_name(5, "my session");
    s.delete_persisted_session(5);
    assert_eq!(s.get_persisted_session(5), None);
    assert_eq!(s.get_session_name(5), None);
    assert!(!s.has_persisted_session(5));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn get_workspaces_returns_a_copy_mutating_it_does_not_affect_the_store() {
    let (dir, s) = temp_sessions("workspaces-copy");

    s.set_workspace("proj", "/abs/proj");
    let mut ws = s.get_workspaces();
    ws.insert("proj".to_string(), "/tampered".to_string());
    ws.insert("injected".to_string(), "/evil".to_string());
    assert_eq!(
        s.get_workspaces().get("proj").map(|s| s.as_str()),
        Some("/abs/proj")
    );
    assert_eq!(s.get_workspaces().get("injected"), None);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn delete_workspace_removes_only_the_named_alias() {
    let (dir, s) = temp_sessions("delete-workspace");

    s.set_workspace("a", "/a");
    s.set_workspace("b", "/b");
    s.delete_workspace("a");
    assert_eq!(s.get_workspaces().get("a"), None);
    assert_eq!(s.get_workspaces().get("b").map(|s| s.as_str()), Some("/b"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn changes_persist_to_disk_fresh_read_of_store_sees_them() {
    let (dir, s) = temp_sessions("persist");

    s.set_persisted_session(99, "persisted");
    let raw = fs::read_to_string(dir.join(".bot-sessions.json")).unwrap();
    let on_disk = SessionStore::from_json_str(&raw).unwrap();
    assert_eq!(
        on_disk.sessions.get("99").map(|s| s.as_str()),
        Some("persisted")
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn changing_the_folder_switches_to_that_folders_store() {
    let first = temp_dir("folder-first");
    let second = temp_dir("folder-second");
    let vars = TestVars::default();
    vars.set("GEMINI_WORKING_DIR", &first);
    let s = vars.sessions();

    s.set_persisted_session(1, "in-first");
    assert_eq!(s.get_persisted_session(1).as_deref(), Some("in-first"));

    // A new folder: the store opens its file, which has none of the first's.
    vars.set("GEMINI_WORKING_DIR", &second);
    assert_eq!(s.get_persisted_session(1), None);
    s.set_persisted_session(2, "in-second");
    assert!(second.join(".bot-sessions.json").is_file());

    // AGY_WORKING_DIR wins over GEMINI_WORKING_DIR as soon as it is set.
    vars.set("AGY_WORKING_DIR", &first);
    assert_eq!(s.get_persisted_session(1).as_deref(), Some("in-first"));
    assert_eq!(s.get_persisted_session(2), None);

    // Back on the first folder, the store reads what is on disk there now, not
    // what it held before: a change made behind its back is seen.
    fs::write(
        first.join(".bot-sessions.json"),
        r#"{"sessions":{"1":"edited-on-disk"},"sessionNames":{},"workspaces":{}}"#,
    )
    .unwrap();
    vars.set("AGY_WORKING_DIR", &second);
    assert_eq!(s.get_persisted_session(2).as_deref(), Some("in-second"));
    vars.set("AGY_WORKING_DIR", &first);
    assert_eq!(
        s.get_persisted_session(1).as_deref(),
        Some("edited-on-disk")
    );

    let _ = fs::remove_dir_all(&first);
    let _ = fs::remove_dir_all(&second);
}
