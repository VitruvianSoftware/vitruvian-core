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

//! Per-app notes against the pinned Python store, `plain_note` and
//! `freefall notes` (fixtures/record_app_notes.py): every name comparison,
//! cleaned note, read, change (with the file's exact bytes after it) and
//! command run must match. Where Python's error names its JSON reader's
//! complaint, only the "cannot read <file>:" part is held. The command's
//! own name differs on purpose: `pilot-brain notes`, not `freefall notes`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use base64::Engine;
use pilot_brain::app_notes::{self, AppNotes, AppNotesError};
use pilot_brain::prompt::plain_note;
use serde_json::{Value, json};

fn fixture() -> Value {
    let path = std::env::var("APP_NOTES").expect("APP_NOTES points at the fixture");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn fresh_dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let d = base.join(format!(
        "notes-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn b64(s: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(s).unwrap()
}

fn place(d: &Path, file: &Value) {
    let p = d.join(app_notes::FILE_NAME);
    if file.is_null() {
    } else if file["dir"] == true {
        std::fs::create_dir(&p).unwrap();
    } else if let Some(b) = file["bytes_b64"].as_str() {
        std::fs::write(&p, b64(b)).unwrap();
    } else {
        std::fs::write(&p, file["text"].as_str().unwrap()).unwrap();
    }
}

fn file_after(d: &Path) -> Value {
    let p = d.join(app_notes::FILE_NAME);
    if p.is_dir() {
        json!({"dir": true})
    } else if !p.exists() {
        Value::Null
    } else {
        json!({"bytes_b64": base64::engine::general_purpose::STANDARD.encode(std::fs::read(&p).unwrap())})
    }
}

/// Python's error, held exactly or (a JSON or file reader's own wording)
/// up to the "cannot read <file>:" part.
fn check_error(case: &str, d: &Path, want: &Value, got: &AppNotesError) {
    let got = got.0.replace(&d.display().to_string(), "{DIR}");
    let want_msg = want["error"].as_str().unwrap();
    if want["exact"] == true {
        assert_eq!(got, want_msg, "{case}");
    } else {
        let head = want_msg.split(": ").next().unwrap();
        assert!(head.starts_with("cannot read "), "{case}: {want_msg}");
        assert!(
            got.starts_with(&format!("{head}: ")) && got.len() > head.len() + 2,
            "{case}: {got:?} is not {head:?} with a reason"
        );
    }
}

fn notes_json(notes: &[(String, Vec<String>)]) -> Value {
    json!(notes.iter().map(|(a, l)| json!([a, l])).collect::<Vec<_>>())
}

#[test]
fn app_keys_match_python() {
    let f = fixture();
    for c in f["keys"].as_array().unwrap() {
        assert_eq!(app_notes::app_key(c[0].as_str().unwrap()), c[1], "{}", c[0]);
    }
}

#[test]
fn plain_notes_match_python() {
    let f = fixture();
    for c in f["plain"].as_array().unwrap() {
        assert_eq!(plain_note(c[0].as_str().unwrap()), c[1], "{}", c[0]);
    }
}

fn running_of(v: &Value) -> Vec<(String, String)> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r[0].as_str().unwrap().to_string(),
                r[1].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[test]
fn shown_name_hints_match_python() {
    let f = fixture();
    for c in f["hints"].as_array().unwrap() {
        let got = app_notes::shown_name_hint(c[0].as_str().unwrap(), &running_of(&c[1]));
        assert_eq!(json!(got), c[2], "{c}");
    }
}

#[test]
fn reads_match_python() {
    let f = fixture();
    for r in f["reads"].as_array().unwrap() {
        let name = r["name"].as_str().unwrap();
        let d = fresh_dir();
        place(&d, &r["file"]);
        let store = AppNotes::in_data_dir(&d);
        match (store.all(), r["all"].get("notes")) {
            (Ok(notes), Some(want)) => assert_eq!(notes_json(&notes), *want, "{name}"),
            (Err(e), None) => check_error(name, &d, &r["all"], &e),
            (got, _) => panic!("{name}: Python {} but Rust {got:?}", r["all"]),
        }
        for q in r["for_app"].as_array().unwrap() {
            let got = store.for_app(q[0].as_str());
            assert_eq!(json!(got), q[1], "{name}: for_app({})", q[0]);
        }
    }
}

#[test]
fn changes_match_python_byte_for_byte() {
    let f = fixture();
    for o in f["ops"].as_array().unwrap() {
        let name = o["name"].as_str().unwrap();
        let d = fresh_dir();
        place(&d, &o["file"]);
        let store = AppNotes::in_data_dir(&d);
        for (i, s) in o["steps"].as_array().unwrap().iter().enumerate() {
            let step = s["step"].as_array().unwrap();
            let arg = |n: usize| step[n].as_str().unwrap();
            let got: Result<Value, AppNotesError> = match arg(0) {
                "add" => store.add(arg(1), arg(2)).map(|(a, l)| json!([a, l])),
                "remove" => store.remove(arg(1)).map(|a| json!(a)),
                "clear" => store.clear().map(|()| Value::Null),
                other => panic!("unknown step {other}"),
            };
            let case = format!("{name} step {i} {step:?}");
            match (got, s["result"].get("ok")) {
                (Ok(v), Some(want)) => assert_eq!(v, *want, "{case}"),
                (Err(e), None) => check_error(&case, &d, &s["result"], &e),
                (got, _) => panic!("{case}: Python {} but Rust {got:?}", s["result"]),
            }
            assert_eq!(file_after(&d), s["file"], "{case}: the file after");
        }
    }
}

#[test]
fn the_folder_and_file_are_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let d = fresh_dir().join("new").join(".freefall");
    let store = AppNotes::in_data_dir(&d);
    store.add("Mail", "Sign with Best").unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&d), 0o700);
    assert_eq!(mode(&d.join(app_notes::FILE_NAME)), 0o600);
    assert_eq!(mode(&d.join("app-notes.json.lock")), 0o600);
    // No temp file is left next to it.
    let names: Vec<String> = std::fs::read_dir(&d)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
}

