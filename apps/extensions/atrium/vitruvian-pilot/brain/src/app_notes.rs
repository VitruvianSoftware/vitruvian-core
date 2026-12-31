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

//! Per-app notes: Freefall's `app_notes.py`, ported.
//!
//! "In Mail, sign emails with 'Best, Sam'" reaches the model only while Mail
//! is the session's target app or the app the client reports in front, and
//! never in any other app. The notes are the user's own words, kept in one
//! owner-only JSON file in the data folder (`~/.freefall/app-notes.json`,
//! Freefall's own file, so Pilot and Freefall on one Mac share them). They
//! are capped so they cannot crowd the prompt, and they never change the
//! safety rules: the prompt says so, and the gate does not read them.
//!
//! `tests/app_notes_parity.rs` holds reading, matching and every change to
//! what the Python store does, byte for byte in the file it writes. Two
//! known differences, both only for a file edited by hand into something
//! Freefall never writes: a file Python's `json` reads but strict JSON does
//! not (`NaN`, a lone surrogate escape) is unreadable here, so it gives no
//! notes; and the reason in "cannot read <file>: <reason>" is worded by the
//! Rust JSON reader, not Python's.

use std::fs::{DirBuilder, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use freefall_pycompat::text;

use crate::pyjson::Ordered;

pub const FILE_NAME: &str = "app-notes.json";
pub const MAX_APPS: usize = 10;
/// Per app.
pub const MAX_LINES: usize = 5;
/// Per line.
pub const MAX_CHARS: usize = 200;
pub const MAX_APP_NAME: usize = 256;

/// A note or app name the store refuses, or a file it will not read or write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppNotesError(pub String);

impl std::fmt::Display for AppNotesError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AppNotesError {}

fn err<T>(msg: impl Into<String>) -> Result<T, AppNotesError> {
    Err(AppNotesError(msg.into()))
}

/// Every app's notes, in the order the file lists them.
pub type Notes = Vec<(String, Vec<String>)>;

/// How app names are compared: case, spaces and a trailing .app or .exe do
/// not matter ("Mail", "mail.app"). Matching is exact otherwise, so notes for
/// "Mail" never reach "Mailspring".
pub fn app_key(name: &str) -> String {
    let mut key = text::strip(name).to_string();
    for suffix in [".app", ".exe"] {
        let len = suffix.len();
        if key.len() >= len
            && key.is_char_boundary(key.len() - len)
            && key[key.len() - len..].eq_ignore_ascii_case(suffix)
        {
            key.truncate(key.len() - len);
        }
    }
    text::lower(text::strip(&key))
}

/// The name macOS shows for a running app that `app` names only by its
/// bundle ("Mail" typed, "Mail.app" running, shown as "Courrier" on a French
/// Mac), or None. Notes match the name the client reports, which is the
/// shown one, so notes under the bundle name would never be used.
/// `running`: (bundle file name, shown name) pairs.
pub fn shown_name_hint(app: &str, running: &[(String, String)]) -> Option<String> {
    let key = app_key(app);
    running
        .iter()
        .find(|(bundle, shown)| !key.is_empty() && app_key(bundle) == key && app_key(shown) != key)
        .map(|(_, shown)| shown.clone())
}

fn check_app(name: &str) -> Result<String, AppNotesError> {
    if app_key(name).is_empty() {
        return err("app name is empty");
    }
    let name = text::strip(name);
    if text::len(name) > MAX_APP_NAME || !text::is_printable(name) {
        return err(format!(
            "app name must be printable and at most {MAX_APP_NAME} characters"
        ));
    }
    Ok(name.to_string())
}

fn check_line(line: &str) -> Result<String, AppNotesError> {
    let line = text::strip(line);
    if line.is_empty() {
        return err("note is empty");
    }
    if !text::is_printable(line) {
        return err("a note is one line of plain text");
    }
    if text::len(line) > MAX_CHARS {
        return err(format!("a note is at most {MAX_CHARS} characters"));
    }
    Ok(line.to_string())
}

/// `Path.expanduser` for the forms a data folder takes: `~` and `~/...`.
pub fn expand_user(path: &str) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match (path, path.strip_prefix("~/"), home) {
        ("~", _, Some(h)) => h,
        (_, Some(rest), Some(h)) => h.join(rest),
        _ => PathBuf::from(path),
    }
}

