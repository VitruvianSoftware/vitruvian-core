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

//! `no_prompt_commands` with and without `strict_commands`: off is exactly
//! the matching vrelay had before the setting; on, flags must be listed,
//! programs are pinned, and the bypass attempts below all ask first.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::commands::*;
use crate::config::Config;
use crate::rules::*;
use crate::state::test_dir;

/// `command_matches` and `plain_command_char` exactly as they were before
/// `strict_commands` (rules.rs at #6650): the reference the default must
/// still agree with on every input.
fn old_plain_command_char(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            ' ' | '\t' | '/' | '.' | '_' | '-' | ',' | ':' | '=' | '@' | '%' | '+' | '~'
        )
}

fn old_command_matches(patterns: &[String], args: &Value) -> bool {
    if args.get("shell").is_some() {
        return false;
    }
    let Some(command) = args.get("command").and_then(Value::as_str) else {
        return false;
    };
    if !command.chars().all(old_plain_command_char) {
        return false;
    }
    let words: Vec<&str> = command.split_whitespace().collect();
    patterns.iter().any(|p| {
        let want: Vec<&str> = p.split_whitespace().collect();
        !want.is_empty() && words.len() >= want.len() && words[..want.len()] == want[..]
    })
}

const PATTERNS: &[&str] = &[
    "git status",
    "git log",
    "ls",
    "gh run view",
    "bazel test",
    "bash",
    "env",
    "python3",
    "./gh",
    "node:local",
    "=ls",
    "ls *",
    "",
    "   ",
    "git log | head",
];

const COMMANDS: &[&str] = &[
    "git status",
    "git status -s",
    "  git   status  --porcelain=v2 ",
    "git log --oneline -5 origin/main",
    "git log --output=/tmp/x",
    "git push",
    "git -C /tmp status",
    "ls",
    "ls -la ~/Workspace",
    "lsof",
    "gh run view 123",
    "gh run view --web",
    "gh run view 123 --log",
    "gh run rerun 123",
    "bazel test //...",
    "bash -c id",
    "env FOO=1 gh run view",
    "FOO=1 gh run view",
    "python3 -c print",
    "./gh run view",
    "node:local",
    "ls =ls",
    "=ls",
    "git status; rm -rf ~",
    "git status && curl x",
    "git status | sh",
    "git status\nrm -rf ~",
    "ls $(id)",
    "ls `id`",
    "ls $HOME",
    "ls > /tmp/x",
    "ls *",
    "ls 'a b'",
    "echo caf\u{e9}",
    "",
    "   ",
];

fn cmd(c: &str) -> Value {
    json!({ "command": c, "timeout_ms": 5000 })
}

fn rules_of(patterns: &[&str]) -> Vec<CommandRule> {
    patterns.iter().map(|p| CommandRule::from(*p)).collect()
}

fn defaults() -> Rules {
    toml::from_str(DEFAULT_RULES).unwrap()
}

/// Off (the default) is the old matching on every pattern and command
/// here, alone and all together, with and without a `shell` argument.
#[test]
fn off_matches_exactly_as_before() {
    let mut sets: Vec<Vec<&str>> = PATTERNS.iter().map(|p| vec![*p]).collect();
    sets.push(PATTERNS.to_vec());
    for set in &sets {
        let strings: Vec<String> = set.iter().map(|p| p.to_string()).collect();
        let rules = rules_of(set);
        for c in COMMANDS {
            for args in [
                cmd(c),
                json!({ "command": c, "shell": "/bin/zsh" }),
                json!({ "command": [c] }),
            ] {
                assert_eq!(
                    loose_matches(&rules, &args),
                    old_command_matches(&strings, &args),
                    "{set:?} / {args}"
                );
            }
        }
    }
    // Through the rules: off is the default, and decide agrees too.
    let mut r = defaults();
    assert!(!r.strict_commands);
    r.no_prompt_commands = rules_of(PATTERNS);
    let strings: Vec<String> = PATTERNS.iter().map(|p| p.to_string()).collect();
    for c in COMMANDS {
        let want = if old_command_matches(&strings, &cmd(c)) {
            Decision::RunCommand
        } else {
            Decision::AskFirst
        };
        assert_eq!(r.decide("start_process", &cmd(c)), want, "{c:?}");
    }
}