#[test]
fn concurrent_writers_lose_no_note() {
    // Each writer adds to its own app; the lock keeps every read-modify-write whole.
    let d = fresh_dir();
    let threads: Vec<_> = (0..8)
        .map(|t| {
            let d = d.clone();
            std::thread::spawn(move || {
                let store = AppNotes::in_data_dir(&d);
                for n in 0..5 {
                    store.add(&format!("App{t}"), &format!("note {n}")).unwrap();
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    let notes = AppNotes::in_data_dir(&d).all().unwrap();
    assert_eq!(notes.len(), 8);
    assert!(notes.iter().all(|(_, l)| l.len() == 5), "{notes:?}");
}

#[test]
fn the_notes_command_matches_python() {
    let f = fixture();
    for c in f["cli"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let d = fresh_dir();
        place(&d, &c["file"]);
        let args: Vec<String> = c["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().to_string())
            .collect();
        let running = running_of(&c["running"]);
        let out = app_notes::notes_command(
            &args,
            &AppNotes::in_data_dir(&d),
            c["enabled"] == true,
            || running.clone(),
        );
        let dir = d.display().to_string();
        let ours = |s: &str| s.replace(&dir, "{DIR}");
        let python = |v: &Value| {
            v.as_str()
                .unwrap()
                .replace("freefall notes add", "pilot-brain notes add")
        };
        assert_eq!(
            out.code as i64,
            c["code"].as_i64().unwrap(),
            "{name}: {out:?}"
        );
        if name.starts_with("usage_") {
            // argparse words its usage errors its own way; the exit code and
            // nothing on stdout are the contract.
            assert_eq!(out.stdout, "", "{name}");
            assert!(
                out.stderr.starts_with("usage: pilot-brain notes"),
                "{name}: {out:?}"
            );
        } else {
            assert_eq!(ours(&out.stdout), python(&c["stdout"]), "{name}: stdout");
            assert_eq!(ours(&out.stderr), python(&c["stderr"]), "{name}: stderr");
        }
        assert_eq!(file_after(&d), c["after"], "{name}: the file after");
    }
}