/// The data folder: `FREEFALL_DATA_DIR` when set and not blank, as in
/// Freefall, else `~/.freefall`.
pub fn data_dir() -> Result<PathBuf, AppNotesError> {
    data_dir_from(std::env::var("FREEFALL_DATA_DIR").ok().as_deref())
}

/// `data_dir` for the variable's value (None: not set).
pub fn data_dir_from(raw: Option<&str>) -> Result<PathBuf, AppNotesError> {
    match raw {
        Some(v) if text::strip(v).is_empty() => {
            err("data_dir cannot be blank (check FREEFALL_DATA_DIR or the config file)")
        }
        Some(v) => Ok(expand_user(v)),
        None => Ok(expand_user("~/.freefall")),
    }
}

/// Whether notes reach the model at all: Freefall's `app_notes` setting,
/// read from `FREEFALL_APP_NOTES` as Freefall reads a boolean (on unless set
/// to something other than 1, true, yes or on).
pub fn enabled() -> bool {
    enabled_from(std::env::var("FREEFALL_APP_NOTES").ok().as_deref())
}

/// `enabled` for the variable's value (None: not set).
pub fn enabled_from(raw: Option<&str>) -> bool {
    raw.is_none_or(|v| matches!(text::lower(v).as_str(), "1" | "true" | "yes" | "on"))
}

#[derive(Debug, Clone)]
pub struct AppNotes {
    path: PathBuf,
}

impl AppNotes {
    pub fn new(path: impl AsRef<Path>) -> AppNotes {
        AppNotes {
            path: expand_user(&path.as_ref().to_string_lossy()),
        }
    }

    pub fn in_data_dir(dir: impl AsRef<Path>) -> AppNotes {
        AppNotes::new(expand_user(&dir.as_ref().to_string_lossy()).join(FILE_NAME))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn cannot_read(&self, why: impl std::fmt::Display) -> AppNotesError {
        AppNotesError(format!("cannot read {}: {why}", self.path.display()))
    }

    /// The stored notes; an error when the file is unreadable.
    fn read(&self) -> Result<Notes, AppNotesError> {
        let bytes = match std::fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(self.cannot_read(e)),
        };
        let raw_text = String::from_utf8(bytes).map_err(|e| self.cannot_read(e))?;
        let raw: Ordered = serde_json::from_str(&raw_text).map_err(|e| self.cannot_read(e))?;
        let Some(Ordered::Object(apps)) = raw.get("apps") else {
            return Err(self.cannot_read("no apps table"));
        };
        let version_ok = match raw.get("version") {
            None => true,
            Some(Ordered::Number(n)) => n.as_i64() == Some(1) || n.as_u64() == Some(1),
            Some(_) => false,
        };
        if !version_ok {
            return Err(self.cannot_read("unsupported app-notes version"));
        }
        // The file can be edited by hand: keep only what the caps allow.
        let mut out: Notes = vec![];
        for (name, lines) in apps {
            let Ordered::Array(lines) = lines else {
                continue;
            };
            if out.len() >= MAX_APPS {
                continue;
            }
            let Ok(name) = check_app(name) else {
                continue;
            };
            let kept: Vec<String> = lines
                .iter()
                .filter_map(|l| l.as_str().and_then(|s| check_line(s).ok()))
                .collect();
            if kept.is_empty() {
                continue;
            }
            let kept = kept.into_iter().take(MAX_LINES).collect();
            // A dict: a name seen again keeps its first place, takes the new notes.
            match out.iter_mut().find(|(n, _)| *n == name) {
                Some(slot) => slot.1 = kept,
                None => out.push((name, kept)),
            }
        }
        Ok(out)
    }

