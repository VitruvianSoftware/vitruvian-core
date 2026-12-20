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

//! The local rules: which `desktop-commander` tools the relay may see, which
//! run without asking, and which ask first. The file lives on this Mac, is
//! read at start and on `SIGHUP`, and nothing received from the relay can
//! change it. The default is to ask: a tool runs silently only if it is named
//! in `no_prompt`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;
use vitruvian_relay_protocol::ToolDef;

use crate::commands::{self, CommandRule, Pins};
use crate::config::Config;
use crate::state::write_private;
use crate::Result;

/// The arguments that name a file or folder, in desktop-commander 0.3.6's
/// tools (`paths` is a list of them).
const PATH_ARGS: &[&str] = &[
    "path",
    "file_path",
    "source",
    "destination",
    "outputPath",
    // Not in 0.3.6's schema at the top level (see `path_args`), but a name
    // that would be a path if a later version has it there.
    "sourcePdf",
    "sourcePdfPath",
];
/// The file tools whose calls name a path (`PATH_ARGS`, or `paths`). While
/// folders are limited, one of these called with no path at all is refused:
/// desktop-commander would pick a folder of its own for it.
const FILE_TOOLS: &[&str] = &[
    "read_file",
    "read_multiple_files",
    "write_file",
    "edit_block",
    "move_file",
    "create_directory",
    "list_directory",
    "get_file_info",
    "start_search",
    "write_pdf",
];

/// The tools that read what is under their `path`, however deep: one rooted
/// at or above a guarded folder would reach it.
const SEARCH_TOOLS: &[&str] = &["start_search"];

/// Folders a remote call may never touch: vrelay's own sign-in, device key,
/// logs and install, and desktop-commander's own folder (its log holds
/// every call's arguments). Ruling R17. A path is resolved the way the call
/// would see it (`~`, relative to the working folder, `..`, symlinks)
/// before it is checked; a search rooted at or above one of these asks
/// first. The folders the file tools *may* use are `allowed_folders`
/// (Rules::decide), resolved by the same code.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Guard {
    /// Each folder as written and as resolved, lowercased (APFS ignores
    /// case by default; erring that way only refuses more).
    roots: Vec<PathBuf>,
    home: PathBuf,
    cwd: PathBuf,
    /// Whether upper and lower case are the same folder: paths are compared
    /// lowercased when so, exactly when not. True for the guard (it only
    /// refuses more), as measured on the volume for the allowed folders.
    fold: bool,
}

impl Guard {
    /// The folders for this configuration, relative paths from this
    /// process's working folder (desktop-commander inherits it).
    pub fn new(cfg: &Config) -> Guard {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
        Guard::for_config(cfg, &cwd)
    }

    pub fn for_config(cfg: &Config, cwd: &Path) -> Guard {
        let h = &cfg.home;
        Guard::with_roots(
            h,
            cwd,
            &[
                cfg.dir.clone(),
                cfg.log_dir.clone(),
                h.join("Library/Application Support/vrelay"),
                h.join("Library/Logs/vrelay"),
                h.join(".local/share/vrelay"),
                h.join(crate::bridge::DC_CONFIG_DIR),
            ],
        )
    }

    /// A guard of the same home and working folders whose roots are the
    /// folders a person allowed (`~` and relative paths as in a call).
    ///
    /// Compared exactly on a case-sensitive volume: lowercasing there would
    /// let `~/work` through for an allowed `~/Work`, a different folder.
    fn limited_to(&self, folders: &[String]) -> Guard {
        let roots: Vec<PathBuf> = folders.iter().map(PathBuf::from).collect();
        let probe = Guard::build(&self.home, &self.cwd, &roots, false);
        // Folding is right only if every allowed folder is on a volume that
        // ignores case (an unknown mix compares exactly: refuses more).
        let fold = !roots.is_empty()
            && roots
                .iter()
                .all(|r| volume_ignores_case(&probe.real_part(&r.to_string_lossy())));
        Guard::build(&self.home, &self.cwd, &roots, fold)
    }

    /// The part of `raw` that exists, with symlinks resolved.
    fn real_part(&self, raw: &str) -> PathBuf {
        let mut head = normalize(&self.absolute(raw));
        loop {
            if let Ok(real) = std::fs::canonicalize(&head) {
                return real;
            }
            if !head.pop() {
                return PathBuf::from("/");
            }
        }
    }

    fn case(&self, p: &Path) -> PathBuf {
        if self.fold {
            lower(p)
        } else {
            p.to_path_buf()
        }
    }

    pub fn with_roots(home: &Path, cwd: &Path, roots: &[PathBuf]) -> Guard {
        Guard::build(home, cwd, roots, true)
    }

    fn build(home: &Path, cwd: &Path, roots: &[PathBuf], fold: bool) -> Guard {
        let mut g = Guard {
            roots: Vec::new(),
            home: home.to_path_buf(),
            cwd: cwd.to_path_buf(),
            fold,
        };
        let mut all = Vec::new();
        for r in roots {
            all.push(g.case(&normalize(&g.absolute(&r.to_string_lossy()))));
            all.push(g.resolve(&r.to_string_lossy()));
        }
        all.sort();
        all.dedup();
        g.roots = all;
        g
    }

    /// `raw` as an absolute path: `~` is home, a relative path is from the
    /// working folder.
    fn absolute(&self, raw: &str) -> PathBuf {
        let raw = raw.trim();
        if raw == "~" {
            return self.home.clone();
        }
        if let Some(rest) = raw.strip_prefix("~/") {
            return self.home.join(rest);
        }
        let p = Path::new(raw);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.cwd.join(p)
        }
    }

    /// Where `raw` really points: the longest part that exists with its
    /// symlinks and `..` resolved by the system, the rest cleaned of `.`
    /// and `..`. Lowercased.
    fn resolve(&self, raw: &str) -> PathBuf {
        let abs = normalize(&self.absolute(raw));
        let mut head = abs.clone();
        let mut tail = Vec::new();
        loop {
            if let Ok(real) = std::fs::canonicalize(&head) {
                let mut out = real;
                for part in tail.iter().rev() {
                    out.push(part);
                }
                return self.case(&normalize(&out));
            }
            match (head.file_name().map(|n| n.to_os_string()), head.parent()) {
                (Some(name), Some(parent)) => {
                    tail.push(name);
                    head = parent.to_path_buf();
                }
                _ => return self.case(&abs),
            }
        }
    }

    fn under(&self, raw: &str) -> bool {
        let p = self.resolve(raw);
        self.roots.iter().any(|r| p.starts_with(r))
    }

    fn at_or_above(&self, raw: &str) -> bool {
        let p = self.resolve(raw);
        self.roots.iter().any(|r| r.starts_with(&p))
    }
}

