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

//! The rehearsal of Vitruvian Code's release runs the steps the release runs.
//!
//! Two workflows hold the same steps:
//!
//! - apps/desktop/vitruvian-code/.github/workflows/release.yml is exported to the
//!   public mirror and builds, packages and publishes a release there. It never
//!   runs in this repository, and the mirror tags a release before it builds.
//! - .github/workflows/vitruvian-code-mirror-toolchain.yaml rehearses its build and
//!   packaging here, on pull requests.
//!
//! A rehearsal of different steps proves nothing about the release, and nothing
//! else would say they had drifted apart. So this compares, step by step, what
//! both run between `swift build` and the ZIP: the build command, what is
//! uploaded and where it is downloaded to, the `lipo` step, every bundle.sh call,
//! the DMGs and the ZIP. It reads the files as text; nothing is built.

use std::collections::HashMap;
use std::fs;
use std::process::ExitCode;

const DOC: &str = "The rehearsal of Vitruvian Code's release runs the steps the release runs.\n\
\n\
Two workflows hold the same steps:\n\
\n\
- apps/desktop/vitruvian-code/.github/workflows/release.yml is exported to the\n\
  public mirror and builds, packages and publishes a release there. It never\n\
  runs in this repository, and the mirror tags a release before it builds.\n\
- .github/workflows/vitruvian-code-mirror-toolchain.yaml rehearses its build and\n\
  packaging here, on pull requests.\n\
\n\
A rehearsal of different steps proves nothing about the release, and nothing\n\
else would say they had drifted apart. So this compares, step by step, what\n\
both run between `swift build` and the ZIP: the build command, what is\n\
uploaded and where it is downloaded to, the `lipo` step, every bundle.sh call,\n\
the DMGs and the ZIP. It reads the files as text; nothing is built.\n\
\n\
Usage: vitruvian_code_release_rehearsal_test <release.yml> <rehearsal.yaml> <rust-cache-dir/action.yml> <copy.bara.sky>\n";

/// Release job -> the rehearsal job that stands in for it.
const JOBS: &[(&str, &str)] = &[("build-macos", "build"), ("package", "package")];

/// Steps only the release has: they publish, with the mirror's token.
const RELEASE_ONLY: &[&str] = &[
    "Upload release assets",
    "Say what the catalog entry pins",
    // The release is a draft until every file is on it (#5718).
    "Publish the release",
    "Update Homebrew Cask",
];

/// Steps only the rehearsal has: what it prints and what it checks.
const REHEARSAL_ONLY: &[&str] = &[
    "Show the toolchain the mirror builds with",
    "Run the tests",
    "Show what was downloaded",
    // The rehearsal starts the app it packaged; a release starts nothing.
    "Start the packaged app",
    "Check the app inside the ZIP",
    // The rehearsal judges the tool's folder as the Vitruvian app would; a
    // release attaches its zip and judges nothing.
    "Check the tool's folder",
];

/// Where the package is in this repository. The mirror has it at its root.
const PACKAGE_PREFIX: &str = "apps/desktop/vitruvian-code/";

/// Folders from outside the package that Copybara copies into the mirror
/// (`extra_exports` in tools/copybara/copy.bara.sky): where each is here, and
/// where the mirror has it. A step that names one (rustc compiling
/// packages/script-env, say) names the mirror's path in release.yml and this
/// repository's in the rehearsal. Each pair must be in copy.bara.sky, which
/// `mirror_exports_match_copybara` checks, so the table cannot drift from what
/// the mirror really gets.
const MIRROR_EXPORTS: &[(&str, &str)] = &[("packages/script-env/", "script-env/")];

/// Lines the rehearsal may add to a shared step: its artifacts are read once,
/// minutes later, so they are not kept for the default ninety days.
const REHEARSAL_EXTRA_LINES: &[&str] = &["retention-days: 1"];

/// The ONLY steps in release.yml's `package` job that may see the five
/// Developer ID signing / notary secrets. Every other step (and the rehearsal
/// workflow, which runs on pull requests) must never see them.
const SIGNING_STEPS: &[&str] = &["Sign and notarize apps and tool", "Sign and notarize DMGs"];

const SIGNING_SECRET_ENV_LINES: &[&str] = &[
    "VITRUVIAN_SIGNING_CERT_P12: ${{ secrets.VITRUVIAN_SIGNING_CERT_P12 }}",
    "VITRUVIAN_SIGNING_CERT_PASSWORD: ${{ secrets.VITRUVIAN_SIGNING_CERT_PASSWORD }}",
    "VITRUVIAN_NOTARY_API_KEY_P8: ${{ secrets.VITRUVIAN_NOTARY_API_KEY_P8 }}",
    "VITRUVIAN_NOTARY_KEY_ID: ${{ secrets.VITRUVIAN_NOTARY_KEY_ID }}",
    "VITRUVIAN_NOTARY_ISSUER_ID: ${{ secrets.VITRUVIAN_NOTARY_ISSUER_ID }}",
];

const SIGNING_SECRET_NAMES: &[&str] = &[
    "VITRUVIAN_SIGNING_CERT_P12",
    "VITRUVIAN_SIGNING_CERT_PASSWORD",
    "VITRUVIAN_NOTARY_API_KEY_P8",
    "VITRUVIAN_NOTARY_KEY_ID",
    "VITRUVIAN_NOTARY_ISSUER_ID",
];

const CHECKOUT: &str = "uses: actions/checkout";

/// Commands after which SwiftPM's checkouts of the package's dependencies
/// exist in a job's own copy of the repository.
const FETCHES: &[&str] = &["swift build", "swift test", "swift package resolve"];
const CHECKOUTS: &str = ".build/checkouts";

fn shared_steps(release_job: &str) -> &'static [&'static str] {
    match release_job {
        "build-macos" => &[
            "Compute Rust 1.98.1 cache key and path",
            "Restore Rust 1.98.1 toolchain cache (read-only)",
            "Restore and save Rust 1.98.1 toolchain cache (main only)",
            "Check the restored Rust 1.98.1 toolchain",
            "Install Rust 1.98.1 toolchain",
            "Build for ${{ matrix.arch }}",
            "Upload arch binary",
        ],
        "package" => &[
            "Download arm64 binary",
            "Download x86_64 binary",
            "Compute bundled Node cache key",
            "Restore bundled Node cache (read-only)",
            "Restore and save bundled Node cache (main only)",
            "Fetch and verify bundled Node",
            "Create universal binary",
            "Compute Rust 1.98.1 cache key and path",
            "Restore Rust 1.98.1 toolchain cache (read-only)",
            "Restore and save Rust 1.98.1 toolchain cache (main only)",
            "Check the restored Rust 1.98.1 toolchain",
            "Install Rust 1.98.1 toolchain",
            "Assemble .app bundles",
            "Sign and notarize apps and tool",
            "Check the apps",
            "Free disk space before the DMGs",
            "Create DMGs",
            "Sign and notarize DMGs",
            "Create ZIP for auto-updater",
            "Zip the tool's folder",
            "Zip the per-Mac tool folders",
        ],
        _ => &[],
    }
}

/// The lines of one job, without the line that names it.
pub fn job_lines(text: &str, job: &str) -> Option<Vec<String>> {
    let lines: Vec<&str> = text.lines().collect();
    let target = format!("  {}:", job);
    let start = lines.iter().position(|&l| l == target)?;
    let mut end = lines.len();
    for (i, &line) in lines.iter().enumerate().skip(start + 1) {
        if let Some(rest) = line.strip_prefix("  ") {
            if rest.chars().next().is_some_and(|c| !c.is_whitespace()) {
                end = i;
                break;
            }
        }
    }
    Some(
        lines[start + 1..end]
            .iter()
            .map(|&s| s.to_string())
            .collect(),
    )
}

/// Stripped lines, without blank ones and comments.
pub fn significant<S: AsRef<str>>(lines: &[S]) -> Vec<String> {
    let mut out = Vec::new();
    for line in lines {
        let stripped = line.as_ref().trim();
        if !stripped.is_empty() && !stripped.starts_with('#') {
            out.push(stripped.to_string());
        }
    }
    out
}

/// A job's own settings, then its steps as (title, lines) in order.
pub fn split_job(lines: &[String]) -> (Vec<String>, Vec<(String, Vec<String>)>) {
    let mut header: Vec<String> = Vec::new();
    let mut steps: Vec<Vec<String>> = Vec::new();
    let mut in_steps = false;

    for line in lines {
        if line == "    steps:" {
            in_steps = true;
            continue;
        }
        if !in_steps {
            header.push(line.clone());
            continue;
        }
        if line.starts_with("      - ") {
            steps.push(vec![line.replacen("- ", "", 1)]);
        } else if let Some(current) = steps.last_mut() {
            current.push(line.clone());
        }
    }

    let mut titled = Vec::new();
    for step in &steps {
        let body = significant(step);
        let mut title = body.first().cloned().unwrap_or_default();
        for entry in &body {
            if let Some(rest) = entry.strip_prefix("name: ") {
                title = rest.to_string();
                break;
            }
        }
        titled.push((title, body));
    }
    (significant(&header), titled)
}

fn parse_version_digits_and_dots(s: &str) -> Option<&str> {
    let digits_len = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_len == 0 {
        return None;
    }
    if s[digits_len..]
        .bytes()
        .all(|b| b.is_ascii_digit() || b == b'.')
    {
        Some(&s[..digits_len])
    } else {
        None
    }
}

