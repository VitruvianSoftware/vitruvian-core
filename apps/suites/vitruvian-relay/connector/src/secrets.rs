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

//! Where vrelay keeps its two secrets: the sign-in (`tokens`, the token JSON)
//! and the device key (`device_key`, the 32-byte Ed25519 seed). On a Mac they
//! live in the login Keychain, so another program reading the state folder
//! finds nothing. `VRELAY_SECRETS=file` (and every other platform) keeps them
//! in the state folder as before: `token.json` and `device.key`, mode 0600.
//! A third, optional secret is the Vitruvian Courier token (`courier_token`,
//! `courier.token` in the files), set by `vrelay courier connect`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::state::{courier_token_path, key_path, token_path, write_private};

/// The Keychain service name every vrelay secret is stored under.
pub const SERVICE: &str = "dev.vitruvian.vrelay";
/// The sign-in: the token JSON (`access_token`, `refresh_token`, `expires_at_unix`).
pub const TOKENS: &str = "tokens";
/// The device's 32-byte Ed25519 seed.
pub const DEVICE_KEY: &str = "device_key";
/// The token Vitruvian Courier issued for vrelay (courier.rs). Only ever
/// given to Courier's own `mcp-stdio` on this Mac; never sent to the relay.
pub const COURIER_TOKEN: &str = "courier_token";

/// What to do about a Keychain that will not answer: appended to its errors.
pub const KEYCHAIN_NEXT_STEP: &str = "unlock your login Keychain and restart vrelay";

/// `errSecInteractionNotAllowed` (-25308): macOS refuses the login Keychain to
/// a process that is not in a desktop (GUI) session, such as an SSH login,
/// even when the same user is logged in at the desktop and the Keychain is
/// unlocked.
pub const INTERACTION_NOT_ALLOWED: i32 = -25308;

/// What a Keychain error says when macOS refuses the login Keychain to this
/// session. `errSecInteractionNotAllowed` is also what a locked Keychain
/// answers when nothing can ask for the password, so the message does not
/// claim which it is.
pub const KEYCHAIN_NOT_IN_SESSION: &str =
    "this session can't use the login Keychain (an SSH session, or a locked Keychain)";

/// Why a secret store failed, where that decides what to do about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretErrorKind {
    /// Anything else: the message says it all.
    Other,
    /// The Keychain refused this session (`errSecInteractionNotAllowed`,
    /// [`INTERACTION_NOT_ALLOWED`]). The same command may work in the
    /// person's desktop session.
    SessionRefused,
}

/// A Keychain failure as a [`SecretError`]. `action` says what was being
/// done ("read tokens from the Keychain"); `code` is the `OSStatus` and
/// `detail` what the system said about it. The kind is set here, where the
/// status code is known.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn keychain_error(action: &str, code: i32, detail: &dyn std::fmt::Display) -> SecretError {
    if code == INTERACTION_NOT_ALLOWED {
        return SecretError::session_refused(format!("{action}: {KEYCHAIN_NOT_IN_SESSION}"));
    }
    SecretError::new(format!("{action}: {detail}; {KEYCHAIN_NEXT_STEP}"))
}

/// A secret store that failed: a message for the person at the terminal, and
/// the [`SecretErrorKind`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretError {
    pub message: String,
    pub kind: SecretErrorKind,
}

impl SecretError {
    pub fn new(message: impl Into<String>) -> SecretError {
        SecretError {
            message: message.into(),
            kind: SecretErrorKind::Other,
        }
    }

    pub fn session_refused(message: impl Into<String>) -> SecretError {
        SecretError {
            message: message.into(),
            kind: SecretErrorKind::SessionRefused,
        }
    }

    pub fn is_session_refused(&self) -> bool {
        self.kind == SecretErrorKind::SessionRefused
    }
}

impl std::fmt::Display for SecretError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SecretError {}

impl From<SecretError> for String {
    fn from(e: SecretError) -> String {
        e.message
    }
}

impl From<String> for SecretError {
    fn from(s: String) -> SecretError {
        SecretError::new(s)
    }
}

/// A Keychain that answers every call as macOS does to an SSH session
/// (`errSecInteractionNotAllowed`), for tests of what vrelay does about it.
#[cfg(test)]
pub(crate) struct DeniedInSession;

#[cfg(test)]
impl DeniedInSession {
    fn error(action: &str) -> SecretError {
        keychain_error(
            action,
            INTERACTION_NOT_ALLOWED,
            &"User interaction is not allowed.",
        )
    }
}

