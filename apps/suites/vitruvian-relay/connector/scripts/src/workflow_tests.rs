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

//! The release workflow, read as text: the order and the scope of what it does
//! with the signing and notary secrets. `actionlint` checks the syntax; these
//! check the properties a review asked for, so they do not quietly go.

use std::process::{Command, Stdio};

fn workflow() -> String {
    let p = std::path::PathBuf::from(std::env::var("TEST_SRCDIR").expect("run under bazel test"))
        .join("_main/.github/workflows/vitruvian-relay-connector-release.yaml");
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The text of one job (from its `  name:` line to the next job's).
fn job(text: &str, name: &str) -> String {
    let jobs = text.split("\njobs:\n").nth(1).expect("a jobs: section");
    let mut out = Vec::new();
    let mut inside = false;
    for line in jobs.lines() {
        let is_job_line =
            line.starts_with("  ") && !line.starts_with("   ") && line.trim_end().ends_with(':');
        if is_job_line {
            inside = line.trim() == format!("{name}:");
        }
        if inside {
            out.push(line);
        }
    }
    assert!(!out.is_empty(), "no job {name}");
    out.join("\n")
}

/// The index of the first line of `job` that contains `needle`.
fn at(job: &str, needle: &str) -> usize {
    job.lines()
        .position(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} is not in the job"))
}

const TAG_REGEX: &str = r"^vitruvian-relay-connector-v[0-9]+\.[0-9]+\.[0-9]+$";

/// The script of the "Check the tag" step of `job`, as the runner would run it.
fn check_script(job: &str) -> String {
    let lines: Vec<&str> = job.lines().collect();
    let name = lines
        .iter()
        .position(|l| l.contains("name: Check the tag"))
        .expect("a Check the tag step");
    let run = name
        + lines[name..]
            .iter()
            .position(|l| l.trim() == "run: |")
            .expect("a run: | block");
    let indent = lines[run].len() - lines[run].trim_start().len() + 2;
    lines[run + 1..]
        .iter()
        .take_while(|l| l.trim().is_empty() || l.len() - l.trim_start().len() >= indent)
        .map(|l| if l.len() >= indent { &l[indent..] } else { "" })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Runs the workflow's own check on `tag`, with bash, as a runner does.
fn check_accepts(job_name: &str, tag: &str) -> bool {
    let w = workflow();
    let script = check_script(&job(&w, job_name));
    Command::new("bash")
        .arg("-c")
        .arg(&script)
        .env("TAG", tag)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

#[test]
fn the_tag_is_checked_before_the_checkout_and_before_any_secret_is_used() {
    let w = workflow();
    for name in ["publish-package", "publish-mcp-registry"] {
        let j = job(&w, name);
        let check = at(&j, "name: Check the tag");
        let checkout = at(&j, "actions/checkout@");
        assert!(check < checkout, "{name}: the checkout comes first");
        // The regex is the one the tests below run, and it sits in that step.
        assert!(
            j.lines()
                .skip(check)
                .take(checkout - check)
                .any(|l| l.contains(TAG_REGEX)),
            "{name}: the check does not use {TAG_REGEX}"
        );
        // Nothing that uses a secret, or fetches anything, is before it.
        for before in j
            .lines()
            .take(check)
            .filter(|l| !l.trim_start().starts_with('#'))
        {
            assert!(
                !before.contains("secrets.") && !before.contains("uses:"),
                "{name}: {before}"
            );
        }
    }
    // The signing identity is imported after the check, in the publishing job.
    let j = job(&w, "publish-package");
    assert!(at(&j, "name: Check the tag") < at(&j, "ci_setup_signing"));
    assert!(at(&j, "name: Check the tag") < at(&j, "VITRUVIAN_SIGNING_CERT_P12"));
}

#[test]
fn the_check_accepts_a_release_tag_and_nothing_else() {
    for j in ["publish-package", "publish-mcp-registry"] {
        for good in [
            "vitruvian-relay-connector-v0.1.1",
            "vitruvian-relay-connector-v10.20.300",
        ] {
            assert!(check_accepts(j, good), "{j}: {good}");
        }
        for bad in [
            "main",
            "refs/heads/main",
            "0.1.1",
            "v0.1.1",
            "3d3c42e5aac5ba805825da76410c181273ba90b1",
            "vitruvian-relay-connector-v0.1",
            "vitruvian-relay-connector-v0.1.1-rc.1",
            "vitruvian-relay-connector-v0.1.1+7",
            "vitruvian-relay-connector-v0.1.1/../../x",
            "vitruvian-speaker-v1.0.0",
            "",
            // A line break: a line-oriented match sees a good first (or last)
            // line, and the whole string is not a tag.
            "vitruvian-relay-connector-v0.1.1\nmain",
            "main\nvitruvian-relay-connector-v0.1.1",
            "vitruvian-relay-connector-v0.1.1\n",
            "vitruvian-relay-connector-v0.1.1\r",
            "\nvitruvian-relay-connector-v0.1.1",
        ] {
            assert!(!check_accepts(j, bad), "{j}: {bad:?} was accepted");
        }
    }
    // And the regex agrees with the tag parser the updater uses for what it
    // can both express.
    for tag in [
        "vitruvian-relay-connector-v0.1.1",
        "vitruvian-relay-connector-v7.0.12",
    ] {
        assert!(vitruvian_relay_connector::version::parse_tag(tag).is_ok());
        assert!(check_accepts("publish-package", tag));
    }
}

#[test]
fn the_checkout_takes_a_tag_and_never_a_branch_or_a_commit() {
    let w = workflow();
    for name in ["publish-package", "publish-mcp-registry"] {
        let j = job(&w, name);
        let refs: Vec<&str> = j
            .lines()
            .filter(|l| l.trim_start().starts_with("ref:"))
            .collect();
        assert_eq!(refs.len(), 1, "{name}: {refs:?}");
        assert!(
            refs[0].contains(
                "ref: refs/tags/${{ inputs.tag || needs.release-please.outputs.tag_name }}"
            ),
            "{name}: {}",
            refs[0]
        );
    }
}

#[test]
fn permissions_are_given_per_job_and_id_token_only_to_the_registry_job() {
    let w = workflow();
    // The workflow's own default is read-only.
    let top = w.split("\njobs:\n").next().unwrap();
    let perms: Vec<&str> = top
        .lines()
        .skip_while(|l| !l.starts_with("permissions:"))
        .skip(1)
        .take_while(|l| l.starts_with("  "))
        .collect();
    assert_eq!(perms, ["  contents: read"], "{perms:?}");
    // Each job says what it uses.
    let perms_of = |name: &str| -> Vec<String> {
        let j = job(&w, name);
        let lines: Vec<&str> = j.lines().collect();
        let start = lines
            .iter()
            .position(|l| l.trim() == "permissions:")
            .unwrap_or_else(|| panic!("{name} has no permissions"));
        lines[start + 1..]
            .iter()
            .take_while(|l| l.starts_with("      ") && !l.starts_with("       "))
            .map(|l| l.trim().to_string())
            .collect()
    };
    assert_eq!(
        perms_of("release-please"),
        ["contents: write", "pull-requests: write"]
    );
    assert_eq!(perms_of("publish-package"), ["contents: write"]);
    assert_eq!(
        perms_of("publish-mcp-registry"),
        ["contents: read", "id-token: write"]
    );
    assert_eq!(
        w.lines().filter(|l| l.trim() == "id-token: write").count(),
        1,
        "id-token is held by one job only"
    );
}

#[test]
fn the_apple_key_is_written_under_a_private_umask() {
    let j = job(&workflow(), "publish-package");
    let notarise = at(&j, &format!("name: {NOTARISE_STEP}"));
    let umask = j
        .lines()
        .position(|l| l.trim() == "umask 077")
        .expect("umask 077");
    let key = j
        .lines()
        .position(|l| l.contains("AuthKey.p8\"") && l.contains("key="))
        .expect("the key file");
    let makes_files = at(&j, "mkdir -p \"$work");
    assert!(
        notarise < umask && umask < makes_files && makes_files < key,
        "{notarise} {umask} {makes_files} {key}"
    );
    // And it is removed when the step ends.
    assert!(j.contains("trap 'rm -f \"$work/AuthKey.p8\"' EXIT"));
}

#[test]
fn both_binaries_are_held_to_the_identity_that_signed_them_not_to_a_pattern() {
    let j = job(&workflow(), "publish-package");
    let step: String = j
        .lines()
        .skip(at(&j, &format!("name: {NOTARISE_STEP}")))
        .collect::<Vec<_>>()
        .join("\n");
    // Not a grep for any of two words.
    assert!(
        !step.contains("grep -E 'Authority"),
        "an alternation grep is back"
    );
    // Exact: the first authority and the team are compared with what was imported.
    assert!(step.contains("security find-identity -v -p codesigning"));
    assert!(step.contains(r#"[ "$got_authority" != "$authority" ]"#));
    assert!(step.contains(r#"[ "$got_team" != "$team" ]"#));
    // The requirement the updater uses, for both files.
    assert!(step.contains("for f in vrelay install; do"));
    let req = vitruvian_relay_connector::update::developer_id_requirement("XXXXXXXXXX").unwrap();
    let in_workflow = step
        .lines()
        .find(|l| l.trim_start().starts_with("requirement="))
        .expect("a requirement");
    let shipped = req.replace("XXXXXXXXXX", "$team").replace('"', "\\\"");
    assert!(
        in_workflow.contains(&shipped),
        "the workflow's requirement is not the updater's:\n{in_workflow}\n{shipped}"
    );
    assert!(step.contains(r#"codesign --verify --strict -R="$requirement" "$folder/$f""#));
}

/// The text of the step of `job` named `name`, from its `- name:` line to the
/// next step's.
fn step(job: &str, name: &str) -> String {
    let lines: Vec<&str> = job.lines().collect();
    let start = at(job, &format!("- name: {name}"));
    let end = lines[start + 1..]
        .iter()
        .position(|l| {
            l.trim_start().starts_with("- name:") || l.trim_start().starts_with("- uses:")
        })
        .map_or(lines.len(), |i| start + 1 + i);
    lines[start..end].join("\n")
}

/// The shell commands of `text` with `\`-continued lines joined into one.
fn commands(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(head) = t.strip_suffix('\\') {
            cur.push_str(head);
            cur.push(' ');
        } else {
            cur.push_str(t);
            out.push(std::mem::take(&mut cur));
        }
    }
    out
}

const SETUP_TARGET: &str =
    "//apps/suites/vitruvian-relay/connector/setup:VitruvianDesktopRelaySetup";
const NOTARISE_STEP: &str = "Notarise vrelay, install and the app";

#[test]
fn the_setup_window_is_built_and_packaged_into_the_release() {
    let j = job(&workflow(), "publish-package");
    let s = step(&j, "Build and sign the release package");
    let cmds = commands(&s);
    // Built with the same flags the path is then asked for with, so the zip
    // named is the one this build wrote; and before `package` runs.
    let build = format!("bazel build -c opt --config=macos-app {SETUP_TARGET}");
    let built = cmds
        .iter()
        .position(|c| c.contains(&build))
        .unwrap_or_else(|| panic!("the setup app is not built with {build:?}:\n{s}"));
    let asked = cmds
        .iter()
        .position(|c| {
            c.contains("bazel cquery -c opt --config=macos-app --output=files")
                && c.contains(SETUP_TARGET)
        })
        .unwrap_or_else(|| panic!("the zip's path is not asked of bazel cquery:\n{s}"));
    let packaged = cmds
        .iter()
        .position(|c| {
            c.contains(
                "bazel run -c opt --config=macos-app //apps/suites/vitruvian-relay/connector/scripts:package",
            )
        })
        .expect("the package command");
    // An optimised build's zip is compressed (`package` reads stored zips
    // only), so the app is unpacked from it and `package` gets the folder.
    let unpacked = cmds
        .iter()
        .position(|c| c == r#"ditto -x -k "$setup_zip" "$setup_dir""#)
        .unwrap_or_else(|| panic!("the setup zip is not unpacked with ditto:\n{s}"));
    assert!(s.contains(r#"setup_app="$setup_dir/Vitruvian Desktop Relay Setup.app""#));
    assert!(
        built < asked && asked < unpacked && unpacked < packaged,
        "{built} {asked} {unpacked} {packaged}"
    );
    // `package` is given it, and still signs and checks the version.
    let pkg = &cmds[packaged];
    for flag in [
        "--setup-app \"$setup_app\"",
        "--sign",
        "--expect-version \"$version\"",
    ] {
        assert!(pkg.contains(flag), "{flag} is not passed to package: {pkg}");
    }
    // No guessed bazel-bin path.
    assert!(
        !s.contains("bazel-bin/"),
        "a hard-coded bazel-bin path:\n{s}"
    );
}

#[test]
fn the_app_is_notarised_as_a_bundle_and_held_to_the_identity_that_signed_it() {
    let j = job(&workflow(), "publish-package");
    let s = step(&j, NOTARISE_STEP);
    let cmds = commands(&s);
    // The app goes to Apple whole: ditto keeps the bundle and its signatures.
    assert!(
        cmds.iter()
            .any(|c| c.starts_with("ditto -c -k --keepParent \"$app\" ")),
        "the app is not zipped with ditto --keepParent:\n{s}"
    );
    assert!(s.contains("app=\"$folder/Vitruvian Desktop Relay.app\""));
    assert!(s.contains("setup=\"$app/Contents/Helpers/Vitruvian Desktop Relay Setup.app\""));
    // Every submission waits for Apple's answer, and both zips are submitted.
    let submits: Vec<&String> = cmds
        .iter()
        .filter(|c| c.contains("notarytool submit"))
        .collect();
    assert!(!submits.is_empty(), "no notarytool submit:\n{s}");
    for c in &submits {
        assert!(c.contains("--wait"), "a submission that does not wait: {c}");
    }
    assert!(s.contains("for zip in vrelay-binaries.zip vrelay-app.zip; do"));
    // Apple's log is printed when it is not Accepted.
    assert!(s.contains("xcrun notarytool log \"$id\""));
    // Both apps, everything nested in them, against the updater's requirement.
    assert!(s.contains(r#"for a in "$app" "$setup"; do"#), "{s}");
    assert!(
        s.contains(r#"codesign --verify --strict --deep -R="$requirement" "$a""#),
        "the apps are not verified with --deep against the requirement:\n{s}"
    );
    let verify_apps = at(
        &s,
        r#"codesign --verify --strict --deep -R="$requirement" "$a""#,
    );
    assert!(at(&s, "requirement=") < verify_apps);
    // And, like the binaries, each is signed by exactly the imported identity.
    let after: String = s.lines().skip(verify_apps).collect::<Vec<_>>().join("\n");
    assert!(
        after.contains(r#"info="$(codesign -dvv "$a" 2>&1)""#),
        "{after}"
    );
    assert!(
        after.contains(r#"[ "$got_authority" != "$authority" ]"#),
        "{after}"
    );
    assert!(after.contains(r#"[ "$got_team" != "$team" ]"#), "{after}");
}

#[test]
fn nothing_is_stapled_and_the_workflow_says_why() {
    let w = workflow();
    // Stapling writes Contents/CodeResources into the app after `package`
    // sealed its tree hash into `install`: every `install --from` would fail.
    assert!(!w.contains("stapler"), "the release staples something");
    let j = job(&w, "publish-package");
    let s = step(&j, NOTARISE_STEP);
    // The comment block right above the step.
    let lines: Vec<&str> = j.lines().collect();
    let mut comment: Vec<&str> = lines[..at(&j, &format!("- name: {NOTARISE_STEP}"))]
        .iter()
        .rev()
        .take_while(|l| l.trim_start().starts_with('#'))
        .copied()
        .collect();
    comment.reverse();
    let comment = comment.join("\n");
    for why in [
        "staple",
        "Contents/CodeResources",
        "install --from",
        "quarantine",
    ] {
        assert!(
            comment.contains(why) || s.contains(why),
            "the reason for not stapling does not mention {why:?}"
        );
    }
}

const BUILD_STEP: &str = "Build and sign the release package";
const PUBLISH_STEP: &str =
    "Attach the tarball, its checksum and the Desktop extension to the release";
const CACHE_FLAGS: &str = r#"${cache[@]+"${cache[@]}"}"#;

/// The release reads (and fills) the BuildBuddy remote cache when it builds:
/// without it every release compiled rules_swift's worker, abseil and the
/// connector's crates from nothing, 12 to 15 minutes (runs 48900862113,
/// 49700556205). The setup window's build, the cquery that names its zip and
/// `package` all take it; the key is in that one step and no other, because
/// the import step holds the signing secrets and the publish step the GitHub
/// token, and a missing key (a fork) builds without it.
#[test]
fn the_package_is_built_with_the_remote_cache_and_only_that_step_has_its_key() {
    let j = job(&workflow(), "publish-package");
    let s = step(&j, BUILD_STEP);
    assert!(
        s.contains("BUILDBUDDY_API_KEY: ${{ secrets.BUILDBUDDY_API_KEY }}"),
        "the build step has no BuildBuddy key:\n{s}"
    );
    assert!(
        s.contains(r#"cache=(--config=remotecache-ci "--remote_header=x-buildbuddy-api-key=${BUILDBUDDY_API_KEY}")"#),
        "{s}"
    );
    // Only when the key is there: an empty --remote_header fails the build.
    assert!(
        s.contains(r#"if [ -n "${BUILDBUDDY_API_KEY}" ]; then"#),
        "{s}"
    );
    // `set -u` under macOS's bash 3.2 fails on "${cache[@]}" when it is empty.
    assert!(
        !s.contains(r#" "${cache[@]}""#),
        "an unguarded empty array:\n{s}"
    );
    let cmds = commands(&s);
    for (what, needle) in [
        (
            "the setup build",
            format!("bazel build -c opt --config=macos-app {SETUP_TARGET}"),
        ),
        (
            "the cquery",
            "bazel cquery -c opt --config=macos-app --output=files".to_string(),
        ),
        (
            "package",
            "bazel run -c opt --config=macos-app //apps/suites/vitruvian-relay/connector/scripts:package"
                .to_string(),
        ),
    ] {
        let c = cmds
            .iter()
            .find(|c| c.contains(&needle))
            .unwrap_or_else(|| panic!("no {what} command:\n{s}"));
        assert!(
            c.contains(CACHE_FLAGS),
            "{what} does not use the remote cache: {c}"
        );
    }
    // Nowhere else in the job (comments aside).
    let elsewhere: String = j
        .replace(&s, "")
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !elsewhere.contains("BUILDBUDDY") && !elsewhere.contains("remotecache"),
        "the BuildBuddy key or cache is used outside {BUILD_STEP:?}"
    );
}

/// `publish` links the connector library `package` was just built with at
/// -c opt; at the default (fastbuild) it threw the analysis cache away and
/// compiled all of it again in debug (114 compiles in run 49700556205).
#[test]
fn publish_is_built_as_package_was() {
    let j = job(&workflow(), "publish-package");
    let s = step(&j, PUBLISH_STEP);
    assert!(
        commands(&s).iter().any(|c| c.starts_with(
            "bazel run -c opt --config=macos-app //apps/suites/vitruvian-relay/connector/scripts:publish -- "
        )),
        "publish is not run with -c opt:\n{s}"
    );
}

/// Every Bazel command in the publishing job carries --config=macos-app, so it
/// uses Xcode's C/C++ toolchain and never downloads the hermetic LLVM one. The
/// signing import is the job's first Bazel command: without the config it
/// fetched and extracted LLVM (about 3m49s cold) for a target that links none
/// of it.
#[test]
fn the_signing_identity_is_imported_with_the_macos_app_config() {
    let j = job(&workflow(), "publish-package");
    let s = step(&j, "Import the signing identity");
    assert!(
        commands(&s).iter().any(|c| c.contains(
            "bazel run --config=macos-app //apps/desktop/vitruvian-atrium:ci_setup_signing"
        )),
        "the signing identity is not imported with --config=macos-app:\n{s}"
    );
}