fn normalise_uses_line(line: &str) -> String {
    let Some(after_uses) = line.strip_prefix("uses: ") else {
        return line.to_string();
    };
    let Some((action, rest)) = after_uses.split_once('@') else {
        return line.to_string();
    };
    if action.is_empty() || action.chars().any(|c| c.is_whitespace()) {
        return line.to_string();
    }

    // `^(uses: [^@\s]+)@v(\d+)[.\d]*$`
    if let Some(v_rest) = rest.strip_prefix('v') {
        if let Some(major) = parse_version_digits_and_dots(v_rest) {
            return format!("uses: {}@v{}", action, major);
        }
    }

    // `^(uses: [^@\s]+)@[0-9a-f]{40}\s+#\s*v(\d+)[.\d]*$`
    if rest.len() > 40 {
        let (sha, tail) = rest.split_at(40);
        if sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            let trimmed_ws = tail.trim_start_matches(char::is_whitespace);
            if trimmed_ws.len() < tail.len() {
                if let Some(after_hash) = trimmed_ws.strip_prefix('#') {
                    let after_hash_ws = after_hash.trim_start_matches(char::is_whitespace);
                    if let Some(v_rest) = after_hash_ws.strip_prefix('v') {
                        if let Some(major) = parse_version_digits_and_dots(v_rest) {
                            return format!("uses: {}@v{}", action, major);
                        }
                    }
                }
            }
        }
    }

    line.to_string()
}

/// A step's lines with what may differ between the two files taken out.
pub fn normalise(body: &[String], rehearsal: bool) -> Vec<String> {
    let mut out = Vec::new();
    for raw in body {
        let mut line = raw.clone();
        if rehearsal {
            if REHEARSAL_EXTRA_LINES.contains(&line.as_str()) {
                continue;
            }
            line = line.replace(PACKAGE_PREFIX, "");
            for (here, mirror) in MIRROR_EXPORTS {
                line = line.replace(here, mirror);
            }
        }
        line = normalise_uses_line(&line);
        if line.starts_with("VERSION=\"") && line.ends_with('"') && line.len() >= 10 {
            line = "VERSION=\"<version>\"".to_string();
        }
        out.push(line);
    }
    out
}

/// The lines of a job's settings that start with `key`.
pub fn setting(header: &[String], key: &str) -> Vec<String> {
    header
        .iter()
        .filter(|line| line.starts_with(key))
        .cloned()
        .collect()
}

fn py_str_repr(s: &str) -> String {
    if s.contains('\'') && !s.contains('"') {
        format!("\"{}\"", s)
    } else {
        format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
    }
}

fn py_list_repr<S: AsRef<str>>(items: &[S]) -> String {
    let inner: Vec<String> = items.iter().map(|s| py_str_repr(s.as_ref())).collect();
    format!("[{}]", inner.join(", "))
}

fn unified_diff(want: &[String], got: &[String], fromfile: &str, tofile: &str) -> String {
    // Simple LCS-based unified diff with context n=1 matching difflib.unified_diff(..., lineterm="", n=1)
    let n = want.len();
    let m = got.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            if want[i] == got[j] {
                dp[i][j] = 1 + dp[i + 1][j + 1];
            } else {
                dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
            }
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Op {
        Equal(usize, usize),
        Delete(usize),
        Insert(usize),
    }

    let mut ops = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if want[i] == got[j] {
            ops.push(Op::Equal(i, j));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            ops.push(Op::Delete(i));
            i += 1;
        } else {
            ops.push(Op::Insert(j));
            j += 1;
        }
    }
    while i < n {
        ops.push(Op::Delete(i));
        i += 1;
    }
    while j < m {
        ops.push(Op::Insert(j));
        j += 1;
    }

    let mut out = vec![format!("--- {}", fromfile), format!("+++ {}", tofile)];
    let changed: Vec<bool> = ops
        .iter()
        .map(|op| !matches!(op, Op::Equal(_, _)))
        .collect();
    let mut idx = 0;
    while idx < ops.len() {
        if !changed[idx] {
            idx += 1;
            continue;
        }
        let start = idx.saturating_sub(1);
        let mut end = idx;
        while end + 1 < ops.len() {
            if changed[end + 1]
                || (end + 2 < ops.len() && changed[end + 2])
                || (end + 3 < ops.len() && changed[end + 3])
            {
                end += 1;
            } else {
                break;
            }
        }
        let end = (end + 2).min(ops.len());

        let mut a_start = None;
        let mut b_start = None;
        let mut a_count = 0usize;
        let mut b_count = 0usize;
        let mut hunk_lines = Vec::new();
        for op in &ops[start..end] {
            match *op {
                Op::Equal(ai, bi) => {
                    a_start.get_or_insert(ai + 1);
                    b_start.get_or_insert(bi + 1);
                    a_count += 1;
                    b_count += 1;
                    hunk_lines.push(format!(" {}", want[ai]));
                }
                Op::Delete(ai) => {
                    a_start.get_or_insert(ai + 1);
                    a_count += 1;
                    hunk_lines.push(format!("-{}", want[ai]));
                }
                Op::Insert(bi) => {
                    b_start.get_or_insert(bi + 1);
                    b_count += 1;
                    hunk_lines.push(format!("+{}", got[bi]));
                }
            }
        }
        let a_s = a_start.unwrap_or(1);
        let b_s = b_start.unwrap_or(1);
        let a_range = if a_count == 1 {
            format!("{}", a_s)
        } else {
            format!("{},{}", a_s, a_count)
        };
        let b_range = if b_count == 1 {
            format!("{}", b_s)
        } else {
            format!("{},{}", b_s, b_count)
        };
        out.push(format!("@@ -{} +{} @@", a_range, b_range));
        out.extend(hunk_lines);
        idx = end;
    }
    out.join("\n")
}

/// Every way the two files differ where they must not. Empty when in step.
pub fn compare(release_text: &str, rehearsal_text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for &(release_job, rehearsal_job) in JOBS {
        let mut sides: HashMap<&str, (Vec<String>, HashMap<String, Vec<String>>)> = HashMap::new();
        for (name, text, job, only) in [
            ("release.yml", release_text, release_job, RELEASE_ONLY),
            (
                "the rehearsal",
                rehearsal_text,
                rehearsal_job,
                REHEARSAL_ONLY,
            ),
        ] {
            let Some(lines) = job_lines(text, job) else {
                problems.push(format!("{} has no job `{}`", name, job));
                continue;
            };
            let (header, steps) = split_job(&lines);
            let kept: Vec<(String, Vec<String>)> = steps
                .into_iter()
                .filter(|(title, _)| {
                    !only.contains(&title.as_str()) && !title.starts_with(CHECKOUT)
                })
                .collect();
            let titles: Vec<String> = kept.iter().map(|(t, _)| t.clone()).collect();
            let expected = shared_steps(release_job);
            let expected_strings: Vec<String> = expected.iter().map(|s| (*s).to_string()).collect();
            if titles != expected_strings {
                problems.push(format!(
                    "{}, job `{}`: the steps are\n    {}\n  expected\n    {}\n  \
                    A step added to one file belongs in the other too, and in \
                    the lists at the top of this test.",
                    name,
                    job,
                    py_list_repr(&titles),
                    py_list_repr(&expected_strings)
                ));
            }
            sides.insert(name, (header, kept.into_iter().collect()));
        }
        if sides.len() != 2 {
            continue;
        }
        let (release_header, release_steps) = &sides["release.yml"];
        let (rehearsal_header, rehearsal_steps) = &sides["the rehearsal"];

        for key in ["runs-on:", "arch:"] {
            let ours = setting(rehearsal_header, key);
            let theirs = setting(release_header, key);
            if ours != theirs {
                problems.push(format!(
                    "job `{}`: release.yml has {}, the rehearsal's `{}` has {}",
                    release_job,
                    py_list_repr(&theirs),
                    rehearsal_job,
                    py_list_repr(&ours)
                ));
            }
        }

        for &title in shared_steps(release_job) {
            let (Some(rel_step), Some(reh_step)) =
                (release_steps.get(title), rehearsal_steps.get(title))
            else {
                continue;
            };
            let rel_filtered: Vec<String> = if SIGNING_STEPS.contains(&title) {
                rel_step
                    .iter()
                    .filter(|l| {
                        l.as_str() != "env:" && !SIGNING_SECRET_ENV_LINES.contains(&l.as_str())
                    })
                    .cloned()
                    .collect()
            } else {
                rel_step.clone()
            };
            let want = normalise(&rel_filtered, false);
            let got = normalise(reh_step, true);
            if want != got {
                let diff = unified_diff(&want, &got, "release.yml", "the rehearsal");
                problems.push(format!("step `{}` differs:\n{}", title, diff));
            }
        }
    }
    problems
}