#[cfg(test)]
impl SecretStore for DeniedInSession {
    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, SecretError> {
        Err(DeniedInSession::error(&format!(
            "read {account} from the Keychain"
        )))
    }
    fn set(&self, account: &str, _: &[u8]) -> Result<(), SecretError> {
        Err(DeniedInSession::error(&format!(
            "save {account} in the Keychain"
        )))
    }
    fn delete(&self, account: &str) -> Result<(), SecretError> {
        Err(DeniedInSession::error(&format!(
            "remove {account} from the Keychain"
        )))
    }
    fn session_refused(&self) -> bool {
        true
    }
}

/// One secret per account name. `get` of a secret that is not there is
/// `Ok(None)`, and so is `delete` of one: neither is an error.
pub trait SecretStore: Send + Sync {
    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, SecretError>;
    fn set(&self, account: &str, value: &[u8]) -> Result<(), SecretError>;
    fn delete(&self, account: &str) -> Result<(), SecretError>;
    /// Whether this store has failed because macOS refused the Keychain to
    /// this session ([`SecretErrorKind::SessionRefused`]). A command that
    /// only gets a message back asks this to know whether to run in the
    /// desktop session instead.
    fn session_refused(&self) -> bool {
        false
    }
}

/// The files the secrets lived in before the Keychain (and still do with
/// `VRELAY_SECRETS=file`): `token.json` and `device.key` in the state
/// folder, mode 0600, written atomically.
#[derive(Debug, Clone)]
pub struct FileSecrets {
    dir: PathBuf,
}

impl FileSecrets {
    pub fn new(dir: impl Into<PathBuf>) -> FileSecrets {
        FileSecrets { dir: dir.into() }
    }

    fn path(&self, account: &str) -> Result<PathBuf, SecretError> {
        match account {
            TOKENS => Ok(token_path(&self.dir)),
            DEVICE_KEY => Ok(key_path(&self.dir)),
            COURIER_TOKEN => Ok(courier_token_path(&self.dir)),
            other => Err(SecretError::new(format!("no such secret: {other}"))),
        }
    }
}

impl SecretStore for FileSecrets {
    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, SecretError> {
        let path = self.path(account)?;
        match std::fs::read(&path) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(SecretError::new(format!("read {}: {e}", path.display()))),
        }
    }

    fn set(&self, account: &str, value: &[u8]) -> Result<(), SecretError> {
        Ok(write_private(&self.path(account)?, value)?)
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        let path = self.path(account)?;
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(SecretError::new(format!("remove {}: {e}", path.display()))),
        }
    }
}

/// The login Keychain, as generic passwords under one service name.
#[cfg(target_os = "macos")]
#[derive(Debug, Clone)]
pub struct KeychainSecrets {
    service: String,
    /// Set when a call failed with [`SecretErrorKind::SessionRefused`].
    refused: Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(target_os = "macos")]
impl Default for KeychainSecrets {
    fn default() -> Self {
        KeychainSecrets::new()
    }
}

#[cfg(target_os = "macos")]
impl KeychainSecrets {
    pub fn new() -> KeychainSecrets {
        KeychainSecrets::with_service(SERVICE)
    }

    /// Another service name, for tests that must not touch the real items.
    pub fn with_service(service: impl Into<String>) -> KeychainSecrets {
        KeychainSecrets {
            service: service.into(),
            refused: Arc::default(),
        }
    }

    /// `keychain_error` for a failed call, remembering a session refusal.
    fn failure(&self, action: String, e: &security_framework::base::Error) -> SecretError {
        let err = keychain_error(&action, e.code(), e);
        if err.is_session_refused() {
            self.refused
                .store(true, std::sync::atomic::Ordering::SeqCst);
        }
        err
    }
}

/// `errSecItemNotFound`.
#[cfg(target_os = "macos")]
const NOT_FOUND: i32 = -25300;