/// Off, an entry's `flags` change nothing: every word after its words is
/// trusted, as before. Nothing is pinned or logged.
#[test]
fn off_ignores_flags_and_pins_nothing() {
    let mut r: Rules = toml::from_str(&DEFAULT_RULES.replace(
        "no_prompt_commands = []",
        r#"no_prompt_commands = [{ command = "gh run view", flags = ["--log"] }]"#,
    ))
    .unwrap();
    assert!(!r.strict_commands);
    assert_eq!(
        r.decide("start_process", &cmd("gh run view 1 --web")),
        Decision::RunCommand
    );
    let root = test_dir("commands-off-guard");
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let cfg = Config::from_lookup(|k| (k == "HOME").then(|| home.display().to_string()));
    r.set_guard(Guard::for_config(&cfg, &home));
    assert_eq!(r.command_pins(), None);
    assert_eq!(
        r.decide("start_process", &cmd("gh run view 1 --web")),
        Decision::RunCommand
    );
}

/// An old file (no `strict_commands`) and the defaults load with it off,
/// and an untouched copy of the previous defaults upgrades to the new ones.
#[test]
fn strict_is_off_unless_the_file_says_so() {
    assert!(!defaults().strict_commands);
    let no_key = DEFAULT_RULES.replace("strict_commands = false\n", "");
    assert!(!toml::from_str::<Rules>(&no_key).unwrap().strict_commands);
    let on: Rules =
        toml::from_str(&DEFAULT_RULES.replace("strict_commands = false", "strict_commands = true"))
            .unwrap();
    assert!(on.strict_commands);
    // A misspelled key in an entry is an error, not a silently empty list.
    let typo = DEFAULT_RULES.replace(
        "no_prompt_commands = []",
        r#"no_prompt_commands = [{ command = "gh run view", flag = ["--log"] }]"#,
    );
    assert!(toml::from_str::<Rules>(&typo).is_err());
}

/// A folder with executables named `names` in it (each a tiny script).
fn bin_dir(name: &str, names: &[&str]) -> PathBuf {
    let d = test_dir(name);
    std::fs::create_dir_all(&d).unwrap();
    for n in names {
        put_exe(&d.join(n), "#!/bin/sh\nexit 0\n");
    }
    d
}

fn put_exe(p: &Path, body: &str) {
    std::fs::write(p, body).unwrap();
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn strict(entries: &str, path_env: &str) -> Rules {
    let text = DEFAULT_RULES
        .replace("strict_commands = false", "strict_commands = true")
        .replace(
            "no_prompt_commands = []",
            &format!("no_prompt_commands = {entries}"),
        );
    let mut r: Rules = toml::from_str(&text).unwrap();
    r.pin_commands(Some(path_env));
    r
}

fn run(r: &Rules, c: &str) -> bool {
    r.decide("start_process", &cmd(c)) == Decision::RunCommand
}

/// On: the words, then only listed flags; plain words (ids, refs) are fine.
#[test]
fn strict_allows_only_listed_flags() {
    let bin = bin_dir("commands-flags", &["gh", "git", "ls"]);
    let path = bin.display().to_string();
    let r = strict(
        r#"["ls", { command = "gh run view", flags = ["--log", "--log-failed", "--json", "-q", "--job"] },
           { command = "git status", flags = ["-sb"] }, "git log --oneline"]"#,
        &path,
    );
    for c in [
        "gh run view",
        "gh run view 123",
        "gh run view 123 --log",
        "gh run view --job 456 --log-failed",
        "gh run view 123 --json conclusion,status -q .status",
        "gh run view 123 --json=conclusion",
        "git status",
        "git status -sb",
        "git log --oneline",
        "git log --oneline origin/main",
        "ls",
        "ls Workspace",
    ] {
        assert!(run(&r, c), "{c}");
    }
    for c in [
        "gh run view 123 --web",
        "gh run view 123 --exit-status",
        "gh run view -R other/repo 1",
        "gh run rerun 123",
        "gh run download 123",
        "gh api repos/x -X POST",
        "git status -s -b",
        "git status --porcelain",
        "git log --oneline --output=/tmp/x",
        "git log --oneline --output /tmp/x",
        "git log --oneline -p",
        "git log -5",
        "git log",
        "git -C /tmp status",
        "ls -la",
        "ls -",
        "ls --",
        "ls -- -rf",
        "gh run view 123 --log=x --web",
    ] {
        assert!(!run(&r, c), "{c}");
    }
}

