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

//! //tools/license:verify in Rust: the CONTENT license gate (issue #457).
//!
//! Two checks:
//!   1. every first-party app ships an MIT LICENSE naming VitruvianSoftware;
//!   2. every tracked file of the types in [`PATHSPECS`] (those addlicense
//!      writes headers into and this repo uses) that carries a license
//!      header carries a COMPLETE one naming VitruvianSoftware: either the
//!      full MIT text, every sentence present and in order ([`MIT_TEXT`]),
//!      or the short SPDX form (`Copyright (c) <year> VitruvianSoftware` +
//!      `SPDX-License-Identifier: MIT`, the tag just before or after the
//!      holder line), and no other licence named in the same comment block.
//!      A header cut short fails and names the first missing words.
//!      Header-less files are addlicense's business, so they are skipped.
//!
//! Headers are read from the file directly, so the SIGPIPE false verdict
//! the old verify.sh's herestrings guarded against cannot arise here at all.

use std::io::Write;
use std::process::{Command, Stdio};

/// The apps that must each ship an MIT LICENSE.
pub const APPS: &[&str] = &[
    "apps/suites/vitruvian-tabs",
    "apps/web/oauth-user-inspector",
    "apps/cli/vitruvian-devx",
    "apps/cli/vitruvian-homelab",
    "apps/mcp/vitruvian-slack-mcp",
    "apps/desktop/vitruvian-code",
    "apps/desktop/vitruvian-speaker",
];

/// The `git ls-files` pathspecs whose headers are content-checked: the file
/// types addlicense writes headers into AND that first-party code in this repo
/// uses today. Each one's addlicense comment style (`//`, `#`, `/* */`,
/// `/** */`, `<!-- -->`, `--`) is one [`strip_comment`] reads, and the test
/// `every_pathspec_reads_its_addlicense_comment_style` holds that true.
///
/// To add a type, add its pathspec here and its addlicense comment style to
/// that test; if the style is new, teach [`strip_comment`] to strip it first.
/// Types addlicense also covers but this repo has no first-party file of
/// (e.g. `.java`, `.hs`, `.erl`, `.ml`, `.ps1`) are left out on purpose, so
/// the gate never meets a comment style it cannot read. BUILD and BUILD.bazel
/// are left out because tools/license/ignore-globs.txt keeps addlicense out of
/// them (gazelle owns them).
pub const PATHSPECS: &[&str] = &[
    // `//`
    "*.go",
    "*.rs",
    "*.swift",
    "*.cpp",
    // `/* */`
    "*.c",
    "*.h",
    "*.kt",
    // `/** */`
    "*.js",
    "*.mjs",
    "*.cjs",
    "*.ts",
    "*.tsx",
    "*.css",
    // `<!-- -->`
    "*.html",
    "*.xml",
    "*.vue",
    // `#`
    "*.py",
    "*.sh",
    "*.yaml",
    "*.yml",
    "*.toml",
    "*.bzl",
    "*.bazel",
    ":(glob)**/Dockerfile",
    ":(glob)**/Gemfile",
    // `--`
    "*.sql",
    // gazelle owns these; addlicense's ignore list skips them
    ":(exclude,glob)**/BUILD.bazel",
];

/// The MIT grant, conditions and warranty disclaimer that follow the
/// `Copyright (c) <year> VitruvianSoftware` line, as the LICENSE files and
/// addlicense's `-l mit` template carry them.
pub const MIT_TEXT: &str =
    "Permission is hereby granted, free of charge, to any person obtaining a copy \
of this software and associated documentation files (the \"Software\"), to deal \
in the Software without restriction, including without limitation the rights \
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell \
copies of the Software, and to permit persons to whom the Software is \
furnished to do so, subject to the following conditions: \
The above copyright notice and this permission notice shall be included in \
all copies or substantial portions of the Software. \
THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR \
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, \
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE \
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER \
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, \
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE \
SOFTWARE.";

/// How many leading lines are searched for a header (as verify.sh's `head -n 30`).
const HEADER_LINES: usize = 30;

/// How far a full MIT text that STARTS within [`HEADER_LINES`] may run on.
const TEXT_LINES: usize = 60;

/// Trees exempt from the header check, as verify.sh's `grep -vE ^...` filters.
const EXEMPT_PREFIXES: &[&str] = &[
    "pulumi/library/",
    "pulumi/examples/",
    "packages/pulumi/library/",
    "packages/pulumi/examples/",
    // an imported GPL-3.0-or-later fork, kept with its upstream headers
    "apps/desktop/vitruvian-atrium/",
    // carries code from that fork, so GPL-3.0-or-later too
    "apps/extensions/atrium/vitruvian-github/",
    // Vitruvian Code's unmodified vendored Mermaid (another holder's MIT)
    "apps/desktop/vitruvian-code/macos/Sources/VitruvianCodeUI/Resources/",
    // Vitruvian Code's generated Claude helper bundle (carries third-party code)
    "apps/desktop/vitruvian-code/macos/claude-helper/bundle/",
    // AGPL-3.0-or-later, with SPDX AGPL headers
    "apps/desktop/vitruvian-courier/",
    // Vendored MIT upstream DashHub core (Copyright 2026 Alexis Thierry-Bellefond)
    "apps/extensions/atrium/vitruvian-hub/upstream/",
    // Vendored MIT upstream Freefall Swift client and protocol
    "apps/extensions/atrium/vitruvian-pilot/upstream/",
    // Vendored MIT upstream Handy assets and transcribe.cpp headers
    "apps/extensions/atrium/vitruvian-scribe/upstream/",
    "apps/extensions/atrium/vitruvian-scribe/third_party/",
    // AGPL-3.0-or-later upstream-tracked tree, kept with its upstream headers
    "apps/embedded/tinkerglass/",
    // Vitruvian Userkit's verbatim upstreams, kept with their authors' headers:
    // Stylus (GPL-3.0) and Violentmonkey (MIT)
    "apps/extensions/chrome/vitruvian-userkit/upstream-stylus/",
    "apps/extensions/chrome/vitruvian-userkit/upstream-violentmonkey/",
];