    pub fn all(&self) -> Result<Notes, AppNotesError> {
        self.read()
    }

    /// (stored app name, its notes) for `name`, or None. Never fails: a
    /// broken file means no notes, not a failed task.
    pub fn for_app(&self, name: Option<&str>) -> Option<(String, Vec<String>)> {
        let key = app_key(name?);
        if key.is_empty() {
            return None;
        }
        self.read()
            .ok()?
            .into_iter()
            .find(|(app, _)| app_key(app) == key)
    }

    /// One writer at a time (the app and a terminal can both change notes):
    /// an exclusive `flock` on a lock file next to the notes for the whole
    /// read-modify-write, released when the returned file closes.
    fn locked(&self) -> Result<File, AppNotesError> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        let io = |e: std::io::Error| AppNotesError(e.to_string());
        let dir = self.path.parent().unwrap_or(Path::new("."));
        // Private like the rest of the data folder.
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(io)?;
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(".lock");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(self.path.with_file_name(name))
            .map_err(io)?;
        // SAFETY: flock on a file descriptor this function owns.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return Err(io(std::io::Error::last_os_error()));
        }
        Ok(file)
    }

    /// Replace the file atomically through a unique temp file in the same
    /// folder, so a reader never sees half a file. Call with the lock held.
    fn write(&self, notes: &Notes) -> Result<(), AppNotesError> {
        use std::os::unix::fs::OpenOptionsExt;
        if notes.is_empty() {
            return self.unlink();
        }
        let io = |e: std::io::Error| AppNotesError(e.to_string());
        let dir = self.path.parent().unwrap_or(Path::new("."));
        let base = self.path.file_name().unwrap_or_default().to_string_lossy();
        let (tmp, mut file) = loop {
            let mut r = [0u8; 6];
            getrandom::getrandom(&mut r).map_err(|e| AppNotesError(e.to_string()))?;
            let tag: String = r.iter().map(|b| format!("{b:02x}")).collect();
            let tmp = dir.join(format!("{base}.{tag}.tmp"));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)
            {
                Ok(f) => break (tmp, f),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(io(e)),
            }
        };
        let done = file
            .write_all(dump(notes).as_bytes())
            .and_then(|()| file.sync_all())
            .and_then(|()| std::fs::rename(&tmp, &self.path));
        if let Err(e) = done {
            let _ = std::fs::remove_file(&tmp);
            return Err(io(e));
        }
        Ok(())
    }

    fn unlink(&self) -> Result<(), AppNotesError> {
        match std::fs::remove_file(&self.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(AppNotesError(e.to_string())),
            _ => Ok(()),
        }
    }

    /// Append one note for `app`; returns the app's stored name (as first
    /// added, so "mail.app" adds to "Mail") and its notes.
    pub fn add(&self, app: &str, line: &str) -> Result<(String, Vec<String>), AppNotesError> {
        let app = check_app(app)?;
        let line = check_line(line)?;
        let _lock = self.locked()?;
        let mut notes = self.read()?;
        let key = app_key(&app);
        let i = match notes.iter().position(|(a, _)| app_key(a) == key) {
            Some(i) => i,
            None => {
                if notes.len() >= MAX_APPS {
                    return err(format!(
                        "notes are kept for at most {MAX_APPS} apps; remove one first"
                    ));
                }
                notes.push((app, vec![]));
                notes.len() - 1
            }
        };
        let (stored, lines) = &mut notes[i];
        if lines.contains(&line) {
            // Exact text only (case counts): two equal notes add nothing.
            return err(format!("{stored} already has that note"));
        }
        if lines.len() >= MAX_LINES {
            return err(format!(
                "{stored} already has {MAX_LINES} notes; remove some first"
            ));
        }
        lines.push(line);
        let out = (stored.clone(), lines.clone());
        self.write(&notes)?;
        Ok(out)
    }

    /// Forget every note for `app`; returns its stored name, or None when it
    /// had none.
    pub fn remove(&self, app: &str) -> Result<Option<String>, AppNotesError> {
        let key = app_key(app);
        if key.is_empty() {
            return Ok(None);
        }
        let _lock = self.locked()?;
        let mut notes = self.read()?;
        let Some(i) = notes.iter().position(|(a, _)| app_key(a) == key) else {
            return Ok(None);
        };
        let (stored, _) = notes.remove(i);
        self.write(&notes)?;
        Ok(Some(stored))
    }

    /// Delete the notes file (all apps).
    pub fn clear(&self) -> Result<(), AppNotesError> {
        let _lock = self.locked()?;
        self.unlink()
    }
}