/// Problems when the lines this test exists for were not among those read.
pub fn looked_at_what_matters(release_text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut found: HashMap<String, Vec<String>> = HashMap::new();
    for &(job, _) in JOBS {
        if let Some(lines) = job_lines(release_text, job) {
            for (title, step_body) in split_job(&lines).1 {
                found.insert(title, step_body);
            }
        }
    }

    let body = |title: &str| -> &[String] { found.get(title).map_or(&[], Vec::as_slice) };
    let mut expect = |what: &str, ok: bool| {
        if !ok {
            problems.push(format!("release.yml: did not find {}", what));
        }
    };

    let build = body("Build for ${{ matrix.arch }}");
    expect(
        "the `swift build` line",
        build.iter().any(|l| l == "ARCH: ${{ matrix.arch }}")
            && build
                .iter()
                .any(|l| l == "swift build -c release --arch \"$ARCH\""),
    );
    expect(
        "the pinned `rustup toolchain install 1.98.1` line",
        body("Install Rust 1.98.1 toolchain")
            .iter()
            .any(|l| l.contains("rustup toolchain install 1.98.1")),
    );

    let upload = body("Upload arch binary");
    let mut paths = Vec::new();
    if let Some(idx) = upload.iter().position(|l| l == "path: |") {
        for line in &upload[idx + 1..] {
            if line.contains(':') {
                break;
            }
            paths.push(line.as_str());
        }
    }
    expect(
        "four uploaded paths: the executable, the resource folder, the tool and the bot engine",
        paths.len() == 4,
    );
    expect(
        "`if-no-files-found: error` on the upload",
        upload.iter().any(|l| l == "if-no-files-found: error"),
    );
    for arch in ["arm64", "x86_64"] {
        let want_path = format!("path: /tmp/{}", arch);
        let step_name = format!("Download {} binary", arch);
        expect(
            &format!("where the {} artifact is downloaded to", arch),
            body(&step_name).iter().any(|l| l == &want_path),
        );
    }
    let fetch_node = body("Fetch and verify bundled Node");
    expect(
        "Fetch and verify bundled Node reads node.lock and checks shasum -a 256",
        fetch_node.iter().any(|l| l.contains("node.lock"))
            && fetch_node.iter().any(|l| l.contains("shasum -a 256")),
    );
    expect(
        "the `lipo -create` line",
        body("Create universal binary")
            .iter()
            .any(|l| l.starts_with("lipo -create")),
    );
    let calls = body("Assemble .app bundles")
        .iter()
        .filter(|l| l.starts_with("\"$RUNNER_TEMP/bundle-app\" "))
        .count();
    expect(
        "three bundle-app calls: universal, arm64 and x86_64",
        calls == 3,
    );
    for step_name in ["Assemble .app bundles", "Check the apps"] {
        let step_body = body(step_name);
        let has_pinned_rustc = step_body.iter().any(|l| l.starts_with("rustc +1.98.1 "));
        let has_unpinned_rustc = step_body
            .iter()
            .any(|l| l.starts_with("rustc ") && !l.starts_with("rustc +1.98.1 "));
        expect(
            &format!("pinned `rustc +1.98.1` invocations in `{}`", step_name),
            has_pinned_rustc && !has_unpinned_rustc,
        );
    }
    let sign_apps = body("Sign and notarize apps and tool");
    expect(
        "explicit --entitlements-app, --macho and --node-macho paths on `Sign and notarize apps and tool`",
        sign_apps
            .iter()
            .filter(|l| l.contains("--entitlements-app "))
            .count()
            == 3
            && !sign_apps.iter().any(|l| l.contains("--plain-app "))
            && sign_apps.iter().any(|l| l.contains("--macho "))
            && sign_apps.iter().any(|l| l.contains("--node-macho ")),
    );
    let dmgs = body("Create DMGs");
    expect(
        "DMGs built with `until /usr/bin/hdiutil create` (retried on \"Resource busy\") in UDZO format with an /Applications symlink",
        dmgs.iter()
            .any(|l| l.starts_with("until /usr/bin/hdiutil create"))
            && dmgs.iter().any(|l| l.contains("hdiutil detach -force"))
            && dmgs.iter().any(|l| l.contains("-format UDZO"))
            && dmgs.iter().any(|l| l.contains("/Applications")),
    );
    let zips = body("Create ZIP for auto-updater");
    expect(
        "the app's zip built with `ditto -c -k --keepParent`, saying macos and never universal",
        zips.iter().any(|l| {
            l.starts_with("ditto -c -k --keepParent ")
                && l.contains("Vitruvian Code.app\"")
                && l.contains("VitruvianCode-${VERSION}-macos.zip\"")
        }),
    );
    expect(
        "no `zip -r -y` in `Create ZIP for auto-updater`",
        !zips.iter().any(|l| l.contains("zip -r -y")),
    );
    expect(
        "the new app's checksum file",
        zips.iter()
            .any(|l| l.contains("> \"VitruvianCode-${VERSION}-macos.zip.sha256\"")),
    );
    let tool_zip = body("Zip the tool's folder");
    expect(
        "the tool's zip, with the manifest at its top and bundled node + claude-helper",
        tool_zip
            .iter()
            .any(|l| l.starts_with("(cd \"$folder\" && zip -r -X"))
            && tool_zip.iter().any(|l| l.contains("$folder/bin/node"))
            && tool_zip
                .iter()
                .any(|l| l.contains("check-packaged-app\" --tool-folder \"$folder\" arm64 x86_64"))
            && tool_zip
                .iter()
                .any(|l| l.contains("$folder/bin/claude-helper/claude-helper.mjs")),
    );
    let catalog_pins = body("Say what the catalog entry pins");
    expect(
        "Say what the catalog entry pins lists the all-Macs, arm64, and x86_64 tool zips as Markdown bullets",
        catalog_pins
            .iter()
            .any(|l| l.contains("vitruvian-code-tool-${VERSION}.zip"))
            && catalog_pins
                .iter()
                .any(|l| l.contains("vitruvian-code-tool-${VERSION}-arm64.zip"))
            && catalog_pins
                .iter()
                .any(|l| l.contains("vitruvian-code-tool-${VERSION}-x86_64.zip"))
            && catalog_pins
                .iter()
                .any(|l| l.contains("- `%s`: `size`: %s, `sha256`: %s")),
    );
    problems
}

fn run_body_lines(body: &[String]) -> Option<&[String]> {
    body.iter()
        .position(|l| l == "run: |" || l == "run: |-")
        .map(|idx| &body[idx + 1..])
}

fn has_guard_followed_by_exit_1<F: Fn(&str) -> bool>(lines: &[String], cond: F) -> bool {
    lines.iter().enumerate().any(|(i, l)| {
        cond(l)
            && lines[i..lines.len().min(i + 4)]
                .iter()
                .any(|x| x == "exit 1" || x.contains("exit 1"))
    })
}

fn check_folder_guard(
    run_lines: &[String],
    label: &str,
    job: &str,
    step: &str,
    problems: &mut Vec<String>,
) {
    let zip_idx = run_lines
        .iter()
        .position(|l| l.starts_with("(cd \"$folder\" && zip -r -X"));
    let before_zip = zip_idx.map_or(run_lines, |p| &run_lines[..p]);
    let has_bytes_limit = run_lines.iter().any(|l| l.contains("268435456"));
    let has_items_limit = run_lines.iter().any(|l| l.contains("10000"));
    let counts_bytes = before_zip
        .iter()
        .any(|l| l.contains("folder_bytes=") && l.contains("find \"$folder\" -type f"));
    let counts_items = before_zip
        .iter()
        .any(|l| l.contains("folder_items=") && l.contains("find \"$folder\" -mindepth 1"));
    let guards_bytes = has_guard_followed_by_exit_1(before_zip, |l| {
        l.contains("\"$folder_bytes\"")
            && l.contains("-gt")
            && (l.contains("\"$max_bytes\"") || l.contains("268435456"))
    });
    let guards_items = has_guard_followed_by_exit_1(before_zip, |l| {
        l.contains("\"$folder_items\"")
            && l.contains("-gt")
            && (l.contains("\"$max_items\"") || l.contains("10000"))
    });

    for (desc, ok) in [
        (
            "defines the 268435456-byte Atrium folder cap",
            has_bytes_limit,
        ),
        ("defines the 10000-item Atrium folder cap", has_items_limit),
        (
            "counts regular-file bytes in `$folder` before zipping",
            counts_bytes,
        ),
        ("counts items under `$folder` before zipping", counts_items),
        (
            "enforces the folder byte cap with `-gt` followed by `exit 1` before zipping",
            guards_bytes,
        ),
        (
            "enforces the folder item cap with `-gt` followed by `exit 1` before zipping",
            guards_items,
        ),
    ] {
        if !ok {
            problems.push(format!(
                "{}, job `{}`, step `{}`: missing {}",
                label, job, step, desc
            ));
        }
    }
}