/// Whether verify.sh's filters drop this `git ls-files` line.
pub fn is_exempt(path: &str) -> bool {
    // (^|/)(node_modules|dist|dist-server|bazel-[^/]*)/
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() > 1
        && parts[..parts.len() - 1].iter().any(|c| {
            matches!(*c, "node_modules" | "dist" | "dist-server") || c.starts_with("bazel-")
        })
    {
        return true;
    }
    path.ends_with(".d.ts")
        || path.contains("/internal/scaffold/templates/")
        || EXEMPT_PREFIXES.iter().any(|p| path.starts_with(p))
}

/// `grep -qE "Copyright \(c\) [0-9]{4} VitruvianSoftware"`.
pub fn has_holder(text: &[u8]) -> bool {
    const LEAD: &[u8] = b"Copyright (c) ";
    const TAIL: &[u8] = b" VitruvianSoftware";
    let mut i = 0;
    while let Some(off) = find(&text[i..], LEAD) {
        let at = i + off + LEAD.len();
        if text.len() >= at + 4 + TAIL.len()
            && text[at..at + 4].iter().all(u8::is_ascii_digit)
            && &text[at + 4..at + 4 + TAIL.len()] == TAIL
        {
            return true;
        }
        i = i + off + 1;
    }
    false
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// `grep -qiE "copyright|licensed under|SPDX-License-Identifier"`.
pub fn has_any_header(text: &[u8]) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        &b"copyright"[..],
        b"licensed under",
        b"spdx-license-identifier",
    ]
    .iter()
    .any(|n| find(&lower, n).is_some())
}

/// `grep -q "Permission is hereby granted, free of charge"`.
pub fn has_mit_grant(text: &[u8]) -> bool {
    find(text, b"Permission is hereby granted, free of charge").is_some()
}

/// Comment markers stripped from both ends of a header line, longest first
/// (so Rust's `//!` and `///` doc comments go before `//`).
const LEADING_MARKERS: &[&str] = &[
    "<!--", "-->", "/*", "*/", "//!", "///", "//", "--", "#", "*", ";",
];
const TRAILING_MARKERS: &[&str] = &["-->", "*/"];

/// One header line without its comment markers and surrounding whitespace,
/// so `// x`, `//! x`, `/// x`, `# x`, ` * x`, `-- x`, `;; x` and
/// `<!-- x -->` all read `x`.
pub fn strip_comment(line: &str) -> &str {
    let mut s = line.trim();
    loop {
        let before = s.len();
        for m in LEADING_MARKERS {
            if let Some(rest) = s.strip_prefix(m) {
                s = rest.trim_start();
            }
        }
        for m in TRAILING_MARKERS {
            if let Some(rest) = s.strip_suffix(m) {
                s = rest.trim_end();
            }
        }
        if s.len() == before {
            return s;
        }
    }
}

/// [`MIT_TEXT`]'s words, split once per run.
fn mit_words() -> &'static [&'static str] {
    static WORDS: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    WORDS.get_or_init(|| MIT_TEXT.split_whitespace().collect())
}

/// Whether a stripped header line is exactly the SPDX tag for MIT (after
/// whatever precedes it on the line, e.g. `Copyright ... / `).
fn is_spdx_mit(line: &str) -> bool {
    const TAG: &str = "SPDX-License-Identifier:";
    match line.find(TAG) {
        Some(at) => line[at + TAG.len()..].trim() == "MIT",
        None => false,
    }
}

/// Phrases, lower-cased, that name a licence other than MIT.
const OTHER_LICENSES: &[&str] = &[
    "licensed under",
    "apache license",
    "general public license",
    "mozilla public license",
];

/// The first mention of a licence other than MIT in `lines`: a non-MIT
/// SPDX tag, or one of [`OTHER_LICENSES`].
fn other_license<'a>(lines: impl IntoIterator<Item = &'a str>) -> Option<String> {
    for raw in lines {
        let l = strip_comment(raw);
        let lower = l.to_ascii_lowercase();
        if lower.contains("spdx-license-identifier") && !is_spdx_mit(l) {
            return Some(l.to_string());
        }
        if let Some(p) = OTHER_LICENSES.iter().find(|p| lower.contains(*p)) {
            return Some(p.to_string());
        }
    }
    None
}

/// The comment block holding the header: the lines of `text` from `start`
/// on while they are comment lines (or inside a `/* */` or `<!-- -->`
/// block), up to the first blank or code line.
fn header_block(text: &str, start: usize) -> Vec<&str> {
    const LINE_MARKERS: &[&str] = &["//", "#", "--", ";", "*", "/*", "<!--"];
    let mut in_block = false;
    let mut block = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let t = raw.trim();
        let member = in_block || LINE_MARKERS.iter().any(|m| t.starts_with(m));
        if i >= start {
            if !member {
                break;
            }
            block.push(t);
        }
        for (open, close) in [("/*", "*/"), ("<!--", "-->")] {
            match (t.rfind(open), t.rfind(close)) {
                (Some(o), Some(c)) => in_block = c < o,
                (Some(_), None) => in_block = true,
                (None, Some(_)) => in_block = false,
                (None, None) => {}
            }
        }
    }
    block
}