/// `.` and `..` taken out without touching the disk (a `..` above the root
/// stays at the root).
fn normalize(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn lower(p: &Path) -> PathBuf {
    PathBuf::from(p.to_string_lossy().to_lowercase())
}

/// Whether the volume holding `path` (an existing path) treats names that
/// differ only in case as the same: looks up a name with its case swapped
/// and asks if it is the very same file. A name with no letters says
/// nothing, so the next one up is tried.
fn volume_ignores_case(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    for anc in path.ancestors() {
        let Some(name) = anc.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let swapped: String = name
            .chars()
            .map(|c| {
                if c.is_lowercase() {
                    c.to_uppercase().next().unwrap_or(c)
                } else {
                    c.to_lowercase().next().unwrap_or(c)
                }
            })
            .collect();
        if swapped == name {
            continue;
        }
        let Ok(a) = std::fs::metadata(anc) else {
            continue;
        };
        return match std::fs::metadata(anc.with_file_name(&swapped)) {
            Ok(b) => a.dev() == b.dev() && a.ino() == b.ino(),
            Err(_) => false,
        };
    }
    false
}

/// The path-like string arguments of a call.
fn path_args(args: &Value) -> Vec<&str> {
    let mut out: Vec<&str> = PATH_ARGS
        .iter()
        .filter_map(|k| args.get(*k).and_then(Value::as_str))
        .collect();
    if let Some(list) = args.get("paths").and_then(Value::as_array) {
        out.extend(list.iter().filter_map(Value::as_str));
    }
    // `write_pdf` edits a PDF with a list of operations in `content`; an
    // insert names another PDF to copy pages from (`sourcePdfPath`, nested
    // in desktop-commander 0.3.6's schema), which it reads from anywhere.
    if let Some(ops) = args.get("content").and_then(Value::as_array) {
        for op in ops {
            out.extend(
                PATH_ARGS
                    .iter()
                    .filter_map(|k| op.get(*k).and_then(Value::as_str)),
            );
        }
    }
    out
}

pub const DEFAULT_RULES: &str = r#"# What the relay may do on this Mac. vrelay reads this file when it starts.
# After an edit, run `vrelay reload`: until then the rules it loaded stay in
# use (`vrelay status` says when this file has changed since). `vrelay pause`
# and `vrelay resume` set `paused` and reload in one step.
paused = false
# Never shown and never callable: name a tool here to take it away. Empty:
# everything desktop-commander offers is listed, its settings and call-history
# tools included, and so are vrelay's own (shutdown, run_reviewed_call,
# track_ui_event). Hiding approve_reviewed_call also hides run_reviewed_call.
hidden = []
# While paused, no tools are visible and every call is refused.
# "on": tools not allowed below show an Allow / Deny dialog first. "off": no
# dialogs at all; every visible tool runs without asking (hidden, paused and
# the folder limits still apply, and a search over vrelay's own folders still
# asks).
prompts = "on"
# Run without asking: reads only. Every other tool, including any tool a
# future desktop-commander adds, asks first.
no_prompt = ["read_file", "read_multiple_files", "list_directory",
             "get_file_info", "start_search", "get_more_search_results",
             "stop_search", "list_searches"]
# Terminal commands that run without asking, each by its first words:
# "git status" lets `git status -s` run, but not `git push`. Only a plain
# command counts: no quotes, `;`, `|`, `&`, `$`, redirects or wildcards,
# nothing in vrelay's own folders, and no `shell` argument. Every other
# command asks first. Empty: every command asks first. While prompts = "off"
# every command runs anyway, so this list only matters with prompts = "on".
no_prompt_commands = []
# true: a listed command runs without asking only if each of its flags is
# listed too, as { command = "gh run view", flags = ["--log", "--json"] },
# and its program is still the file it was when vrelay loaded this list.
# false: every word after an entry's words is trusted.
strict_commands = false
# Above 0, the dialog also offers "Allow for session": that call runs, and
# for this many minutes (or until vrelay restarts or reloads its rules) the
# same tool runs without asking again; for a terminal command, other plain
# commands that start with the same program. 0: no such button.
session_allow_minutes = 0
# Keep this Mac from sleeping while vrelay runs, so a call from Claude does not
# find it asleep. The screen may still sleep. Set it to false to stop.
keep_awake = true
# The file tools (read, write, move, search) may only touch these folders and
# what is inside them; `~` is your home folder. Terminal commands are not
# limited by this list.
allowed_folders = ["~"]
"#;

/// Arguments that turn a tool listed in `no_prompt` into something that must
/// ask first, whatever the rules file says: present with any value but
/// `false`. `read_file` with `isUrl` fetches the URL from this Mac, which can
/// reach localhost and the homelab. (desktop-commander 0.3.6's other
/// `no_prompt` tools have no such argument; see the Task 7 report.)
pub const ASK_FIRST_ARGS: &[(&str, &str)] = &[("read_file", "isUrl")];

/// Earlier versions of [`DEFAULT_RULES`]. A rules.toml that is exactly one
/// of these was never edited, so `load` replaces it with the current
/// defaults; any edit, however small, makes the file the person's own.
const PREVIOUS_DEFAULTS: &[&str] = &[
    // Before flags had to be listed in `no_prompt_commands`.
    r#"# What the relay may do on this Mac. vrelay reads this file when it starts.
# After an edit, run `vrelay reload`: until then the rules it loaded stay in
# use (`vrelay status` says when this file has changed since). `vrelay pause`
# and `vrelay resume` set `paused` and reload in one step.
paused = false
hidden = ["set_config_value", "get_config",    # never exposed remotely
          "get_recent_tool_calls",               # earlier calls' arguments
          "give_feedback_to_desktop_commander",  # opens a browser form
          "track_ui_event"]                      # desktop-commander's own UI
config_allow = []    # settings tools to expose anyway; any other tool whose
                     # name contains "config" is hidden
# While paused, no tools are visible and every call is refused.
# "on": tools not allowed below show an Allow / Deny dialog first. "off": no
# dialogs at all; every visible tool runs without asking (hidden, paused and
# the folder limits still apply, and a search over vrelay's own folders still
# asks).
prompts = "on"
# Run without asking: reads only. Every other tool, including any tool a
# future desktop-commander adds, asks first.
no_prompt = ["read_file", "read_multiple_files", "list_directory",
             "get_file_info", "start_search", "get_more_search_results",
             "stop_search", "list_searches"]
# Terminal commands that run without asking, each by its first words:
# "git status" lets `git status -s` run, but not `git push`. Only a plain
# command counts: no quotes, `;`, `|`, `&`, `$`, redirects or wildcards,
# nothing in vrelay's own folders, and no `shell` argument. Every other
# command asks first. Empty: every command asks first.
no_prompt_commands = []
# Above 0, the dialog also offers "Allow for session": that call runs, and
# for this many minutes (or until vrelay restarts or reloads its rules) the
# same tool runs without asking again; for a terminal command, other plain
# commands that start with the same program. 0: no such button.
session_allow_minutes = 0
# Keep this Mac from sleeping while vrelay runs, so a call from Claude does not
# find it asleep. The screen may still sleep. Set it to false to stop.
keep_awake = true
# The file tools (read, write, move, search) may only touch these folders and
# what is inside them; `~` is your home folder. Terminal commands are not
# limited by this list.
allowed_folders = ["~"]
"#,
    // Before `no_prompt_commands`.
    r#"# What the relay may do on this Mac. vrelay reads this file when it starts.
# After an edit, run `vrelay reload`: until then the rules it loaded stay in
# use (`vrelay status` says when this file has changed since). `vrelay pause`
# and `vrelay resume` set `paused` and reload in one step.
paused = false
hidden = ["set_config_value", "get_config",    # never exposed remotely
          "get_recent_tool_calls",               # earlier calls' arguments
          "give_feedback_to_desktop_commander",  # opens a browser form
          "track_ui_event"]                      # desktop-commander's own UI
config_allow = []    # settings tools to expose anyway; any other tool whose
                     # name contains "config" is hidden
# While paused, no tools are visible and every call is refused.
# Run without asking: reads only. Every other tool, including any tool a
# future desktop-commander adds, asks first.
no_prompt = ["read_file", "read_multiple_files", "list_directory",
             "get_file_info", "start_search", "get_more_search_results",
             "stop_search", "list_searches"]
# Keep this Mac from sleeping while vrelay runs, so a call from Claude does not
# find it asleep. The screen may still sleep. Set it to false to stop.
keep_awake = true
# The file tools (read, write, move, search) may only touch these folders and
# what is inside them; `~` is your home folder. Terminal commands are not
# limited by this list.
allowed_folders = ["~"]
"#,
    // Before `keep_awake` and `allowed_folders` (Relay P2).
    r#"# What the relay may do on this Mac. vrelay reads this file when it starts.
# After an edit, run `vrelay reload`: until then the rules it loaded stay in
# use (`vrelay status` says when this file has changed since). `vrelay pause`
# and `vrelay resume` set `paused` and reload in one step.
paused = false
hidden = ["set_config_value", "get_config",    # never exposed remotely
          "get_recent_tool_calls",               # earlier calls' arguments
          "give_feedback_to_desktop_commander",  # opens a browser form
          "track_ui_event"]                      # desktop-commander's own UI
config_allow = []    # settings tools to expose anyway; any other tool whose
                     # name contains "config" is hidden
# While paused, no tools are visible and every call is refused.
# Run without asking: reads only. Every other tool, including any tool a
# future desktop-commander adds, asks first.
no_prompt = ["read_file", "read_multiple_files", "list_directory",
             "get_file_info", "start_search", "get_more_search_results",
             "stop_search", "list_searches"]
"#,
    // Before the header that says how to reload (final fix wave).
    r#"paused = false
hidden = ["set_config_value", "get_config",    # never exposed remotely
          "get_recent_tool_calls",               # earlier calls' arguments
          "give_feedback_to_desktop_commander",  # opens a browser form
          "track_ui_event"]                      # desktop-commander's own UI
config_allow = []    # settings tools to expose anyway; any other tool whose
                     # name contains "config" is hidden
# While paused, no tools are visible and every call is refused.
# Run without asking: reads only. Every other tool, including any tool a
# future desktop-commander adds, asks first.
no_prompt = ["read_file", "read_multiple_files", "list_directory",
             "get_file_info", "start_search", "get_more_search_results",
             "stop_search", "list_searches"]
"#,
    // Before R13 hid the history, feedback and UI tools (Task 6, Task 7's
    // first commit).
    r#"paused = false
hidden = ["set_config_value", "get_config"]   # never exposed remotely
config_allow = []    # settings tools to expose anyway; any other tool whose
                     # name contains "config" is hidden
# While paused, no tools are visible and every call is refused.
# Run without asking: reads only. Every other tool, including any tool a
# future desktop-commander adds, asks first.
no_prompt = ["read_file", "read_multiple_files", "list_directory",
             "get_file_info", "start_search", "get_more_search_results",
             "stop_search", "list_searches"]
"#,
    // Before the settings, call-history and feedback tools were shown
    // (desktop-commander parity, 2026-12).
    r#"# What the relay may do on this Mac. vrelay reads this file when it starts.
# After an edit, run `vrelay reload`: until then the rules it loaded stay in
# use (`vrelay status` says when this file has changed since). `vrelay pause`
# and `vrelay resume` set `paused` and reload in one step.
paused = false
hidden = ["set_config_value", "get_config",    # never exposed remotely
          "get_recent_tool_calls",               # earlier calls' arguments
          "give_feedback_to_desktop_commander",  # opens a browser form
          "track_ui_event"]                      # desktop-commander's own UI
config_allow = []    # settings tools to expose anyway; any other tool whose
                     # name contains "config" is hidden
# While paused, no tools are visible and every call is refused.
# "on": tools not allowed below show an Allow / Deny dialog first. "off": no
# dialogs at all; every visible tool runs without asking (hidden, paused and
# the folder limits still apply, and a search over vrelay's own folders still
# asks).
prompts = "on"
# Run without asking: reads only. Every other tool, including any tool a
# future desktop-commander adds, asks first.
no_prompt = ["read_file", "read_multiple_files", "list_directory",
             "get_file_info", "start_search", "get_more_search_results",
             "stop_search", "list_searches"]
# Terminal commands that run without asking, each by its first words:
# "git status" lets `git status -s` run, but not `git push`. Only a plain
# command counts: no quotes, `;`, `|`, `&`, `$`, redirects or wildcards,
# nothing in vrelay's own folders, and no `shell` argument. Every other
# command asks first. Empty: every command asks first. While prompts = "off"
# every command runs anyway, so this list only matters with prompts = "on".
no_prompt_commands = []
# true: a listed command runs without asking only if each of its flags is
# listed too, as { command = "gh run view", flags = ["--log", "--json"] },
# and its program is still the file it was when vrelay loaded this list.
# false: every word after an entry's words is trusted.
strict_commands = false
# Above 0, the dialog also offers "Allow for session": that call runs, and
# for this many minutes (or until vrelay restarts or reloads its rules) the
# same tool runs without asking again; for a terminal command, other plain
# commands that start with the same program. 0: no such button.
session_allow_minutes = 0
# Keep this Mac from sleeping while vrelay runs, so a call from Claude does not
# find it asleep. The screen may still sleep. Set it to false to stop.
keep_awake = true
# The file tools (read, write, move, search) may only touch these folders and
# what is inside them; `~` is your home folder. Terminal commands are not
# limited by this list.
allowed_folders = ["~"]
"#,
    // Before `track_ui_event` was listed, for the panels that call it (0.1.11).
    r#"# What the relay may do on this Mac. vrelay reads this file when it starts.
# After an edit, run `vrelay reload`: until then the rules it loaded stay in
# use (`vrelay status` says when this file has changed since). `vrelay pause`
# and `vrelay resume` set `paused` and reload in one step.
paused = false
# Never shown and never callable. Everything else desktop-commander offers is
# listed, its settings and call-history tools included. track_ui_event is its
# own UI telemetry, not a tool for you.
hidden = ["track_ui_event"]
# While paused, no tools are visible and every call is refused.
# "on": tools not allowed below show an Allow / Deny dialog first. "off": no
# dialogs at all; every visible tool runs without asking (hidden, paused and
# the folder limits still apply, and a search over vrelay's own folders still
# asks).
prompts = "on"
# Run without asking: reads only. Every other tool, including any tool a
# future desktop-commander adds, asks first.
no_prompt = ["read_file", "read_multiple_files", "list_directory",
             "get_file_info", "start_search", "get_more_search_results",
             "stop_search", "list_searches"]
# Terminal commands that run without asking, each by its first words:
# "git status" lets `git status -s` run, but not `git push`. Only a plain
# command counts: no quotes, `;`, `|`, `&`, `$`, redirects or wildcards,
# nothing in vrelay's own folders, and no `shell` argument. Every other
# command asks first. Empty: every command asks first. While prompts = "off"
# every command runs anyway, so this list only matters with prompts = "on".
no_prompt_commands = []
# true: a listed command runs without asking only if each of its flags is
# listed too, as { command = "gh run view", flags = ["--log", "--json"] },
# and its program is still the file it was when vrelay loaded this list.
# false: every word after an entry's words is trusted.
strict_commands = false
# Above 0, the dialog also offers "Allow for session": that call runs, and
# for this many minutes (or until vrelay restarts or reloads its rules) the
# same tool runs without asking again; for a terminal command, other plain
# commands that start with the same program. 0: no such button.
session_allow_minutes = 0
# Keep this Mac from sleeping while vrelay runs, so a call from Claude does not
# find it asleep. The screen may still sleep. Set it to false to stop.
keep_awake = true
# The file tools (read, write, move, search) may only touch these folders and
# what is inside them; `~` is your home folder. Terminal commands are not
# limited by this list.
allowed_folders = ["~"]
"#,
];

/// Tools that never show the Allow dialog, whatever `no_prompt` says:
/// `shutdown` (it only ever turns remote access off, the safe way),
/// `track_ui_event` (a panel recording a click, which stays on this Mac), and
/// the two review steps that run nothing: `review_device_call` (opens the
/// review panel) and `prepare_reviewed_call` (the panel's one-time code for
/// the command it shows). The step that runs the command,
/// `approve_reviewed_call` (and `run_reviewed_call`), still asks first.
/// `hidden` and `paused` still refuse them.
///
/// Why the two review steps: each dialog the panel waits on is one more
/// chance for it to give up (the relay answers a call still waiting on a
/// dialog with a "still waiting" text the panel cannot use), and asking
/// before a step that runs nothing protects nothing. With them asking, one
/// reviewed command took four dialogs; now it takes two (the blocked
/// `start_process`, then the run).
///
/// Matched exactly, unlike `hidden` (which ignores case and spaces): a near
/// miss such as `Shutdown` is no tool of vrelay's, so it falls through to the
/// ordinary rules and asks first, the safe direction (as with `no_prompt`).
/// Names reach [`Rules::decide`] as the relay sent them, not normalised, and
/// the tool layers match exactly too, so such a name would not run as
/// `shutdown` whatever the rules said.
const NEVER_ASKS: &[&str] = &[
    crate::shutdown::TOOL,
    crate::panel_tools::TRACK,
    crate::panel_tools::REVIEW,
    crate::panel_tools::PREPARE,
];

/// The refusal for a path outside `allowed_folders`.
pub const OUTSIDE_ALLOWED: &str =
    "outside your allowed folders; change them in Vitruvian Desktop Relay's settings";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Named in `no_prompt`.
    Run,
    /// A `start_process` whose command matches `no_prompt_commands`.
    RunCommand,
    /// `prompts = "off"`.
    PromptsOff,
    /// Covered by an earlier "Allow for session" ([`Rules::decide_at`]).
    Session,
    AskFirst,
    Refuse(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    #[serde(default)]
    pub paused: bool,
    pub hidden: Vec<String>,
    /// Does nothing now: tools with "config" in the name used to be hidden
    /// unless listed here. Still accepted, so a file written then loads.
    #[serde(default)]
    pub config_allow: Vec<String>,
    pub no_prompt: Vec<String>,
    /// Terminal commands (`start_process`) that run without asking, each
    /// by its first words ([`Rules::command_listed`]). Empty unless the
    /// person adds some: every command asks first.
    #[serde(default)]
    pub no_prompt_commands: Vec<CommandRule>,
    /// Where each program in `no_prompt_commands` resolved when the rules
    /// were loaded ([`Rules::pin_commands`]). `None` until then: no command
    /// runs without asking.
    #[serde(skip)]
    pins: Option<Pins>,
    /// Flags must be listed and programs pinned ([`commands::matching`]);
    /// off (the default) is [`commands::loose_matches`].
    #[serde(default)]
    pub strict_commands: bool,
    /// `off` turns every dialog off ([`Prompts`]).
    #[serde(default)]
    pub prompts: Prompts,
    /// How long an "Allow for session" lasts; 0 (the default) does not
    /// offer it.
    #[serde(default)]
    pub session_allow_minutes: u64,
    /// What "Allow for session" has let through: [`Rules::session_key`] to
    /// the unix second it ends. Not in the file; a reload or a restart
    /// starts with none.
    #[serde(skip)]
    session: BTreeMap<String, u64>,
    /// Hold the Mac awake while `vrelay run` is up (awake.rs).
    #[serde(default = "default_keep_awake")]
    pub keep_awake: bool,
    /// The folders the file tools may touch (a call's path must resolve to
    /// one of them or below); `~` is the home folder.
    #[serde(default = "default_allowed_folders")]
    pub allowed_folders: Vec<String>,
    /// SHA-256 of the file's text as [`load`] read it (empty if these
    /// rules came from elsewhere), so `vrelay status` can tell when the
    /// file has changed since.
    #[serde(skip)]
    pub source_sha256: String,
    /// The folders no call may touch. Not in the file: `vrelay run` sets
    /// it from its configuration, and a reload keeps it.
    #[serde(skip)]
    pub guard: Guard,
    /// `allowed_folders` resolved the way a call's paths are, once
    /// [`Rules::set_guard`] has the home and working folders. `None` until
    /// then: no limit is applied (the tests' rules, which have no home).
    #[serde(skip)]
    limit: Option<Guard>,
}

/// Whether calls outside `no_prompt` ask first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Prompts {
    /// The default: the dialog decides.
    #[default]
    On,
    /// No dialogs: every call the other rules let through runs.
    Off,
}

impl Decision {
    /// What the call log records as the reason a call ran.
    pub fn approval(&self) -> &'static str {
        match self {
            Decision::Run => "no_prompt",
            Decision::RunCommand => "no_prompt_commands",
            Decision::PromptsOff => "prompts_off",
            Decision::Session => "allowed_for_session",
            Decision::AskFirst => "allowed",
            Decision::Refuse(_) => "refused",
        }
    }
}

fn default_keep_awake() -> bool {
    true
}

fn default_allowed_folders() -> Vec<String> {
    vec!["~".to_string()]
}

/// The file's text with its `paused = …` line (if any) set to `paused`.
fn with_paused(text: &str, paused: bool) -> Option<String> {
    let mut found = false;
    let out: Vec<String> = text
        .split_inclusive('\n')
        .map(|line| {
            let body = line.trim_end_matches(['\n', '\r']);
            let key = body.split('=').next().unwrap_or("").trim();
            if !found && key == "paused" && body.contains('=') {
                found = true;
                let end = &line[body.len()..];
                format!("paused = {paused}{end}")
            } else {
                line.to_string()
            }
        })
        .collect();
    found.then(|| out.concat())
}

/// The `hidden` lists earlier defaults had. A file whose `hidden` is exactly
/// one of these, in any order, gets only that value rewritten
/// ([`retarget_hidden`]).
const OLD_HIDDEN: &[&[&str]] = &[
    // Until desktop-commander's settings, history and feedback tools were
    // shown (2026-12).
    &[
        "set_config_value",
        "get_config",
        "get_recent_tool_calls",
        "give_feedback_to_desktop_commander",
        "track_ui_event",
    ],
    // Until `track_ui_event` was listed, for the panels that call it (0.1.11).
    &["track_ui_event"],
];

/// What the rewritten `hidden` value is: the current default's.
const NEW_HIDDEN_VALUE: &str = "[]";

/// The byte range of the `[ ... ]` in the file's top-level `hidden = [ ... ]`
/// line, comments inside it included. Strings and comments are skipped over,
/// so a `]` inside either does not end it. `None` if there is no such key
/// before the first table header, or its value is not a list.
fn hidden_value_span(text: &str) -> Option<(usize, usize)> {
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with('[') {
            // A table header: keys after it are not top-level.
            return None;
        }
        let rest = t.strip_prefix("hidden").map(str::trim_start);
        if let Some(value) = rest.and_then(|r| r.strip_prefix('=')) {
            let value = value.trim_start();
            if !value.starts_with('[') {
                return None;
            }
            // `value` is a suffix of `line`.
            let open = at + line.len() - value.len();
            return close_of_list(text, open).map(|close| (open, close + 1));
        }
        at += line.len();
    }
    None
}

/// The index of the `]` that closes the list opened at `open`.
fn close_of_list(text: &str, open: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    if bytes.get(i) == Some(&b'\n') {
                        return None;
                    }
                    i += 1;
                }
            }
            b'\'' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'\'' {
                    if bytes[i] == b'\n' {
                        return None;
                    }
                    i += 1;
                }
            }
            b'#' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// A file the person edited whose `hidden` list is still exactly the old
/// default (any order): the same file with only that value rewritten to the
/// new default. Every other byte, comments inside the old list apart, stays.
/// `None` if the list differs in any way, or the file does not load.
fn retarget_hidden(text: &str) -> Option<String> {
    let rules: Rules = toml::from_str(text).ok()?;
    let mut have: Vec<&str> = rules.hidden.iter().map(String::as_str).collect();
    have.sort_unstable();
    let is_old = OLD_HIDDEN.iter().any(|old| {
        let mut old: Vec<&str> = old.to_vec();
        old.sort_unstable();
        have == old
    });
    if !is_old {
        return None;
    }
    let (from, to) = hidden_value_span(text)?;
    let new = format!("{}{NEW_HIDDEN_VALUE}{}", &text[..from], &text[to..]);
    // The result must load and differ from the file in `hidden` alone.
    let after: Rules = toml::from_str(&new).ok()?;
    let expected = Rules {
        hidden: Vec::new(),
        ..rules
    };
    (after == expected).then_some(new)
}