/// Ensures `job` in `text` builds per-Mac (`arm64` and `x86_64`) thin tool zips
/// after signing and disk cleanup, using `lipo -thin` from the signed universal
/// binaries, verifying each with `check-packaged-app`, guarding unpacked folder
/// bytes/items before zipping, writing `.sha256` sidecars, and enforcing the
/// 268435456-byte cap on each zip.
pub fn per_mac_tool_zips_ok(text: &str, label: &str, job: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let Some(lines) = job_lines(text, job) else {
        problems.push(format!("{}: has no job `{}`", label, job));
        return problems;
    };
    let (_, steps) = split_job(&lines);
    let step_idx = |name: &str| -> Option<usize> { steps.iter().position(|(t, _)| t == name) };

    let per_mac_idx = step_idx("Zip the per-Mac tool folders");
    let Some(idx) = per_mac_idx else {
        problems.push(format!(
            "{}, job `{}`: missing step `Zip the per-Mac tool folders`",
            label, job
        ));
        return problems;
    };

    for prior in [
        "Sign and notarize apps and tool",
        "Free disk space before the DMGs",
        "Zip the tool's folder",
    ] {
        match step_idx(prior) {
            None => problems.push(format!(
                "{}, job `{}`: missing prerequisite step `{}`",
                label, job, prior
            )),
            Some(p_idx) if idx <= p_idx => problems.push(format!(
                "{}, job `{}`: `Zip the per-Mac tool folders` must run after `{}`",
                label, job, prior
            )),
            _ => {}
        }
    }

    if let Some(clean_idx) = step_idx("Free disk space before the DMGs") {
        let clean_body = &steps[clean_idx].1;
        for kept in [
            "/tmp/universal/tool-node",
            "/tmp/universal/vitruvian-code-tool",
        ] {
            if clean_body.iter().any(|l| l.contains(kept)) {
                problems.push(format!(
                    "{}, job `{}`, step `Free disk space before the DMGs`: must not remove `{}` before per-Mac zips are built",
                    label, job, kept
                ));
            }
        }
    }

    if let Some(tool_zip_idx) = step_idx("Zip the tool's folder") {
        if let Some(run_lines) = run_body_lines(&steps[tool_zip_idx].1) {
            check_folder_guard(
                run_lines,
                label,
                job,
                "Zip the tool's folder",
                &mut problems,
            );
        } else {
            problems.push(format!(
                "{}, job `{}`, step `Zip the tool's folder`: missing `run: |` block",
                label, job
            ));
        }
    }

    let body = &steps[idx].1;
    let Some(run_lines) = run_body_lines(body) else {
        problems.push(format!(
            "{}, job `{}`, step `Zip the per-Mac tool folders`: missing `run: |` block",
            label, job
        ));
        return problems;
    };

    if run_lines.first().map(String::as_str) != Some("set -euo pipefail") {
        problems.push(format!(
            "{}, job `{}`, step `Zip the per-Mac tool folders`: first non-empty line of `run:` must be `set -euo pipefail`",
            label, job
        ));
    }

    check_folder_guard(
        run_lines,
        label,
        job,
        "Zip the per-Mac tool folders",
        &mut problems,
    );

    let zip_idx = run_lines.iter().position(|l| {
        l.starts_with("(cd \"$folder\" && zip -r -X \"${GITHUB_WORKSPACE}/${asset}\" .)")
    });
    let after_zip = zip_idx.map_or(&[][..], |p| &run_lines[p + 1..]);
    let has_zip_cap_guard = has_guard_followed_by_exit_1(after_zip, |l| {
        l.contains("-gt") && (l.contains("\"$max_bytes\"") || l.contains("268435456"))
    });

    let checks: &[(&str, bool)] = &[
        (
            "iterates `arm64` and `x86_64`",
            run_lines
                .iter()
                .any(|l| l.contains("arm64") && l.contains("x86_64")),
        ),
        (
            "extracts thin `bin/node` with `lipo /tmp/universal/tool-node -thin \"$arch\" -output \"$folder/bin/node\"`",
            run_lines.iter().any(|l| {
                l.contains("lipo /tmp/universal/tool-node -thin \"$arch\" -output \"$folder/bin/node\"")
            }),
        ),
        (
            "extracts thin `bin/tool` with `lipo /tmp/universal/vitruvian-code-tool -thin \"$arch\" -output \"$folder/bin/tool\"`",
            run_lines.iter().any(|l| {
                l.contains(
                    "lipo /tmp/universal/vitruvian-code-tool -thin \"$arch\" -output \"$folder/bin/tool\"",
                )
            }),
        ),
        (
            "runs `\"$RUNNER_TEMP/check-packaged-app\" --tool-folder \"$folder\" \"$arch\"`",
            run_lines.iter().any(|l| {
                l.contains("\"$RUNNER_TEMP/check-packaged-app\" --tool-folder \"$folder\" \"$arch\"")
            }),
        ),
        (
            "creates `vitruvian-code-tool-${VERSION}-${arch}.zip`",
            run_lines
                .iter()
                .any(|l| l.contains("vitruvian-code-tool-${VERSION}-${arch}.zip"))
                && zip_idx.is_some(),
        ),
        (
            "writes `shasum -a 256 \"$asset\" > \"$asset.sha256\"`",
            run_lines
                .iter()
                .any(|l| l.contains("shasum -a 256 \"$asset\" > \"$asset.sha256\"")),
        ),
        (
            "enforces the 268435456-byte zip cap with `-gt \"$max_bytes\"` followed by `exit 1`",
            has_zip_cap_guard,
        ),
    ];

    for (desc, ok) in checks {
        if !ok {
            problems.push(format!(
                "{}, job `{}`, step `Zip the per-Mac tool folders`: missing {}",
                label, job, desc
            ));
        }
    }

    problems
}

/// Ensures the rehearsal's `Check the tool's folder` step builds `vitruvian-tool`
/// and `conformance` once before the loop, unpacks and validates all three tool
/// zips (`all`, `arm64`, `x86_64`), checks sorted `lipo -archs` and `codesign` on
/// both `bin/tool` and `bin/node`, and runs `validate`.
pub fn rehearsal_tool_folder_check_ok(rehearsal_text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let Some(lines) = job_lines(rehearsal_text, "package") else {
        problems.push("the rehearsal: has no job `package`".to_string());
        return problems;
    };
    let (_, steps) = split_job(&lines);
    let Some((_, body)) = steps.iter().find(|(t, _)| t == "Check the tool's folder") else {
        problems.push(
            "the rehearsal, job `package`: missing step `Check the tool's folder`".to_string(),
        );
        return problems;
    };
    let Some(run_lines) = run_body_lines(body) else {
        problems.push(
            "the rehearsal, job `package`, step `Check the tool's folder`: missing `run: |` block"
                .to_string(),
        );
        return problems;
    };

    if run_lines.first().map(String::as_str) != Some("set -euo pipefail") {
        problems.push("the rehearsal, job `package`, step `Check the tool's folder`: missing `set -euo pipefail`".to_string());
    }

    let loop_idx = run_lines.iter().position(|l| l.starts_with("for "));
    let swift_idx = run_lines
        .iter()
        .position(|l| l.contains("swift build") && l.contains("--product vitruvian-tool"));
    let cargo_idx = run_lines.iter().enumerate().position(|(i, l)| {
        l.contains("cargo +1.98.1 build")
            && (l.contains("--bin conformance")
                || run_lines
                    .get(i + 1)
                    .is_some_and(|next| next.contains("--bin conformance")))
    });
    let validate_idx = run_lines
        .iter()
        .position(|l| l.contains("validate \"$dir\"") || l.contains("vitruvian-tool\" validate"));

    let checks: &[(&str, bool)] = &[
        (
            "all-Macs zip `vitruvian-code-tool-${VERSION}.zip`",
            run_lines
                .iter()
                .any(|l| l.contains("vitruvian-code-tool-${VERSION}.zip")),
        ),
        (
            "arm64 zip `vitruvian-code-tool-${VERSION}-arm64.zip`",
            run_lines
                .iter()
                .any(|l| l.contains("vitruvian-code-tool-${VERSION}-arm64.zip")),
        ),
        (
            "x86_64 zip `vitruvian-code-tool-${VERSION}-x86_64.zip`",
            run_lines
                .iter()
                .any(|l| l.contains("vitruvian-code-tool-${VERSION}-x86_64.zip")),
        ),
        (
            "`ditto -x -k` unpack",
            run_lines.iter().any(|l| l.contains("ditto -x -k")),
        ),
        (
            "sorted `lipo -archs` check on `bin/tool`",
            run_lines
                .iter()
                .any(|l| l.contains("lipo -archs") && l.contains("bin/tool") && l.contains("sort")),
        ),
        (
            "sorted `lipo -archs` check on `bin/node`",
            run_lines
                .iter()
                .any(|l| l.contains("lipo -archs") && l.contains("bin/node") && l.contains("sort")),
        ),
        (
            "`codesign --verify --strict` on `bin/node`",
            run_lines
                .iter()
                .any(|l| l.contains("codesign --verify --strict") && l.contains("bin/node")),
        ),
        (
            "`codesign --verify --strict` on `bin/tool`",
            run_lines
                .iter()
                .any(|l| l.contains("codesign --verify --strict") && l.contains("bin/tool")),
        ),
        (
            "`swift build --product vitruvian-tool` before the loop",
            matches!((swift_idx, loop_idx), (Some(s), Some(l)) if s < l),
        ),
        (
            "`cargo +1.98.1 build ... --bin conformance` before the loop",
            matches!((cargo_idx, loop_idx), (Some(c), Some(l)) if c < l),
        ),
        (
            "`validate` inside the loop over the unpacked tool folders",
            matches!((loop_idx, validate_idx), (Some(l), Some(v)) if v > l),
        ),
    ];

    for (desc, ok) in checks {
        if !ok {
            problems.push(format!(
                "the rehearsal, job `package`, step `Check the tool's folder`: missing {}",
                desc
            ));
        }
    }

    problems
}

fn mentions_signing_secret(line: &str) -> bool {
    SIGNING_SECRET_NAMES.iter().any(|name| line.contains(name))
}

/// Ensures the five signing/notary secrets are passed ONLY to the two signing
/// steps in `release.yml`, never at job scope, never to other steps, and never
/// in the pull-request rehearsal workflow.
pub fn signing_secrets_scoped(release_text: &str, rehearsal_text: &str) -> Vec<String> {
    let mut problems = Vec::new();

    for job in ["detect", "build-macos", "package"] {
        let Some(lines) = job_lines(release_text, job) else {
            continue;
        };
        let (header, steps) = split_job(&lines);
        for line in &header {
            if mentions_signing_secret(line) {
                problems.push(format!(
                    "release.yml, job `{}` header exposes signing secret (`{}`); pass signing secrets only to the two signing steps",
                    job, line
                ));
            }
        }
        let step_map: HashMap<String, Vec<String>> = steps.iter().cloned().collect();
        if job == "package" {
            for &sign_step in SIGNING_STEPS {
                match step_map.get(sign_step) {
                    None => problems.push(format!(
                        "release.yml, job `package` is missing signing step `{}`",
                        sign_step
                    )),
                    Some(body) => {
                        if !body.iter().any(|l| l == "env:") {
                            problems.push(format!(
                                "release.yml, step `{}` has no `env:` block for signing secrets",
                                sign_step
                            ));
                        }
                        for &expected in SIGNING_SECRET_ENV_LINES {
                            if !body.iter().any(|l| l == expected) {
                                problems.push(format!(
                                    "release.yml, step `{}` is missing `{}`",
                                    sign_step, expected
                                ));
                            }
                        }
                    }
                }
            }
        }
        for (title, body) in &steps {
            let allowed = job == "package" && SIGNING_STEPS.contains(&title.as_str());
            if !allowed {
                for line in body {
                    if mentions_signing_secret(line) {
                        problems.push(format!(
                            "release.yml, job `{}`, step `{}` sees signing secret (`{}`); no step other than the two signing steps may see them",
                            job, title, line
                        ));
                    }
                }
            }
        }
    }

    for job in ["build", "package"] {
        let Some(lines) = job_lines(rehearsal_text, job) else {
            continue;
        };
        let (header, steps) = split_job(&lines);
        for line in &header {
            if mentions_signing_secret(line) {
                problems.push(format!(
                    "the rehearsal, job `{}` header references signing secret (`{}`)",
                    job, line
                ));
            }
        }
        for (title, body) in &steps {
            for line in body {
                if mentions_signing_secret(line) {
                    problems.push(format!(
                        "the rehearsal, job `{}`, step `{}` references signing secret (`{}`)",
                        job, title, line
                    ));
                }
            }
        }
    }

    problems
}