/// Checks the license header at the top of a file. `head` is its first
/// [`HEADER_LINES`] lines; `text` is its first [`TEXT_LINES`] lines, so a full
/// MIT text that starts near the end of `head` is still read whole.
///
/// The header starts at the first line of `head` naming the holder,
/// `Copyright (c) <year> VitruvianSoftware`. What follows it (blank comment
/// lines aside) must be one of:
///
///   * the full MIT text ([`MIT_TEXT`]), every word present and in order.
///     Comment markers ([`strip_comment`]) and line wrapping do not matter;
///     missing or changed words do;
///   * the short SPDX form: `SPDX-License-Identifier: MIT`, on the line just
///     before or after the holder, or after the holder on the same line. An
///     MIT text right after the holder (or the tag) must be complete too.
///
/// And the comment block holding it ([`header_block`]) must not name another
/// licence as well ([`other_license`]).
///
/// Only the lines right after the holder count, so MIT text that appears
/// further down (a string the code writes into other files, say) is not
/// mistaken for the header. Returns the failure message on anything else.
/// Call it only on a file whose head carries a header ([`has_any_header`]).
pub fn check_header(head: &[u8], text: &[u8]) -> Result<(), String> {
    const HOLDER: &str = "license header holder is not 'VitruvianSoftware'";
    const NON_MIT: &str = "has a non-MIT license header";
    let want = mit_words();
    let grant = &want[..4]; // "Permission is hereby granted,"
    let starts_grant = |ws: &[&str]| ws.len() >= grant.len() && &ws[..grant.len()] == grant;

    // `head` is the first HEADER_LINES lines of `text`, so the holder is
    // looked for there; the lines are read lazily and only as far as needed.
    let text = String::from_utf8_lossy(text);
    let mut lines = text.lines().map(strip_comment).enumerate();
    // `before` is the last non-blank line ahead of the holder: the SPDX tag
    // may sit there (the REUSE order) instead of after it.
    let mut before: Option<(usize, &str)> = None;
    let mut holder = None;
    for (i, l) in lines.by_ref().take(HEADER_LINES) {
        if has_holder(l.as_bytes()) {
            holder = Some((i, l));
            break;
        }
        if !l.is_empty() {
            before = Some((i, l));
        }
    }
    let (at, holder) = match holder {
        Some(h) => h,
        None => {
            // Not our holder: say so when the header is otherwise MIT, and
            // that it is not MIT at all when it carries no MIT text or tag.
            // The grant is looked for in the normalised text, so a line
            // break inside it does not matter.
            let head = String::from_utf8_lossy(head);
            let stripped: Vec<&str> = head.lines().map(strip_comment).collect();
            let words: Vec<&str> = stripped.iter().flat_map(|l| l.split_whitespace()).collect();
            let mit = has_mit_grant(words.join(" ").as_bytes())
                || stripped.iter().any(|l| is_spdx_mit(l));
            return Err(if mit { HOLDER } else { NON_MIT }.to_string());
        }
    };
    // The header is right; it must not name another licence too.
    let alone = |start: usize| match other_license(header_block(&text, start)) {
        None => Ok(()),
        Some(other) => Err(format!(
            "license header names another licence as well as MIT: '{other}'"
        )),
    };
    if is_spdx_mit(holder) {
        return alone(at);
    }
    let start = match before {
        Some((i, l)) if is_spdx_mit(l) => i,
        _ => at,
    };
    let mut lines = lines
        .map(|(_, l)| l)
        .skip_while(|l| l.is_empty())
        .peekable();
    let mut spdx = start < at;
    if lines.peek().is_some_and(|l| is_spdx_mit(l)) {
        spdx = true;
        lines.next();
    }
    let rest = lines
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    // Fast path: the usual single-spaced text, compared as one string.
    if let Some(after) = rest.strip_prefix(MIT_TEXT) {
        if after.is_empty() || after.starts_with(' ') {
            return alone(start);
        }
    }
    let rest: Vec<&str> = rest.split_whitespace().take(want.len()).collect();
    if starts_grant(&rest) {
        if let Some(i) = (0..want.len()).find(|&i| rest.get(i) != Some(&want[i])) {
            let missing = want[i..want.len().min(i + 6)].join(" ");
            let missing = missing.trim_end_matches([',', ';', ':']);
            return Err(format!("license header is incomplete: missing '{missing}'"));
        }
        return alone(start);
    }
    if spdx {
        return alone(start);
    }
    // Another licence named: not MIT. Otherwise the MIT header is just
    // incomplete, or its tag is not next to the holder.
    if other_license(String::from_utf8_lossy(head).lines()).is_some() {
        return Err(NON_MIT.to_string());
    }
    Err(format!(
        "license header is incomplete: missing '{}' (the MIT text) or 'SPDX-License-Identifier: MIT'",
        want[..7].join(" ").trim_end_matches(',')
    ))
}

/// `head -n` as bash's `$(...)` keeps it: NUL bytes dropped.
fn head_lines(data: &[u8], n: usize) -> Vec<u8> {
    strip_nul(&data[..head_end(data, n)])
}

/// The offset just past the `n`th newline of `data`, or its length.
fn head_end(data: &[u8], n: usize) -> usize {
    let mut end = 0;
    for _ in 0..n {
        match data[end..].iter().position(|&b| b == b'\n') {
            Some(i) => end += i + 1,
            None => return data.len(),
        }
    }
    end
}

/// The start of the file at `path`: its first [`TEXT_LINES`] lines (or all of
/// it, if shorter), read in growing chunks so a big file is not read whole.
fn read_head(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut buf = Vec::new();
    let mut chunk: u64 = 8192;
    loop {
        let n = (&mut file).take(chunk).read_to_end(&mut buf)?;
        if (n as u64) < chunk || head_end(&buf, TEXT_LINES) < buf.len() {
            return Ok(buf);
        }
        chunk *= 2;
    }
}

fn strip_nul(data: &[u8]) -> Vec<u8> {
    if data.contains(&0) {
        data.iter().copied().filter(|&b| b != 0).collect()
    } else {
        data.to_vec()
    }
}

fn head_error(path: &str, e: &std::io::Error) -> String {
    let why = match e.raw_os_error() {
        Some(2) => "No such file or directory".to_string(),
        Some(13) => "Permission denied".to_string(),
        Some(21) => "Is a directory".to_string(),
        _ => e.to_string(),
    };
    if cfg!(target_os = "macos") {
        format!("head: {path}: {why}\n")
    } else {
        format!("head: cannot open '{path}' for reading: {why}\n")
    }
}

/// Runs the gate in the current directory; returns the exit code.
pub fn verify() -> i32 {
    let mut out = std::io::stdout().lock();
    let mut err = std::io::stderr().lock();
    verify_in(std::path::Path::new("."), &mut out, &mut err)
}

