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

//! Native Rust port of `apps/desktop/vitruvian-code/src/sessions.js`.
//! Manages persistent `.bot-sessions.json` state for Telegram chat sessions,
//! session labels, and workspace shortcuts.

use crate::JsonValue;
use std::collections::BTreeMap;
use std::env;
use std::fmt::Display;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionStore {
    pub sessions: BTreeMap<String, String>,
    pub session_names: BTreeMap<String, String>,
    pub workspaces: BTreeMap<String, String>,
}

impl SessionStore {
    pub fn from_json_str(content: &str) -> Result<Self, String> {
        let parsed = JsonValue::parse(content)?;
        let Some(entries) = parsed.as_object() else {
            return Err("Expected JSON object in .bot-sessions.json".to_string());
        };
        if let Some(sessions_val) = parsed.get("sessions") {
            Ok(SessionStore {
                sessions: extract_string_map(sessions_val),
                session_names: parsed
                    .get("sessionNames")
                    .map(extract_string_map)
                    .unwrap_or_default(),
                workspaces: parsed
                    .get("workspaces")
                    .map(extract_string_map)
                    .unwrap_or_default(),
            })
        } else {
            // Legacy flat format (chatId -> sessionId)
            let mut sessions = BTreeMap::new();
            for (k, v) in entries {
                if let Some(s) = v.as_str() {
                    sessions.insert(k.clone(), s.to_string());
                }
            }
            Ok(SessionStore {
                sessions,
                session_names: BTreeMap::new(),
                workspaces: BTreeMap::new(),
            })
        }
    }

    pub fn to_json_pretty(&self) -> String {
        let to_obj = |map: &BTreeMap<String, String>| -> JsonValue {
            JsonValue::Object(
                map.iter()
                    .map(|(k, v)| (k.clone(), JsonValue::String(v.clone())))
                    .collect(),
            )
        };
        let root = JsonValue::Object(vec![
            ("sessions".to_string(), to_obj(&self.sessions)),
            ("sessionNames".to_string(), to_obj(&self.session_names)),
            ("workspaces".to_string(), to_obj(&self.workspaces)),
        ]);
        root.to_json_pretty(0)
    }
}

fn extract_string_map(val: &JsonValue) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    if let Some(entries) = val.as_object() {
        for (k, v) in entries {
            if let Some(s) = v.as_str() {
                map.insert(k.clone(), s.to_string());
            }
        }
    }
    map
}

pub fn resolve_sessions_file_path() -> PathBuf {
    resolve_sessions_file_path_with_env(&|key| env::var(key).ok())
}

/// `resolve_sessions_file_path`, reading the variables through `var` instead of
/// from this process. Tests pass their own: they run as threads of one process,
/// so setting the real variables in one test would change them under the others.
pub fn resolve_sessions_file_path_with_env(var: &dyn Fn(&str) -> Option<String>) -> PathBuf {
    let base = var("AGY_WORKING_DIR")
        .filter(|s| !s.is_empty())
        .or_else(|| var("GEMINI_WORKING_DIR").filter(|s| !s.is_empty()))
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    base.join(".bot-sessions.json")
}

#[derive(Debug, Clone)]
pub struct SessionManager {
    file_path: PathBuf,
    store: SessionStore,
}

impl SessionManager {
    pub fn new(file_path: PathBuf) -> Self {
        let mut mgr = SessionManager {
            file_path,
            store: SessionStore::default(),
        };
        mgr.load();
        mgr
    }

    pub fn load(&mut self) {
        if self.file_path.exists() {
            if let Ok(raw) = fs::read_to_string(&self.file_path) {
                if let Ok(loaded) = SessionStore::from_json_str(&raw) {
                    self.store = loaded;
                }
            }
        }
    }

    pub fn save(&self) {
        let _ = fs::write(&self.file_path, self.store.to_json_pretty());
    }

    pub fn file_path(&self) -> &Path {
        &self.file_path
    }

    pub fn get_persisted_session(&self, chat_id: &str) -> Option<String> {
        self.store.sessions.get(chat_id).cloned()
    }

    pub fn set_persisted_session(&mut self, chat_id: &str, session_id: &str) {
        self.store
            .sessions
            .insert(chat_id.to_string(), session_id.to_string());
        self.save();
    }

    pub fn delete_persisted_session(&mut self, chat_id: &str) {
        self.store.sessions.remove(chat_id);
        self.store.session_names.remove(chat_id);
        self.save();
    }

    pub fn has_persisted_session(&self, chat_id: &str) -> bool {
        self.store.sessions.contains_key(chat_id)
    }

    pub fn get_session_name(&self, chat_id: &str) -> Option<String> {
        self.store.session_names.get(chat_id).cloned()
    }

    pub fn set_session_name(&mut self, chat_id: &str, name: &str) {
        self.store
            .session_names
            .insert(chat_id.to_string(), name.to_string());
        self.save();
    }

    pub fn get_workspaces(&self) -> BTreeMap<String, String> {
        self.store.workspaces.clone()
    }