/// Ensures release.yml narrows top-level permissions to `contents: read`,
/// pins every `uses:` line to a 40-char commit SHA with `# vX.Y.Z`, and runs
/// no unpinned Homebrew installs in either workflow.
pub fn workflow_hardened(release_text: &str, rehearsal_text: &str) -> Vec<String> {
    let mut problems = Vec::new();

    let before_jobs = release_text
        .split("\njobs:\n")
        .next()
        .unwrap_or(release_text);
    let mut top_perms: Vec<&str> = Vec::new();
    let mut in_perms = false;
    for line in before_jobs.lines() {
        if line == "permissions:" {
            in_perms = true;
            continue;
        }
        if in_perms {
            if line.starts_with("  ") {
                let trimmed = line.trim();
                if !trimmed.is_empty() && !trimmed.starts_with('#') {
                    top_perms.push(trimmed);
                }
            } else if !line.trim().is_empty() {
                in_perms = false;
            }
        }
    }
    if top_perms != ["contents: read"] {
        problems.push(format!(
            "release.yml top-level permissions = {:?}, want [\"contents: read\"]",
            top_perms
        ));
    }

    if let Some(build_lines) = job_lines(release_text, "build-macos") {
        let (header, _) = split_job(&build_lines);
        if header.iter().any(|l| l.contains("contents: write")) {
            problems
                .push("release.yml job `build-macos` must not grant `contents: write`".to_string());
        }
    }

    for (lineno, raw_line) in release_text.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        let after_dash = trimmed.strip_prefix("- ").unwrap_or(trimmed).trim_start();
        if let Some(after_uses) = after_dash.strip_prefix("uses:") {
            let spec = after_uses.trim_start();
            let pinned = spec.split_once('@').is_some_and(|(action, rest)| {
                !action.is_empty()
                    && !action.chars().any(char::is_whitespace)
                    && rest.len() > 40
                    && rest[..40]
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                    && {
                        let tail = rest[40..].trim_start();
                        tail.len() < rest[40..].len()
                            && tail
                                .strip_prefix('#')
                                .is_some_and(|c| c.trim_start().starts_with('v'))
                    }
            });
            if !pinned {
                problems.push(format!(
                    "release.yml:{} `uses:` must be pinned to a 40-char SHA with `# vX.Y.Z`: `{}`",
                    lineno + 1,
                    trimmed
                ));
            }
        }
    }

    for (label, text) in [
        ("release.yml", release_text),
        ("the rehearsal", rehearsal_text),
    ] {
        for (lineno, raw_line) in text.lines().enumerate() {
            let trimmed = raw_line.trim();
            if trimmed.starts_with('#') {
                continue;
            }
            if trimmed.contains("brew install") || trimmed.contains("create-dmg") {
                problems.push(format!(
                    "{}:{} runs unpinned Homebrew/create-dmg (`{}`); build DMGs with `/usr/bin/hdiutil`",
                    label,
                    lineno + 1,
                    trimmed
                ));
            }
        }
        problems.extend(no_expressions_in_run_blocks(label, text));
    }

    problems
}

/// Ensures no `run:` block in `text` contains a `${{ ... }}` expression (use `env:` instead).
pub fn no_expressions_in_run_blocks(label: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut in_run_indent: Option<usize> = None;

    for (lineno, raw_line) in text.lines().enumerate() {
        let trimmed = raw_line.trim();
        let indent = raw_line.len() - raw_line.trim_start().len();

        if let Some(r_indent) = in_run_indent {
            if trimmed.is_empty() {
                continue;
            }
            if indent > r_indent {
                if raw_line.contains("${{") {
                    problems.push(format!(
                        "{}:{} contains `${{{{` inside a `run:` block (`{}`); pass via `env:` instead",
                        label,
                        lineno + 1,
                        trimmed
                    ));
                }
                continue;
            }
            in_run_indent = None;
        }

        if trimmed.starts_with('#') {
            continue;
        }
        let after_dash = trimmed.strip_prefix("- ").unwrap_or(trimmed).trim_start();
        if let Some(after_run) = after_dash.strip_prefix("run:") {
            let spec = after_run.trim();
            if spec.starts_with('|') || spec.starts_with('>') {
                in_run_indent = Some(indent);
            } else if !spec.is_empty() && spec.contains("${{") {
                problems.push(format!(
                    "{}:{} contains `${{{{` inside a `run:` block (`{}`); pass via `env:` instead",
                    label,
                    lineno + 1,
                    trimmed
                ));
            }
        }
    }

    problems
}

/// Extracts every `verify_toolchain() { ... }` function block verbatim, stripping
/// only the opening line's leading indentation from each line.
pub fn extract_verify_toolchain_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut active: Option<(String, Vec<String>)> = None;

    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        let indent = raw_line.len() - raw_line.trim_start().len();

        if let Some((ref prefix, ref mut lines)) = active {
            let stripped = raw_line.strip_prefix(prefix.as_str()).unwrap_or(raw_line);
            lines.push(stripped.to_string());
            if trimmed == "}" && indent == prefix.len() {
                blocks.push(lines.join("\n"));
                active = None;
            }
            continue;
        }

        if trimmed == "verify_toolchain() {" {
            let prefix = raw_line[..indent].to_string();
            active = Some((prefix, vec!["verify_toolchain() {".to_string()]));
        }
    }

    blocks
}

/// Ensures `verify_toolchain` is identical byte-for-byte across
/// `.github/actions/rust-cache-dir/action.yml`, `release.yml`, and the rehearsal,
/// and probes with `--edition 2021 --target "${RUST_TARGET}"`.
pub fn verify_toolchain_in_sync(
    action_text: &str,
    release_text: &str,
    rehearsal_text: &str,
) -> Vec<String> {
    let mut problems = Vec::new();

    let action_blocks = extract_verify_toolchain_blocks(action_text);
    if action_blocks.len() != 1 {
        problems.push(format!(
            ".github/actions/rust-cache-dir/action.yml: expected 1 verify_toolchain block, found {}",
            action_blocks.len()
        ));
        return problems;
    }
    let canonical = &action_blocks[0];
    if !canonical.contains("--edition 2021 --target \"${RUST_TARGET}\"") {
        problems.push(
            ".github/actions/rust-cache-dir/action.yml: verify_toolchain must probe with `--edition 2021 --target \"${RUST_TARGET}\"`"
                .to_string(),
        );
    }

    for (label, text, want_count) in [
        ("release.yml", release_text, 2usize),
        ("the rehearsal", rehearsal_text, 2usize),
    ] {
        let blocks = extract_verify_toolchain_blocks(text);
        if blocks.len() != want_count {
            problems.push(format!(
                "{}: expected {} verify_toolchain blocks, found {}",
                label,
                want_count,
                blocks.len()
            ));
            continue;
        }
        for (idx, block) in blocks.iter().enumerate() {
            if block != canonical {
                let want_lines: Vec<String> = canonical.lines().map(str::to_string).collect();
                let got_lines: Vec<String> = block.lines().map(str::to_string).collect();
                let diff = unified_diff(
                    &want_lines,
                    &got_lines,
                    "rust-cache-dir/action.yml",
                    &format!("{}#{}", label, idx + 1),
                );
                problems.push(format!(
                    "{} verify_toolchain #{} differs from .github/actions/rust-cache-dir/action.yml:\n{}",
                    label,
                    idx + 1,
                    diff
                ));
            }
        }
    }

    problems
}