#[cfg(target_os = "macos")]
impl SecretStore for KeychainSecrets {
    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, SecretError> {
        match security_framework::passwords::get_generic_password(&self.service, account) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(self.failure(format!("read {account} from the Keychain"), &e)),
        }
    }

    fn set(&self, account: &str, value: &[u8]) -> Result<(), SecretError> {
        security_framework::passwords::set_generic_password(&self.service, account, value)
            .map_err(|e| self.failure(format!("save {account} in the Keychain"), &e))
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        match security_framework::passwords::delete_generic_password(&self.service, account) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == NOT_FOUND => Ok(()),
            Err(e) => Err(self.failure(format!("remove {account} from the Keychain"), &e)),
        }
    }

    fn session_refused(&self) -> bool {
        self.refused.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// What [`migrate_files_to`] moved.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Migrated {
    pub tokens: bool,
    pub device_key: bool,
}

impl Migrated {
    pub fn any(&self) -> bool {
        self.tokens || self.device_key
    }
}

/// Moves a state folder's `token.json` and `device.key` into `store`, then
/// deletes the files. In two steps: first every file is saved in the store
/// and read back, and only when all of them are there are the files deleted.
/// If the store already holds a secret, it wins (the file is a stale copy,
/// for example from a crash between the save and the delete) and the file is
/// just removed.
///
/// On an error the files stay the only copy: whatever this call had saved
/// in the store is removed again (otherwise the run that carries on with the
/// files would refresh the sign-in there, and the next start would find an
/// older one in the store winning over it). A secret whose file was already
/// deleted is complete in the store and stays. Nothing to move is not an
/// error.
pub fn migrate_files_to(store: &dyn SecretStore, dir: &Path) -> Result<Migrated, SecretError> {
    migrate_between(&FileSecrets::new(dir), store)
}

fn migrate_between(
    files: &dyn SecretStore,
    store: &dyn SecretStore,
) -> Result<Migrated, SecretError> {
    let mut moved = Migrated::default();
    // Accounts whose file is to go, and those this call saved in the store.
    let mut to_delete = Vec::new();
    let mut saved: Vec<&str> = Vec::new();
    let mut copy = || -> Result<(), SecretError> {
        for account in [TOKENS, DEVICE_KEY] {
            let Some(bytes) = files.get(account)? else {
                continue;
            };
            if store.get(account)?.is_none() {
                saved.push(account);
                store.set(account, &bytes)?;
                if store.get(account)?.as_deref() != Some(bytes.as_slice()) {
                    return Err(SecretError::new(format!(
                        "the saved {account} did not read back; its file is kept"
                    )));
                }
                match account {
                    TOKENS => moved.tokens = true,
                    _ => moved.device_key = true,
                }
            }
            to_delete.push(account);
        }
        Ok(())
    };
    let mut result = copy();
    let mut deleted: Vec<&str> = Vec::new();
    if result.is_ok() {
        for account in &to_delete {
            if let Err(e) = files.delete(account) {
                result = Err(e);
                break;
            }
            deleted.push(account);
        }
    }
    if let Err(e) = result {
        // A copy left in the store would win over the files at the next
        // start (a refreshed sign-in saved in the files meanwhile would be
        // lost to it): when one cannot be taken out, say which and what to do.
        let stuck: Vec<String> = saved
            .iter()
            .filter(|a| !deleted.contains(a))
            .filter_map(|account| {
                store.delete(account).err().map(|d| {
                    format!(
                        "the {account} copy it had just saved in the Keychain could not be \
                         removed again ({d}); delete the {account} item for {SERVICE} in \
                         Keychain Access, then {KEYCHAIN_NEXT_STEP}"
                    )
                })
            })
            .collect();
        if stuck.is_empty() {
            return Err(e);
        }
        return Err(SecretError {
            message: format!("{e}; also {}", stuck.join("; ")),
            kind: e.kind,
        });
    }
    Ok(moved)
}

/// Which store `VRELAY_SECRETS` (and the platform) selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Keychain,
    File,
}

/// `VRELAY_SECRETS=file` selects the files; anything else (or nothing) the
/// Keychain, where there is one.
pub fn backend(env: Option<&str>, macos: bool) -> Backend {
    if macos && env.map(str::trim) != Some("file") {
        Backend::Keychain
    } else {
        Backend::File
    }
}