/// A string as Python's `json.dump(..., ensure_ascii=False)` writes it.
fn json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// The file as Python writes it: `json.dump({"version": 1, "apps": notes},
/// ensure_ascii=False, indent=2)`, no trailing newline.
pub fn dump(notes: &Notes) -> String {
    let mut out = String::from("{\n  \"version\": 1,\n  \"apps\": {");
    if notes.is_empty() {
        out.push('}');
    }
    for (i, (app, lines)) in notes.iter().enumerate() {
        out.push_str(if i == 0 { "\n    " } else { ",\n    " });
        json_str(&mut out, app);
        out.push_str(": [");
        for (j, line) in lines.iter().enumerate() {
            out.push_str(if j == 0 { "\n      " } else { ",\n      " });
            json_str(&mut out, line);
        }
        out.push_str(if lines.is_empty() { "]" } else { "\n    ]" });
        if i + 1 == notes.len() {
            out.push_str("\n  }");
        }
    }
    out.push_str("\n}");
    out
}

/// What the `notes` command printed and its exit code.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

pub const NOTES_USAGE: &str =
    "usage: pilot-brain notes [--json] [{list,add,remove,clear}] [app] [text]";

/// `freefall notes`: list, add, remove or clear per-app notes. `args` are
/// the words after `notes`: `[--json] [list | add APP TEXT | remove APP |
/// clear]`, with `--` before an app name or note that starts with `-`.
/// `--json` prints one JSON object, which the client's Settings reads:
/// `{"ok", "error", "app", "apps", "enabled"}`, ASCII only. `running` lists
/// the running apps, for the hint when an app is added under a name macOS
/// does not show.
pub fn notes_command(
    args: &[String],
    store: &AppNotes,
    enabled: bool,
    running: impl Fn() -> Vec<(String, String)>,
) -> Output {
    let usage = |why: &str| Output {
        stdout: String::new(),
        stderr: format!("{NOTES_USAGE}\npilot-brain notes: error: {why}\n"),
        code: 2,
    };
    let mut json = false;
    let mut i = 0;
    while let Some(a) = args.get(i) {
        match a.as_str() {
            "--json" => json = true,
            "--" => {}
            a if a.starts_with('-') && a.len() > 1 => {
                return usage(&format!("unrecognized arguments: {a}"));
            }
            _ => break,
        }
        i += 1;
    }
    let cmd = args.get(i).map(String::as_str).unwrap_or("list");
    // The sub-command's own words: `--` ends its options.
    let mut words: Vec<&str> = vec![];
    let mut options_end = false;
    for a in args.iter().skip(i + 1) {
        if !options_end && a == "--" {
            options_end = true;
        } else if !options_end && a.starts_with('-') && a.len() > 1 {
            return usage(&format!("unrecognized arguments: {a}"));
        } else {
            words.push(a);
        }
    }
    let wanted = match cmd {
        "list" | "clear" => 0,
        "remove" => 1,
        "add" => 2,
        other => {
            return usage(&format!(
                "argument notes_cmd: invalid choice: '{other}' (choose from list, add, remove, clear)"
            ));
        }
    };
    if words.len() < wanted {
        return usage("the following arguments are required: app");
    }
    if words.len() > wanted {
        return usage(&format!(
            "unrecognized arguments: {}",
            words[wanted..].join(" ")
        ));
    }
    if json {
        notes_json(cmd, &words, store, enabled)
    } else {
        notes_text(cmd, &words, store, enabled, running)
    }
}