/// Runs the gate in `root`; returns the exit code.
pub fn verify_in(root: &std::path::Path, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let mut fail = false;
    let mut note = |msg: String, err: &mut dyn Write| {
        let _ = writeln!(err, "license-verify: FAIL — {msg}");
        fail = true;
    };

    // 1. Every first-party app has an MIT LICENSE + VitruvianSoftware holder.
    for app in APPS {
        let lf = format!("{app}/LICENSE");
        let lf_path = root.join(&lf);
        if !std::fs::metadata(&lf_path)
            .map(|m| m.is_file())
            .unwrap_or(false)
        {
            note(format!("{lf} is missing"), err);
            continue;
        }
        let data = std::fs::read(&lf_path).unwrap_or_default();
        let first: Vec<u8> = head_lines(&data, 1)
            .into_iter()
            .filter(|&b| b != b'\r' && b != b'\n')
            .collect();
        if first != b"MIT License" {
            note(
                format!("{lf} is not an MIT License (first line is not 'MIT License')"),
                err,
            );
        }
        if !has_holder(&data) {
            note(
                format!("{lf} does not carry 'Copyright (c) <year> VitruvianSoftware'"),
                err,
            );
        }
    }

    // 2. Any source header present must be MIT + VitruvianSoftware.
    let listed = Command::new("git")
        .current_dir(root)
        .arg("ls-files")
        .args(PATHSPECS)
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map(|o| o.stdout)
        .unwrap_or_default();
    for f in String::from_utf8_lossy(&listed).lines() {
        if is_exempt(f) {
            continue;
        }
        let data = match read_head(&root.join(f)) {
            Ok(d) => d,
            Err(e) => {
                // verify.sh runs `head` under `set -e`: an unreadable file
                // stops the gate there.
                let _ = err.write_all(head_error(f, &e).as_bytes());
                return 1;
            }
        };
        // The first HEADER_LINES lines hold a header's start; the next
        // TEXT_LINES - HEADER_LINES are read only when there is one.
        let end = head_end(&data, HEADER_LINES);
        let hdr = strip_nul(&data[..end]);
        if !has_any_header(&hdr) {
            continue;
        }
        let more = head_end(&data[end..], TEXT_LINES - HEADER_LINES);
        let mut text = hdr.clone();
        text.extend(strip_nul(&data[end..end + more]));
        if let Err(why) = check_header(&hdr, &text) {
            note(format!("{f}: {why}"), err);
        }
    }

    if fail {
        let _ = writeln!(
            err,
            "license-verify: FAILED — first-party LICENSE files and source headers must be MIT + 'VitruvianSoftware'."
        );
        return 1;
    }
    let _ = writeln!(
        out,
        "license-verify: OK — all first-party LICENSE files + source headers are MIT + VitruvianSoftware."
    );
    0
}

