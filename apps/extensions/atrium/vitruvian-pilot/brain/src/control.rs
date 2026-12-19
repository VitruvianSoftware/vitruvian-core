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

//! The brain's owner-only local control channel (Freefall's
//! `server/__init__.py`): how MCP clients (`pilot-brain mcp`) reach the
//! session of the app that started the brain.
//!
//! A unix socket, `~/.freefall/control-<port>.sock`, in a folder only the
//! user can open (0700, refused otherwise), the socket itself 0600. One
//! JSON line per connection, `{"op": ..., args...}`, answered with one line:
//! `{"value": ...}`, `{"error": "..."}`, or `{"offline": true}` when no app
//! session is connected. A brain the app started serves no other client
//! (`server`), so the one session here is the app's.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use crate::session::Session;

/// What Python's hub answers for a request that failed in any way other
/// than a ValueError.
pub const FAILED: &str = "control request failed";
/// `socket_path`'s refusal.
pub const NOT_PRIVATE: &str = "~/.freefall must be private (0700)";
/// How long a client has to send its request line.
const REQUEST_WAIT: Duration = Duration::from_secs(5);
/// asyncio's default stream limit (64 KiB): a longer request line fails.
const REQUEST_LIMIT: u64 = 64 << 10;

/// `~/.freefall`, from `$HOME` as Python's `Path.home()` reads it.
pub fn default_dir() -> std::io::Result<PathBuf> {
    match std::env::var_os("HOME") {
        Some(home) if !home.is_empty() => Ok(Path::new(&home).join(".freefall")),
        _ => Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no home folder",
        )),
    }
}

/// `socket_path(port)` in `dir`: makes the folder (0700) when missing,
/// tightens one made earlier under the default umask (others could read it
/// but never write to it, so nothing can have been planted), and refuses a
/// folder another user owns or others may open.
pub fn socket_path(dir: &Path, port: u16) -> std::io::Result<PathBuf> {
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let uid = unsafe { libc::getuid() };
    let mut info = std::fs::metadata(dir)?;
    let mode = info.mode();
    if info.uid() == uid && mode & 0o077 != 0 && mode & 0o022 == 0 {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        info = std::fs::metadata(dir)?;
    }
    if !info.is_dir() || info.uid() != uid || info.mode() & 0o077 != 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            NOT_PRIVATE,
        ));
    }
    Ok(dir.join(format!("control-{port}.sock")))
}

/// The app sessions MCP control may reach (`Hub.sessions`): each one from
/// its session.create until its connection ends.
#[derive(Default)]
pub struct Hub {
    sessions: Mutex<Vec<(u64, Weak<Session>)>>,
    next: Mutex<u64>,
}

/// Takes a session out of the hub when its connection ends.
pub struct Registered {
    hub: Arc<Hub>,
    key: u64,
}

impl Drop for Registered {
    fn drop(&mut self) {
        self.hub
            .sessions
            .lock()
            .unwrap()
            .retain(|(k, _)| *k != self.key);
    }
}

impl Hub {
    pub fn new() -> Arc<Hub> {
        Arc::new(Hub::default())
    }

    /// Adds `session` until the returned guard drops. It counts only once
    /// its session.create has been taken.
    pub fn register(self: &Arc<Self>, session: &Arc<Session>) -> Registered {
        let key = {
            let mut n = self.next.lock().unwrap();
            *n += 1;
            *n
        };
        self.sessions
            .lock()
            .unwrap()
            .push((key, Arc::downgrade(session)));
        Registered {
            hub: Arc::clone(self),
            key,
        }
    }