fn notes_text(
    cmd: &str,
    words: &[&str],
    store: &AppNotes,
    enabled: bool,
    running: impl Fn() -> Vec<(String, String)>,
) -> Output {
    let mut out = Output::default();
    let result: Result<i32, AppNotesError> = (|| {
        match cmd {
            "add" => {
                let (app, lines) = store.add(words[0], words[1])?;
                out.stdout += &format!("{app}: {} of {MAX_LINES} notes\n", lines.len());
                if let Some(shown) = shown_name_hint(&app, &running()) {
                    out.stderr += &format!(
                        "note: macOS shows this app as \"{shown}\" here, and notes are matched by that name, \
                         so these will not be used. Add them under it: pilot-brain notes add \"{shown}\" \"...\"\n"
                    );
                }
            }
            "remove" => match store.remove(words[0])? {
                None => {
                    out.stdout += &format!("no notes for {}\n", text::strip(words[0]));
                    return Ok(1);
                }
                Some(app) => out.stdout += &format!("removed the notes for {app}\n"),
            },
            "clear" => {
                store.clear()?;
                out.stdout += "removed all app notes\n";
            }
            _ => {
                let notes = store.all()?;
                if notes.is_empty() {
                    out.stdout += "no app notes yet: pilot-brain notes add <App> \"<note>\"\n";
                }
                for (app, lines) in &notes {
                    out.stdout += &format!("{app}:\n");
                    for line in lines {
                        out.stdout += &format!("  - {line}\n");
                    }
                }
                out.stdout += &format!(
                    "(up to {MAX_APPS} apps, {MAX_LINES} notes each, {MAX_CHARS} characters per note; \
                     stored in {})\n",
                    store.path().display()
                );
                if !enabled {
                    out.stdout += "note: app_notes is off in the config, so these are not sent to the model\n";
                }
            }
        }
        Ok(0)
    })();
    match result {
        Ok(code) => out.code = code,
        Err(e) => {
            out.stderr += &format!("error: {e}\n");
            out.code = 2;
        }
    }
    out
}

fn notes_json(cmd: &str, words: &[&str], store: &AppNotes, enabled: bool) -> Output {
    let mut ok = true;
    let mut error: Option<String> = None;
    let mut app: Option<String> = None;
    let done = match cmd {
        "add" => store.add(words[0], words[1]).map(|(a, _)| app = Some(a)),
        "remove" => store.remove(words[0]).map(|a| {
            if a.is_none() {
                ok = false;
                error = Some(format!("no notes for {}", text::strip(words[0])));
            }
            app = a;
        }),
        "clear" => store.clear(),
        _ => Ok(()),
    };
    if let Err(e) = done {
        ok = false;
        error = Some(e.0);
    }
    // What is stored now, also after a refused change.
    let apps = match store.all() {
        Ok(notes) => notes,
        Err(e) => {
            ok = false;
            error = error.or(Some(e.0));
            vec![]
        }
    };
    let s = |v: Option<String>| v.map_or(Ordered::Null, Ordered::String);
    let value = Ordered::Object(vec![
        ("ok".into(), Ordered::Bool(ok)),
        ("error".into(), s(error)),
        ("app".into(), s(app)),
        (
            "apps".into(),
            Ordered::Object(
                apps.into_iter()
                    .map(|(a, lines)| {
                        (
                            a,
                            Ordered::Array(lines.into_iter().map(Ordered::String).collect()),
                        )
                    })
                    .collect(),
            ),
        ),
        ("enabled".into(), Ordered::Bool(enabled)),
    ]);
    Output {
        stdout: format!("{}\n", crate::pyjson::dumps(&value)),
        stderr: String::new(),
        code: if ok { 0 } else { 1 },
    }
}