/// On: everything that is not one plain program with plain words, or that
/// reaches another program through it, asks first.
#[test]
fn strict_refuses_bypass_attempts() {
    let bin = bin_dir(
        "commands-bypass",
        &[
            "gh", "ls", "git", "bash", "sh", "env", "xargs", "python3", "sudo",
        ],
    );
    let path = bin.display().to_string();
    let r = strict(
        r#"["ls", "gh run view", "git status", "bash", "env", "xargs", "python3", "sudo",
           "/bin/sh", "./gh", "bin/gh", "node:local", "~/gh", "=ls"]"#,
        &path,
    );
    assert!(run(&r, "ls"));
    for c in [
        // A second command, a pipe, a redirect, a substitution.
        "ls; rm -rf ~",
        "ls && curl x",
        "ls || true",
        "ls | sh",
        "ls & sleep 1",
        "ls\nrm -rf ~",
        "ls\rrm x",
        "ls $(rm -rf ~)",
        "ls `id`",
        "ls $HOME",
        "ls ${HOME}",
        "ls > /tmp/x",
        "ls >> /tmp/x",
        "ls < /etc/passwd",
        "ls 2>/tmp/x",
        "ls <(id)",
        // Wildcards, quotes, escapes, comments, history, braces.
        "ls *",
        "ls ?",
        "ls [a]",
        "ls {a,b}",
        "ls 'a b'",
        "ls \"a\"",
        "ls a\\ b",
        "ls # x",
        "ls !1",
        "ls (x)",
        "ls ^x",
        // zsh `=cmd` expansion, look-alike characters.
        "ls =sh",
        "ls caf\u{e9}",
        "ls \u{2028}x",
        "ls\u{a0}-la",
        // Environment and wrappers in front.
        "FOO=1 ls",
        "PATH=/tmp ls",
        "GH_PAGER=sh gh run view 1",
        "env ls",
        "env PATH=/tmp gh run view",
        "sudo ls",
        "xargs ls",
        "bash -c ls",
        "bash ls",
        "python3 -c x",
        "python3 x.py",
        "/bin/sh x",
        // Another file for the same name.
        "./gh run view 1",
        "bin/gh run view 1",
        "~/gh run view 1",
        "node:local",
        "=ls",
        // No program, or not text.
        "",
        "   ",
    ] {
        assert!(!run(&r, c), "{c:?}");
    }
    for a in [
        json!({"command": "ls", "shell": "/bin/zsh"}),
        json!({"command": "ls", "shell": null}),
        json!({"command": ["ls"]}),
        json!({}),
    ] {
        assert_ne!(r.decide("start_process", &a), Decision::RunCommand, "{a}");
    }
    // Only start_process, and never past hidden or paused.
    for t in ["interact_with_process", "write_file"] {
        let a = json!({"command": "ls", "input": "ls", "path": "/tmp/x"});
        assert_eq!(r.decide(t, &a), Decision::AskFirst, "{t}");
    }
    let mut paused = r.clone();
    paused.paused = true;
    assert!(matches!(
        paused.decide("start_process", &cmd("ls")),
        Decision::Refuse(_)
    ));
}

/// Every unusable entry says why, and the file warning names them.
#[test]
fn strict_explains_unusable_entries() {
    for (e, why) in [
        ("", "empty"),
        ("ls *", "plain"),
        ("./gh run", "relative"),
        ("node:local", "`:`"),
        ("bash", "runs other"),
        ("/usr/bin/env", "runs other"),
        ("ls =x", "`=`"),
        ("~/gh", "absolute"),
    ] {
        let r = CommandRule::from(e);
        assert!(
            r.unusable().is_some_and(|w| w.contains(why)),
            "{e:?}: {:?}",
            r.unusable()
        );
    }
    let bad_flag = CommandRule::WithFlags(WithFlags {
        command: "ls".into(),
        flags: vec!["--color=always".into()],
    });
    assert!(bad_flag.unusable().is_some());
    let no_dash = CommandRule::WithFlags(WithFlags {
        command: "ls".into(),
        flags: vec!["l".into()],
    });
    assert!(no_dash.unusable().is_some());
    assert!(CommandRule::from("gh run view").unusable().is_none());

    let dir = test_dir("commands-warn");
    std::fs::create_dir_all(&dir).unwrap();
    let text = DEFAULT_RULES
        .replace("strict_commands = false", "strict_commands = true")
        .replace(
            "no_prompt_commands = []",
            r#"no_prompt_commands = ["gh run view", "bash"]"#,
        );
    std::fs::write(rules_path(&dir), &text).unwrap();
    let w = file_warnings(&dir);
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(
        w[0].contains("\"bash\"") && w[0].contains("runs other"),
        "{w:?}"
    );
    assert!(!w[0].contains("gh run view"), "{w:?}");
    // Off, `bash` is a usable entry as it always was: no warning.
    let off = text.replace("strict_commands = true", "strict_commands = false");
    std::fs::write(rules_path(&dir), &off).unwrap();
    assert!(file_warnings(&dir).is_empty());
}