    /// The live, created sessions.
    fn live(&self) -> Vec<Arc<Session>> {
        self.sessions
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(_, w)| w.upgrade())
            .filter(|s| s.created())
            .collect()
    }

    /// One request, as `Hub.control` answers it.
    pub async fn answer(&self, line: &[u8]) -> Value {
        let req: Map<String, Value> = match serde_json::from_slice(line) {
            Ok(Value::Object(m)) => m,
            // Python: json.loads fails (a ValueError) or call(**req) does not.
            Ok(_) => return json!({ "error": FAILED }),
            Err(e) => return json!({ "error": e.to_string() }),
        };
        let mut sessions = self.live();
        if sessions.is_empty() {
            return json!({ "offline": true });
        }
        if sessions.len() > 1 {
            return json!({ "error": "connect only one app for MCP control" });
        }
        let session = sessions.remove(0);
        let mut args = req;
        let Some(Value::String(op)) = args.remove("op") else {
            return json!({ "error": FAILED });
        };
        match session.call(&op, &args).await {
            Ok(value) => json!({ "value": value }),
            Err(error) => json!({ "error": error }),
        }
    }
}

/// Binds the control socket at `path`, 0600. A socket file a brain left
/// behind is replaced; one a running brain still answers on is not taken
/// over (Err AddrInUse): that brain keeps its MCP clients.
pub fn bind(path: &Path) -> std::io::Result<UnixListener> {
    if let Ok(info) = std::fs::symlink_metadata(path) {
        use std::os::unix::fs::FileTypeExt;
        if !info.file_type().is_socket() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!("{} is not a socket", path.display()),
            ));
        }
        if std::os::unix::net::UnixStream::connect(path).is_ok() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AddrInUse,
                "another brain answers on this control socket",
            ));
        }
        std::fs::remove_file(path)?;
    }
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// Serves control requests until the listener fails.
pub async fn serve(listener: UnixListener, hub: Arc<Hub>) -> std::io::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        // Only this user: the socket is 0600 in a 0700 folder; the peer's
        // uid is checked too, should either be loosened by hand.
        let peer = stream.peer_cred().map(|c| c.uid());
        if peer.ok() != Some(unsafe { libc::getuid() }) {
            continue;
        }
        let hub = Arc::clone(&hub);
        tokio::spawn(async move {
            if let Err(e) = connection(stream, hub).await {
                eprintln!("pilot-brain: control request: {e}");
            }
        });
    }
}

async fn connection(stream: UnixStream, hub: Arc<Hub>) -> std::io::Result<()> {
    let (read, mut write) = stream.into_split();
    let mut reader = tokio::io::BufReader::new(read).take(REQUEST_LIMIT);
    let mut line = vec![];
    let answer = match tokio::time::timeout(REQUEST_WAIT, reader.read_until(b'\n', &mut line)).await
    {
        Err(_) => json!({ "error": "timed out waiting for the request" }),
        Ok(Err(e)) => json!({ "error": e.to_string() }),
        Ok(Ok(_)) if !line.ends_with(b"\n") && reader.limit() == 0 => {
            json!({ "error": "request too long" })
        }
        Ok(Ok(_)) => hub.answer(&line).await,
    };
    let mut out = answer.to_string().into_bytes();
    out.push(b'\n');
    write.write_all(&out).await?;
    write.shutdown().await
}

/// Why a request got no value.
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    /// No brain answers, or the brain has no app session.
    Offline,
    /// The brain's error, in its words.
    Error(String),
}