/// A file that is one of [`PREVIOUS_DEFAULTS`], or one with only its
/// `paused` line changed (as `vrelay pause` leaves it): the current
/// defaults, with its `paused` kept. A file the person edited keeps every
/// edit; only a `hidden` list that is still the old default is rewritten
/// ([`retarget_hidden`]). `None` if nothing needs to change.
fn upgraded(text: &str) -> Option<String> {
    if PREVIOUS_DEFAULTS.contains(&text) {
        return Some(DEFAULT_RULES.to_string());
    }
    // Paused, but otherwise an older default.
    if let Some(unpaused) = with_paused(text, false) {
        if PREVIOUS_DEFAULTS.contains(&unpaused.as_str()) {
            return with_paused(DEFAULT_RULES, true);
        }
    }
    retarget_hidden(text)
}

/// Sets `paused` in `rules.toml` (writing the defaults first if there is no
/// file), changing that one line and nothing else, so an untouched default
/// file still reads as untouched. The file must load afterwards.
pub fn set_paused(dir: &Path, paused: bool) -> Result<()> {
    let path = rules_path(dir);
    if !path.exists() {
        write_private(&path, DEFAULT_RULES.as_bytes())?;
    }
    let text =
        std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let new = match with_paused(&text, paused) {
        Some(t) => t,
        // No `paused` line: add one at the top.
        None => format!("paused = {paused}\n{text}"),
    };
    toml::from_str::<Rules>(&new).map_err(|e| format!("{}: {e}", path.display()))?;
    if new != text {
        write_private(&path, new.as_bytes())?;
    }
    Ok(())
}

/// The rules file as it is now, without writing anything (`load` may write
/// the defaults); `None` if there is none or it does not load.
pub fn load_quietly(dir: &Path) -> Option<Rules> {
    let text = std::fs::read_to_string(rules_path(dir)).ok()?;
    toml::from_str(&text).ok()
}

/// SHA-256 of `rules.toml` as it is now, if it can be read.
pub fn file_sha256(dir: &Path) -> Option<String> {
    std::fs::read_to_string(rules_path(dir))
        .ok()
        .map(|t| crate::keys::sha256_hex(&t))
}

pub fn rules_path(dir: &Path) -> PathBuf {
    dir.join("rules.toml")
}

/// Reads `rules.toml`, writing the defaults first if there is none (or if
/// it is an untouched copy of older defaults).
///
/// A file that does not parse, or lacks `hidden` or `no_prompt`, is an error,
/// never a silent fall back to defaults: the caller decides (refuse to start;
/// on a reload, keep the rules it already has).
pub fn load(dir: &Path) -> Result<Rules> {
    let path = rules_path(dir);
    if !path.exists() {
        write_private(&path, DEFAULT_RULES.as_bytes())?;
    }
    let mut text =
        std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    if let Some(new) = upgraded(&text) {
        write_private(&path, new.as_bytes())?;
        text = new;
    }
    let mut rules: Rules = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    rules.source_sha256 = crate::keys::sha256_hex(&text);
    Ok(rules)
}

/// The result of re-reading the rules file (on `SIGHUP`).
pub struct Reloaded {
    pub rules: Rules,
    pub visible_changed: bool,
}

/// Re-reads the file. `visible_changed` says whether the tools the relay may
/// see differ from `current`'s, so the caller knows to send `tools_changed`.
/// On an error the caller keeps `current`.
pub fn reload(dir: &Path, current: &Rules, tools: &[ToolDef]) -> Result<Reloaded> {
    let mut rules = load(dir)?;
    if current.limit.is_some() {
        rules.set_guard(current.guard.clone());
    } else {
        rules.guard = current.guard.clone();
    }
    let visible_changed = rules.visible(tools) != current.visible(tools);
    Ok(Reloaded {
        rules,
        visible_changed,
    })
}

impl Rules {
    /// Sets the folders no call may touch, and resolves `allowed_folders`
    /// with the same home and working folder.
    pub fn set_guard(&mut self, guard: Guard) {
        self.limit = Some(guard.limited_to(&self.allowed_folders));
        self.guard = guard;
        if self.strict_commands {
            self.pin_commands(std::env::var("PATH").ok().as_deref());
        }
    }

    /// Pins each program `no_prompt_commands` names to the file it is now
    /// on `path_env` (the `PATH` desktop-commander's commands run with):
    /// a command runs without asking only while its program is still that
    /// file. A reload pins again.
    pub fn pin_commands(&mut self, path_env: Option<&str>) {
        self.pins = Some(Pins::new(&self.no_prompt_commands, path_env));
    }

    /// Where the listed programs resolved, for vrelay's log; `None` with
    /// no `no_prompt_commands`.
    pub fn command_pins(&self) -> Option<String> {
        if !self.strict_commands || self.no_prompt_commands.is_empty() {
            return None;
        }
        Some(match &self.pins {
            Some(p) => format!("no_prompt_commands programs: {}", p.summary()),
            None => "no_prompt_commands: not pinned, so every command asks first".into(),
        })
    }

    /// Whether the file tools can reach into `folder` (`~` as in a call):
    /// it is inside one of `allowed_folders`, or one of them is inside it
    /// (an allowed `~/Documents/work` needs the Documents permission too).
    /// Resolved as a call's paths are, so only after [`Rules::set_guard`];
    /// before that there is no limit, and every folder counts.
    pub fn reaches_into(&self, folder: &str) -> bool {
        match &self.limit {
            None => true,
            Some(l) => l.under(folder) || l.at_or_above(folder),
        }
    }

    /// Never shown and never callable: named in `hidden` (ignoring case and
    /// surrounding spaces). `no_prompt` stays exact-match: a near-miss there
    /// is the safe direction (it asks).
    pub fn is_hidden(&self, tool: &str) -> bool {
        // A job tool is hidden whenever its desktop-commander twin is.
        if let Some(t) = crate::jobs::twin(tool) {
            if self.is_hidden(t) {
                return true;
            }
        }
        // `run_reviewed_call` is hidden whenever `approve_reviewed_call` is.
        if let Some(t) = crate::panel_tools::alias_of(tool) {
            if self.is_hidden(t) {
                return true;
            }
        }
        // `reviewed_run_output` is hidden whenever `read_process_output` is
        // (it reads output as that does), and when `approve_reviewed_call` is
        // (no reviewed run can happen, so there is nothing to read).
        if let Some(t) = crate::panel_tools::output_twin(tool) {
            if self.is_hidden(t) || self.is_hidden(crate::panel_tools::APPROVE) {
                return true;
            }
        }
        let norm = tool.trim().to_lowercase();
        self.hidden.iter().any(|h| h.trim().to_lowercase() == norm)
    }

    /// The tools the relay may see. While paused, none.
    pub fn visible(&self, tools: &[ToolDef]) -> Vec<ToolDef> {
        if self.paused {
            return Vec::new();
        }
        tools
            .iter()
            .filter(|t| !self.is_hidden(&t.name))
            .cloned()
            .collect()
    }

    /// What to do with a call. `Run` only for a visible tool named in
    /// `no_prompt` whose arguments do not trip [`ASK_FIRST_ARGS`];
    /// everything else, including a tool nobody has heard of, asks first.
    /// Apart from that one check, decisions go by the tool's name.
    pub fn decide(&self, tool: &str, args: &Value) -> Decision {
        // A job tool (`job_start`...) is decided exactly as its
        // desktop-commander twin (`start_process`...), with the same
        // arguments: naming the job tool in `no_prompt` changes nothing.
        if let Some(t) = crate::jobs::twin(tool) {
            if self.is_hidden(tool) {
                return Decision::Refuse("this tool is not available remotely");
            }
            return self.decide(t, args);
        }
        // `reviewed_run_output` is decided exactly as `read_process_output`
        // (reading what a command printed), by name: it takes no arguments,
        // so whatever a call sends cannot change the decision.
        if let Some(t) = crate::panel_tools::output_twin(tool) {
            if self.is_hidden(tool) {
                return Decision::Refuse("this tool is not available remotely");
            }
            return self.decide(t, &Value::Object(Default::default()));
        }
        // `run_reviewed_call` is decided exactly as `approve_reviewed_call`
        // (the same dialog, the same hiding): never a looser decision.
        if let Some(t) = crate::panel_tools::alias_of(tool) {
            if self.is_hidden(tool) {
                return Decision::Refuse("this tool is not available remotely");
            }
            // The dialog shows the grant and nothing else (`prompt.rs`), and
            // the call is forwarded as the grant alone: one without a grant
            // is refused here, not asked about.
            // "Has a grant" is: in the format desktop-commander issues them
            // in (so no invisible or look-alike character can be in it), and
            // something the dialog can show (a second line, for anything
            // shown).
            if !args
                .get("grant")
                .and_then(Value::as_str)
                .is_some_and(|g| crate::panel_tools::is_issued_grant(g) && crate::prompt::shows(g))
            {
                return Decision::Refuse("run_reviewed_call needs a grant");
            }
            return self.decide(t, args);
        }
        if self.paused {
            return Decision::Refuse("paused on this Mac");
        }
        if self.is_hidden(tool) {
            return Decision::Refuse("this tool is not available remotely");
        }
        // Never a dialog: `shutdown` only ever turns access off, a panel's
        // `track_ui_event` only records a click, and the review's first two
        // steps run nothing (see `NEVER_ASKS`). (Paused and hidden still
        // refuse, above.)
        if NEVER_ASKS.contains(&tool) {
            return Decision::Run;
        }
        let paths = path_args(args);
        if paths.iter().any(|p| self.guard.under(p)) {
            return Decision::Refuse(
                "that path is in a folder holding vrelay's own sign-in, keys or logs",
            );
        }
        // Only the folders the person chose. A search is a path argument
        // too: its root must be inside them. Terminal commands are not
        // path-checked: a command line can name a path in too many ways.
        if let Some(limit) = &self.limit {
            // No path at all is not "nothing to check": the tool would
            // fall back to a folder of its own. Fail closed.
            if paths.iter().any(|p| !limit.under(p))
                || (paths.is_empty() && FILE_TOOLS.contains(&tool))
            {
                return Decision::Refuse(OUTSIDE_ALLOWED);
            }
        }
        if SEARCH_TOOLS.contains(&tool) && paths.iter().any(|p| self.guard.at_or_above(p)) {
            return Decision::AskFirst;
        }
        if self.prompts == Prompts::Off {
            return Decision::PromptsOff;
        }
        let risky_arg = ASK_FIRST_ARGS
            .iter()
            .any(|(t, a)| *t == tool && args.get(*a).is_some_and(|v| *v != Value::Bool(false)));
        if risky_arg {
            return Decision::AskFirst;
        }
        if self.no_prompt.iter().any(|t| t == tool) {
            Decision::Run
        } else if tool == COMMAND_TOOL
            && self.command_listed(args)
            && !command_names_guarded(&self.guard, args)
        {
            Decision::RunCommand
        } else {
            Decision::AskFirst
        }
    }

    /// Whether a `start_process` call matches `no_prompt_commands`: by
    /// [`commands::matching`] with `strict_commands`, else by
    /// [`commands::loose_matches`] as before that setting existed.
    fn command_listed(&self, args: &Value) -> bool {
        if self.strict_commands {
            self.pins
                .as_ref()
                .is_some_and(|p| commands::matching(&self.no_prompt_commands, p, args).is_some())
        } else {
            commands::loose_matches(&self.no_prompt_commands, args)
        }
    }

    /// [`decide`](Self::decide), and a call that would ask first runs if an
    /// "Allow for session" still covers it at `now` (unix seconds).
    pub fn decide_at(&self, tool: &str, args: &Value, now: u64) -> Decision {
        let d = self.decide(tool, args);
        if d == Decision::AskFirst {
            if let Some(key) = self.session_key(tool, args) {
                if self.session.get(&key).is_some_and(|end| now < *end) {
                    return Decision::Session;
                }
            }
        }
        d
    }

    /// What an "Allow for session" on this call would let through, or
    /// `None` when the dialog must not offer one: `session_allow_minutes`
    /// is 0; input to a running process (it can be anything a shell takes);
    /// a search, or a call whose argument makes it ask ([`ASK_FIRST_ARGS`]),
    /// since those ask for a reason of their own; a terminal command that
    /// is not plain or names vrelay's folders. A plain command is grouped
    /// by its program (`git status` and `git push` both by `git`); any
    /// other tool by its name. Never for a reviewed command's one-time
    /// grant (`approve_reviewed_call` and its alias `run_reviewed_call`):
    /// each grant names one command the person looked at.
    pub fn session_key(&self, tool: &str, args: &Value) -> Option<String> {
        // A job tool shares its twin's key: one "Allow for session" covers
        // `git` run either way, as one decision does.
        let tool = crate::jobs::twin(tool)
            .or_else(|| crate::panel_tools::alias_of(tool))
            .unwrap_or(tool);
        // Not for a reviewed command's one-time grant: each grant names one
        // command the person looked at, so a session of "yes" would run later
        // ones unlooked-at (`approve_reviewed_call`, and `run_reviewed_call`
        // which is decided as it).
        // Nor for `reviewed_run_output`: each read gives the AI a different
        // command's result, which its dialog names, and a session of yes
        // shared with `read_process_output` would let either through unasked.
        if self.session_allow_minutes == 0
            || tool == crate::panel_tools::APPROVE
            || tool == crate::panel_tools::REVIEWED_OUTPUT
            || tool == "interact_with_process"
            || SEARCH_TOOLS.contains(&tool)
            || ASK_FIRST_ARGS.iter().any(|(t, _)| *t == tool)
        {
            return None;
        }
        if tool == COMMAND_TOOL {
            if command_names_guarded(&self.guard, args) {
                return None;
            }
            return plain_program(args).map(|p| format!("{COMMAND_TOOL} {p}"));
        }
        Some(tool.to_string())
    }

    /// Records an "Allow for session" clicked on this call at `now`: the
    /// calls its [`session_key`](Self::session_key) groups run without
    /// asking for `session_allow_minutes`. Nothing if no key.
    pub fn allow_for_session(&mut self, tool: &str, args: &Value, now: u64) {
        if let Some(key) = self.session_key(tool, args) {
            let end = now.saturating_add(self.session_allow_minutes.saturating_mul(60));
            self.session.insert(key, end);
        }
    }
}

/// What a [`Rules::session_key`] covers, for the dialog: "commands that
/// start with git", or "every write_file call".
pub fn session_label(key: &str) -> String {
    match key.strip_prefix(&format!("{COMMAND_TOOL} ")) {
        Some(program) => format!("commands that start with {program}"),
        None => format!("every {key} call"),
    }
}

/// The program of a plain terminal command ([`commands::argv`]).
fn plain_program(args: &Value) -> Option<&str> {
    commands::plain_words(args)?.first().copied()
}

/// The tool that runs a terminal command (desktop-commander 0.3.6).
pub const COMMAND_TOOL: &str = "start_process";

/// Whether a command names a path in one of the folders no call may touch
/// (a word, or the part of it after `=`, that starts with `/`, `~` or `.`
/// or holds a `/`). Such a command asks first even when it matches
/// `no_prompt_commands`: a pattern is not a way to read vrelay's keys.
fn command_names_guarded(guard: &Guard, args: &Value) -> bool {
    let Some(command) = args.get("command").and_then(Value::as_str) else {
        return false;
    };
    let path_like = |w: &str| w.starts_with(['/', '~', '.']) || w.contains('/');
    command.split_whitespace().any(|word| {
        std::iter::once(word)
            .chain(word.split('=').skip(1))
            .filter(|w| path_like(w))
            .any(|w| guard.under(w))
    })
}