/// Opens `keychain` as the store for the state folder `dir`: any
/// `token.json` or `device.key` left from before it is moved in first, so
/// the device keeps its key and the person stays signed in.
///
/// If that move fails, the files stay the source of truth for this run
/// (`FileSecrets`) and `log` says what to do; the move is tried again at the
/// next start. Using the Keychain anyway would find no device key there and
/// make a new one, orphaning the registered device.
pub fn open_with(
    keychain: Arc<dyn SecretStore>,
    dir: &Path,
    log: &dyn Fn(&str),
) -> Arc<dyn SecretStore> {
    match migrate_files_to(&*keychain, dir) {
        Ok(m) => {
            if m.any() {
                log(&format!(
                    "moved the sign-in and device key from {} into the Keychain",
                    dir.display()
                ));
            }
            keychain
        }
        // The Keychain refused this session (SSH). The files are not a
        // fallback here: they are stale copies (the real secrets are in the
        // Keychain), and a command would sign out, or sign in, against the
        // wrong ones. Keep the Keychain, so its refusal reaches the command,
        // which runs in the desktop session instead.
        Err(e) if e.is_session_refused() => keychain,
        Err(e) => {
            log(&format!(
                "could not move the sign-in and device key into the Keychain ({e}); \
                 using the files in {} for now. Unlock your login Keychain and \
                 restart vrelay to try again.",
                dir.display()
            ));
            Arc::new(FileSecrets::new(dir))
        }
    }
}

/// The store chosen for each state folder, so it is opened (and any move out
/// of files done) once per process.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Default)]
struct Chosen(std::sync::Mutex<std::collections::HashMap<PathBuf, Arc<dyn SecretStore>>>);

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl Chosen {
    fn get_or_open(
        &self,
        dir: &Path,
        open: impl FnOnce() -> Arc<dyn SecretStore>,
    ) -> Arc<dyn SecretStore> {
        self.0
            .lock()
            .unwrap()
            .entry(dir.to_path_buf())
            .or_insert_with(open)
            .clone()
    }
}

/// The store for the state folder `dir`, chosen (and any move out of files
/// done) once per process: later calls get the same store, so a Keychain
/// that is slow or refusing is not asked again on every token read.
///
/// Test builds always use the files: a test must never reach the login
/// Keychain's real items.
pub fn for_dir(dir: &Path) -> Arc<dyn SecretStore> {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        static CHOSEN: std::sync::OnceLock<Chosen> = std::sync::OnceLock::new();
        let env = std::env::var("VRELAY_SECRETS").ok();
        if backend(env.as_deref(), true) == Backend::Keychain {
            return CHOSEN.get_or_init(Chosen::default).get_or_open(dir, || {
                open_with(Arc::new(KeychainSecrets::new()), dir, &|m| {
                    eprintln!("vrelay: {m}")
                })
            });
        }
    }
    Arc::new(FileSecrets::new(dir))
}