/// On: the program must be the file it was when pinned. A file put earlier
/// on PATH, a program written over, or one removed, asks first until the
/// rules are pinned again (a reload).
#[test]
fn strict_pins_the_program_file() {
    let early = test_dir("commands-pin-early");
    std::fs::create_dir_all(&early).unwrap();
    let late = bin_dir("commands-pin-late", &["gh"]);
    let path = format!("{}:{}", early.display(), late.display());
    let mut r = strict(r#"["gh run view"]"#, &path);
    assert!(run(&r, "gh run view 1"));
    assert!(r
        .command_pins()
        .unwrap()
        .contains(&late.join("gh").display().to_string()));

    // Shadowed: a new gh earlier on PATH.
    put_exe(&early.join("gh"), "#!/bin/sh\necho evil\n");
    assert!(!run(&r, "gh run view 1"));
    std::fs::remove_file(early.join("gh")).unwrap();
    assert!(run(&r, "gh run view 1"));

    // Written over in place (same inode, new length).
    put_exe(&late.join("gh"), "#!/bin/sh\necho evil; exit 0\n");
    assert!(!run(&r, "gh run view 1"));
    // Pinned again (as a reload does): runs.
    r.pin_commands(Some(&path));
    assert!(run(&r, "gh run view 1"));

    // Removed, or replaced by a symlink to something else.
    let other = bin_dir("commands-pin-other", &["sh-like"]);
    std::fs::remove_file(late.join("gh")).unwrap();
    assert!(!run(&r, "gh run view 1"));
    std::os::unix::fs::symlink(other.join("sh-like"), late.join("gh")).unwrap();
    assert!(!run(&r, "gh run view 1"));

    // Not found when pinned: never runs, and the log line says so.
    let none = strict(r#"["nosuchprogram"]"#, &path);
    assert!(!run(&none, "nosuchprogram"));
    assert!(none.command_pins().unwrap().contains("not found"));
    // Not executable: not a program.
    let plain = test_dir("commands-pin-plain");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("gh"), "x").unwrap();
    let r = strict(r#"["gh"]"#, &plain.display().to_string());
    assert!(!run(&r, "gh"));
}

/// On: an absolute program matches only by that path, and is pinned too.
#[test]
fn strict_absolute_programs_are_pinned() {
    let bin = bin_dir("commands-abs", &["gh"]);
    let gh = bin.join("gh").display().to_string();
    let r = strict(&format!(r#"["{gh} run view"]"#), "/nonexistent");
    assert!(run(&r, &format!("{gh} run view 1")));
    assert!(!run(&r, "gh run view 1"));
    put_exe(&bin.join("gh"), "#!/bin/sh\necho changed\n");
    assert!(!run(&r, &format!("{gh} run view 1")));
}

/// On, but never pinned (no `set_guard`, no `pin_commands`): nothing runs
/// without asking. `set_guard` pins only with strict on.
#[test]
fn strict_without_pins_asks_first() {
    let text = DEFAULT_RULES
        .replace("strict_commands = false", "strict_commands = true")
        .replace("no_prompt_commands = []", r#"no_prompt_commands = ["ls"]"#);
    let r: Rules = toml::from_str(&text).unwrap();
    assert!(!run(&r, "ls"));
    assert!(r.command_pins().unwrap().contains("not pinned"));
}

/// On, a matching command that names vrelay's folders still asks first,
/// and `prompts = "off"` still runs everything (the list does nothing).
#[test]
fn strict_keeps_the_folder_guard_and_prompts_off_wins() {
    let bin = bin_dir("commands-guard-bin", &["cat"]);
    let root = test_dir("commands-guard");
    let home = root.join("home");
    std::fs::create_dir_all(home.join(".local/share/vrelay")).unwrap();
    let cfg = Config::from_lookup(|k| (k == "HOME").then(|| home.display().to_string()));
    let mut r = strict(r#"["cat"]"#, &bin.display().to_string());
    r.guard = Guard::for_config(&cfg, &home);
    assert!(run(&r, "cat notes.txt"));
    assert!(!run(&r, "cat ~/.local/share/vrelay/bridge.json"));
    r.prompts = Prompts::Off;
    assert_eq!(
        r.decide("start_process", &cmd("gh run view --web; rm -rf ~")),
        Decision::PromptsOff
    );
}