/// Runs the extracted `verify_toolchain` bash function under `if verify_toolchain`
/// (where `set -e` is disabled) to prove it fails closed on `mktemp`, `printf`,
/// `rustc`, and `cargo` errors, and succeeds on a valid toolchain probe.
pub fn test_verify_toolchain_bash(verify_fn: &str) -> Vec<String> {
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    let mut problems = Vec::new();
    let base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let root = base.join("verify-toolchain-bash");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create verify-toolchain-bash tmpdir");

    let write_exe = |path: &Path, body: &str| {
        fs::write(path, body).expect("write exe");
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod exe");
    };

    let has_probe_leftover = |dir: &Path| -> bool {
        fs::read_dir(dir).ok().is_some_and(|entries| {
            entries
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("rust-probe."))
        })
    };

    let run_case = |case_dir: &Path,
                    path_env: &str,
                    extra_setup: &str,
                    toolchain_dir: &Path,
                    runner_temp: &Path| {
        let script = format!(
            "{verify_fn}\n{extra_setup}\nrc=0\nif verify_toolchain; then\n  rc=0\nelse\n  rc=$?\nfi\nexit \"$rc\"\n"
        );
        Command::new("/bin/bash")
            .arg("-euo")
            .arg("pipefail")
            .arg("-c")
            .arg(&script)
            .current_dir(case_dir)
            .env("PATH", path_env)
            .env("TOOLCHAIN_DIR", toolchain_dir)
            .env("RUNNER_TEMP", runner_temp)
            .env("RUST_TARGET", "x86_64-apple-darwin")
            .output()
            .expect("run /bin/bash")
    };

    // Case 1: failing mktemp must return 1 immediately and never attempt probe.rs redirection or rustc.
    {
        let cdir = root.join("case-mktemp-fail");
        let fake_bin = cdir.join("fake-bin");
        let tc_bin = cdir.join("toolchain/bin");
        let rtmp = cdir.join("runner-temp");
        fs::create_dir_all(&fake_bin).unwrap();
        fs::create_dir_all(&tc_bin).unwrap();
        fs::create_dir_all(&rtmp).unwrap();
        let rustc_marker = cdir.join("rustc-was-called");
        write_exe(&fake_bin.join("mktemp"), "#!/bin/sh\nexit 1\n");
        write_exe(
            &tc_bin.join("rustc"),
            &format!("#!/bin/sh\n: > \"{}\"\nexit 0\n", rustc_marker.display()),
        );
        write_exe(&tc_bin.join("cargo"), "#!/bin/sh\nexit 0\n");
        let out = run_case(
            &cdir,
            &format!("{}:/usr/bin:/bin", fake_bin.display()),
            "",
            &cdir.join("toolchain"),
            &rtmp,
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        if out.status.code() != Some(1) {
            problems.push(format!(
                "verify_toolchain bash test (failing mktemp): expected exit 1, got {:?} (stderr: {})",
                out.status.code(),
                stderr
            ));
        }
        if stderr.contains("probe.rs") {
            problems.push(format!(
                "verify_toolchain bash test (failing mktemp): fell through to probe.rs after mktemp failed (stderr: {})",
                stderr.trim()
            ));
        }
        if rustc_marker.exists() {
            problems.push(
                "verify_toolchain bash test (failing mktemp): rustc ran after mktemp failed"
                    .to_string(),
            );
        }
    }

    // Case 2: failing printf must return 1 and clean up probe_dir.
    {
        let cdir = root.join("case-printf-fail");
        let tc_bin = cdir.join("toolchain/bin");
        let rtmp = cdir.join("runner-temp");
        fs::create_dir_all(&tc_bin).unwrap();
        fs::create_dir_all(&rtmp).unwrap();
        write_exe(&tc_bin.join("rustc"), "#!/bin/sh\nexit 0\n");
        write_exe(&tc_bin.join("cargo"), "#!/bin/sh\nexit 0\n");
        let out = run_case(
            &cdir,
            "/usr/bin:/bin",
            "printf() { return 1; }",
            &cdir.join("toolchain"),
            &rtmp,
        );
        if out.status.code() != Some(1) {
            problems.push(format!(
                "verify_toolchain bash test (failing printf): expected exit 1, got {:?}",
                out.status.code()
            ));
        }
        if has_probe_leftover(&rtmp) {
            problems.push(
                "verify_toolchain bash test (failing printf): left rust-probe directory behind"
                    .to_string(),
            );
        }
    }

    // Case 3: happy path validates rustc flags and cleans up probe_dir.
    {
        let cdir = root.join("case-happy");
        let tc_bin = cdir.join("toolchain/bin");
        let rtmp = cdir.join("runner-temp");
        fs::create_dir_all(&tc_bin).unwrap();
        fs::create_dir_all(&rtmp).unwrap();
        write_exe(
            &tc_bin.join("rustc"),
            "#!/bin/sh\nset -eu\n[ \"$1\" = \"--edition\" ] && [ \"$2\" = \"2021\" ] && [ \"$3\" = \"--target\" ] && [ \"$4\" = \"x86_64-apple-darwin\" ] && [ -r \"$5\" ] && [ \"$6\" = \"-o\" ]\n: > \"$7\"\n",
        );
        write_exe(
            &tc_bin.join("cargo"),
            "#!/bin/sh\n[ \"$1\" = \"--version\" ]\n",
        );
        let out = run_case(&cdir, "/usr/bin:/bin", "", &cdir.join("toolchain"), &rtmp);
        if out.status.code() != Some(0) {
            problems.push(format!(
                "verify_toolchain bash test (happy path): expected exit 0, got {:?} (stderr: {})",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        if has_probe_leftover(&rtmp) {
            problems.push(
                "verify_toolchain bash test (happy path): left rust-probe directory behind"
                    .to_string(),
            );
        }
    }

    // Case 4: failing rustc returns 1 and cleans up probe_dir.
    {
        let cdir = root.join("case-rustc-fail");
        let tc_bin = cdir.join("toolchain/bin");
        let rtmp = cdir.join("runner-temp");
        fs::create_dir_all(&tc_bin).unwrap();
        fs::create_dir_all(&rtmp).unwrap();
        write_exe(&tc_bin.join("rustc"), "#!/bin/sh\nexit 1\n");
        write_exe(&tc_bin.join("cargo"), "#!/bin/sh\nexit 0\n");
        let out = run_case(&cdir, "/usr/bin:/bin", "", &cdir.join("toolchain"), &rtmp);
        if out.status.code() != Some(1) {
            problems.push(format!(
                "verify_toolchain bash test (failing rustc): expected exit 1, got {:?}",
                out.status.code()
            ));
        }
        if has_probe_leftover(&rtmp) {
            problems.push(
                "verify_toolchain bash test (failing rustc): left rust-probe directory behind"
                    .to_string(),
            );
        }
    }

    // Case 5: failing cargo returns 1 and cleans up probe_dir.
    {
        let cdir = root.join("case-cargo-fail");
        let tc_bin = cdir.join("toolchain/bin");
        let rtmp = cdir.join("runner-temp");
        fs::create_dir_all(&tc_bin).unwrap();
        fs::create_dir_all(&rtmp).unwrap();
        write_exe(&tc_bin.join("rustc"), "#!/bin/sh\nexit 0\n");
        write_exe(&tc_bin.join("cargo"), "#!/bin/sh\nexit 1\n");
        let out = run_case(&cdir, "/usr/bin:/bin", "", &cdir.join("toolchain"), &rtmp);
        if out.status.code() != Some(1) {
            problems.push(format!(
                "verify_toolchain bash test (failing cargo): expected exit 1, got {:?}",
                out.status.code()
            ));
        }
        if has_probe_leftover(&rtmp) {
            problems.push(
                "verify_toolchain bash test (failing cargo): left rust-probe directory behind"
                    .to_string(),
            );
        }
    }

    problems
}

/// Problems where a job reads SwiftPM's checkouts and never fetched them.
pub fn reads_only_what_it_fetched(text: &str, name: &str, jobs: &[&str]) -> Vec<String> {
    let mut problems = Vec::new();
    for &job in jobs {
        let Some(lines) = job_lines(text, job) else {
            continue;
        };
        let mut fetched = false;
        for (title, body) in split_job(&lines).1 {
            for line in body {
                if FETCHES.iter().any(|f| line.starts_with(f)) {
                    fetched = true;
                } else if line.contains(CHECKOUTS) && !fetched {
                    problems.push(format!(
                        "{}, job `{}`, step `{}` reads {}, which nothing in \
                        that job has fetched: run `swift package resolve` first",
                        name, job, title, CHECKOUTS
                    ));
                    break;
                }
            }
        }
    }
    problems
}

/// The release stays a draft until every file is on it (#5718). v1.55.0 was
/// published, empty and marked Latest, when a build leg never got a runner:
/// `detect` created the public release before anything was built, and every
/// later push saw the tag and called it released. So: `detect` creates the
/// release only as a draft, `detect` looks at the release (draft? tool ZIP
/// there?) rather than at the tag alone, and `package` publishes only after
/// it uploads.
pub fn release_stays_draft_until_files(release_text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let steps_of = |job: &str| job_lines(release_text, job).map(|l| split_job(&l).1);
    let Some(detect) = steps_of("detect") else {
        return vec!["release.yml: has no job `detect`".to_string()];
    };
    let creates: Vec<&String> = detect
        .iter()
        .flat_map(|(_, body)| body.iter())
        .filter(|l| l.contains("gh release create"))
        .collect();
    if creates.is_empty() {
        problems.push("release.yml, job `detect`: no `gh release create`".to_string());
    }
    for line in &creates {
        if !line.contains("--draft") {
            problems.push(format!(
                "release.yml, job `detect`: `{}` publishes before anything is built; create it with --draft (#5718)",
                line
            ));
        }
    }
    if !detect
        .iter()
        .flat_map(|(_, body)| body.iter())
        .any(|l| l.contains("isDraft"))
    {
        problems.push(
            "release.yml, job `detect`: decides \"already released\" without looking at whether the release is still a draft (#5718)"
                .to_string(),
        );
    }
    let Some(package) = steps_of("package") else {
        problems.push("release.yml: has no job `package`".to_string());
        return problems;
    };
    let at = |title: &str| package.iter().position(|(t, _)| t == title);
    match (at("Upload release assets"), at("Publish the release")) {
        (Some(upload), Some(publish)) if upload < publish => {
            if !package[publish].1.iter().any(|l| l.contains("gh release edit") && l.contains("--draft=false")) {
                problems.push(
                    "release.yml, job `package`, step `Publish the release`: no `gh release edit ... --draft=false`".to_string(),
                );
            }
        }
        (Some(_), Some(_)) => problems.push(
            "release.yml, job `package`: `Publish the release` runs before `Upload release assets` (#5718)".to_string(),
        ),
        _ => problems.push(
            "release.yml, job `package`: needs `Upload release assets` and then `Publish the release` (#5718)".to_string(),
        ),
    }
    // The cask is updated in a job of its own, so a later run retries it once
    // the release is finished; inside `package` a failed tap push was lost.
    if at("Update Homebrew Cask").is_some() {
        problems.push(
            "release.yml, job `package`: updates the Homebrew cask itself; that belongs in the `cask` job, which is retried".to_string(),
        );
    }
    match job_lines(release_text, "cask") {
        Some(lines)
            if lines.iter().any(|l| l.contains("needs: [detect, package]"))
                && lines.iter().any(|l| l.contains("needs.detect.outputs.released")) => {}
        _ => problems.push(
            "release.yml: no `cask` job that runs after `package`, and again when `detect` finds the release finished".to_string(),
        ),
    }
    problems
}

/// Every [`MIRROR_EXPORTS`] pair is one of Vitruvian Code's `extra_exports`
/// in copy.bara.sky (`"packages/x": "x"`), so the mirror really has the folder
/// release.yml names.
pub fn mirror_exports_match_copybara(sky_text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for (here, mirror) in MIRROR_EXPORTS {
        let entry = format!(
            "\"{}\": \"{}\"",
            here.trim_end_matches('/'),
            mirror.trim_end_matches('/')
        );
        if !sky_text.contains(&entry) {
            problems.push(format!(
                "the rehearsal maps {here} to the mirror's {mirror}, but copy.bara.sky's \
                extra_exports has no {entry}: the mirror would not have that folder"
            ));
        }
    }
    problems
}

fn run_self_tests() {
    // MIRROR_EXPORTS: a step naming an exported package matches across the
    // two files, and a pair missing from copy.bara.sky is caught.
    {
        let release = vec!["rustc --crate-name script_env script-env/src/lib.rs".to_string()];
        let rehearsal =
            vec!["rustc --crate-name script_env packages/script-env/src/lib.rs".to_string()];
        assert_eq!(normalise(&release, false), normalise(&rehearsal, true));
        let sky_with = "\"extra_exports\": {\n    \"packages/script-env\": \"script-env\",\n}";
        assert!(mirror_exports_match_copybara(sky_with).is_empty());
        assert_eq!(
            mirror_exports_match_copybara("\"extra_exports\": {}").len(),
            1
        );
    }
    // 0. release_stays_draft_until_files: a draft created in detect and
    //    published after the upload passes; the v1.55.0 shape does not.
    let draft_wf = "\
jobs:
  detect:
    steps:
      - id: detect
        run: |
          gh release view \"v$V\" --json isDraft,assets
      - name: Tag
        run: |
          gh release create \"v$V\" --title \"v$V\" --generate-notes --draft --verify-tag
  package:
    steps:
      - name: Upload release assets
        run: |
          gh release upload \"$TAG\" \"$f\" --clobber
      - name: Publish the release
        run: |
          gh release edit \"$TAG\" --draft=false --latest
  cask:
    needs: [detect, package]
    if: always() && needs.detect.outputs.released != ''
";
    assert_eq!(
        release_stays_draft_until_files(draft_wf),
        Vec::<String>::new()
    );
    let v1_55_0 = draft_wf
        .replace(" --draft --verify-tag", "")
        .replace("--json isDraft,assets", "");
    let errs = release_stays_draft_until_files(&v1_55_0);
    assert_eq!(errs.len(), 2, "{:?}", errs);
    assert!(errs[0].contains("publishes before anything is built"));
    assert!(errs[1].contains("still a draft"));
    let publish_first = "\
jobs:
  detect:
    steps:
      - id: detect
        run: |
          gh release view \"v$V\" --json isDraft,assets
      - name: Tag
        run: |
          gh release create \"v$V\" --draft
  package:
    steps:
      - name: Publish the release
        run: |
          gh release edit \"$TAG\" --draft=false --latest
      - name: Upload release assets
        run: |
          gh release upload \"$TAG\" \"$f\" --clobber
  cask:
    needs: [detect, package]
    if: always() && needs.detect.outputs.released != ''
";
    let errs = release_stays_draft_until_files(publish_first);
    assert_eq!(errs.len(), 1, "{:?}", errs);
    assert!(errs[0].contains("runs before `Upload release assets`"));
    // The cask step back inside `package`, with no `cask` job: the lost retry.
    let cask_in_package = draft_wf
        .replace(
            "  cask:\n    needs: [detect, package]\n    if: always() && needs.detect.outputs.released != ''\n",
            "",
        )
        .replace(
            "      - name: Publish the release",
            "      - name: Update Homebrew Cask\n        run: git push\n      - name: Publish the release",
        );
    let errs = release_stays_draft_until_files(&cask_in_package);
    assert_eq!(errs.len(), 2, "{:?}", errs);
    assert!(errs[0].contains("belongs in the `cask` job"));
    assert!(errs[1].contains("no `cask` job"));

    // 1. normalise strips package prefix, retention-days, action SHA pins, and VERSION
    let raw = vec![
        "uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2"
            .to_string(),
        "uses: actions/download-artifact@v8.1.0".to_string(),
        "retention-days: 1".to_string(),
        "cd apps/desktop/vitruvian-code/macos".to_string(),
        "VERSION=\"0.0.0-rehearsal\"".to_string(),
    ];
    let norm = normalise(&raw, true);
    assert_eq!(
        norm,
        vec![
            "uses: actions/upload-artifact@v7",
            "uses: actions/download-artifact@v8",
            "cd macos",
            "VERSION=\"<version>\"",
        ]
    );

    // 2. reads_only_what_it_fetched catches reading .build/checkouts without swift build/resolve
    let bad_wf = "\
jobs:
  package:
    runs-on: macos-15
    steps:
      - name: Grab dependency
        run: |
          cp .build/checkouts/foo/bar /tmp/
";
    let errs = reads_only_what_it_fetched(bad_wf, "release.yml", &["package"]);
    assert_eq!(errs.len(), 1);
    assert!(errs[0].contains("reads .build/checkouts, which nothing in that job has fetched"));

    let good_wf = "\
jobs:
  package:
    runs-on: macos-15
    steps:
      - name: Resolve
        run: |
          swift package resolve
      - name: Grab dependency
        run: |
          cp .build/checkouts/foo/bar /tmp/
";
    assert!(reads_only_what_it_fetched(good_wf, "release.yml", &["package"]).is_empty());

    // 3. signing_secrets_scoped rejects job-level or non-signing-step exposure
    let leaked_job_wf = "\
jobs:
  package:
    runs-on: macos-15
    env:
      VITRUVIAN_SIGNING_CERT_P12: ${{ secrets.VITRUVIAN_SIGNING_CERT_P12 }}
    steps:
      - name: Sign and notarize apps and tool
        env:
          VITRUVIAN_SIGNING_CERT_P12: ${{ secrets.VITRUVIAN_SIGNING_CERT_P12 }}
          VITRUVIAN_SIGNING_CERT_PASSWORD: ${{ secrets.VITRUVIAN_SIGNING_CERT_PASSWORD }}
          VITRUVIAN_NOTARY_API_KEY_P8: ${{ secrets.VITRUVIAN_NOTARY_API_KEY_P8 }}
          VITRUVIAN_NOTARY_KEY_ID: ${{ secrets.VITRUVIAN_NOTARY_KEY_ID }}
          VITRUVIAN_NOTARY_ISSUER_ID: ${{ secrets.VITRUVIAN_NOTARY_ISSUER_ID }}
        run: scripts/sign-and-notarize.sh apps --macho /tmp/tool
      - name: Sign and notarize DMGs
        env:
          VITRUVIAN_SIGNING_CERT_P12: ${{ secrets.VITRUVIAN_SIGNING_CERT_P12 }}
          VITRUVIAN_SIGNING_CERT_PASSWORD: ${{ secrets.VITRUVIAN_SIGNING_CERT_PASSWORD }}
          VITRUVIAN_NOTARY_API_KEY_P8: ${{ secrets.VITRUVIAN_NOTARY_API_KEY_P8 }}
          VITRUVIAN_NOTARY_KEY_ID: ${{ secrets.VITRUVIAN_NOTARY_KEY_ID }}
          VITRUVIAN_NOTARY_ISSUER_ID: ${{ secrets.VITRUVIAN_NOTARY_ISSUER_ID }}
        run: scripts/sign-and-notarize.sh dmgs foo.dmg
      - name: Check the apps
        env:
          VITRUVIAN_NOTARY_KEY_ID: ${{ secrets.VITRUVIAN_NOTARY_KEY_ID }}
        run: echo check
";
    let secret_errs = signing_secrets_scoped(leaked_job_wf, "jobs:\n  package:\n    steps:\n");
    assert_eq!(
        secret_errs.len(),
        2,
        "expected job-header and step leaks: {:?}",
        secret_errs
    );

    // 4. workflow_hardened rejects workflow-level write permissions, unpinned actions, and brew install
    let unhardened_wf = "\
permissions:
  contents: write
jobs:
  package:
    steps:
      - uses: actions/checkout@v7
      - run: brew install create-dmg
";
    let hard_errs = workflow_hardened(unhardened_wf, "");
    assert_eq!(hard_errs.len(), 3, "got: {:?}", hard_errs);

    // 5. no_expressions_in_run_blocks rejects ${{ ... }} inside run: blocks and allows env:
    let expr_bad = "\
jobs:
  p:
    steps:
      - name: Bad
        run: |
          V=\"${{ needs.detect.outputs.version }}\"
      - name: Good
        env:
          V: ${{ needs.detect.outputs.version }}
        run: |
          echo \"$V\"
";
    assert_eq!(no_expressions_in_run_blocks("test", expr_bad).len(), 1);

    // 6. verify_toolchain_in_sync catches a one-character diff
    let canonical_fn = "        verify_toolchain() {\n          \"${TOOLCHAIN_DIR}/bin/rustc\" --edition 2021 --target \"${RUST_TARGET}\"\n        }\n";
    let two_copies = format!("{canonical_fn}\n{canonical_fn}");
    assert!(verify_toolchain_in_sync(canonical_fn, &two_copies, &two_copies).is_empty());
    let tweaked = two_copies.replacen("--edition 2021", "--edition 2024", 1);
    assert_eq!(
        verify_toolchain_in_sync(canonical_fn, &tweaked, &two_copies).len(),
        1
    );

    // 7. per_mac_tool_zips_ok fails when missing step or lipo -thin, passes when complete
    let missing_per_mac_wf = "\
jobs:
  package:
    steps:
      - name: Sign and notarize apps and tool
        run: echo sign
      - name: Free disk space before the DMGs
        run: rm -rf /tmp/arm64
      - name: Zip the tool's folder
        run: echo zip
";
    assert_eq!(
        per_mac_tool_zips_ok(missing_per_mac_wf, "test", "package").len(),
        1
    );

    let bad_per_mac_wf = "\
jobs:
  package:
    steps:
      - name: Sign and notarize apps and tool
        run: echo sign
      - name: Free disk space before the DMGs
        run: rm -rf /tmp/arm64
      - name: Zip the tool's folder
        run: echo zip
      - name: Zip the per-Mac tool folders
        run: |
          for arch in arm64 x86_64; do
            echo \"$arch\"
          done
";
    assert!(!per_mac_tool_zips_ok(bad_per_mac_wf, "test", "package").is_empty());

    let good_per_mac_wf = "\
jobs:
  package:
    steps:
      - name: Sign and notarize apps and tool
        run: echo sign
      - name: Free disk space before the DMGs
        run: rm -rf /tmp/arm64
      - name: Zip the tool's folder
        run: |
          set -euo pipefail
          max_bytes=268435456
          max_items=10000
          folder=\"/tmp/tool/vitruvian-code\"
          folder_bytes=\"$(find \"$folder\" -type f -exec stat -f %z {} + | awk '{s+=$1} END {print s+0}')\"
          folder_items=\"$(find \"$folder\" -mindepth 1 | wc -l | tr -d ' ')\"
          if [ \"$folder_bytes\" -gt \"$max_bytes\" ]; then
            exit 1
          fi
          if [ \"$folder_items\" -gt \"$max_items\" ]; then
            exit 1
          fi
          (cd \"$folder\" && zip -r -X \"${GITHUB_WORKSPACE}/${asset}\" .)
      - name: Zip the per-Mac tool folders
        run: |
          set -euo pipefail
          max_bytes=268435456
          max_items=10000
          for arch in arm64 x86_64; do
            folder=\"/tmp/tool-${arch}/vitruvian-code\"
            lipo /tmp/universal/vitruvian-code-tool -thin \"$arch\" -output \"$folder/bin/tool\"
            lipo /tmp/universal/tool-node -thin \"$arch\" -output \"$folder/bin/node\"
            \"$RUNNER_TEMP/check-packaged-app\" --tool-folder \"$folder\" \"$arch\"
            folder_bytes=\"$(find \"$folder\" -type f -exec stat -f %z {} + | awk '{s+=$1} END {print s+0}')\"
            folder_items=\"$(find \"$folder\" -mindepth 1 | wc -l | tr -d ' ')\"
            if [ \"$folder_bytes\" -gt \"$max_bytes\" ]; then
              exit 1
            fi
            if [ \"$folder_items\" -gt \"$max_items\" ]; then
              exit 1
            fi
            asset=\"vitruvian-code-tool-${VERSION}-${arch}.zip\"
            (cd \"$folder\" && zip -r -X \"${GITHUB_WORKSPACE}/${asset}\" .)
            shasum -a 256 \"$asset\" > \"$asset.sha256\"
            if [ \"$size\" -gt \"$max_bytes\" ]; then
              exit 1
            fi
          done
";
    assert!(
        per_mac_tool_zips_ok(good_per_mac_wf, "test", "package").is_empty(),
        "unexpected problems: {:?}",
        per_mac_tool_zips_ok(good_per_mac_wf, "test", "package")
    );

    let no_set_euo = good_per_mac_wf.replacen("          set -euo pipefail\n", "", 2);
    assert!(
        !per_mac_tool_zips_ok(&no_set_euo, "test", "package").is_empty(),
        "must reject missing set -euo pipefail"
    );

    let no_zip_cap = good_per_mac_wf.replacen(
        "            if [ \"$size\" -gt \"$max_bytes\" ]; then\n              exit 1\n            fi\n",
        "",
        1,
    );
    assert!(
        !per_mac_tool_zips_ok(&no_zip_cap, "test", "package").is_empty(),
        "must reject missing zip cap check"
    );

    let no_exit_1_in_cap = good_per_mac_wf.replacen(
        "            if [ \"$size\" -gt \"$max_bytes\" ]; then\n              exit 1\n            fi\n",
        "            if [ \"$size\" -gt \"$max_bytes\" ]; then\n              echo too big\n            fi\n",
        1,
    );
    assert!(
        !per_mac_tool_zips_ok(&no_exit_1_in_cap, "test", "package").is_empty(),
        "must reject cap guard without exit 1"
    );

    let no_folder_items_guard = good_per_mac_wf.replacen(
        "          if [ \"$folder_items\" -gt \"$max_items\" ]; then\n            exit 1\n          fi\n",
        "",
        1,
    );
    assert!(
        !per_mac_tool_zips_ok(&no_folder_items_guard, "test", "package").is_empty(),
        "must reject missing folder items guard"
    );

    // 8. rehearsal_tool_folder_check_ok rejects missing per-arch zips or validate
    let bad_rehearsal_check = "\
jobs:
  package:
    steps:
      - name: Check the tool's folder
        run: |
          set -euo pipefail
          ditto -x -k \"vitruvian-code-tool-${VERSION}.zip\" \"$RUNNER_TEMP/tool\"
          lipo -archs \"$RUNNER_TEMP/tool/bin/node\"
          codesign --verify --strict \"$RUNNER_TEMP/tool/bin/node\"
";
    assert!(!rehearsal_tool_folder_check_ok(bad_rehearsal_check).is_empty());

    let good_rehearsal_check = "\
jobs:
  package:
    steps:
      - name: Check the tool's folder
        run: |
          set -euo pipefail
          swift build --package-path \"$sdk\" --product vitruvian-tool
          cargo +1.98.1 build --locked --release --manifest-path packages/vitruvian-sdk/verification/Cargo.toml --bin conformance
          entries=(
            \"all|vitruvian-code-tool-${VERSION}.zip|arm64 x86_64|yes\"
            \"arm64|vitruvian-code-tool-${VERSION}-arm64.zip|arm64|yes\"
            \"x86_64|vitruvian-code-tool-${VERSION}-x86_64.zip|x86_64|no\"
          )
          for entry in \"${entries[@]}\"; do
            ditto -x -k \"$zip\" \"$dir\"
            tool_archs=\"$(lipo -archs \"$dir/bin/tool\" | tr ' ' '\\n' | awk 'NF' | sort | paste -sd' ' -)\"
            node_archs=\"$(lipo -archs \"$dir/bin/node\" | tr ' ' '\\n' | awk 'NF' | sort | paste -sd' ' -)\"
            codesign --verify --strict \"$dir/bin/node\"
            codesign --verify --strict \"$dir/bin/tool\"
            \"$vitruvian_tool\" validate \"$dir\"
          done
";
    assert!(
        rehearsal_tool_folder_check_ok(good_rehearsal_check).is_empty(),
        "unexpected problems: {:?}",
        rehearsal_tool_folder_check_ok(good_rehearsal_check)
    );
}

fn main() -> ExitCode {
    run_self_tests();

    let argv: Vec<String> = std::env::args().collect();
    if argv.len() != 5 {
        print!("{}", DOC);
        return ExitCode::from(2);
    }
    let release_text = fs::read_to_string(&argv[1]).expect("read release workflow");
    let rehearsal_text = fs::read_to_string(&argv[2]).expect("read rehearsal workflow");
    let action_text = fs::read_to_string(&argv[3]).expect("read rust-cache-dir action");
    let sky_text = fs::read_to_string(&argv[4]).expect("read copy.bara.sky");

    let release_jobs: Vec<&str> = JOBS.iter().map(|&(rel, _)| rel).collect();
    let rehearsal_jobs: Vec<&str> = JOBS.iter().map(|&(_, reh)| reh).collect();

    let mut problems = Vec::new();
    problems.extend(mirror_exports_match_copybara(&sky_text));
    problems.extend(looked_at_what_matters(&release_text));
    problems.extend(release_stays_draft_until_files(&release_text));
    problems.extend(per_mac_tool_zips_ok(
        &release_text,
        "release.yml",
        "package",
    ));
    problems.extend(per_mac_tool_zips_ok(
        &rehearsal_text,
        "the rehearsal",
        "package",
    ));
    problems.extend(rehearsal_tool_folder_check_ok(&rehearsal_text));
    problems.extend(workflow_hardened(&release_text, &rehearsal_text));
    problems.extend(signing_secrets_scoped(&release_text, &rehearsal_text));
    problems.extend(compare(&release_text, &rehearsal_text));
    problems.extend(reads_only_what_it_fetched(
        &release_text,
        "release.yml",
        &release_jobs,
    ));
    problems.extend(reads_only_what_it_fetched(
        &rehearsal_text,
        "the rehearsal",
        &rehearsal_jobs,
    ));
    problems.extend(verify_toolchain_in_sync(
        &action_text,
        &release_text,
        &rehearsal_text,
    ));
    if let Some(verify_fn) = extract_verify_toolchain_blocks(&action_text).first() {
        problems.extend(test_verify_toolchain_bash(verify_fn));
    }

    if !problems.is_empty() {
        println!(
            "The release ({}) and its rehearsal ({}) are out of step:\n",
            argv[1], argv[2]
        );
        for problem in problems {
            println!("- {}\n", problem);
        }
        println!(
            "Make the same change in both files. The rehearsal may differ only \
            in the path to the package ({}) and to the folders the mirror gets \
            from outside it ({}), in pinning actions to commits, and in the \
            version it packages.",
            PACKAGE_PREFIX,
            MIRROR_EXPORTS
                .iter()
                .map(|(here, mirror)| format!("{here} -> {mirror}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        return ExitCode::from(1);
    }

    let shared: usize = JOBS.iter().map(|&(rel, _)| shared_steps(rel).len()).sum();
    println!("in step: {} shared steps in {} jobs", shared, JOBS.len());
    ExitCode::SUCCESS
}