    pub fn set_workspace(&mut self, alias: &str, absolute_path: &str) {
        self.store
            .workspaces
            .insert(alias.to_string(), absolute_path.to_string());
        self.save();
    }

    pub fn delete_workspace(&mut self, alias: &str) {
        self.store.workspaces.remove(alias);
        self.save();
    }
}

/// Reads one environment variable: `std::env::var(key).ok()` for the bot, a
/// private set in tests.
pub type EnvLookup = dyn Fn(&str) -> Option<String> + Send + Sync;

/// The store behind the module-level functions: one `SessionManager` on the
/// file [`resolve_sessions_file_path_with_env`] names, opened again whenever
/// that file changes (when `AGY_WORKING_DIR` or `GEMINI_WORKING_DIR` changes).
/// Chat ids may be any value that prints, such as a number; they are stored as
/// text.
///
/// The module-level functions use one of these on this process's environment.
/// Tests make their own with [`Sessions::with_env`], so they never set the real
/// variables: Rust runs tests as threads of one process, and a variable set in
/// one test changes under every other.
pub struct Sessions {
    var: Box<EnvLookup>,
    manager: Mutex<Option<SessionManager>>,
}

impl Sessions {
    /// A store that reads its variables through `var`, asked again on every call.
    pub fn with_env(var: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> Self {
        Sessions {
            var: Box::new(var),
            manager: Mutex::new(None),
        }
    }

    /// Runs `f` on the manager for the file the variables name now, opening that
    /// file when it is not the one already open.
    fn with_manager<F, R>(&self, f: F) -> R
    where
        F: FnOnce(&mut SessionManager) -> R,
    {
        let mut guard = self.manager.lock().unwrap_or_else(|e| e.into_inner());
        let expected_path = resolve_sessions_file_path_with_env(&*self.var);
        let current = match guard.take() {
            Some(m) if m.file_path() == expected_path => m,
            _ => SessionManager::new(expected_path),
        };
        f(guard.insert(current))
    }

    pub fn get_persisted_session<T: Display>(&self, chat_id: T) -> Option<String> {
        let key = chat_id.to_string();
        self.with_manager(|m| m.get_persisted_session(&key))
    }

    pub fn set_persisted_session<T: Display>(&self, chat_id: T, session_id: &str) {
        let key = chat_id.to_string();
        self.with_manager(|m| m.set_persisted_session(&key, session_id));
    }

    pub fn delete_persisted_session<T: Display>(&self, chat_id: T) {
        let key = chat_id.to_string();
        self.with_manager(|m| m.delete_persisted_session(&key));
    }

    pub fn has_persisted_session<T: Display>(&self, chat_id: T) -> bool {
        let key = chat_id.to_string();
        self.with_manager(|m| m.has_persisted_session(&key))
    }

    pub fn get_session_name<T: Display>(&self, chat_id: T) -> Option<String> {
        let key = chat_id.to_string();
        self.with_manager(|m| m.get_session_name(&key))
    }

    pub fn set_session_name<T: Display>(&self, chat_id: T, name: &str) {
        let key = chat_id.to_string();
        self.with_manager(|m| m.set_session_name(&key, name));
    }

    pub fn get_workspaces(&self) -> BTreeMap<String, String> {
        self.with_manager(|m| m.get_workspaces())
    }

    pub fn set_workspace(&self, alias: &str, absolute_path: &str) {
        self.with_manager(|m| m.set_workspace(alias, absolute_path));
    }

    pub fn delete_workspace(&self, alias: &str) {
        self.with_manager(|m| m.delete_workspace(alias));
    }
}

static GLOBAL_SESSIONS: OnceLock<Sessions> = OnceLock::new();

/// The store the module-level functions share, on this process's environment.
fn global() -> &'static Sessions {
    GLOBAL_SESSIONS.get_or_init(|| Sessions::with_env(|key| env::var(key).ok()))
}

// ─── Module-Level Functions (matching sessions.js exports) ──────────────────

pub fn get_persisted_session<T: Display>(chat_id: T) -> Option<String> {
    global().get_persisted_session(chat_id)
}

pub fn set_persisted_session<T: Display>(chat_id: T, session_id: &str) {
    global().set_persisted_session(chat_id, session_id);
}

pub fn delete_persisted_session<T: Display>(chat_id: T) {
    global().delete_persisted_session(chat_id);
}

pub fn has_persisted_session<T: Display>(chat_id: T) -> bool {
    global().has_persisted_session(chat_id)
}

pub fn get_session_name<T: Display>(chat_id: T) -> Option<String> {
    global().get_session_name(chat_id)
}

pub fn set_session_name<T: Display>(chat_id: T, name: &str) {
    global().set_session_name(chat_id, name);
}

pub fn get_workspaces() -> BTreeMap<String, String> {
    global().get_workspaces()
}

pub fn set_workspace(alias: &str, absolute_path: &str) {
    global().set_workspace(alias, absolute_path);
}

pub fn delete_workspace(alias: &str) {
    global().delete_workspace(alias);
}