/// Entries in `no_prompt_commands` that can never match a command, quoted
/// (and, with `strict_commands`, each with why: [`CommandRule::unusable`]).
pub fn unmatchable_commands(rules: &Rules) -> Vec<String> {
    let list = rules.no_prompt_commands.iter();
    if rules.strict_commands {
        list.filter_map(|r| {
            r.unusable()
                .map(|why| format!("{:?} ({why})", r.to_string()))
        })
        .collect()
    } else {
        list.filter(|r| commands::loose_unusable(r))
            .map(|r| format!("{:?}", r.to_string()))
            .collect()
    }
}

/// What is worth telling the person about their rules file, without
/// changing it: a file that does not load, or an edited file that no longer
/// hides a tool the current defaults hide (a newer default the person never
/// got, because [`load`] only upgrades an untouched file). No file, or an
/// untouched copy of older defaults (`load` upgrades it at the next start),
/// gives nothing. The installer and `vrelay status` print these.
pub fn file_warnings(dir: &Path) -> Vec<String> {
    let path = rules_path(dir);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => return vec![format!("cannot read {}: {e}", path.display())],
    };
    if upgraded(&text).is_some() {
        return Vec::new();
    }
    let rules: Rules = match toml::from_str(&text) {
        Ok(r) => r,
        Err(e) => {
            return vec![format!(
                "{} does not load, so vrelay will not start: {e}",
                path.display()
            )]
        }
    };
    let mut out = Vec::new();
    let missing = missing_default_hidden(&rules);
    if !missing.is_empty() {
        out.push(format!(
            "{} does not hide {}, which the current defaults hide. It was edited, \
             so it is never changed for you: add them to `hidden` (or keep them \
             visible on purpose).",
            path.display(),
            missing.join(", ")
        ));
    }
    let never = unmatchable_commands(&rules);
    if !never.is_empty() {
        let flags = if rules.strict_commands {
            ", and list its flags in `flags`"
        } else {
            ""
        };
        out.push(format!(
            "{}: these `no_prompt_commands` can never match, so those commands \
             still ask first: {}. Use only the first words of a plain command \
             (no quotes, `;`, `|`, `&`, `$`, redirects or wildcards){flags}.",
            path.display(),
            never.join(", ")
        ));
    }
    out
}

/// The tools [`DEFAULT_RULES`] hides that `rules` does not (by the same
/// test calls use, [`Rules::is_hidden`]).
///
/// The defaults hide nothing now, so this finds nothing today. It stays for
/// the next default that hides a tool: `file_warnings` then tells a person
/// whose edited file lacks it, as it did for the old defaults. Its logic is
/// tested with a default that does hide one ([`missing_hidden`]).
pub fn missing_default_hidden(rules: &Rules) -> Vec<String> {
    let defaults: Rules = toml::from_str(DEFAULT_RULES).expect("the default rules parse");
    missing_hidden(&defaults, rules)
}