/// Moves to the workspace, as verify.sh's opening `cd` does.
pub fn enter_workspace() -> Result<(), i32> {
    let dir = match std::env::var("BUILD_WORKSPACE_DIRECTORY") {
        Ok(d) if !d.is_empty() => d,
        _ => {
            let out = Command::new("git")
                .args(["rev-parse", "--show-toplevel"])
                .stdin(Stdio::null())
                .stderr(Stdio::inherit())
                .output()
                .map(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .trim_end_matches('\n')
                        .to_string()
                })
                .unwrap_or_default();
            if out.is_empty() {
                return Ok(());
            }
            out
        }
    };
    std::env::set_current_dir(&dir).map_err(|e| {
        eprintln!("license-verify: cd: {dir}: {e}");
        1
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holder() {
        assert!(has_holder(b"// Copyright (c) 2026 VitruvianSoftware\n"));
        assert!(has_holder(
            b"Copyright (c) Copyright (c) 1999 VitruvianSoftware"
        ));
        assert!(!has_holder(b"Copyright (c) 202 VitruvianSoftware"));
        assert!(!has_holder(b"Copyright (c) 20266 VitruvianSoftware"));
        assert!(!has_holder(b"Copyright (C) 2026 VitruvianSoftware"));
        assert!(!has_holder(b"Copyright (c) 2026 Somebody"));
    }

    #[test]
    fn headers() {
        assert!(has_any_header(b"// COPYRIGHT 2026"));
        assert!(has_any_header(b"// spdx-license-identifier: MIT"));
        assert!(!has_any_header(b"package main\n"));
        assert!(has_mit_grant(
            b"// Permission is hereby granted, free of charge, to"
        ));
    }

    #[test]
    fn exemptions() {
        for p in [
            "a/node_modules/x.js",
            "dist/x.js",
            "a/bazel-out/x.go",
            "x.d.ts",
            "a/internal/scaffold/templates/t.go",
            "pulumi/library/x.go",
            "packages/pulumi/examples/y.ts",
            "apps/desktop/vitruvian-atrium/S/main.swift",
            "apps/desktop/vitruvian-code/macos/claude-helper/bundle/claude-helper.mjs",
            "apps/desktop/vitruvian-code/macos/Sources/VitruvianCodeUI/Resources/mermaid.min.js",
            "apps/desktop/vitruvian-courier/a.swift",
            "apps/embedded/tinkerglass/host/main.js",
            "bazel-/x.go",
        ] {
            assert!(is_exempt(p), "{p}");
        }
        for p in [
            "a.go",
            "dist.go",
            "a/dist",
            "apps/desktop/vitruvian-x/a.swift",
            "x/pulumi/library/a.go",
            "a/distx/b.go",
        ] {
            assert!(!is_exempt(p), "{p}");
        }
    }

    #[test]
    fn head() {
        assert_eq!(head_lines(b"a\nb\nc", 2), b"a\nb\n");
        assert_eq!(head_lines(b"a\0b", 1), b"ab");
    }

    /// The MIT text as addlicense wraps it, one line each ("" = blank line).
    const MIT_LINES: &[&str] = &[
        "Permission is hereby granted, free of charge, to any person obtaining a copy",
        "of this software and associated documentation files (the \"Software\"), to deal",
        "in the Software without restriction, including without limitation the rights",
        "to use, copy, modify, merge, publish, distribute, sublicense, and/or sell",
        "copies of the Software, and to permit persons to whom the Software is",
        "furnished to do so, subject to the following conditions:",
        "",
        "The above copyright notice and this permission notice shall be included in",
        "all copies or substantial portions of the Software.",
        "",
        "THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR",
        "IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,",
        "FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE",
        "AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER",
        "LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,",
        "OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE",
        "SOFTWARE.",
    ];

    /// A full `//` MIT header after its holder line, as the fixtures use it.
    const MIT_BODY: &str = "//\n// Permission is hereby granted, free of charge, to any person obtaining a copy\n// of this software and associated documentation files (the \"Software\"), to deal\n// in the Software without restriction, including without limitation the rights\n// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell\n// copies of the Software, and to permit persons to whom the Software is\n// furnished to do so, subject to the following conditions:\n//\n// The above copyright notice and this permission notice shall be included in\n// all copies or substantial portions of the Software.\n//\n// THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR\n// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,\n// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE\n// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER\n// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,\n// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE\n// SOFTWARE.";

    /// A comment style: the opening line, each line's prefix, the closing line
    /// ("" = none).
    type Style = (&'static str, &'static str, &'static str);
    const SLASHES: Style = ("", "// ", "");
    const HASHES: Style = ("", "# ", "");
    const BLOCK: Style = ("/**", " * ", " */");
    const C_BLOCK: Style = ("/*", "   ", "*/");
    const MARKUP: Style = ("<!--", "  ", "-->");
    const DASHES: Style = ("", "-- ", "");

    /// A `Copyright (c) 2026 VitruvianSoftware` MIT header in `style`, with
    /// the MIT lines that start with any of `drop` left out.
    fn header(style: Style, drop: &[&str]) -> String {
        let (open, prefix, close) = style;
        let mut lines = vec!["Copyright (c) 2026 VitruvianSoftware", ""];
        lines.extend(
            MIT_LINES
                .iter()
                .filter(|l| !drop.iter().any(|d| l.starts_with(d))),
        );
        let mut s = String::new();
        if !open.is_empty() {
            s.push_str(open);
            s.push('\n');
        }
        for l in lines {
            if l.is_empty() {
                s.push_str(prefix.trim_end());
            } else {
                s.push_str(prefix);
                s.push_str(l);
            }
            s.push('\n');
        }
        if !close.is_empty() {
            s.push_str(close);
            s.push('\n');
        }
        s
    }

    /// Runs the gate over one file and returns its exit code and output.
    fn run_one(name: &str, content: &str) -> (i32, String) {
        run_repo_case(|root| {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        })
    }

    fn run_repo_case(setup: impl FnOnce(&std::path::Path)) -> (i32, String) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp =
            std::env::temp_dir().join(format!("license-verify-test-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        assert!(Command::new("git")
            .args(["init", "-q", "."])
            .current_dir(&tmp)
            .status()
            .unwrap()
            .success());
        for app in APPS {
            let dir = tmp.join(app);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("LICENSE"),
                "MIT License\n\nCopyright (c) 2026 VitruvianSoftware\n",
            )
            .unwrap();
        }
        setup(&tmp);
        assert!(Command::new("git")
            .args(["add", "-A"])
            .current_dir(&tmp)
            .status()
            .unwrap()
            .success());
        let mut out = Vec::new();
        let mut err = Vec::new();
        let rc = verify_in(&tmp, &mut out, &mut err);
        let _ = std::fs::remove_dir_all(&tmp);
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&out),
            String::from_utf8_lossy(&err)
        );
        (rc, combined)
    }

    fn write_big_header(path: &std::path::Path, holder: &str) {
        let pad = "x".repeat(8192);
        let mut s = format!("// Copyright (c) 2026 {holder}\n{MIT_BODY}\n");
        for _ in 0..25 {
            s.push_str("// ");
            s.push_str(&pad);
            s.push('\n');
        }
        s.push_str("\npackage main\n");
        std::fs::write(path, s).unwrap();
    }

    #[test]
    fn repo_cases() {
        let (rc, _) = run_repo_case(|root| {
            std::fs::write(
                root.join("a.go"),
                format!("// Copyright (c) 2026 VitruvianSoftware\n{MIT_BODY}\n\npackage main\n"),
            )
            .unwrap();
        });
        assert_eq!(rc, 0, "valid-header");

        let (rc, _) = run_repo_case(|root| {
            write_big_header(&root.join("big.go"), "VitruvianSoftware");
        });
        assert_eq!(rc, 0, "big-valid-header");

        let (rc, _) = run_repo_case(|root| {
            std::fs::write(root.join("plain.go"), "package main\n\nfunc main() {}\n").unwrap();
        });
        assert_eq!(rc, 0, "no-header-skipped");

        let (rc, out) = run_repo_case(|root| {
            std::fs::write(
                root.join("bad.go"),
                format!("// Copyright (c) 2026 Somebody Else\n{MIT_BODY}\n\npackage main\n"),
            )
            .unwrap();
        });
        assert_ne!(rc, 0, "wrong-holder");
        assert!(out.contains("license header holder is not 'VitruvianSoftware'"));

        let (rc, out) = run_repo_case(|root| {
            write_big_header(&root.join("bigbad.go"), "Somebody Else");
        });
        assert_ne!(rc, 0, "big-header-wrong-holder");
        assert!(out.contains("license header holder is not 'VitruvianSoftware'"));

        let (rc, out) = run_repo_case(|root| {
            std::fs::write(
                root.join("apache.go"),
                "// Copyright 2026 VitruvianSoftware\n//\n// Licensed under the Apache License, Version 2.0\n\npackage main\n",
            )
            .unwrap();
        });
        assert_ne!(rc, 0, "non-mit-header");
        assert!(out.contains("has a non-MIT license header"));

        let (rc, _) = run_repo_case(|root| {
            let dir = root.join("apps/desktop/vitruvian-atrium/Sources");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("main.swift"),
                "// SPDX-License-Identifier: GPL-3.0-or-later\n// Copyright (C) 2026 Vorssaint\n\nimport AppKit\n",
            )
            .unwrap();
        });
        assert_eq!(rc, 0, "gpl-fork-exempt");

        let (rc, out) = run_repo_case(|root| {
            let dir = root.join("apps/desktop/other");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("main.swift"),
                "// SPDX-License-Identifier: GPL-3.0-or-later\n// Copyright (C) 2026 Vorssaint\n\nimport AppKit\n",
            )
            .unwrap();
        });
        assert_ne!(rc, 0, "gpl-header-elsewhere");
        assert!(out.contains("has a non-MIT license header"));

        let (rc, out) = run_repo_case(|root| {
            std::fs::write(
                root.join("a.go"),
                format!("// Copyright (c) 2026 VitruvianSoftware\n{MIT_BODY}\n\npackage main\n"),
            )
            .unwrap();
            std::fs::remove_file(root.join("apps/suites/vitruvian-tabs/LICENSE")).unwrap();
        });
        assert_ne!(rc, 0, "missing-LICENSE");
        assert!(out.contains("apps/suites/vitruvian-tabs/LICENSE is missing"));
    }

    // ---- A header that is present must be complete (cut-short headers). ----
    //
    // Every test below goes through verify_in only, so it also runs against
    // the gate as it was before this check, where each one fails.

    #[test]
    fn full_header_passes_and_cut_short_fails_in_each_comment_style() {
        for (name, style, body) in [
            ("a.rs", SLASHES, "fn main() {}\n"),
            ("a.py", HASHES, "print()\n"),
            ("a.ts", BLOCK, "export {};\n"),
            ("a.c", C_BLOCK, "int x;\n"),
            ("a.html", MARKUP, "<p></p>\n"),
            ("a.sql", DASHES, "SELECT 1;\n"),
        ] {
            let (rc, out) = run_one(name, &format!("{}\n{body}", header(style, &[])));
            assert_eq!(rc, 0, "{name}: full header must pass: {out}");
            let (rc, out) = run_one(name, &format!("{}\n{body}", header(style, &["SOFTWARE."])));
            assert_ne!(rc, 0, "{name}: header without its last line must fail");
            assert!(
                out.contains(&format!(
                    "{name}: license header is incomplete: missing 'SOFTWARE.'"
                )),
                "{name}: {out}"
            );
        }
    }

    #[test]
    fn spdx_short_form_passes() {
        for (name, content) in [
            (
                "a.go",
                "// Copyright (c) 2026 VitruvianSoftware\n// SPDX-License-Identifier: MIT\n\npackage main\n",
            ),
            (
                "a.sh",
                "#!/usr/bin/env bash\n# Copyright (c) 2026 VitruvianSoftware\n# SPDX-License-Identifier: MIT\n#\n# Does a thing.\n",
            ),
            (
                "a.html",
                "<!-- Copyright (c) 2026 VitruvianSoftware / SPDX-License-Identifier: MIT -->\n<p></p>\n",
            ),
        ] {
            let (rc, out) = run_one(name, content);
            assert_eq!(rc, 0, "{name}: {out}");
        }
        // Another holder, or a licence that is not plain MIT, still fails.
        let (rc, out) = run_one(
            "b.go",
            "// Copyright (c) 2026 Somebody Else\n// SPDX-License-Identifier: MIT\n\npackage main\n",
        );
        assert_ne!(rc, 0);
        assert!(
            out.contains("b.go: license header holder is not 'VitruvianSoftware'"),
            "{out}"
        );
        let (rc, out) = run_one(
            "c.go",
            "// Copyright (c) 2026 VitruvianSoftware\n// SPDX-License-Identifier: MIT-0\n\npackage main\n",
        );
        assert_ne!(rc, 0);
        assert!(out.contains("c.go: has a non-MIT license header"), "{out}");
    }

    #[test]
    fn header_missing_a_middle_sentence_fails() {
        let body = "\npackage main\n";
        let (rc, out) = run_one(
            "a.go",
            &format!("{}{body}", header(SLASHES, &["The above", "all copies"])),
        );
        assert_ne!(rc, 0);
        assert!(
            out.contains(
                "a.go: license header is incomplete: missing 'The above copyright notice and this'"
            ),
            "{out}"
        );
        // A line missing from inside the first sentence, as in the cut-short
        // vrelay headers that prompted this check.
        let (rc, out) = run_one(
            "b.go",
            &format!("{}{body}", header(SLASHES, &["to use, copy"])),
        );
        assert_ne!(rc, 0);
        assert!(
            out.contains("b.go: license header is incomplete: missing 'to use, copy, modify, merge, publish'"),
            "{out}"
        );
    }

    #[test]
    fn header_missing_the_warranty_paragraph_fails() {
        let warranty = [
            "THE SOFTWARE",
            "IMPLIED",
            "FITNESS",
            "AUTHORS",
            "LIABILITY",
            "OUT OF",
            "SOFTWARE.",
        ];
        let (rc, out) = run_one(
            "a.go",
            &format!("{}\npackage main\n", header(SLASHES, &warranty)),
        );
        assert_ne!(rc, 0);
        assert!(
            out.contains(
                "a.go: license header is incomplete: missing 'THE SOFTWARE IS PROVIDED \"AS IS\"'"
            ),
            "{out}"
        );
    }

    #[test]
    fn header_with_a_changed_word_fails() {
        let full = header(SLASHES, &[]);
        let changed = full.replace("MERCHANTABILITY", "MERCHANTIBILITY");
        assert_ne!(full, changed);
        let (rc, out) = run_one("a.go", &format!("{changed}\npackage main\n"));
        assert_ne!(rc, 0);
        assert!(
            out.contains("a.go: license header is incomplete: missing 'MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE'"),
            "{out}"
        );
    }

    #[test]
    fn holder_line_alone_fails() {
        let (rc, out) = run_one(
            "a.go",
            "// Copyright (c) 2026 VitruvianSoftware\n\npackage main\n",
        );
        assert_ne!(rc, 0);
        assert!(
            out.contains("a.go: license header is incomplete: missing 'Permission is hereby granted, free of charge' (the MIT text) or 'SPDX-License-Identifier: MIT'"),
            "{out}"
        );
    }

    #[test]
    fn rust_files_are_in_scope() {
        assert!(PATHSPECS.contains(&"*.rs"));
        let (rc, out) = run_one(
            "src/lib.rs",
            &format!("{}\npub fn f() {{}}\n", header(SLASHES, &["SOFTWARE."])),
        );
        assert_ne!(rc, 0, "a cut-short .rs header must fail: {out}");
        assert!(
            out.contains("src/lib.rs: license header is incomplete"),
            "{out}"
        );
    }

    #[test]
    fn header_less_files_of_every_new_type_are_still_skipped() {
        let files = [
            ("a.rs", "fn main() {}\n"),
            ("a.py", "print()\n"),
            ("a.kt", "fun main() {}\n"),
            ("a.yaml", "a: 1\n"),
            ("a.xml", "<a/>\n"),
            ("a.sh", "echo hi\n"),
        ];
        for (name, _) in files {
            let pat = format!("*{}", &name[1..]);
            assert!(
                PATHSPECS.contains(&pat.as_str()),
                "{pat} is not content-checked"
            );
        }
        let (rc, out) = run_repo_case(|root| {
            for (name, body) in files {
                std::fs::write(root.join(name), body).unwrap();
            }
        });
        assert_eq!(rc, 0, "{out}");
    }

    #[test]
    fn mit_text_below_a_short_header_is_not_the_header() {
        // gitops/argocd/platform/headscale/src/lib.rs: an SPDX header, then
        // code holding (part of) an MIT header it writes into other files.
        let content = "// Copyright (c) 2026 VitruvianSoftware\n// SPDX-License-Identifier: MIT\n\nconst H: &str = \"\\\n# Copyright (c) 2026 VitruvianSoftware\n#\n# Permission is hereby granted, free of charge, to any person obtaining a copy\n\";\n";
        let (rc, out) = run_one("a.rs", content);
        assert_eq!(rc, 0, "{out}");
    }

    #[test]
    fn full_text_after_the_spdx_tag_must_be_complete_too() {
        let cut = header(SLASHES, &["SOFTWARE."]).replacen(
            "// Copyright (c) 2026 VitruvianSoftware\n",
            "// Copyright (c) 2026 VitruvianSoftware\n// SPDX-License-Identifier: MIT\n",
            1,
        );
        let (rc, out) = run_one("a.go", &format!("{cut}\npackage main\n"));
        assert_ne!(rc, 0);
        assert!(
            out.contains("a.go: license header is incomplete: missing 'SOFTWARE.'"),
            "{out}"
        );
    }

    #[test]
    fn comment_markers_are_stripped() {
        assert_eq!(strip_comment("  // x y "), "x y");
        assert_eq!(strip_comment("# x"), "x");
        assert_eq!(strip_comment(" * x"), "x");
        assert_eq!(strip_comment("/** x */"), "x");
        assert_eq!(strip_comment("<!-- x -->"), "x");
        assert_eq!(strip_comment("-- x"), "x");
        assert_eq!(strip_comment(";; x"), "x");
        assert_eq!(strip_comment("//"), "");
    }

    // ---- Review follow-ups. ----

    /// addlicense v1.2.0's comment style for each pathspec, as `:add` writes
    /// it (checked by running the pinned binary on one file of each type).
    const ADDLICENSE_STYLES: &[(&str, &str, Style)] = &[
        ("*.go", "a.go", SLASHES),
        ("*.rs", "a.rs", SLASHES),
        ("*.swift", "a.swift", SLASHES),
        ("*.cpp", "a.cpp", SLASHES),
        ("*.c", "a.c", ("/*", " * ", " */")),
        ("*.h", "a.h", ("/*", " * ", " */")),
        ("*.kt", "a.kt", ("/*", " * ", " */")),
        ("*.js", "a.js", BLOCK),
        ("*.mjs", "a.mjs", BLOCK),
        ("*.cjs", "a.cjs", BLOCK),
        ("*.ts", "a.ts", BLOCK),
        ("*.tsx", "a.tsx", BLOCK),
        ("*.css", "a.css", BLOCK),
        ("*.html", "a.html", ("<!--", " ", "-->")),
        ("*.xml", "a.xml", ("<!--", " ", "-->")),
        ("*.vue", "a.vue", ("<!--", " ", "-->")),
        ("*.py", "a.py", HASHES),
        ("*.sh", "a.sh", HASHES),
        ("*.yaml", "a.yaml", HASHES),
        ("*.yml", "a.yml", HASHES),
        ("*.toml", "a.toml", HASHES),
        ("*.bzl", "a.bzl", HASHES),
        ("*.bazel", "MODULE.bazel", HASHES),
        (":(glob)**/Dockerfile", "web/Dockerfile", HASHES),
        (":(glob)**/Gemfile", "Gemfile", HASHES),
        ("*.sql", "a.sql", DASHES),
    ];

    #[test]
    fn every_pathspec_reads_its_addlicense_comment_style() {
        // Every type the gate reads has a known comment style, so a correct
        // header in it can never be rejected for a style the gate cannot strip.
        let listed: Vec<&str> = PATHSPECS
            .iter()
            .copied()
            .filter(|p| !p.starts_with(":(exclude"))
            .collect();
        let styled: Vec<&str> = ADDLICENSE_STYLES.iter().map(|(p, _, _)| *p).collect();
        assert_eq!(listed, styled, "PATHSPECS and ADDLICENSE_STYLES differ");
        for (_, name, style) in ADDLICENSE_STYLES {
            let (rc, out) = run_one(name, &format!("{}\nx\n", header(*style, &[])));
            assert_eq!(rc, 0, "{name}: full header must pass: {out}");
            let (rc, out) = run_one(name, &format!("{}\nx\n", header(*style, &["SOFTWARE."])));
            assert_ne!(rc, 0, "{name}: header without its last line must fail");
            assert!(
                out.contains("license header is incomplete: missing 'SOFTWARE.'"),
                "{name}: {out}"
            );
        }
    }

    #[test]
    fn rust_doc_comment_headers_pass_and_cut_short_ones_fail() {
        for (style, what) in [(("", "//! ", ""), "//!"), (("", "/// ", ""), "///")] {
            let (rc, out) = run_one(
                "src/lib.rs",
                &format!("{}\npub fn f() {{}}\n", header(style, &[])),
            );
            assert_eq!(rc, 0, "{what}: full header must pass: {out}");
            let (rc, out) = run_one(
                "src/lib.rs",
                &format!(
                    "{}\npub fn f() {{}}\n",
                    header(style, &["The above", "all copies"])
                ),
            );
            assert_ne!(rc, 0, "{what}: cut-short header must fail");
            assert!(
                out.contains(
                    "license header is incomplete: missing 'The above copyright notice and this'"
                ),
                "{what}: {out}"
            );
        }
        assert_eq!(strip_comment("//! x"), "x");
        assert_eq!(strip_comment("/// x"), "x");
        assert_eq!(strip_comment("//!"), "");
    }

    #[test]
    fn spdx_tag_before_the_holder_passes() {
        for content in [
            "// SPDX-License-Identifier: MIT\n// Copyright (c) 2026 VitruvianSoftware\n\npackage main\n",
            "// SPDX-License-Identifier: MIT\n//\n// Copyright (c) 2026 VitruvianSoftware\n\npackage main\n",
            "#!/usr/bin/env bash\n# SPDX-License-Identifier: MIT\n# Copyright (c) 2026 VitruvianSoftware\n\necho hi\n",
        ] {
            let name = if content.starts_with('#') { "a.sh" } else { "a.go" };
            let (rc, out) = run_one(name, content);
            assert_eq!(rc, 0, "{content:?}: {out}");
        }
        // The tag must sit right above the holder, not anywhere earlier.
        let (rc, out) = run_one(
            "b.go",
            "// SPDX-License-Identifier: MIT\n// Some words.\n// Copyright (c) 2026 VitruvianSoftware\n\npackage main\n",
        );
        assert_ne!(rc, 0, "{out}");
        assert!(out.contains("b.go: license header is incomplete"), "{out}");
        // An MIT text after the holder must still be complete.
        let cut = format!(
            "// SPDX-License-Identifier: MIT\n{}",
            header(SLASHES, &["SOFTWARE."])
        );
        let (rc, out) = run_one("c.go", &format!("{cut}\npackage main\n"));
        assert_ne!(rc, 0);
        assert!(
            out.contains("c.go: license header is incomplete: missing 'SOFTWARE.'"),
            "{out}"
        );
    }

    #[test]
    fn another_holder_is_named_only_when_the_header_is_mit() {
        // MIT text (has_mit_grant) under another holder: the holder is wrong.
        let (rc, out) = run_one(
            "a.go",
            &format!("// Copyright (c) 2026 Somebody Else\n{MIT_BODY}\n\npackage main\n"),
        );
        assert_ne!(rc, 0);
        assert!(
            out.contains("a.go: license header holder is not 'VitruvianSoftware'"),
            "{out}"
        );
        // No MIT text and no MIT tag: the licence itself is wrong.
        let (rc, out) = run_one(
            "b.go",
            "// Copyright (c) 2026 Somebody Else\n// All rights reserved.\n\npackage main\n",
        );
        assert_ne!(rc, 0);
        assert!(out.contains("b.go: has a non-MIT license header"), "{out}");
        assert!(!out.contains("b.go: license header holder"), "{out}");
    }

    // ---- Second review follow-ups. ----

    #[test]
    fn another_licence_in_the_header_block_fails() {
        let spdx = "// Copyright (c) 2026 VitruvianSoftware\n// SPDX-License-Identifier: MIT\n";
        for (name, content, other) in [
            (
                "a.go",
                format!("{spdx}// Licensed under the Apache License, Version 2.0\n\npackage main\n"),
                "licensed under",
            ),
            (
                "b.go",
                format!("{spdx}// SPDX-License-Identifier: Apache-2.0\n\npackage main\n"),
                "SPDX-License-Identifier: Apache-2.0",
            ),
            (
                "c.py",
                format!("{}#\n# GNU General Public License v3 applies too.\n\nprint()\n", header(HASHES, &[])),
                "general public license",
            ),
            (
                "d.html",
                "<!-- Copyright (c) 2026 VitruvianSoftware / SPDX-License-Identifier: MIT -->\n<!-- Mozilla Public License 2.0 -->\n<p></p>\n".to_string(),
                "mozilla public license",
            ),
            (
                "e.ts",
                format!("{}/** Apache License 2.0 */\nexport {{}};\n", header(BLOCK, &[])),
                "apache license",
            ),
            (
                "f.go",
                "// SPDX-License-Identifier: MIT\n// Copyright (c) 2026 VitruvianSoftware\n// Licensed under MPL-2.0\n\npackage main\n".to_string(),
                "licensed under",
            ),
        ] {
            let (rc, out) = run_one(name, &content);
            assert_ne!(rc, 0, "{name}: {out}");
            assert!(
                out.contains(&format!("{name}: license header names another licence as well as MIT: '{other}'")),
                "{name}: {out}"
            );
        }
        // Outside the header's comment block, the words are just words.
        for (name, content) in [
            (
                "g.go",
                format!("{spdx}\n// Converts Apache License headers.\npackage main\n"),
            ),
            (
                "h.go",
                format!("{}const A = \"Apache License\"\n", header(SLASHES, &[])),
            ),
            (
                "i.xml",
                format!(
                    "{}<a>GNU General Public License</a>\n",
                    header(("<!--", " ", "-->"), &[])
                ),
            ),
            (
                "j.ts",
                format!(
                    "{}export const a = \"licensed under\";\n",
                    header(BLOCK, &[])
                ),
            ),
        ] {
            let (rc, out) = run_one(name, &content);
            assert_eq!(rc, 0, "{name}: {out}");
        }
    }

    #[test]
    fn wrapped_grant_under_another_holder_names_the_holder() {
        // "free of / charge" broken across lines is still the MIT grant.
        let wrapped = "// Copyright (c) 2026 Somebody Else\n//\n// Permission is hereby granted, free of\n// charge, to any person obtaining a copy of this software.\n\npackage main\n";
        let (rc, out) = run_one("a.go", wrapped);
        assert_ne!(rc, 0);
        assert!(
            out.contains("a.go: license header holder is not 'VitruvianSoftware'"),
            "{out}"
        );
        assert!(!out.contains("non-MIT"), "{out}");
    }
}