/// The client side (`Bridge.call`): one request to the socket at `path`.
/// Waits as long as the brain takes (a confirmation waits on the user).
pub fn request(path: &Path, op: &str, args: Map<String, Value>) -> Result<Value, Refusal> {
    let mut stream = match std::os::unix::net::UnixStream::connect(path) {
        Ok(s) => s,
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            return Err(Refusal::Offline);
        }
        Err(e) => return Err(Refusal::Error(e.to_string())),
    };
    let mut req = Map::new();
    req.insert("op".into(), json!(op));
    req.extend(args);
    let mut line = Value::Object(req).to_string().into_bytes();
    line.push(b'\n');
    let io = |e: std::io::Error| Refusal::Error(e.to_string());
    stream.write_all(&line).map_err(io)?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).map_err(io)?;
    let answer: Value = serde_json::from_str(&answer)
        .map_err(|_| Refusal::Error("the brain sent no answer".into()))?;
    if let Some(error) = answer.get("error") {
        return Err(Refusal::Error(
            error
                .as_str()
                .map_or_else(|| error.to_string(), String::from),
        ));
    }
    match answer.get("value") {
        Some(v) => Ok(v.clone()),
        None => Err(Refusal::Offline),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A short, fresh folder: unix socket paths are limited to 104 bytes.
    fn scratch(name: &str) -> PathBuf {
        let base = std::env::var_os("TEST_TMPDIR")
            .map(PathBuf::from)
            .filter(|p| p.as_os_str().len() < 60)
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        let dir = base.join(format!("pbc-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn mode(p: &Path) -> u32 {
        std::fs::metadata(p).unwrap().mode() & 0o777
    }

    #[test]
    fn the_folder_is_made_private() {
        let dir = scratch("made").join(".freefall");
        let path = socket_path(&dir, 8765).unwrap();
        assert_eq!(path, dir.join("control-8765.sock"));
        assert_eq!(mode(&dir), 0o700);
    }

    #[test]
    fn a_folder_others_may_only_read_is_tightened() {
        let dir = scratch("tighten").join(".freefall");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        socket_path(&dir, 1).unwrap();
        assert_eq!(mode(&dir), 0o700);
    }

    #[test]
    fn a_folder_others_may_write_is_refused() {
        let dir = scratch("refused").join(".freefall");
        std::fs::create_dir(&dir).unwrap();
        for loose in [0o777, 0o770, 0o702] {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(loose)).unwrap();
            let e = socket_path(&dir, 1).unwrap_err();
            assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied, "{loose:o}");
            assert_eq!(e.to_string(), NOT_PRIVATE);
            assert_eq!(mode(&dir), loose, "left as it was");
        }
    }

    #[tokio::test]
    async fn the_socket_is_owner_only_and_a_live_one_is_not_taken_over() {
        let dir = scratch("sock").join(".freefall");
        let path = socket_path(&dir, 2).unwrap();
        let listener = bind(&path).unwrap();
        assert_eq!(mode(&path), 0o600);
        assert_eq!(
            bind(&path).unwrap_err().kind(),
            std::io::ErrorKind::AddrInUse
        );
        drop(listener);
        // Left behind by a brain that is gone: replaced.
        let again = bind(&path).unwrap();
        assert_eq!(mode(&path), 0o600);
        drop(again);
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, b"not a socket").unwrap();
        assert!(bind(&path).is_err(), "a plain file is never removed");
    }

    #[tokio::test]
    async fn no_app_session_answers_offline() {
        let dir = scratch("offline").join(".freefall");
        let path = socket_path(&dir, 3).unwrap();
        let listener = bind(&path).unwrap();
        tokio::spawn(serve(listener, Hub::new()));
        let p = path.clone();
        let answer = tokio::task::spawn_blocking(move || request(&p, "tasks", Map::new()))
            .await
            .unwrap();
        assert_eq!(answer, Err(Refusal::Offline));
        std::fs::remove_file(&path).unwrap();
        let p = path.clone();
        let answer = tokio::task::spawn_blocking(move || request(&p, "tasks", Map::new()))
            .await
            .unwrap();
        assert_eq!(answer, Err(Refusal::Offline), "no socket at all");
    }

    #[tokio::test]
    async fn a_bad_request_is_answered_not_dropped() {
        let hub = Hub::new();
        assert_eq!(hub.answer(b"[1]\n").await, json!({"error": FAILED}));
        assert!(hub.answer(b"{nope\n").await["error"].is_string());
        assert_eq!(
            hub.answer(b"{\"op\": \"tasks\"}\n").await,
            json!({"offline": true})
        );
    }
}