/// (bundle file name, shown name) for each running app, read from macOS's
/// `lsappinfo list` (each entry's quoted name and its `bundle path`); empty
/// off macOS or when it cannot be read.
pub fn running_apps() -> Vec<(String, String)> {
    let Ok(out) = std::process::Command::new("/usr/bin/lsappinfo")
        .arg("list")
        .output()
    else {
        return vec![];
    };
    parse_lsappinfo(&String::from_utf8_lossy(&out.stdout))
}

pub fn parse_lsappinfo(listing: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut shown: Option<String> = None;
    for line in listing.lines() {
        let t = line.trim_start();
        // ` 12) "Mail" ASN:0x0-0x1a01a: `
        if let Some((num, rest)) = t.split_once(") \"")
            && !num.is_empty()
            && num.bytes().all(|b| b.is_ascii_digit())
        {
            shown = rest.rsplit_once("\" ASN:").map(|(n, _)| n.to_string());
            continue;
        }
        if let Some(path) = t
            .strip_prefix("bundle path=\"")
            .and_then(|p| p.strip_suffix('"'))
            && let (Some(name), Some(file)) = (shown.take(), Path::new(path).file_name())
            && path.ends_with(".app")
            && !name.is_empty()
        {
            out.push((file.to_string_lossy().into_owned(), name));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_bundle_and_shown_names_from_lsappinfo() {
        let listing = concat!(
            " 1) \"loginwindow\" ASN:0x0-0x2002: \n",
            "    bundleID=\"com.apple.loginwindow\"\n",
            "    bundle path=\"/System/Library/CoreServices/loginwindow.app\"\n",
            " 2) \"universalaccessd\" ASN:0x0-0xb00b: \n",
            "    bundle path=\"/usr/sbin/universalaccessd\"\n",
            "31) \"Courrier\" ASN:0x0-0x1a01a: \n",
            "    bundle path=\"/System/Applications/Mail.app\"\n",
        );
        assert_eq!(
            parse_lsappinfo(listing),
            vec![
                ("loginwindow.app".to_string(), "loginwindow".to_string()),
                ("Mail.app".to_string(), "Courrier".to_string()),
            ]
        );
    }

    #[test]
    fn settings_read_as_freefall_reads_them() {
        // config.py `_coerce` for a bool: only these words are on.
        assert!(enabled_from(None));
        for on in ["1", "true", "TRUE", "Yes", "on"] {
            assert!(enabled_from(Some(on)), "{on}");
        }
        for off in ["0", "false", "no", "off", "", " 1", "2", "enabled"] {
            assert!(!enabled_from(Some(off)), "{off}");
        }
        let home = std::env::var("HOME").unwrap();
        assert_eq!(
            data_dir_from(None).unwrap(),
            Path::new(&home).join(".freefall")
        );
        assert_eq!(
            data_dir_from(Some("~/notes")).unwrap(),
            Path::new(&home).join("notes")
        );
        assert_eq!(
            data_dir_from(Some("/srv/ff")).unwrap(),
            Path::new("/srv/ff")
        );
        assert_eq!(data_dir_from(Some(".")).unwrap(), Path::new("."));
        for blank in ["", "  ", "\t"] {
            assert!(data_dir_from(Some(blank)).is_err(), "{blank:?}");
        }
    }

    #[test]
    fn dump_writes_python_indent_two() {
        let notes = vec![(
            "Mail".to_string(),
            vec!["Sign \"Best\"".to_string(), "é".to_string()],
        )];
        assert_eq!(
            dump(&notes),
            "{\n  \"version\": 1,\n  \"apps\": {\n    \"Mail\": [\n      \"Sign \\\"Best\\\"\",\n      \"é\"\n    ]\n  }\n}"
        );
    }
}