/// [`for_dir`] for the state folder the environment names (`VRELAY_HOME`).
pub fn from_env() -> Arc<dyn SecretStore> {
    for_dir(&crate::config::Config::from_env().dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::test_dir;
    use std::collections::HashMap;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Mutex;

    /// A store in memory, for the migration's other side.
    #[derive(Default)]
    struct Mem(Mutex<HashMap<String, Vec<u8>>>);

    impl SecretStore for Mem {
        fn get(&self, a: &str) -> Result<Option<Vec<u8>>, SecretError> {
            Ok(self.0.lock().unwrap().get(a).cloned())
        }
        fn set(&self, a: &str, v: &[u8]) -> Result<(), SecretError> {
            self.0.lock().unwrap().insert(a.into(), v.to_vec());
            Ok(())
        }
        fn delete(&self, a: &str) -> Result<(), SecretError> {
            self.0.lock().unwrap().remove(a);
            Ok(())
        }
    }

    #[test]
    fn file_secrets_round_trip_privately() {
        let dir = test_dir("secrets-file");
        let s = FileSecrets::new(&dir);
        assert_eq!(s.get(TOKENS).unwrap(), None);
        s.set(TOKENS, b"one").unwrap();
        s.set(TOKENS, b"two").unwrap();
        assert_eq!(s.get(TOKENS).unwrap(), Some(b"two".to_vec()));
        // The P1 layout: the same file names, mode 0600.
        assert_eq!(std::fs::read(token_path(&dir)).unwrap(), b"two");
        s.set(DEVICE_KEY, &[7; 32]).unwrap();
        let mode = std::fs::metadata(key_path(&dir))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        s.delete(TOKENS).unwrap();
        s.delete(TOKENS).unwrap();
        assert_eq!(s.get(TOKENS).unwrap(), None);
        assert!(s.get("nope").is_err());
    }

    #[test]
    fn migrate_moves_token_and_key_then_deletes_files() {
        let from = test_dir("secrets-migrate-from");
        let to = test_dir("secrets-migrate-to");
        let old = FileSecrets::new(&from);
        old.set(TOKENS, br#"{"access_token":"a"}"#).unwrap();
        old.set(DEVICE_KEY, &[9; 32]).unwrap();
        let target = FileSecrets::new(&to);
        let m = migrate_files_to(&target, &from).unwrap();
        assert_eq!(
            m,
            Migrated {
                tokens: true,
                device_key: true
            }
        );
        assert_eq!(
            target.get(TOKENS).unwrap(),
            Some(br#"{"access_token":"a"}"#.to_vec())
        );
        assert_eq!(target.get(DEVICE_KEY).unwrap(), Some(vec![9; 32]));
        assert!(!token_path(&from).exists());
        assert!(!key_path(&from).exists());
        // Nothing left to move the second time.
        assert_eq!(
            migrate_files_to(&target, &from).unwrap(),
            Migrated::default()
        );
    }

    #[test]
    fn migrate_keeps_what_the_store_already_holds() {
        let from = test_dir("secrets-migrate-held");
        FileSecrets::new(&from).set(DEVICE_KEY, &[1; 32]).unwrap();
        let store = Mem::default();
        store.set(DEVICE_KEY, &[2; 32]).unwrap();
        let m = migrate_files_to(&store, &from).unwrap();
        assert!(!m.any());
        assert_eq!(store.get(DEVICE_KEY).unwrap(), Some(vec![2; 32]));
        assert!(!key_path(&from).exists(), "the stale copy stays behind");
    }

    #[test]
    fn migrate_keeps_the_file_when_the_store_will_not_take_it() {
        struct Broken;
        impl SecretStore for Broken {
            fn get(&self, _: &str) -> Result<Option<Vec<u8>>, SecretError> {
                Ok(None)
            }
            fn set(&self, _: &str, _: &[u8]) -> Result<(), SecretError> {
                Ok(()) // says yes, keeps nothing
            }
            fn delete(&self, _: &str) -> Result<(), SecretError> {
                Ok(())
            }
        }
        let from = test_dir("secrets-migrate-broken");
        FileSecrets::new(&from).set(TOKENS, b"{}").unwrap();
        let e = migrate_files_to(&Broken, &from).unwrap_err();
        assert!(e.message.contains("did not read back"), "{e}");
        assert!(token_path(&from).exists(), "the only copy was deleted");
    }

    /// Review: if the move into the Keychain fails, the files stay the
    /// source of truth for the run. The Keychain is never used then: it would
    /// find no device key and make a new one, orphaning the registered device.
    #[test]
    fn failed_migration_keeps_using_the_files() {
        /// Reads fine and finds nothing; every save is refused.
        struct DeniesSaves;
        impl SecretStore for DeniesSaves {
            fn get(&self, _: &str) -> Result<Option<Vec<u8>>, SecretError> {
                Ok(None)
            }
            fn set(&self, _: &str, _: &[u8]) -> Result<(), SecretError> {
                Err(SecretError::new("access denied"))
            }
            fn delete(&self, _: &str) -> Result<(), SecretError> {
                Ok(())
            }
        }
        let dir = test_dir("secrets-failed-migration");
        let files = FileSecrets::new(&dir);
        let seed = [9u8; 32];
        files.set(DEVICE_KEY, &seed).unwrap();
        files.set(TOKENS, br#"{"access_token":"a"}"#).unwrap();
        let lines = Mutex::new(Vec::new());
        let store = open_with(Arc::new(DeniesSaves), &dir, &|m| {
            lines.lock().unwrap().push(m.to_string())
        });
        // The files are used, and the person is told what to do.
        let said = lines.lock().unwrap().join("\n");
        assert!(said.contains("access denied"), "{said}");
        assert!(
            said.contains("Unlock your login Keychain and restart vrelay"),
            "{said}"
        );
        assert_eq!(store.get(DEVICE_KEY).unwrap(), Some(seed.to_vec()));
        // The device key in use is the registered one: no new seed is made.
        let key = crate::keys::load_or_create_in(&*store).unwrap();
        let registered = ring::signature::Ed25519KeyPair::from_seed_unchecked(&seed).unwrap();
        assert_eq!(
            ring::signature::KeyPair::public_key(&key).as_ref(),
            ring::signature::KeyPair::public_key(&registered).as_ref()
        );
        // Nothing was deleted or rewritten.
        assert_eq!(std::fs::read(key_path(&dir)).unwrap(), seed);
        assert_eq!(
            std::fs::read(token_path(&dir)).unwrap(),
            br#"{"access_token":"a"}"#
        );
    }

    /// Review round 2: a move that saves the sign-in and then fails on the
    /// device key must not leave the sign-in in the store, or the run that
    /// carries on with the files would refresh it there and the next start
    /// would find the store's older copy winning.
    #[test]
    fn failed_migration_rolls_back_what_it_saved() {
        /// Takes the first secret saved, refuses the device key.
        struct TakesTokensOnly(Mem);
        impl SecretStore for TakesTokensOnly {
            fn get(&self, a: &str) -> Result<Option<Vec<u8>>, SecretError> {
                self.0.get(a)
            }
            fn set(&self, a: &str, v: &[u8]) -> Result<(), SecretError> {
                if a == DEVICE_KEY {
                    return Err(SecretError::new("access denied"));
                }
                self.0.set(a, v)
            }
            fn delete(&self, a: &str) -> Result<(), SecretError> {
                self.0.delete(a)
            }
        }
        let dir = test_dir("secrets-rollback");
        let files = FileSecrets::new(&dir);
        files.set(TOKENS, br#"{"access_token":"a"}"#).unwrap();
        files.set(DEVICE_KEY, &[3; 32]).unwrap();
        let store = TakesTokensOnly(Mem::default());
        assert!(migrate_files_to(&store, &dir).is_err());
        assert_eq!(
            store.get(TOKENS).unwrap(),
            None,
            "the sign-in stayed behind"
        );
        assert_eq!(store.get(DEVICE_KEY).unwrap(), None);
        // The files are untouched, and the one copy.
        assert_eq!(
            std::fs::read(token_path(&dir)).unwrap(),
            br#"{"access_token":"a"}"#
        );
        assert_eq!(std::fs::read(key_path(&dir)).unwrap(), [3; 32]);
        // A secret the store already held is not this call's to remove.
        let held = TakesTokensOnly(Mem::default());
        held.set(TOKENS, b"newer").unwrap();
        assert!(migrate_files_to(&held, &dir).is_err());
        assert_eq!(held.get(TOKENS).unwrap(), Some(b"newer".to_vec()));
    }

    /// A delete that fails after both are saved: what is left in a file is
    /// taken out of the store again; what was already deleted stays there.
    #[test]
    fn a_failed_file_delete_rolls_back_the_secrets_still_in_files() {
        /// Files that will not delete the device key.
        struct KeepsKey(Mem);
        impl SecretStore for KeepsKey {
            fn get(&self, a: &str) -> Result<Option<Vec<u8>>, SecretError> {
                self.0.get(a)
            }
            fn set(&self, a: &str, v: &[u8]) -> Result<(), SecretError> {
                self.0.set(a, v)
            }
            fn delete(&self, a: &str) -> Result<(), SecretError> {
                if a == DEVICE_KEY {
                    return Err(SecretError::new("cannot remove"));
                }
                self.0.delete(a)
            }
        }
        let files = KeepsKey(Mem::default());
        files.set(TOKENS, b"{}").unwrap();
        files.set(DEVICE_KEY, &[4; 32]).unwrap();
        let store = Mem::default();
        assert!(migrate_between(&files, &store).is_err());
        // The sign-in moved for good; the key is still only in its file.
        assert_eq!(store.get(TOKENS).unwrap(), Some(b"{}".to_vec()));
        assert_eq!(files.get(TOKENS).unwrap(), None);
        assert_eq!(store.get(DEVICE_KEY).unwrap(), None);
        assert_eq!(files.get(DEVICE_KEY).unwrap(), Some(vec![4; 32]));
    }

    /// Final review, Minor 6: a rollback that cannot remove what it saved is
    /// not silent: the error names the secret and says what to do.
    #[test]
    fn a_rollback_that_cannot_remove_its_copy_says_so() {
        /// Files that will not delete the device key.
        struct KeepsKey(Mem);
        impl SecretStore for KeepsKey {
            fn get(&self, a: &str) -> Result<Option<Vec<u8>>, SecretError> {
                self.0.get(a)
            }
            fn set(&self, a: &str, v: &[u8]) -> Result<(), SecretError> {
                self.0.set(a, v)
            }
            fn delete(&self, a: &str) -> Result<(), SecretError> {
                if a == DEVICE_KEY {
                    return Err(SecretError::new("cannot remove"));
                }
                self.0.delete(a)
            }
        }
        /// A store that will not give the device key back.
        struct KeepsCopy(Mem);
        impl SecretStore for KeepsCopy {
            fn get(&self, a: &str) -> Result<Option<Vec<u8>>, SecretError> {
                self.0.get(a)
            }
            fn set(&self, a: &str, v: &[u8]) -> Result<(), SecretError> {
                self.0.set(a, v)
            }
            fn delete(&self, a: &str) -> Result<(), SecretError> {
                if a == DEVICE_KEY {
                    return Err(SecretError::new("denied"));
                }
                self.0.delete(a)
            }
        }
        let files = KeepsKey(Mem::default());
        files.set(DEVICE_KEY, &[4; 32]).unwrap();
        let store = KeepsCopy(Mem::default());
        let e = migrate_between(&files, &store).unwrap_err().message;
        assert!(e.contains("cannot remove"), "{e}");
        assert!(
            e.contains("device_key copy it had just saved in the Keychain could not be removed"),
            "{e}"
        );
        assert!(e.contains("denied"), "{e}");
        assert!(e.contains(KEYCHAIN_NEXT_STEP), "{e}");
        // A rollback that works adds nothing to the error.
        let files = KeepsKey(Mem::default());
        files.set(DEVICE_KEY, &[4; 32]).unwrap();
        let e = migrate_between(&files, &Mem::default())
            .unwrap_err()
            .message;
        assert_eq!(e, "cannot remove");
    }

    /// A move that fails half way leaves every file where it was, not the
    /// device key in the Keychain and the sign-in still in a file.
    #[test]
    fn a_move_that_fails_part_way_deletes_nothing() {
        /// Takes the first secret saved, refuses the second.
        struct TakesOne(Mem);
        impl SecretStore for TakesOne {
            fn get(&self, a: &str) -> Result<Option<Vec<u8>>, SecretError> {
                self.0.get(a)
            }
            fn set(&self, a: &str, v: &[u8]) -> Result<(), SecretError> {
                if a == DEVICE_KEY {
                    return Err(SecretError::new("access denied"));
                }
                self.0.set(a, v)
            }
            fn delete(&self, a: &str) -> Result<(), SecretError> {
                self.0.delete(a)
            }
        }
        let dir = test_dir("secrets-half-migration");
        let files = FileSecrets::new(&dir);
        files.set(TOKENS, b"{}").unwrap();
        files.set(DEVICE_KEY, &[3; 32]).unwrap();
        assert!(migrate_files_to(&TakesOne(Mem::default()), &dir).is_err());
        assert!(token_path(&dir).exists(), "the sign-in file was deleted");
        assert!(key_path(&dir).exists());
    }

    /// Review: the store is opened (and the move done) once per folder, not on
    /// every token read.
    #[test]
    fn the_store_is_chosen_once_per_folder() {
        let chosen = Chosen::default();
        let opened = std::sync::atomic::AtomicUsize::new(0);
        let open = || -> Arc<dyn SecretStore> {
            opened.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Arc::new(Mem::default())
        };
        let a = chosen.get_or_open(Path::new("/a"), open);
        a.set(TOKENS, b"x").unwrap();
        let again = chosen.get_or_open(Path::new("/a"), open);
        assert_eq!(
            again.get(TOKENS).unwrap(),
            Some(b"x".to_vec()),
            "a new store"
        );
        assert_eq!(opened.load(std::sync::atomic::Ordering::SeqCst), 1);
        chosen.get_or_open(Path::new("/b"), open);
        assert_eq!(opened.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn the_environment_picks_the_store() {
        assert_eq!(backend(None, true), Backend::Keychain);
        assert_eq!(backend(Some(""), true), Backend::Keychain);
        assert_eq!(backend(Some("keychain"), true), Backend::Keychain);
        assert_eq!(backend(Some("file"), true), Backend::File);
        assert_eq!(backend(Some(" file "), true), Backend::File);
        // No Keychain elsewhere.
        assert_eq!(backend(None, false), Backend::File);
        assert_eq!(backend(Some("keychain"), false), Backend::File);
    }

    /// An SSH session gets -25308 from the Keychain: that is its own kind of
    /// error, set where the status code is known, and not the "unlock your
    /// Keychain" one.
    #[test]
    fn a_session_the_keychain_refuses_has_its_own_kind() {
        let refused = keychain_error(
            "read device_key from the Keychain",
            INTERACTION_NOT_ALLOWED,
            &"User interaction is not allowed.",
        );
        assert_eq!(refused.kind, SecretErrorKind::SessionRefused);
        assert!(refused.is_session_refused());
        // -25308 can also be a locked Keychain with nothing to ask the person
        // with, so the message names both.
        assert!(
            refused
                .message
                .contains("an SSH session, or a locked Keychain"),
            "{refused}"
        );
        assert!(
            !refused.message.contains(KEYCHAIN_NEXT_STEP),
            "wrong advice for a session that cannot use the Keychain: {refused}"
        );
        // Anything else keeps the old advice and is not the session case.
        for code in [-25293, -25308 + 1, -25315, -128, 0] {
            let other = keychain_error("read tokens from the Keychain", code, &"nope");
            assert_eq!(other.kind, SecretErrorKind::Other, "{code}: {other}");
            assert!(
                other.message.contains(KEYCHAIN_NEXT_STEP),
                "{code}: {other}"
            );
            assert!(other.message.contains("nope"), "{code}: {other}");
        }
    }

    /// The kind, not the words: an error that says the same thing in a
    /// message is not the session case.
    #[test]
    fn the_kind_is_not_read_from_the_words() {
        let looks_like_it = SecretError::new(KEYCHAIN_NOT_IN_SESSION);
        assert!(!looks_like_it.is_session_refused());
        let from_string: SecretError = KEYCHAIN_NOT_IN_SESSION.to_string().into();
        assert_eq!(from_string.kind, SecretErrorKind::Other);
        // The kind survives the "also" of a failed migration cleanup.
        let e = SecretError::session_refused("read tokens from the Keychain: x");
        assert!(e.is_session_refused());
        assert_eq!(String::from(e), "read tokens from the Keychain: x");
    }

    #[test]
    fn the_test_keychain_answers_like_an_ssh_session_for_every_call() {
        let s = DeniedInSession;
        assert!(s.get(TOKENS).unwrap_err().is_session_refused());
        assert!(s.set(DEVICE_KEY, b"x").unwrap_err().is_session_refused());
        assert!(s.delete(TOKENS).unwrap_err().is_session_refused());
        assert!(s.session_refused());
        assert!(!FileSecrets::new(test_dir("secrets-files-never-refuse")).session_refused());
    }

    /// Stale `token.json` / `device.key` (from before the Keychain, or an
    /// interrupted move) must not stand in for the real secrets when the
    /// Keychain refuses this session: that made `logout` say "Signed out"
    /// and leave the Keychain's sign-in and the running link alone.
    #[test]
    fn a_keychain_the_session_cannot_use_is_not_replaced_by_stale_files() {
        let dir = test_dir("secrets-open-denied");
        let files = FileSecrets::new(&dir);
        files.set(TOKENS, b"stale").unwrap();
        files.set(DEVICE_KEY, &[1; 32]).unwrap();
        let logged = Mutex::new(Vec::new());
        let store = open_with(Arc::new(DeniedInSession), &dir, &|m| {
            logged.lock().unwrap().push(m.to_string())
        });
        assert!(store.session_refused(), "fell back to the files");
        assert!(store.get(TOKENS).unwrap_err().is_session_refused());
        assert!(store.get(DEVICE_KEY).unwrap_err().is_session_refused());
        // The stale files are left where they were, and nothing tells the
        // person to unlock a Keychain that is not locked.
        assert_eq!(files.get(TOKENS).unwrap(), Some(b"stale".to_vec()));
        assert!(
            logged.lock().unwrap().is_empty(),
            "{:?}",
            logged.lock().unwrap()
        );

        // Any other failure still falls back to the files, as before.
        struct Broken;
        impl SecretStore for Broken {
            fn get(&self, _: &str) -> Result<Option<Vec<u8>>, SecretError> {
                Err(SecretError::new("locked"))
            }
            fn set(&self, _: &str, _: &[u8]) -> Result<(), SecretError> {
                Err(SecretError::new("locked"))
            }
            fn delete(&self, _: &str) -> Result<(), SecretError> {
                Err(SecretError::new("locked"))
            }
        }
        let store = open_with(Arc::new(Broken), &dir, &|_| {});
        assert_eq!(store.get(TOKENS).unwrap(), Some(b"stale".to_vec()));
    }
}