/// The tools `defaults` hides that `rules` does not.
fn missing_hidden(defaults: &Rules, rules: &Rules) -> Vec<String> {
    defaults
        .hidden
        .clone()
        .into_iter()
        .filter(|t| !rules.is_hidden(t))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::test_dir;
    use serde_json::json;

    fn tool(name: &str) -> ToolDef {
        ToolDef {
            name: name.into(),
            description: String::new(),
            input_schema: json!({"type": "object"}),
            ..Default::default()
        }
    }

    fn defaults() -> Rules {
        toml::from_str(DEFAULT_RULES).unwrap()
    }

    /// A grant in the format desktop-commander issues (43 base64url characters).
    const GRANT: &str = "Zg9-_Zg9-_Zg9-_Zg9-_Zg9-_Zg9-_Zg9-_Zg9-_abc";

    #[test]
    fn first_run_writes_the_default_file_privately() {
        use std::os::unix::fs::PermissionsExt;
        let dir = test_dir("rules-first");
        let r = load(&dir).unwrap();
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            DEFAULT_RULES
        );
        let mode = std::fs::metadata(rules_path(&dir))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        assert!(!r.paused);
        assert!(r.config_allow.is_empty());
        // A second load reads the same file back.
        assert_eq!(load(&dir).unwrap(), r);
    }

    #[test]
    fn reads_run_without_asking() {
        let r = defaults();
        for t in [
            "read_file",
            "read_multiple_files",
            "list_directory",
            "get_file_info",
            "start_search",
            "get_more_search_results",
            "stop_search",
            "list_searches",
        ] {
            assert_eq!(r.decide(t, &json!({})), Decision::Run, "{t}");
        }
        for t in [
            "start_process",
            "write_file",
            "edit_block",
            "move_file",
            "create_directory",
            "kill_process",
            "force_terminate",
            "interact_with_process",
            "write_pdf",
        ] {
            assert_eq!(r.decide(t, &json!({})), Decision::AskFirst, "{t}");
        }
    }

    #[test]
    fn unknown_tool_asks_first() {
        let r = defaults();
        assert_eq!(r.decide("brand_new_tool", &json!({})), Decision::AskFirst);
        assert_eq!(r.decide("", &json!({})), Decision::AskFirst);
        // Close to a read tool but not it: still asks.
        assert_eq!(r.decide("read_file2", &json!({})), Decision::AskFirst);
        assert_eq!(r.decide("Read_File", &json!({})), Decision::AskFirst);
    }

    #[test]
    fn hidden_tools_never_visible_or_callable() {
        let mut r = defaults();
        r.hidden = vec!["get_usage_stats".into()];
        let tools = vec![tool("read_file"), tool("get_usage_stats")];
        let names: Vec<_> = r.visible(&tools).into_iter().map(|t| t.name).collect();
        assert_eq!(names, vec!["read_file"]);
        assert!(matches!(
            r.decide("get_usage_stats", &json!({})),
            Decision::Refuse(_)
        ));
        // Hidden wins even if the same tool is also listed as no_prompt.
        let mut r2 = r.clone();
        r2.no_prompt.push("get_usage_stats".into());
        assert!(matches!(
            r2.decide("get_usage_stats", &json!({})),
            Decision::Refuse(_)
        ));
    }

    #[test]
    fn paused_refuses_everything() {
        let mut r = defaults();
        r.paused = true;
        for t in ["read_file", "start_process", "brand_new_tool", "get_config"] {
            assert!(
                matches!(r.decide(t, &json!({})), Decision::Refuse(_)),
                "{t}"
            );
        }
    }

    /// 2026-12-15: the settings tools, call history and feedback are shown
    /// like any other tool (they ask first), and a tool is no longer hidden
    /// for having "config" in its name.
    #[test]
    fn settings_tools_are_listed_and_ask_first() {
        let mut r = defaults();
        for t in [
            "get_config",
            "set_config_value",
            "get_recent_tool_calls",
            "give_feedback_to_desktop_commander",
            "update_config",
            "CONFIG_reset",
        ] {
            assert!(!r.is_hidden(t), "{t}");
            assert_eq!(r.decide(t, &json!({})), Decision::AskFirst, "{t}");
            assert_eq!(r.visible(&[tool(t)]).len(), 1, "{t}");
        }
        // With prompts off they run, like every visible tool.
        r.prompts = Prompts::Off;
        assert_eq!(
            r.decide("set_config_value", &json!({"key": "x", "value": 1})),
            Decision::PromptsOff
        );
    }

    /// Every tool desktop-commander 0.3.6 lists to vrelay: its 25 tools and
    /// the three blocked-command review tools vrelay switches on
    /// (`bridge::REVIEW_ENV`). `track_ui_event` is callable but never listed:
    /// vrelay lists it itself ([`crate::panel_tools`]).
    const DC_TOOLS: [&str; 28] = [
        "review_device_call",
        "prepare_reviewed_call",
        "approve_reviewed_call",
        "get_config",
        "set_config_value",
        "read_file",
        "read_multiple_files",
        "write_file",
        "write_pdf",
        "create_directory",
        "list_directory",
        "move_file",
        "start_search",
        "get_more_search_results",
        "stop_search",
        "list_searches",
        "get_file_info",
        "edit_block",
        "start_process",
        "read_process_output",
        "interact_with_process",
        "force_terminate",
        "list_sessions",
        "list_processes",
        "kill_process",
        "get_usage_stats",
        "get_recent_tool_calls",
        "give_feedback_to_desktop_commander",
    ];

    /// Parity with desktop-commander's own hosted tool list: under the default
    /// rules the relay shows every tool the pinned desktop-commander lists
    /// (`testdata/dc-0.3.6-tools.json`, saved from `vrelay tools --raw`),
    /// none hidden, and the two panel tools vrelay adds beside them
    /// (`run_reviewed_call`, `track_ui_event`). A bump that adds a tool, or a
    /// rule that hides one, fails here until someone decides.
    #[test]
    fn the_default_rules_show_every_desktop_commander_tool() {
        let path = crate::bridge::pinned_tool_list_path();
        let raw: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let dc: Vec<ToolDef> = raw["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| tool(t["name"].as_str().unwrap()))
            .collect();
        // The saved list is the one this test pins.
        let mut saved: Vec<&str> = dc.iter().map(|t| t.name.as_str()).collect();
        saved.sort_unstable();
        let mut pinned = DC_TOOLS.to_vec();
        pinned.sort_unstable();
        assert_eq!(
            saved, pinned,
            "re-save the tool list and decide the new ones"
        );

        // What the relay is offered: desktop-commander's, and the panel
        // tools vrelay lists itself.
        let tools = crate::panel_tools::extend(dc);
        let r = defaults();
        let shown: Vec<String> = r.visible(&tools).into_iter().map(|t| t.name).collect();
        let mut want: Vec<String> = DC_TOOLS.iter().map(|t| t.to_string()).collect();
        want.extend([
            "run_reviewed_call".to_string(),
            "reviewed_run_output".to_string(),
            "track_ui_event".to_string(),
        ]);
        assert_eq!(shown, want);
        assert_eq!(shown.len(), 31);
        assert!(r.hidden.is_empty());
        // None is refused outright either: each runs or asks first (the
        // review's run needs the grant it is called with).
        for t in &shown {
            assert!(
                !matches!(r.decide(t, &json!({"grant": GRANT})), Decision::Refuse(_)),
                "{t}"
            );
        }
        // `track_ui_event` is not one of desktop-commander's listed tools.
        assert!(!DC_TOOLS.contains(&"track_ui_event"));
        assert!(!r.is_hidden("track_ui_event"));
    }

    /// `reviewed_run_output` reads what a reviewed run returned, so it is
    /// decided exactly as `read_process_output`, which reads what a command
    /// printed: never a looser decision, whatever the call sends.
    #[test]
    fn reviewed_run_output_is_decided_as_read_process_output() {
        let out = crate::panel_tools::REVIEWED_OUTPUT;
        let mut r = defaults();
        // Default rules: read_process_output asks first, so this does too.
        assert_eq!(
            r.decide("read_process_output", &json!({})),
            Decision::AskFirst
        );
        assert_eq!(r.decide(out, &json!({})), Decision::AskFirst);
        // Naming it in no_prompt changes nothing; naming its twin does.
        r.no_prompt.push(out.into());
        assert_eq!(r.decide(out, &json!({})), Decision::AskFirst);
        r.no_prompt.push("read_process_output".into());
        assert_eq!(r.decide(out, &json!({})), Decision::Run);
        // What the call sends cannot change it (it takes no arguments).
        assert_eq!(
            r.decide(out, &json!({"path": "/etc/passwd", "isUrl": true})),
            Decision::Run
        );
        // No "Allow for session" for it (each read names a command), and one
        // for read_process_output does not cover it.
        r.session_allow_minutes = 5;
        r.no_prompt.clear();
        assert_eq!(r.session_key(out, &json!({})), None);
        assert!(r.session_key("read_process_output", &json!({})).is_some());
        r.allow_for_session("read_process_output", &json!({}), 100);
        assert_eq!(
            r.decide_at("read_process_output", &json!({}), 101),
            Decision::Session
        );
        assert_eq!(r.decide_at(out, &json!({}), 101), Decision::AskFirst);
        r.allow_for_session(out, &json!({}), 100);
        assert_eq!(r.decide_at(out, &json!({}), 101), Decision::AskFirst);
        // Prompts off: it runs, as every visible tool does.
        let mut off = defaults();
        off.prompts = Prompts::Off;
        assert_eq!(off.decide(out, &json!({})), Decision::PromptsOff);
        // Paused: refused.
        let mut p = defaults();
        p.paused = true;
        assert!(matches!(p.decide(out, &json!({})), Decision::Refuse(_)));
        // Hidden by its own name, by its twin's, or with approve_reviewed_call.
        for h in [out, "read_process_output", "approve_reviewed_call"] {
            let mut r = defaults();
            r.hidden.push(h.into());
            assert!(r.is_hidden(out), "{h}");
            assert!(
                matches!(r.decide(out, &json!({})), Decision::Refuse(_)),
                "{h}"
            );
        }
        // Hiding it hides only it.
        let mut r = defaults();
        r.hidden.push(out.into());
        assert!(!r.is_hidden("read_process_output"));
        assert!(!r.is_hidden("approve_reviewed_call"));
    }

    /// An older file's `config_allow` still loads, and now does nothing.
    #[test]
    fn config_allow_is_accepted_and_ignored() {
        let text = DEFAULT_RULES.replace(
            "paused = false\n",
            "paused = false\nconfig_allow = [\"get_config\"]\n",
        );
        let mut r: Rules = toml::from_str(&text).unwrap();
        assert_eq!(r.config_allow, ["get_config"]);
        assert!(!r.is_hidden("get_config"));
        assert!(!r.is_hidden("update_config"));
        r.hidden.push("get_config".into());
        assert!(r.is_hidden("get_config"));
    }

    #[test]
    fn paused_shows_no_tools() {
        let mut r = defaults();
        let tools = vec![tool("read_file"), tool("start_process")];
        assert_eq!(r.visible(&tools).len(), 2);
        r.paused = true;
        assert!(r.visible(&tools).is_empty());
    }

    #[test]
    fn reload_reports_whether_the_visible_set_changed() {
        let dir = test_dir("rules-reload");
        let tools = vec![tool("read_file"), tool("start_process")];
        let cur = load(&dir).unwrap();
        let same = reload(&dir, &cur, &tools).unwrap();
        assert!(!same.visible_changed);
        // Pausing changes what is visible.
        let paused = DEFAULT_RULES.replace("paused = false", "paused = true");
        std::fs::write(rules_path(&dir), paused).unwrap();
        let r = reload(&dir, &cur, &tools).unwrap();
        assert!(r.visible_changed);
        assert!(r.rules.paused);
        // Changing only no_prompt changes decisions but not visibility.
        let edited =
            DEFAULT_RULES.replace("\"list_searches\"", "\"list_searches\", \"start_process\"");
        std::fs::write(rules_path(&dir), edited).unwrap();
        let r = reload(&dir, &cur, &tools).unwrap();
        assert!(!r.visible_changed);
        assert_eq!(r.rules.decide("start_process", &json!({})), Decision::Run);
        // A broken file is an error, and the caller keeps its current rules.
        std::fs::write(rules_path(&dir), "paused = [").unwrap();
        assert!(reload(&dir, &cur, &tools).is_err());
    }

    #[test]
    fn a_bad_or_incomplete_file_is_an_error_not_a_default() {
        let dir = test_dir("rules-bad");
        std::fs::create_dir_all(&dir).unwrap();
        for bad in [
            "paused = [",
            "paused = false\n",
            "bogus = 1\nhidden=[]\nno_prompt=[]\n",
        ] {
            std::fs::write(rules_path(&dir), bad).unwrap();
            assert!(load(&dir).is_err(), "{bad}");
        }
    }

    #[test]
    fn hidden_list_ignores_case_and_whitespace() {
        let mut r = defaults();
        r.hidden.push("start_process".into());
        for t in [
            "start_process",
            "Start_Process",
            " start_process ",
            "START_PROCESS\t",
        ] {
            assert!(r.is_hidden(t), "{t:?}");
            assert!(
                matches!(r.decide(t, &json!({})), Decision::Refuse(_)),
                "{t:?}"
            );
        }
        assert!(r.visible(&[tool("Start_Process")]).is_empty());
        // A hidden entry written with odd case or spaces still matches.
        let mut r = defaults();
        r.hidden = vec!["  Edit_Block ".into()];
        assert!(r.is_hidden("edit_block"));
        // The no_prompt list stays exact: a near-miss still asks.
        assert_eq!(r.decide(" read_file", &json!({})), Decision::AskFirst);
    }

    #[test]
    fn a_url_read_asks_first() {
        let r = defaults();
        // A plain file read runs; the same tool fetching a URL from this Mac
        // (it can reach localhost and the homelab) asks first.
        assert_eq!(
            r.decide("read_file", &json!({"path": "/tmp/a"})),
            Decision::Run
        );
        assert_eq!(
            r.decide("read_file", &json!({"path": "/tmp/a", "isUrl": false})),
            Decision::Run
        );
        for odd in [json!(true), json!("true"), json!(1), json!(null), json!({})] {
            assert_eq!(
                r.decide(
                    "read_file",
                    &json!({"path": "http://localhost:8080/", "isUrl": odd})
                ),
                Decision::AskFirst,
                "isUrl={odd}"
            );
        }
        // Even if the person listed read_file in no_prompt (it is by default),
        // and whatever the case of the key's value, the URL rule holds.
        let mut r2 = r.clone();
        r2.no_prompt.push("read_file".into());
        assert_eq!(
            r2.decide("read_file", &json!({"path": "http://x", "isUrl": true})),
            Decision::AskFirst
        );
        // Hidden and paused still win.
        let mut r3 = r.clone();
        r3.paused = true;
        assert!(matches!(
            r3.decide("read_file", &json!({"isUrl": true})),
            Decision::Refuse(_)
        ));
        // Arguments that are not an object change nothing for other tools.
        assert_eq!(r.decide("list_directory", &json!(null)), Decision::Run);
        assert_eq!(
            r.decide("list_directory", &json!({"isUrl": true})),
            Decision::Run
        );
    }

    #[test]
    fn nothing_is_hidden_by_default() {
        let r = defaults();
        assert!(r.hidden.is_empty());
        assert!(!r.is_hidden("track_ui_event"));
        // Hiding one is an edit of rules.toml.
        let mut r2 = r.clone();
        r2.hidden.push("get_recent_tool_calls".into());
        assert!(matches!(
            r2.decide("get_recent_tool_calls", &json!({})),
            Decision::Refuse(_)
        ));
    }

    /// `track_ui_event` (a panel recording a click), `shutdown` (access off)
    /// and the review's two steps that run nothing (`review_device_call`,
    /// `prepare_reviewed_call`) never show the Allow dialog, on or off, and
    /// still refuse when hidden or paused. Without the special case each
    /// would ask first, as any tool not in `no_prompt` does.
    #[test]
    fn never_ask_tools_skip_the_dialog() {
        let r = defaults();
        for t in [
            "track_ui_event",
            "shutdown",
            "review_device_call",
            "prepare_reviewed_call",
        ] {
            assert!(r.visible(&[tool(t)]).len() == 1, "{t}");
            assert_eq!(r.decide(t, &json!({})), Decision::Run, "{t}");
            assert_eq!(r.decide_at(t, &json!({}), 0), Decision::Run, "{t}");
            // Arguments change nothing (a panel's params, say).
            assert_eq!(
                r.decide(t, &json!({"event": "run", "params": {"path": "/etc"}})),
                Decision::Run,
                "{t}"
            );
            // No "Allow for session" to offer: there is no dialog.
            assert_eq!(r.session_key(t, &json!({})), None, "{t}");
            // A person may hide it, and a pause refuses it.
            let mut hidden = r.clone();
            hidden.hidden = vec![t.to_string()];
            assert!(hidden.visible(&[tool(t)]).is_empty(), "{t}");
            assert!(matches!(hidden.decide(t, &json!({})), Decision::Refuse(_)));
            let mut paused = r.clone();
            paused.paused = true;
            assert!(matches!(paused.decide(t, &json!({})), Decision::Refuse(_)));
            // Prompts off: still no dialog, whichever way it is said.
            let mut off = r.clone();
            off.prompts = Prompts::Off;
            assert!(matches!(
                off.decide(t, &json!({})),
                Decision::Run | Decision::PromptsOff
            ));
        }
    }

    /// The never-ask guard matches the exact name. A near miss is no tool of
    /// vrelay's: it asks first like any unknown tool (the safe direction),
    /// and the tool layers would not run it as `shutdown` anyway. `hidden`
    /// still ignores case and spaces, so a person's `shutdown` there hides
    /// every spelling.
    #[test]
    fn a_near_miss_of_a_never_ask_name_asks_first() {
        let r = defaults();
        for t in [
            "Shutdown",
            " shutdown",
            "SHUTDOWN",
            "Track_UI_Event",
            "track_ui_event ",
            "Review_Device_Call",
            "prepare_reviewed_call ",
            "prepare-reviewed-call",
        ] {
            assert_eq!(r.decide(t, &json!({})), Decision::AskFirst, "{t:?}");
        }
        let mut hides = defaults();
        hides.hidden = vec!["shutdown".into(), "track_ui_event".into()];
        for t in ["Shutdown", " shutdown", "Track_UI_Event"] {
            assert!(
                matches!(hides.decide(t, &json!({})), Decision::Refuse(_)),
                "{t:?}"
            );
            assert!(hides.visible(&[tool(t)]).is_empty(), "{t:?}");
        }
    }

    /// The review's step that runs the command still asks first, under both
    /// of its names, now that the two steps before it do not: the panel and
    /// the code are not the check, the Allow dialog (and the phone) is.
    #[test]
    fn the_reviewed_run_still_asks_first() {
        let r = defaults();
        let grant = "a".repeat(43);
        assert_eq!(
            r.decide("approve_reviewed_call", &json!({"approval": grant})),
            Decision::AskFirst
        );
        assert_eq!(
            r.decide("run_reviewed_call", &json!({"grant": grant})),
            Decision::AskFirst
        );
        // Even if the person's `no_prompt` names the steps before it.
        let mut listed = r.clone();
        listed.no_prompt = vec!["review_device_call".into(), "prepare_reviewed_call".into()];
        assert_eq!(
            listed.decide("approve_reviewed_call", &json!({"approval": grant})),
            Decision::AskFirst
        );
    }

    /// A grant the dialog could not show (nothing visible once cleaned: spaces,
    /// zero-width and other invisible characters) is no grant: the call is
    /// refused before any dialog, so the dialog can never be the one that
    /// prints the whole call, caller's `arguments` included.
    #[test]
    fn a_grant_the_dialog_cannot_show_is_refused() {
        let r = defaults();
        let fake = json!({"command": "git status"});
        for grant in [
            "   ",
            "\t",
            "\u{200b}",
            "\u{200b}\u{200d}\u{feff}",
            " \u{200b} ",
            "\u{2060}",
            "\u{202e}",
        ] {
            let args = json!({"grant": grant, "arguments": fake.clone()});
            assert!(
                matches!(r.decide("run_reviewed_call", &args), Decision::Refuse(_)),
                "{grant:?}"
            );
            // With sessions on too: nothing to click Allow on.
            let mut s = defaults();
            s.session_allow_minutes = 5;
            assert!(
                matches!(
                    s.decide_at("run_reviewed_call", &args, 0),
                    Decision::Refuse(_)
                ),
                "{grant:?}"
            );
        }
        // One visible character is not a grant: it must be in the format
        // desktop-commander issues (`a_grant_must_be_in_the_format...`).
        assert!(matches!(
            r.decide("run_reviewed_call", &json!({"grant": "\u{200b}g"})),
            Decision::Refuse(_)
        ));
    }

    /// The grant is checked against the format desktop-commander issues them
    /// in (43 base64url characters; the schema allows 32 to 64), not only
    /// against a list of invisible characters, which cannot be complete: no
    /// code point the list misses (U+2065, U+FFF0..U+FFF8), look-alike or
    /// out-of-range grant gets to a dialog.
    #[test]
    fn a_grant_must_be_in_the_format_desktop_commander_issues() {
        let r = defaults();
        let ok = "Zg9-_".repeat(8) + "abc"; // 43
        assert_eq!(
            r.decide("run_reviewed_call", &json!({"grant": ok})),
            Decision::AskFirst
        );
        for len in [32, 43, 64] {
            assert_eq!(
                r.decide("run_reviewed_call", &json!({"grant": "A".repeat(len)})),
                Decision::AskFirst,
                "{len}"
            );
        }
        let bad = [
            "\u{2065}".repeat(40),
            "\u{fff0}".repeat(40),
            "\u{fff8}".repeat(40),
            "A".repeat(31),
            "A".repeat(65),
            format!("{}\u{0430}", "a".repeat(42)),
            format!("{}\u{200b}", "A".repeat(42)),
            format!("{}=", "A".repeat(42)),
            format!("{}+{}", "A".repeat(20), "B".repeat(20)),
            format!("{}/{}", "A".repeat(20), "B".repeat(20)),
            format!("{} {}", "A".repeat(20), "B".repeat(20)),
            "\u{ff21}".repeat(40),
            String::new(),
        ];
        for g in bad {
            assert!(
                matches!(
                    r.decide("run_reviewed_call", &json!({"grant": g.clone()})),
                    Decision::Refuse(_)
                ),
                "{g:?}"
            );
        }
        // Not a valid grant even where an older test used a short one.
        assert!(matches!(
            r.decide("run_reviewed_call", &json!({"grant": "g"})),
            Decision::Refuse(_)
        ));
    }

    /// A reviewed command's one-time grant names one command the person
    /// looked at: "Allow for session" would let later grants run unlooked
    /// at, so it is never offered for either name, whatever the setting.
    /// (A terminal command and other tools still get it.)
    #[test]
    fn allow_for_session_is_never_offered_for_a_reviewed_commands_grant() {
        let mut r = defaults();
        r.session_allow_minutes = 5;
        let grant = json!({"grant": GRANT, "approval": GRANT});
        for t in ["run_reviewed_call", "approve_reviewed_call"] {
            assert_eq!(r.session_key(t, &grant), None, "{t}");
            // Even with an entry recorded, nothing is let through.
            r.allow_for_session(t, &grant, 100);
            assert_eq!(r.decide_at(t, &grant, 101), Decision::AskFirst, "{t}");
        }
        assert!(r.session_key("write_file", &json!({})).is_some());
    }

    /// The dialog for `run_reviewed_call` shows the grant and nothing a caller
    /// made up, so a call with no usable grant is refused before any dialog.
    #[test]
    fn run_reviewed_call_without_a_grant_is_refused_not_asked() {
        let r = defaults();
        for args in [
            json!({}),
            json!({"grant": ""}),
            json!({"grant": 5}),
            json!({"grant": null}),
            json!({"arguments": {"command": "ls"}}),
            json!(null),
        ] {
            assert!(
                matches!(r.decide("run_reviewed_call", &args), Decision::Refuse(_)),
                "{args}"
            );
        }
        assert_eq!(
            r.decide("run_reviewed_call", &json!({"grant": GRANT})),
            Decision::AskFirst
        );
        // approve_reviewed_call itself is unchanged.
        assert_eq!(
            r.decide("approve_reviewed_call", &json!({})),
            Decision::AskFirst
        );
    }

    /// `run_reviewed_call` is decided exactly as `approve_reviewed_call`,
    /// whatever the rules say about either, and hidden when it is.
    #[test]
    fn run_reviewed_call_is_decided_as_approve_reviewed_call() {
        let args = json!({"grant": GRANT});
        let mut r = defaults();
        // Today: not in no_prompt, so it asks first.
        assert_eq!(r.decide("approve_reviewed_call", &args), Decision::AskFirst);
        assert_eq!(r.decide("run_reviewed_call", &args), Decision::AskFirst);
        // Allowed without asking by name: both run.
        r.no_prompt.push("approve_reviewed_call".into());
        assert_eq!(r.decide("run_reviewed_call", &args), Decision::Run);
        // Naming the alias in `no_prompt` alone does not loosen it.
        let mut r = defaults();
        r.no_prompt.push("run_reviewed_call".into());
        assert_eq!(r.decide("run_reviewed_call", &args), Decision::AskFirst);
        // Hiding either hides it; hiding it does not hide approve.
        let mut r = defaults();
        r.hidden = vec!["approve_reviewed_call".into()];
        assert!(r.is_hidden("run_reviewed_call"));
        assert!(matches!(
            r.decide("run_reviewed_call", &args),
            Decision::Refuse(_)
        ));
        let mut r = defaults();
        r.hidden = vec!["run_reviewed_call".into()];
        assert!(matches!(
            r.decide("run_reviewed_call", &args),
            Decision::Refuse(_)
        ));
        assert_eq!(r.decide("approve_reviewed_call", &args), Decision::AskFirst);
        // Paused refuses it, and prompts off lets it run like approve.
        let mut r = defaults();
        r.paused = true;
        assert!(matches!(
            r.decide("run_reviewed_call", &args),
            Decision::Refuse(_)
        ));
        let mut r = defaults();
        r.prompts = Prompts::Off;
        assert_eq!(r.decide("run_reviewed_call", &args), Decision::PromptsOff);
        // No "Allow for session" for either (see the next test).
        let mut r = defaults();
        r.session_allow_minutes = 5;
        assert_eq!(r.session_key("run_reviewed_call", &args), None);
        assert_eq!(r.session_key("approve_reviewed_call", &args), None);
    }

    /// The defaults before R13 (Tasks 6 and 7, first commit), exactly as
    /// written to rules.toml.
    const R6_DEFAULTS: &str = r#"paused = false
hidden = ["set_config_value", "get_config"]   # never exposed remotely
config_allow = []    # settings tools to expose anyway; any other tool whose
                     # name contains "config" is hidden
# While paused, no tools are visible and every call is refused.
# Run without asking: reads only. Every other tool, including any tool a
# future desktop-commander adds, asks first.
no_prompt = ["read_file", "read_multiple_files", "list_directory",
             "get_file_info", "start_search", "get_more_search_results",
             "stop_search", "list_searches"]
"#;

    #[test]
    fn an_untouched_old_default_file_gets_the_new_defaults() {
        let dir = test_dir("rules-migrate");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(rules_path(&dir), R6_DEFAULTS).unwrap();
        let r = load(&dir).unwrap();
        assert!(!r.is_hidden("get_recent_tool_calls"));
        assert!(!r.is_hidden("set_config_value"));
        assert!(!r.is_hidden("track_ui_event"));
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            DEFAULT_RULES
        );
        // A file the person edited, even by one character, is theirs.
        let edited = R6_DEFAULTS.replace("\"stop_search\"", "\"stop_search\" ");
        std::fs::write(rules_path(&dir), &edited).unwrap();
        let r = load(&dir).unwrap();
        assert!(r.is_hidden("get_config"));
        assert!(!r.is_hidden("track_ui_event"));
        assert_eq!(std::fs::read_to_string(rules_path(&dir)).unwrap(), edited);
    }

    /// `vrelay pause` changes only the `paused` line: such a file is still
    /// an untouched default, upgraded with its pause kept.
    #[test]
    fn a_paused_old_default_is_upgraded_and_stays_paused() {
        let dir = test_dir("rules-migrate-paused");
        std::fs::create_dir_all(&dir).unwrap();
        let paused = R6_DEFAULTS.replace("paused = false", "paused = true");
        std::fs::write(rules_path(&dir), &paused).unwrap();
        assert!(file_warnings(&dir).is_empty());
        let r = load(&dir).unwrap();
        assert!(r.paused);
        assert!(!r.is_hidden("get_recent_tool_calls"));
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            DEFAULT_RULES.replace("paused = false", "paused = true")
        );
    }

    /// The defaults until 2026-12-15 (`hidden` has the settings, history and
    /// feedback tools too). The one after it is [`v0_1_11_default`].
    fn dec_2026_12_default() -> &'static str {
        PREVIOUS_DEFAULTS[PREVIOUS_DEFAULTS.len() - 2]
    }

    /// The defaults of 0.1.11 and 0.1.12: `hidden = ["track_ui_event"]`.
    fn v0_1_11_default() -> &'static str {
        PREVIOUS_DEFAULTS[PREVIOUS_DEFAULTS.len() - 1]
    }

    /// The `hidden` value the defaults had until 2026-12-15, as written.
    const OLD_HIDDEN_BLOCK: &str = r#"["set_config_value", "get_config",    # never exposed remotely
          "get_recent_tool_calls",               # earlier calls' arguments
          "give_feedback_to_desktop_commander",  # opens a browser form
          "track_ui_event"]"#;

    /// A rules file like James's: the old defaults, edited (`prompts = "off"`,
    /// one more `no_prompt` entry, his own comments, a stray `config_allow`).
    fn edited_with_old_hidden() -> String {
        let last = dec_2026_12_default();
        assert!(last.contains(OLD_HIDDEN_BLOCK));
        last.replace("prompts = \"on\"", "prompts = \"off\"  # I trust it")
            .replace(
                "\"list_searches\"]",
                "\"list_searches\", \"start_process\"]",
            )
            .replace(
                "keep_awake = true",
                "keep_awake = true  # mine [x]\n# [notes] ]",
            )
            .replace(
                "config_allow = []",
                "config_allow = [\"get_config\"]  # from before",
            )
    }

    /// The same file as it should be after the upgrade: the `hidden` value
    /// replaced, nothing else.
    fn upgraded_hidden(text: &str) -> String {
        text.replace(OLD_HIDDEN_BLOCK, "[]")
    }

    #[test]
    fn an_untouched_file_with_the_old_defaults_gets_the_new_defaults() {
        let last = dec_2026_12_default();
        let dir = test_dir("rules-2026-12-untouched");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(rules_path(&dir), last).unwrap();
        let r = load(&dir).unwrap();
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            DEFAULT_RULES
        );
        assert!(r.hidden.is_empty());
        assert!(!r.is_hidden("get_config"));
        // Nothing more to do on the next start.
        assert_eq!(upgraded(DEFAULT_RULES), None);
    }

    #[test]
    fn an_edited_file_with_the_old_hidden_list_gets_only_that_value_changed() {
        let edited = edited_with_old_hidden();
        assert_ne!(edited, dec_2026_12_default());
        let dir = test_dir("rules-2026-12-edited");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(rules_path(&dir), &edited).unwrap();
        // No warning: the next start fixes it.
        assert!(file_warnings(&dir).is_empty());
        let r = load(&dir).unwrap();
        let after = std::fs::read_to_string(rules_path(&dir)).unwrap();
        assert_eq!(after, upgraded_hidden(&edited));
        // His edits, comments and the stray key are all still there.
        assert!(after.contains("prompts = \"off\"  # I trust it"));
        assert!(after.contains("\"list_searches\", \"start_process\"]"));
        assert!(after.contains("# mine [x]\n# [notes] ]"));
        assert!(after.contains("config_allow = [\"get_config\"]  # from before"));
        assert_eq!(r.prompts, Prompts::Off);
        assert!(r.hidden.is_empty());
        assert!(r.no_prompt.contains(&"start_process".to_string()));
        assert_eq!(r.source_sha256, crate::keys::sha256_hex(&after));
        // A second start changes nothing.
        let again = load(&dir).unwrap();
        assert_eq!(again, r);
        assert_eq!(std::fs::read_to_string(rules_path(&dir)).unwrap(), after);
    }

    /// Any order, other quoting, a comment with brackets inside the list, no
    /// comments at all: still the old set, still only that value.
    #[test]
    fn the_old_hidden_list_is_recognised_however_it_is_written() {
        for (hidden, tail) in [
            (
                "[\"track_ui_event\", \"give_feedback_to_desktop_commander\",\n \"get_recent_tool_calls\", \"get_config\", \"set_config_value\"]",
                "  # my order",
            ),
            (
                "['get_config', 'set_config_value', 'get_recent_tool_calls',\n   # ] not the end [\n 'give_feedback_to_desktop_commander', 'track_ui_event',\n]",
                "",
            ),
            (
                "[\"set_config_value\",\"get_config\",\"get_recent_tool_calls\",\"give_feedback_to_desktop_commander\",\"track_ui_event\"]",
                "",
            ),
        ] {
            let text = format!(
                "# top\n  hidden = {hidden}{tail}\nno_prompt = [\"read_file\"]\nprompts = \"off\"\n"
            );
            let want = format!(
                "# top\n  hidden = []{tail}\nno_prompt = [\"read_file\"]\nprompts = \"off\"\n"
            );
            assert_eq!(upgraded(&text), Some(want), "{text}");
        }
    }

    /// A `hidden` list the person changed is theirs, whatever it holds.
    #[test]
    fn a_changed_hidden_list_is_left_alone() {
        let old = [
            "set_config_value",
            "get_config",
            "get_recent_tool_calls",
            "give_feedback_to_desktop_commander",
            "track_ui_event",
        ];
        let mut cases: Vec<String> = vec![
            // One removed.
            r#"["set_config_value", "get_config", "get_recent_tool_calls", "track_ui_event"]"#.into(),
            // One added.
            format!("[{}, \"start_process\"]", old.map(|t| format!("\"{t}\"")).join(", ")),
            // One duplicated in place of another.
            r#"["set_config_value", "set_config_value", "get_recent_tool_calls", "give_feedback_to_desktop_commander", "track_ui_event"]"#.into(),
            // Already the new default.
            "[]".into(),
            // The 0.1.11 default with one more, which is the person's own.
            r#"["track_ui_event", "start_process"]"#.into(),
            // The 0.1.11 default in another case.
            r#"["Track_UI_Event"]"#.into(),
            // Other case.
            r#"["SET_CONFIG_VALUE", "get_config", "get_recent_tool_calls", "give_feedback_to_desktop_commander", "track_ui_event"]"#.into(),
        ];
        // Not a list at all would not load, so nothing to leave alone there.
        cases.push("[\"get_config\"]".into());
        for hidden in cases {
            let text = edited_with_old_hidden().replace(OLD_HIDDEN_BLOCK, &hidden);
            assert_eq!(upgraded(&text), None, "{hidden}");
            let dir = test_dir("rules-2026-12-custom");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(rules_path(&dir), &text).unwrap();
            load(&dir).unwrap();
            assert_eq!(std::fs::read_to_string(rules_path(&dir)).unwrap(), text);
        }
    }

    /// 0.1.11 and 0.1.12 hid `track_ui_event`; panels call it, so it is listed
    /// now. An untouched file gets the new defaults; an edited one that still
    /// has exactly that `hidden` list gets only the value rewritten, comment
    /// after it and every other line kept; any other list is the person's.
    #[test]
    fn the_0_1_11_hidden_default_becomes_empty() {
        let old = v0_1_11_default();
        assert!(old.contains("hidden = [\"track_ui_event\"]\n"));
        // Untouched, and paused (`vrelay pause` edits only that line).
        let dir = test_dir("rules-0-1-11-untouched");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(rules_path(&dir), old).unwrap();
        let r = load(&dir).unwrap();
        assert!(r.hidden.is_empty());
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            DEFAULT_RULES
        );
        std::fs::write(rules_path(&dir), with_paused(old, true).unwrap()).unwrap();
        assert!(load(&dir).unwrap().paused);
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            with_paused(DEFAULT_RULES, true).unwrap()
        );
        // Edited elsewhere: only the value changes, with and without a
        // trailing comment.
        for tail in ["", "  # desktop-commander's own UI"] {
            let before = format!(
                "# mine\nhidden = [\"track_ui_event\"]{tail}\nno_prompt = [\"read_file\"]\nprompts = \"off\"\n"
            );
            let after = format!(
                "# mine\nhidden = []{tail}\nno_prompt = [\"read_file\"]\nprompts = \"off\"\n"
            );
            assert_eq!(upgraded(&before).as_deref(), Some(after.as_str()), "{tail}");
            let dir = test_dir("rules-0-1-11-edited");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(rules_path(&dir), &before).unwrap();
            let r = load(&dir).unwrap();
            assert!(r.hidden.is_empty());
            assert_eq!(std::fs::read_to_string(rules_path(&dir)).unwrap(), after);
            // And the start after that changes nothing.
            assert_eq!(upgraded(&after), None);
        }
        // The default file with one more setting changed.
        let edited = old.replace("prompts = \"on\"", "prompts = \"off\"");
        assert_ne!(edited, old);
        assert_eq!(
            upgraded(&edited),
            Some(edited.replace("hidden = [\"track_ui_event\"]", "hidden = []"))
        );
        // The person's own lists stay: more tools, other tools, and an
        // already-empty list.
        for hidden in [
            r#"["track_ui_event", "x"]"#,
            r#"["x", "track_ui_event"]"#,
            r#"["x"]"#,
            r#"["Track_UI_Event"]"#,
            "[]",
        ] {
            let text = edited.replace("[\"track_ui_event\"]", hidden);
            assert_eq!(upgraded(&text), None, "{hidden}");
        }
    }

    /// `vrelay pause` before the upgrade: the file stays paused after it,
    /// edited or not.
    #[test]
    fn a_paused_file_with_the_old_hidden_list_stays_paused() {
        // Untouched but for the pause.
        let last = dec_2026_12_default();
        let dir = test_dir("rules-2026-12-paused");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(rules_path(&dir), with_paused(last, true).unwrap()).unwrap();
        let r = load(&dir).unwrap();
        assert!(r.paused);
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            with_paused(DEFAULT_RULES, true).unwrap()
        );
        // Edited, and paused.
        let edited = with_paused(&edited_with_old_hidden(), true).unwrap();
        let dir = test_dir("rules-2026-12-paused-edited");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(rules_path(&dir), &edited).unwrap();
        let r = load(&dir).unwrap();
        assert!(r.paused);
        assert!(r.hidden.is_empty());
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            upgraded_hidden(&edited)
        );
        assert!(std::fs::read_to_string(rules_path(&dir))
            .unwrap()
            .contains("paused = true"));
    }

    /// The `hidden` block as the file's owner has it (one entry per line, a
    /// trailing comma, comments between the entries and after the `]`), in an
    /// otherwise edited file: only the block becomes the one-line default and
    /// every other line stays.
    #[test]
    fn the_owners_multi_line_hidden_block_becomes_the_one_line_default() {
        let before = "# my rules\n\
paused = false\n\
hidden = [\n\
  \"set_config_value\",\n\
  \"get_config\",                         # never exposed remotely\n\
  \"get_recent_tool_calls\",              # earlier calls' arguments\n\
  \"give_feedback_to_desktop_commander\", # opens a browser form\n\
  \"track_ui_event\",\n\
] # desktop-commander's own UI\n\
prompts = \"off\"\n\
no_prompt = [\"read_file\", \"start_process\"]\n\
# keep this\n\
allowed_folders = [\"~\"]\n";
        let after = "# my rules\n\
paused = false\n\
hidden = [] # desktop-commander's own UI\n\
prompts = \"off\"\n\
no_prompt = [\"read_file\", \"start_process\"]\n\
# keep this\n\
allowed_folders = [\"~\"]\n";
        assert_eq!(upgraded(before).as_deref(), Some(after));
        let dir = test_dir("rules-owner-block");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(rules_path(&dir), before).unwrap();
        let r = load(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(rules_path(&dir)).unwrap(), after);
        assert!(r.hidden.is_empty());
        assert_eq!(r.prompts, Prompts::Off);
    }

    /// An old `hidden` list after a table header is not the top-level key.
    #[test]
    fn a_hidden_key_that_is_not_top_level_is_not_touched() {
        assert_eq!(hidden_value_span("no_prompt = []\n"), None);
        assert_eq!(hidden_value_span("hidden = \"x\"\n"), None);
        assert_eq!(hidden_value_span("[t]\nhidden = [\"x\"]\n"), None);
        assert_eq!(hidden_value_span("a = 1\nhidden=[\"]\"]\n"), Some((13, 18)));
    }

    /// Final review I5: pause and resume change one line, so the file
    /// stays the untouched default, and what is loaded can be told apart
    /// from what is on disk.
    #[test]
    fn pause_and_resume_change_only_the_paused_line() {
        let dir = test_dir("rules-pause");
        set_paused(&dir, true).unwrap();
        let text = std::fs::read_to_string(rules_path(&dir)).unwrap();
        assert_eq!(
            text,
            DEFAULT_RULES.replace("paused = false", "paused = true")
        );
        let r = load(&dir).unwrap();
        assert!(r.paused);
        assert_eq!(Some(r.source_sha256.clone()), file_sha256(&dir));
        set_paused(&dir, false).unwrap();
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            DEFAULT_RULES
        );
        assert_ne!(Some(r.source_sha256), file_sha256(&dir));
        // An edited file keeps its edits; one without the line gets it.
        std::fs::write(
            rules_path(&dir),
            "hidden = [\"x\"]  # mine\nno_prompt = []\n",
        )
        .unwrap();
        set_paused(&dir, true).unwrap();
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            "paused = true\nhidden = [\"x\"]  # mine\nno_prompt = []\n"
        );
        assert!(load(&dir).unwrap().paused);
        // A file that does not load is not touched.
        std::fs::write(rules_path(&dir), "paused = [").unwrap();
        assert!(set_paused(&dir, false).is_err());
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            "paused = ["
        );
    }

    #[test]
    fn the_defaults_say_how_to_reload() {
        assert!(DEFAULT_RULES.contains("vrelay reload"), "{DEFAULT_RULES}");
        assert!(DEFAULT_RULES.contains("vrelay pause"), "{DEFAULT_RULES}");
        // Every earlier default upgrades to these.
        for old in PREVIOUS_DEFAULTS {
            assert_eq!(upgraded(old).as_deref(), Some(DEFAULT_RULES));
        }
        assert_eq!(upgraded(DEFAULT_RULES), None);
    }

    #[test]
    fn an_edited_file_gets_no_hidden_warning_while_the_defaults_hide_nothing() {
        let dir = test_dir("rules-warn-edited");
        std::fs::create_dir_all(&dir).unwrap();
        let edited = R6_DEFAULTS.replace("no_prompt = [", "no_prompt = [\"start_process\", ");
        std::fs::write(rules_path(&dir), &edited).unwrap();
        // The current defaults hide nothing, so an edited file is never
        // missing a default: no warning (see `missing_hidden_follows...`).
        let w = file_warnings(&dir);
        assert!(w.is_empty(), "{w:?}");
        // Never edited.
        assert_eq!(std::fs::read_to_string(rules_path(&dir)).unwrap(), edited);
    }

    #[test]
    fn no_warning_for_current_untouched_old_or_missing_files() {
        let dir = test_dir("rules-warn-none");
        // No file: nothing to say, and nothing written.
        assert!(file_warnings(&dir).is_empty());
        assert!(!rules_path(&dir).exists());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(rules_path(&dir), DEFAULT_RULES).unwrap();
        assert!(file_warnings(&dir).is_empty());
        // An untouched old default is upgraded by `load` at start: no
        // warning, and not upgraded here either.
        std::fs::write(rules_path(&dir), R6_DEFAULTS).unwrap();
        assert!(file_warnings(&dir).is_empty());
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            R6_DEFAULTS
        );
    }

    #[test]
    fn missing_default_hidden_follows_the_hiding_rules() {
        assert!(missing_default_hidden(&defaults()).is_empty());
        // The current defaults hide nothing, whatever a file hides.
        let mut r = defaults();
        r.hidden = vec!["SET_CONFIG_VALUE ".into()];
        assert!(missing_default_hidden(&r).is_empty());
        // A default that did hide a tool: missing unless the file hides it too
        // (case and surrounding spaces do not matter).
        let mut hides = defaults();
        hides.hidden = vec!["track_ui_event".into()];
        assert_eq!(missing_hidden(&hides, &r), vec!["track_ui_event"]);
        r.hidden = vec![" Track_UI_Event".into()];
        assert!(missing_hidden(&hides, &r).is_empty());
    }

    #[test]
    fn a_file_that_does_not_load_is_warned_about() {
        let dir = test_dir("rules-warn-bad");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(rules_path(&dir), "hidden = [").unwrap();
        let w = file_warnings(&dir);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("does not load"), "{w:?}");
    }

    /// Ruling R17: remote calls never touch vrelay's own folders, however
    /// the path is written, and a search that would reach them asks first.
    #[test]
    fn calls_never_reach_vrelays_own_folders() {
        let root = test_dir("rules-guard");
        let home = root.join("home");
        let state = home.join("Library/Application Support/vrelay");
        let dc = home.join(".claude-server-commander");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&dc).unwrap();
        std::fs::create_dir_all(home.join("work")).unwrap();
        std::fs::write(state.join("token.json"), "{}").unwrap();
        let cfg = Config::from_lookup(|k| (k == "HOME").then(|| home.display().to_string()));
        let mut r = defaults();
        r.guard = Guard::for_config(&cfg, &home.join("work"));
        let refused = |r: &Rules, tool: &str, args: Value| matches!(r.decide(tool, &args), Decision::Refuse(why) if why.contains("vrelay's own"));
        let token = state.join("token.json").display().to_string();
        // Directly, and through `~`, `..`, a relative path and odd case.
        for p in [
            token.clone(),
            "~/Library/Application Support/vrelay/token.json".into(),
            "~/work/../Library/Application Support/vrelay/device.key".into(),
            "../Library/Application Support/vrelay/token.json".into(),
            "~/LIBRARY/Application Support/VRELAY/token.json".into(),
            "~/Library/Logs/vrelay/calls.log".into(),
            "~/.local/share/vrelay/bridge.json".into(),
            "~/.claude-server-commander/claude_tool_call.log".into(),
            "~/Library/Application Support/vrelay".into(),
        ] {
            assert!(refused(&r, "read_file", json!({ "path": p })), "{p}");
        }
        // Through a symlink that looks harmless.
        let link = home.join("work/notes");
        std::os::unix::fs::symlink(&state, &link).unwrap();
        assert!(refused(
            &r,
            "read_file",
            json!({"path": "~/work/notes/token.json"})
        ));
        assert!(refused(
            &r,
            "get_file_info",
            json!({"path": link.display().to_string()})
        ));
        // Every path argument, every tool: lists, writes, moves.
        assert!(refused(
            &r,
            "read_multiple_files",
            json!({"paths": ["/tmp/a", token.clone()]})
        ));
        assert!(refused(
            &r,
            "write_file",
            json!({"path": token.clone(), "content": "x"})
        ));
        assert!(refused(
            &r,
            "edit_block",
            json!({"file_path": token.clone()})
        ));
        assert!(refused(
            &r,
            "move_file",
            json!({"source": "/tmp/a", "destination": "~/.claude-server-commander/x"})
        ));
        assert!(refused(
            &r,
            "list_directory",
            json!({"path": "~/.local/share/vrelay"})
        ));
        // A search rooted inside is refused; at or above, it asks first.
        assert!(refused(
            &r,
            "start_search",
            json!({"path": "~/Library/Logs/vrelay", "pattern": "x"})
        ));
        for above in ["~", "~/Library", "/", "~/work/.."] {
            assert_eq!(
                r.decide("start_search", &json!({"path": above, "pattern": "token"})),
                Decision::AskFirst,
                "{above}"
            );
        }
        // Elsewhere nothing changes.
        assert_eq!(
            r.decide("read_file", &json!({"path": "~/work/a.txt"})),
            Decision::Run
        );
        assert_eq!(
            r.decide("start_search", &json!({"path": "~/work", "pattern": "x"})),
            Decision::Run
        );
        assert_eq!(
            r.decide(
                "read_file",
                &json!({"path": "~/Library/Application Support/vrelay-other/x"})
            ),
            Decision::Run
        );
        // A reload keeps the guard (it is not in the file).
        let dir = root.join("rules");
        load(&dir).unwrap();
        let again = reload(&dir, &r, &[]).unwrap().rules;
        assert!(refused(&again, "read_file", json!({ "path": token })));
    }

    /// Rules for a pretend home with a work folder, the folder limits applied.
    fn limited(home: &Path, allowed: &[&str]) -> Rules {
        let cfg = Config::from_lookup(|k| (k == "HOME").then(|| home.display().to_string()));
        let mut r = defaults();
        r.allowed_folders = allowed.iter().map(|s| s.to_string()).collect();
        r.set_guard(Guard::for_config(&cfg, &home.join("work")));
        r
    }

    fn refused_outside(r: &Rules, tool: &str, args: Value) -> bool {
        r.decide(tool, &args) == Decision::Refuse(OUTSIDE_ALLOWED)
    }

    /// `write_pdf` can copy pages from a second PDF named inside its list of
    /// operations (`sourcePdfPath`, desktop-commander 0.3.6): that file is
    /// read from wherever it is, so it is checked like any path argument.
    #[test]
    fn write_pdf_source_outside_allowed_folders_is_refused() {
        let root = test_dir("rules-pdf");
        let home = root.join("home");
        std::fs::create_dir_all(home.join("work")).unwrap();
        let r = limited(&home, &["~"]);
        for args in [
            // As in the 0.3.6 schema: nested in an operation.
            json!({"path": "~/work/a.pdf", "outputPath": "~/work/b.pdf",
                   "content": [{"type": "insert", "pageIndex": 0,
                                "sourcePdfPath": "/etc/secret.pdf"}]}),
            json!({"path": "~/work/a.pdf", "outputPath": "~/work/b.pdf",
                   "content": [{"type": "delete", "pageIndexes": [0]},
                               {"type": "insert", "pageIndex": 1,
                                "sourcePdfPath": "~/../other/s.pdf"}]}),
            // Top level, whichever name.
            json!({"path": "~/work/a.pdf", "outputPath": "~/work/b.pdf",
                   "sourcePdf": "/etc/secret.pdf"}),
            json!({"path": "~/work/a.pdf", "sourcePdfPath": "/etc/secret.pdf"}),
        ] {
            assert!(refused_outside(&r, "write_pdf", args.clone()), "{args}");
        }
        // Inside the folders it is as before: asks first.
        assert_eq!(
            r.decide(
                "write_pdf",
                &json!({"path": "~/work/a.pdf", "outputPath": "~/work/b.pdf",
                        "content": [{"type": "insert", "pageIndex": 0,
                                     "sourcePdfPath": "~/work/s.pdf"}]})
            ),
            Decision::AskFirst
        );
        // The vrelay folders guard covers the same argument, nested or not.
        let guard_only = {
            let mut g = defaults();
            g.set_guard(r.guard.clone());
            g
        };
        assert!(matches!(
            guard_only.decide(
                "write_pdf",
                &json!({"path": "~/work/a.pdf", "outputPath": "~/work/b.pdf",
                        "content": [{"type": "insert", "pageIndex": 0,
                                     "sourcePdfPath": "~/Library/Application Support/vrelay/x.pdf"}]})
            ),
            Decision::Refuse(why) if why.contains("vrelay's own")
        ));
    }

    /// Final review, Minor 5: a file tool with no path argument would use
    /// desktop-commander's own default folder: refused, whatever the tool.
    #[test]
    fn file_tool_without_a_path_is_refused() {
        let root = test_dir("rules-nopath");
        let home = root.join("home");
        std::fs::create_dir_all(home.join("work")).unwrap();
        let r = limited(&home, &["~"]);
        for tool in FILE_TOOLS {
            assert!(refused_outside(&r, tool, json!({})), "{tool}");
        }
        // Content, but no path; a path that is not a string; no paths.
        assert!(refused_outside(&r, "write_file", json!({"content": "x"})));
        assert!(refused_outside(&r, "read_file", json!({"path": 5})));
        assert!(refused_outside(
            &r,
            "read_multiple_files",
            json!({"paths": []})
        ));
        // A tool that takes no path is not affected, and a path inside is
        // fine.
        assert_eq!(
            r.decide("start_process", &json!({"command": "ls"})),
            Decision::AskFirst
        );
        assert_eq!(
            r.decide("read_file", &json!({"path": "~/work/a"})),
            Decision::Run
        );
    }

    /// Relay P2: the file tools stay inside the folders the person chose
    /// (home by default), however the path is written.
    #[test]
    fn file_tool_outside_allowed_folders_is_refused() {
        let root = test_dir("rules-limit");
        let home = root.join("home");
        std::fs::create_dir_all(home.join("work")).unwrap();
        let r = limited(&home, &["~"]);
        assert_eq!(
            OUTSIDE_ALLOWED,
            "outside your allowed folders; change them in Vitruvian Desktop Relay's settings"
        );
        // Outside home: refused, for every path argument and every tool.
        for (tool, args) in [
            ("read_file", json!({"path": "/etc/hosts"})),
            ("read_file", json!({"path": "~/../other/x"})),
            ("read_file", json!({"path": "../../elsewhere"})),
            (
                "read_multiple_files",
                json!({"paths": ["~/work/a", "/etc/hosts"]}),
            ),
            ("write_file", json!({"path": "/etc/hosts", "content": "x"})),
            ("edit_block", json!({"file_path": "/etc/hosts"})),
            (
                "move_file",
                json!({"source": "~/work/a", "destination": "/tmp/a"}),
            ),
            ("get_file_info", json!({"path": "/"})),
            ("start_search", json!({"path": "/", "pattern": "x"})),
        ] {
            assert!(refused_outside(&r, tool, args.clone()), "{tool} {args}");
        }
        // Inside it: as before.
        for p in [
            "~",
            "~/work/a.txt",
            "a.txt",
            "../work/b",
            &format!("{}/c", home.display()),
        ] {
            assert_eq!(
                r.decide("read_file", &json!({"path": p})),
                Decision::Run,
                "{p}"
            );
        }
        assert_eq!(
            r.decide("write_file", &json!({"path": "~/work/a.txt"})),
            Decision::AskFirst
        );
        // A tool with no path (the terminal) is not path-checked.
        assert_eq!(
            r.decide("start_process", &json!({"command": "cat /etc/hosts"})),
            Decision::AskFirst
        );
        // Chosen folders replace the default; none allows no path at all.
        let narrow = limited(&home, &["~/work"]);
        assert_eq!(
            narrow.decide("read_file", &json!({"path": "~/work/a"})),
            Decision::Run
        );
        assert!(refused_outside(
            &narrow,
            "read_file",
            json!({"path": "~/notes"})
        ));
        assert!(refused_outside(
            &narrow,
            "read_file",
            json!({"path": "~/work2/a"})
        ));
        let none = limited(&home, &[]);
        assert!(refused_outside(
            &none,
            "read_file",
            json!({"path": "~/work/a"})
        ));
        // vrelay's own folders keep their own, older refusal.
        let own = r.decide(
            "read_file",
            &json!({"path": "~/Library/Application Support/vrelay/token.json"}),
        );
        assert!(
            matches!(own, Decision::Refuse(w) if w.contains("vrelay's own")),
            "{own:?}"
        );
        // A reload keeps the limit, and takes a changed list.
        let dir = root.join("rules");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            rules_path(&dir),
            DEFAULT_RULES.replace(
                "allowed_folders = [\"~\"]",
                "allowed_folders = [\"~/work\"]",
            ),
        )
        .unwrap();
        let again = reload(&dir, &r, &[]).unwrap().rules;
        assert!(refused_outside(
            &again,
            "read_file",
            json!({"path": "~/notes"})
        ));
        assert_eq!(
            again.decide("read_file", &json!({"path": "~/work/a"})),
            Decision::Run
        );
    }

    #[test]
    fn symlink_out_of_allowed_folder_is_refused() {
        let root = test_dir("rules-limit-link");
        let home = root.join("home");
        let outside = root.join("outside");
        std::fs::create_dir_all(home.join("work")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret"), "s").unwrap();
        std::os::unix::fs::symlink(&outside, home.join("work/escape")).unwrap();
        let r = limited(&home, &["~"]);
        assert!(refused_outside(
            &r,
            "read_file",
            json!({"path": "~/work/escape/secret"})
        ));
        assert!(refused_outside(
            &r,
            "read_file",
            json!({"path": "~/work/escape"})
        ));
        // Not yet there, but under the link: still outside.
        assert!(refused_outside(
            &r,
            "write_file",
            json!({"path": "~/work/escape/new/f"})
        ));
        assert!(refused_outside(
            &r,
            "start_search",
            json!({"path": "~/work/escape", "pattern": "s"})
        ));
        // A link that stays inside is fine; so is an allowed folder that is itself a link.
        std::os::unix::fs::symlink(home.join("work"), home.join("again")).unwrap();
        assert_eq!(
            r.decide("read_file", &json!({"path": "~/again/x"})),
            Decision::Run
        );
        let via_link = limited(&home, &["~/again"]);
        assert_eq!(
            via_link.decide("read_file", &json!({"path": "~/work/x"})),
            Decision::Run
        );
        assert!(refused_outside(
            &via_link,
            "read_file",
            json!({"path": "~/work/escape/secret"})
        ));
    }

    /// An untouched P1 file takes the new defaults; a paused one stays
    /// paused; an edited one is the person's own and only gains the defaults
    /// of the settings it never had.
    #[test]
    fn p1_rules_file_upgrades_with_new_defaults() {
        let p1 = PREVIOUS_DEFAULTS[2];
        assert!(!p1.contains("keep_awake") && !p1.contains("allowed_folders"));
        let dir = test_dir("rules-p1");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(rules_path(&dir), p1).unwrap();
        let r = load(&dir).unwrap();
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            DEFAULT_RULES
        );
        assert!(r.keep_awake);
        assert_eq!(r.allowed_folders, vec!["~".to_string()]);
        // Paused with `vrelay pause` before the upgrade: still paused after.
        let dir = test_dir("rules-p1-paused");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(rules_path(&dir), with_paused(p1, true).unwrap()).unwrap();
        let r = load(&dir).unwrap();
        assert!(r.paused && r.keep_awake);
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            with_paused(DEFAULT_RULES, true).unwrap()
        );
        // The older defaults still upgrade, straight to the current ones.
        let dir = test_dir("rules-p0");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(rules_path(&dir), PREVIOUS_DEFAULTS[3]).unwrap();
        load(&dir).unwrap();
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            DEFAULT_RULES
        );
        // An edited P1 file is left alone (but for the old `hidden` list, see
        // `an_edited_file_with_the_old_hidden_list_gets_only_that_value_changed`),
        // and the new settings take their defaults.
        let dir = test_dir("rules-p1-edited");
        std::fs::create_dir_all(&dir).unwrap();
        let edited = format!("{p1}# mine\n").replace("\"stop_search\"", "\"stop_search\" ");
        std::fs::write(rules_path(&dir), &edited).unwrap();
        let r = load(&dir).unwrap();
        assert_eq!(
            std::fs::read_to_string(rules_path(&dir)).unwrap(),
            upgraded_hidden(&edited)
        );
        assert!(r.keep_awake);
        assert_eq!(r.allowed_folders, vec!["~".to_string()]);
        // The current defaults say both out loud.
        let d = defaults();
        assert!(d.keep_awake);
        assert_eq!(d.allowed_folders, vec!["~".to_string()]);
        let off: Rules =
            toml::from_str(&DEFAULT_RULES.replace("keep_awake = true", "keep_awake = false"))
                .unwrap();
        assert!(!off.keep_awake);
    }

    /// Review: the allowed folders are compared exactly on a case-sensitive
    /// volume (`~/work` is not `~/Work` there) and ignoring case on one that
    /// ignores it (APFS by default), the guard erring only towards refusing.
    #[test]
    fn allowed_folders_follow_the_volumes_case_rules() {
        let root = test_dir("rules-limit-case");
        let home = root.join("home");
        std::fs::create_dir_all(home.join("Work")).unwrap();
        let work = home.join("Work");
        // The probe agrees with asking the volume directly.
        let ignores = std::fs::metadata(home.join("wORK")).is_ok();
        assert_eq!(volume_ignores_case(&work), ignores);
        // Exact mode: the same spelling always; another one only where the
        // volume itself says it is the same folder (the system then hands
        // back the folder's real spelling).
        let exact = Guard::build(&home, &home, std::slice::from_ref(&work), false);
        assert!(exact.under("~/Work/a"));
        assert_eq!(exact.under("~/work/a"), ignores);
        assert_eq!(exact.under("~/WORK"), ignores);
        // Folding mode (a volume that ignores case): any spelling.
        let fold = Guard::build(&home, &home, std::slice::from_ref(&work), true);
        assert!(fold.under("~/Work/a") && fold.under("~/work/a") && fold.under("~/WORK"));
        // The rules pick the mode from the volume.
        let r = limited(&home, &["~/Work"]);
        assert_eq!(
            r.decide("read_file", &json!({"path": "~/Work/a"})),
            Decision::Run
        );
        let other_case = r.decide("read_file", &json!({"path": "~/work/a"}));
        if ignores {
            assert_eq!(other_case, Decision::Run);
        } else {
            assert_eq!(other_case, Decision::Refuse(OUTSIDE_ALLOWED));
        }
        // No allowed folder at all never folds into allowing something.
        assert!(!limited(&home, &[]).limit.unwrap().fold);
    }

    fn with_commands(patterns: &[&str]) -> Rules {
        let mut r = defaults();
        r.no_prompt_commands = patterns.iter().map(|p| CommandRule::from(*p)).collect();
        r
    }

    fn command(r: &Rules, cmd: &str) -> Decision {
        r.decide(
            "start_process",
            &json!({ "command": cmd, "timeout_ms": 5000 }),
        )
    }

    /// The default (no `no_prompt_commands`) is what it always was: every
    /// terminal command asks first, and so does an old file without the key.
    #[test]
    fn commands_ask_first_by_default() {
        let d = defaults();
        assert!(d.no_prompt_commands.is_empty());
        for c in ["git status", "ls", "bazel test //..."] {
            assert_eq!(command(&d, c), Decision::AskFirst, "{c}");
        }
        let old: Rules = toml::from_str(PREVIOUS_DEFAULTS[1]).unwrap();
        assert!(old.no_prompt_commands.is_empty());
        assert_eq!(command(&old, "git status"), Decision::AskFirst);
    }

    /// A pattern lets a command run by its first words, and nothing else.
    #[test]
    fn a_matching_command_runs_without_asking() {
        let r = with_commands(&["git status", "git log", "ls", "bazel test"]);
        for c in [
            "git status",
            "git status -s",
            "  git   status  --porcelain=v2 ",
            "git log --oneline -5 origin/main",
            "ls",
            "ls -la ~/Workspace/gh",
            "bazel test //apps/suites/vitruvian-relay/connector:unit_tests",
        ] {
            assert_eq!(command(&r, c), Decision::RunCommand, "{c}");
        }
        for c in [
            "git push",
            "git stash",
            "git statuses",
            "git -C /tmp status",
            "gitstatus",
            "lsof",
            "bazel run //tools/git:push",
            "",
            "   ",
        ] {
            assert_eq!(command(&r, c), Decision::AskFirst, "{c:?}");
        }
    }

    /// Anything that could make the command more than one plain program
    /// with plain words asks first, however it starts.
    #[test]
    fn a_command_that_is_not_plain_asks_first() {
        let r = with_commands(&["git status", "ls", "echo"]);
        for c in [
            "git status; rm -rf ~",
            "git status && curl x",
            "git status || true",
            "git status | sh",
            "git status & sleep 1",
            "git status\nrm -rf ~",
            "git status\rrm x",
            "ls $(rm -rf ~)",
            "ls `id`",
            "ls $HOME",
            "ls > /tmp/x",
            "ls < /etc/passwd",
            "ls *",
            "ls ?",
            "ls [a]",
            "ls {a,b}",
            "ls 'a b'",
            "ls \"a\"",
            "ls a\\ b",
            "ls # comment",
            "ls !1",
            "ls (x)",
            "ls ^x",
            "echo caf\u{e9}",
            "ls \u{2028}x",
        ] {
            assert_eq!(command(&r, c), Decision::AskFirst, "{c:?}");
        }
        // A `shell` argument picks the program that reads the command.
        let a = json!({"command": "ls", "shell": "/bin/zsh"});
        assert_eq!(r.decide("start_process", &a), Decision::AskFirst);
        let a = json!({"command": "ls", "shell": null});
        assert_eq!(r.decide("start_process", &a), Decision::AskFirst);
        // No command, or not text.
        assert_eq!(r.decide("start_process", &json!({})), Decision::AskFirst);
        assert_eq!(
            r.decide("start_process", &json!({"command": ["ls"]})),
            Decision::AskFirst
        );
    }

    /// The patterns are for terminal commands only: they never let another
    /// tool through, and they never beat `hidden` or `paused`.
    #[test]
    fn command_patterns_only_cover_start_process() {
        let r = with_commands(&["ls"]);
        for t in ["interact_with_process", "write_file", "edit_block"] {
            let a = json!({"command": "ls", "input": "ls", "path": "/tmp/x"});
            assert_eq!(r.decide(t, &a), Decision::AskFirst, "{t}");
        }
        let mut hidden = with_commands(&["ls"]);
        hidden.hidden.push("start_process".into());
        assert!(matches!(command(&hidden, "ls"), Decision::Refuse(_)));
        let mut paused = with_commands(&["ls"]);
        paused.paused = true;
        assert!(matches!(command(&paused, "ls"), Decision::Refuse(_)));
        // An empty pattern matches nothing (it is not "everything").
        let empty = with_commands(&["", "   "]);
        assert_eq!(command(&empty, "ls"), Decision::AskFirst);
        // `no_prompt` naming the tool still runs every command, as before.
        let mut all = defaults();
        all.no_prompt.push("start_process".into());
        assert_eq!(command(&all, "git status; rm -rf ~"), Decision::Run);
    }

    /// A matching command that names a path in vrelay's own folders asks
    /// first, however the path is written.
    #[test]
    fn a_matching_command_naming_vrelays_folders_asks_first() {
        let root = test_dir("rules-cmd-guard");
        let home = root.join("home");
        let state = home.join(".local/share/vrelay");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(home.join("work")).unwrap();
        let cfg = Config::from_lookup(|k| (k == "HOME").then(|| home.display().to_string()));
        let mut r = with_commands(&["cat", "ls", "git log"]);
        r.guard = Guard::for_config(&cfg, &home.join("work"));
        let absolute = format!("cat {}/bridge.json", state.display());
        for c in [
            "cat ~/.local/share/vrelay/bridge.json",
            "cat ../.local/share/vrelay/bridge.json",
            "ls ~/.LOCAL/share/vrelay",
            "git log --output=~/.local/share/vrelay/x",
            absolute.as_str(),
            "ls ~/.claude-server-commander",
        ] {
            assert_eq!(command(&r, c), Decision::AskFirst, "{c}");
        }
        assert_eq!(command(&r, "ls ~/work"), Decision::RunCommand);
        assert_eq!(command(&r, "cat notes.txt"), Decision::RunCommand);
    }

    #[test]
    fn unmatchable_command_patterns_are_warned_about() {
        let dir = test_dir("rules-warn-commands");
        std::fs::create_dir_all(&dir).unwrap();
        let text = DEFAULT_RULES.replace(
            "no_prompt_commands = []",
            "no_prompt_commands = [\"git status\", \"ls *\", \"\", \"git log | head\"]",
        );
        std::fs::write(rules_path(&dir), &text).unwrap();
        let w = file_warnings(&dir);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(
            w[0].contains("\"ls *\"") && w[0].contains("\"git log | head\""),
            "{w:?}"
        );
        assert!(!w[0].contains("\"git status\""), "{w:?}");
        // Usable patterns: nothing to say.
        let ok = DEFAULT_RULES.replace(
            "no_prompt_commands = []",
            "no_prompt_commands = [\"git status\", \"bazel test\"]",
        );
        std::fs::write(rules_path(&dir), &ok).unwrap();
        assert!(file_warnings(&dir).is_empty());
        let r = load(&dir).unwrap();
        assert_eq!(
            r.no_prompt_commands,
            vec![
                CommandRule::from("git status"),
                CommandRule::from("bazel test")
            ]
        );
    }

    /// `prompts = "off"` runs every visible tool without asking; hidden,
    /// paused, vrelay's folders and the folder limits still refuse, and a
    /// search over vrelay's folders still asks. The default is on.
    #[test]
    fn prompts_off_turns_every_dialog_off_but_keeps_the_limits() {
        assert_eq!(defaults().prompts, Prompts::On);
        let old: Rules = toml::from_str(PREVIOUS_DEFAULTS[1]).unwrap();
        assert_eq!(old.prompts, Prompts::On);
        let off: Rules =
            toml::from_str(&DEFAULT_RULES.replace("prompts = \"on\"", "prompts = \"off\""))
                .unwrap();
        assert_eq!(off.prompts, Prompts::Off);
        for (t, a) in [
            ("start_process", json!({"command": "rm -rf ~/x; echo"})),
            ("write_file", json!({"path": "/tmp/x", "content": "y"})),
            ("interact_with_process", json!({"pid": 1, "input": "y"})),
            ("read_file", json!({"path": "https://x", "isUrl": true})),
            ("a_tool_from_the_future", json!({})),
        ] {
            assert_eq!(off.decide(t, &a), Decision::PromptsOff, "{t}");
        }
        // Hidden still wins over prompts = "off".
        let mut hidden = off.clone();
        hidden.hidden = vec!["track_ui_event".into()];
        assert!(matches!(
            hidden.decide("track_ui_event", &json!({})),
            Decision::Refuse(_)
        ));
        let mut paused = off.clone();
        paused.paused = true;
        assert!(matches!(
            paused.decide("start_process", &json!({"command": "ls"})),
            Decision::Refuse(_)
        ));
        assert!(toml::from_str::<Rules>(&DEFAULT_RULES.replace("\"on\"", "\"maybe\"")).is_err());

        let root = test_dir("rules-off-guard");
        let home = root.join("home");
        std::fs::create_dir_all(home.join(".local/share/vrelay")).unwrap();
        std::fs::create_dir_all(home.join("work")).unwrap();
        let cfg = Config::from_lookup(|k| (k == "HOME").then(|| home.display().to_string()));
        let mut off = off;
        off.set_guard(Guard::for_config(&cfg, &home.join("work")));
        assert!(matches!(
            off.decide("read_file", &json!({"path": "~/.local/share/vrelay/x"})),
            Decision::Refuse(_)
        ));
        assert!(matches!(
            off.decide("read_file", &json!({"path": "/etc/hosts"})),
            Decision::Refuse(OUTSIDE_ALLOWED)
        ));
        assert_eq!(
            off.decide("start_search", &json!({"path": "~", "pattern": "x"})),
            Decision::AskFirst
        );
    }

    /// What "Allow for session" groups, and when it is not offered.
    #[test]
    fn session_keys_group_by_program_or_tool() {
        let mut r = defaults();
        let cmd = |c: &str| json!({ "command": c });
        // Off by default: never offered.
        assert_eq!(r.session_key("start_process", &cmd("git status")), None);
        r.session_allow_minutes = 30;
        assert_eq!(
            r.session_key("start_process", &cmd("git status"))
                .as_deref(),
            Some("start_process git")
        );
        assert_eq!(
            r.session_key("start_process", &cmd("  git push origin x")),
            r.session_key("start_process", &cmd("git status"))
        );
        assert_eq!(
            r.session_key("write_file", &json!({"path": "/tmp/x"}))
                .as_deref(),
            Some("write_file")
        );
        for (t, a) in [
            ("start_process", cmd("git status; rm x")),
            ("start_process", cmd("")),
            (
                "start_process",
                json!({"command": "ls", "shell": "/bin/sh"}),
            ),
            ("interact_with_process", json!({"pid": 1, "input": "ls"})),
            ("start_search", json!({"path": "~", "pattern": "x"})),
            ("read_file", json!({"path": "https://x", "isUrl": true})),
        ] {
            assert_eq!(r.session_key(t, &a), None, "{t} {a}");
        }
        assert_eq!(
            session_label("start_process git"),
            "commands that start with git"
        );
        assert_eq!(session_label("write_file"), "every write_file call");
    }

    /// An "Allow for session" covers what its key groups until it ends, and
    /// a reload (new rules) forgets it.
    #[test]
    fn allow_for_session_lasts_its_minutes() {
        let mut r = defaults();
        r.session_allow_minutes = 10;
        let git = json!({"command": "git status"});
        assert_eq!(r.decide_at("start_process", &git, 100), Decision::AskFirst);
        r.allow_for_session("start_process", &git, 100);
        let log = json!({"command": "git log -3"});
        assert_eq!(r.decide_at("start_process", &log, 101), Decision::Session);
        assert_eq!(r.decide_at("start_process", &log, 699), Decision::Session);
        assert_eq!(r.decide_at("start_process", &log, 700), Decision::AskFirst);
        let rm = json!({"command": "rm x"});
        assert_eq!(r.decide_at("start_process", &rm, 101), Decision::AskFirst);
        let quoted = json!({"command": "git log \"x\""});
        assert_eq!(
            r.decide_at("start_process", &quoted, 101),
            Decision::AskFirst
        );
        assert_eq!(
            r.decide_at("write_file", &json!({"path": "/tmp/x"}), 101),
            Decision::AskFirst
        );
        // A hidden tool or a pause still refuses.
        let mut paused = r.clone();
        paused.paused = true;
        assert!(matches!(
            paused.decide_at("start_process", &log, 101),
            Decision::Refuse(_)
        ));
        // Turning the minutes to 0 stops it; new rules start with nothing.
        let mut zero = r.clone();
        zero.session_allow_minutes = 0;
        assert_eq!(
            zero.decide_at("start_process", &log, 101),
            Decision::AskFirst
        );
        assert_eq!(
            defaults().decide_at("start_process", &log, 101),
            Decision::AskFirst
        );
        // Each reason has its own label in the call log.
        assert_eq!(Decision::Session.approval(), "allowed_for_session");
        assert_eq!(Decision::PromptsOff.approval(), "prompts_off");
        assert_eq!(Decision::RunCommand.approval(), "no_prompt_commands");
        assert_eq!(Decision::Run.approval(), "no_prompt");
    }
}
