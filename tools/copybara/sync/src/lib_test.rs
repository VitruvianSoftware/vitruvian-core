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

//! The Go tool's main_test.go, ported, plus the exact output of each path.

use super::*;
use std::collections::HashMap;
use std::path::PathBuf;

/// A stand-in environment holding exactly `pairs`. The sync logic reads
/// variables through it, so a test never reads or writes the process
/// environment, which every test thread in this binary shares.
fn fake_env(pairs: &[(&str, &[u8])]) -> impl Fn(&str) -> Vec<u8> {
    let map: HashMap<String, Vec<u8>> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_vec()))
        .collect();
    move |name| map.get(name).cloned().unwrap_or_default()
}

struct FakeRunner {
    codes: Vec<i32>,
    calls: usize,
    captured: Vec<Vec<Vec<u8>>>,
    images: Vec<Vec<u8>>,
    /// What mirror_commits answers, and the URLs it was asked for.
    mirror: Option<Vec<Vec<u8>>>,
    probed: Vec<Vec<u8>>,
}

impl FakeRunner {
    fn new(codes: &[i32]) -> FakeRunner {
        FakeRunner {
            codes: codes.to_vec(),
            calls: 0,
            captured: vec![],
            images: vec![],
            mirror: None,
            probed: vec![],
        }
    }
    fn args(&self, i: usize) -> Vec<String> {
        self.captured[i]
            .iter()
            .map(|a| String::from_utf8_lossy(a).into_owned())
            .collect()
    }
}

impl Runner for FakeRunner {
    fn run(&mut self, image: &[u8], docker_args: &[Vec<u8>]) -> Result<i32, Vec<u8>> {
        self.calls += 1;
        self.captured.push(docker_args.to_vec());
        self.images.push(image.to_vec());
        let idx = (self.calls - 1).min(self.codes.len() - 1);
        Ok(self.codes[idx])
    }
    fn mirror_commits(&mut self, url: &[u8]) -> Option<Vec<Vec<u8>>> {
        self.probed.push(url.to_vec());
        self.mirror.clone()
    }
}

struct ErrRunner;

impl Runner for ErrRunner {
    fn run(&mut self, _: &[u8], _: &[Vec<u8>]) -> Result<i32, Vec<u8>> {
        Err(b"exec: \"docker\": executable file not found in $PATH".to_vec())
    }
}

fn v(args: &[&str]) -> Vec<Vec<u8>> {
    args.iter().map(|a| a.as_bytes().to_vec()).collect()
}

/// `run` with `env` as its environment.
fn go_env(
    env: Getenv,
    args: &[&str],
    r: &mut dyn Runner,
    sleeps: &mut Vec<i32>,
) -> (i32, String, String) {
    let (mut o, mut e) = (Vec::new(), Vec::new());
    let mut sleeper = |s: i32| sleeps.push(s);
    let code = run_with_env(&v(args), r, &mut sleeper, &mut o, &mut e, env);
    (
        code,
        String::from_utf8(o).unwrap(),
        String::from_utf8(e).unwrap(),
    )
}

/// `run` with an empty environment.
fn go(args: &[&str], r: &mut dyn Runner, sleeps: &mut Vec<i32>) -> (i32, String, String) {
    go_env(&fake_env(&[]), args, r, sleeps)
}

fn go1(args: &[&str], r: &mut dyn Runner) -> (i32, String, String) {
    go(args, r, &mut vec![])
}

fn go1_env(env: Getenv, args: &[&str], r: &mut dyn Runner) -> (i32, String, String) {
    go_env(env, args, r, &mut vec![])
}

struct Workspace(PathBuf);

impl Workspace {
    /// An environment that selects this workspace through GITHUB_WORKSPACE,
    /// as CI does, and keeps temporary files inside it.
    fn env(&self) -> impl Fn(&str) -> Vec<u8> {
        use std::os::unix::ffi::OsStrExt;
        let dir = self.0.as_os_str().as_bytes();
        fake_env(&[
            ("BUILD_WORKSPACE_DIRECTORY", b""),
            ("GITHUB_WORKSPACE", dir),
            ("TMPDIR", dir),
        ])
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A temp workspace holding tools/copybara/copy.bara.sky with the
/// placeholder; [`Workspace::env`] selects it.
fn setup_workspace() -> Workspace {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!(
        "ws-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(dir.join("tools/copybara")).unwrap();
    std::fs::write(
        dir.join("tools/copybara/copy.bara.sky"),
        "x = \"import-pr-@@PR_NUMBER@@\"\n",
    )
    .unwrap();
    Workspace(dir)
}

#[test]
fn workflow_names() {
    assert_eq!(workflow_name(b"import", b"mcp-slack"), b"import_mcp_slack");
    assert_eq!(workflow_name(b"export", b"devx"), b"export_devx");
    assert_eq!(
        workflow_name(b"import", b"vitruvian-code"),
        b"import_vitruvian_code"
    );
    assert_eq!(
        workflow_name(b"import_pr", b"vitruvian-code"),
        b"import_pr_vitruvian_code"
    );
}

#[test]
fn exit_0_and_4_are_success() {
    let mut fr = FakeRunner::new(&[0]);
    let (code, out, _) = go1(&["export", "devx"], &mut fr);
    assert_eq!((code, fr.calls), (0, 1));
    assert_eq!(out, "Copybara OK (exit 0; 4 = no-op/up-to-date)\n");
    let mut fr = FakeRunner::new(&[4]);
    assert_eq!(go1(&["export", "devx"], &mut fr).0, 0);
    assert_eq!(fr.images[0], PINNED_IMAGE);
}

#[test]
fn export_failure_does_not_retry() {
    let mut fr = FakeRunner::new(&[1]);
    let (code, _, err) = go1(&["export", "devx"], &mut fr);
    assert_eq!((code, fr.calls), (1, 1));
    assert_eq!(err, "Copybara failed (exit 1)\n");
}

#[test]
fn import_retries_three_times_with_backoff() {
    let mut fr = FakeRunner::new(&[1, 1, 1]);
    let mut sleeps = vec![];
    let (code, out, err) = go(&["import", "devx"], &mut fr, &mut sleeps);
    assert_eq!((code, fr.calls), (1, 3));
    assert_eq!(sleeps, vec![10, 15]);
    assert_eq!(err, "Copybara failed (exit 1 after 3 attempts)\n");
    assert_eq!(
        out,
        "Copybara exit 1 (attempt 1/3) — retrying after re-fetch (likely a concurrent import race)\n\
         Copybara exit 1 (attempt 2/3) — retrying after re-fetch (likely a concurrent import race)\n"
    );
}

#[test]
fn import_succeeds_on_retry() {
    let mut fr = FakeRunner::new(&[1, 0]);
    assert_eq!(go1(&["import", "devx"], &mut fr).0, 0);
    assert_eq!(fr.calls, 2);
    let mut fr = FakeRunner::new(&[1, 4]);
    assert_eq!(go1(&["import", "devx"], &mut fr).0, 0);
}

#[test]
fn unknown_direction_is_exit_2_without_docker() {
    let mut fr = FakeRunner::new(&[0]);
    let (code, _, err) = go1(&["sideways", "devx"], &mut fr);
    assert_eq!((code, fr.calls), (2, 0));
    assert_eq!(err, "unknown direction: sideways (use export|import)\n");
}

#[test]
fn too_few_args() {
    let mut fr = FakeRunner::new(&[0]);
    let (code, _, err) = go1(&["export"], &mut fr);
    assert_eq!(code, 2);
    assert!(err.starts_with("usage: sync <export|import>"));
}

#[test]
fn docker_args_and_options() {
    let env = fake_env(&[("BUILD_WORKSPACE_DIRECTORY", b"/ws"), ("HOME", b"/home/u")]);
    let mut fr = FakeRunner::new(&[0]);
    go1_env(&env, &["export", "devx"], &mut fr);
    assert_eq!(
        fr.args(0),
        [
            "--rm",
            "-v",
            "/ws:/usr/src/app",
            "-v",
            "/home/u/.ssh/id_rsa:/root/.ssh/id_rsa",
            "-v",
            "/home/u/.ssh/known_hosts:/root/.ssh/known_hosts",
            "-v",
            "/ws/tools/copybara/copy.bara.sky:/root/copy.bara.sky",
            "-v",
            "/home/u/.git-credentials:/root/.git-credentials",
            "-v",
            "/home/u/.gitconfig:/root/.gitconfig",
            "-e",
            "COPYBARA_CONFIG=/root/copy.bara.sky",
            "-e",
            "COPYBARA_WORKFLOW=export_devx",
            "-e",
            "COPYBARA_OPTIONS=--ignore-noop",
        ]
    );
    let mut fr = FakeRunner::new(&[0]);
    go1_env(
        &env,
        &["export", "devx", "--options", "--force --ignore-noop"],
        &mut fr,
    );
    assert!(fr
        .args(0)
        .contains(&"COPYBARA_OPTIONS=--force --ignore-noop".to_string()));
    // A trailing --options without a value is ignored; the last one wins.
    let mut fr = FakeRunner::new(&[0]);
    go1_env(
        &env,
        &[
            "export",
            "devx",
            "--options",
            "a",
            "--options",
            "b",
            "--options",
        ],
        &mut fr,
    );
    assert!(fr.args(0).contains(&"COPYBARA_OPTIONS=b".to_string()));
}

#[test]
fn docker_error_is_exit_1() {
    let (code, _, err) = go1(&["export", "devx"], &mut ErrRunner);
    assert_eq!(code, 1);
    assert_eq!(
        err,
        "docker error: exec: \"docker\": executable file not found in $PATH\n"
    );
}

#[test]
fn import_pr_missing_or_bad_pr_number() {
    let mut fr = FakeRunner::new(&[0]);
    let (code, _, err) = go1(&["import_pr", "devx"], &mut fr);
    assert_eq!((code, fr.calls), (2, 0));
    assert_eq!(
        err,
        "usage: sync import_pr <component> <pr-number> [--options \"<opts>\"]\n"
    );
    let (code, _, err) = go1(&["import_pr", "devx", "12x"], &mut fr);
    assert_eq!((code, fr.calls), (2, 0));
    assert_eq!(err, "import_pr: pr-number must be digits, got \"12x\"\n");
}

#[test]
fn import_pr_success_docker_args() {
    let ws = setup_workspace();
    let mut fr = FakeRunner::new(&[0]);
    let (code, out, _) = go1_env(&ws.env(), &["import_pr", "mcp-slack", "123"], &mut fr);
    assert_eq!((code, fr.calls), (0, 1));
    assert_eq!(
        out,
        "Copybara import_pr OK (exit 0; 4 = no-op) for mcp-slack PR #123\n"
    );
    let args = fr.args(0);
    assert!(args.contains(&"COPYBARA_WORKFLOW=import_pr_mcp_slack".to_string()));
    assert!(args.contains(&"COPYBARA_SOURCEREF=123".to_string()));
    assert!(args.contains(&"GITHUB_TOKEN".to_string()));
    assert!(!args.iter().any(|a| a.contains("id_rsa")), "{args:?}");
    // The resolved config was handed to docker, then removed.
    let cfg = args[4]
        .strip_suffix(":/root/copy.bara.sky")
        .unwrap()
        .to_string();
    assert!(cfg.contains("copy.bara.") && cfg.ends_with(".sky"), "{cfg}");
    assert!(!std::path::Path::new(&cfg).exists());
}

#[test]
fn import_pr_failure_and_noop() {
    let ws = setup_workspace();
    let env = ws.env();
    let mut fr = FakeRunner::new(&[1]);
    let (code, _, err) = go1_env(&env, &["import_pr", "devx", "5"], &mut fr);
    assert_eq!((code, fr.calls), (1, 1));
    assert_eq!(err, "Copybara import_pr failed (exit 1) for devx PR #5\n");
    let mut fr = FakeRunner::new(&[4]);
    assert_eq!(go1_env(&env, &["import_pr", "devx", "5"], &mut fr).0, 0);
}

#[test]
fn import_pr_missing_config() {
    let env = fake_env(&[("BUILD_WORKSPACE_DIRECTORY", b"/nonexistent/ws/")]);
    let mut fr = FakeRunner::new(&[0]);
    let (code, _, err) = go1_env(&env, &["import_pr", "devx", "5"], &mut fr);
    assert_eq!((code, fr.calls), (1, 0));
    assert_eq!(
        err,
        "import_pr: read /nonexistent/ws/tools/copybara/copy.bara.sky: open /nonexistent/ws/tools/copybara/copy.bara.sky: no such file or directory\n"
    );
}

#[test]
fn resolve_import_pr_config_rewrites_placeholder() {
    let ws = setup_workspace();
    use std::os::unix::ffi::OsStrExt;
    let path = resolve_import_pr_config(ws.0.as_os_str().as_bytes(), b"77").unwrap();
    let p = std::ffi::OsStr::from_bytes(&path);
    let data = std::fs::read_to_string(p).unwrap();
    std::fs::remove_file(p).unwrap();
    assert!(!data.contains("@@PR_NUMBER@@"));
    assert!(data.contains("import-pr-77"));
}

// ---- First export of a brand-new mirror ----

const SKY: &str = r#"STANDALONE_SSH_PREFIX = "git@github.com:VitruvianSoftware/"
COMPONENTS = [
    {
        "name": "mcp-slack",
        "repo": "vitruvian-slack-mcp",
    },
    {
        "name": "norepo",
        "subtree": "x",
    },
    {
        "name": "next",
        "repo": "next-repo",
    },
]
"#;

/// A workspace whose copy.bara.sky is SKY.
fn sky_workspace() -> Workspace {
    let ws = setup_workspace();
    std::fs::write(ws.0.join("tools/copybara/copy.bara.sky"), SKY).unwrap();
    ws
}

fn options_of(fr: &FakeRunner, i: usize) -> String {
    fr.args(i)
        .into_iter()
        .find(|a| a.starts_with("COPYBARA_OPTIONS="))
        .unwrap()
}

#[test]
fn mirror_url_reads_the_repo_not_the_name() {
    let s = SKY.as_bytes();
    assert_eq!(
        mirror_url(s, b"mcp-slack").unwrap(),
        b"git@github.com:VitruvianSoftware/vitruvian-slack-mcp.git"
    );
    // An entry without "repo" must not borrow the next entry's.
    assert_eq!(mirror_url(s, b"norepo"), None);
    assert_eq!(mirror_url(s, b"missing"), None);
    // A name that is a prefix of another is not a match.
    assert_eq!(mirror_url(s, b"mcp"), None);
    assert_eq!(mirror_url(b"\"name\": \"a\",\n\"repo\": \"b\"", b"a"), None);
}

#[test]
fn mirror_url_resolves_every_component_in_the_real_config() {
    let path = std::env::var("COPY_BARA_SKY").expect("COPY_BARA_SKY (set by BUILD)");
    let sky = std::fs::read(path).unwrap();
    assert_eq!(
        mirror_url(&sky, b"catalog-userkit").unwrap(),
        b"git@github.com:VitruvianSoftware/catalog-userkit.git"
    );
    let text = String::from_utf8(sky.clone()).unwrap();
    let names: Vec<&str> = text
        .lines()
        .filter_map(|l| l.trim().strip_prefix("\"name\": \""))
        .filter_map(|l| l.strip_suffix("\","))
        .collect();
    assert!(names.len() > 20, "found only {names:?}");
    for n in names {
        let url = mirror_url(&sky, n.as_bytes())
            .unwrap_or_else(|| panic!("no mirror URL for component {n}"));
        assert!(url.starts_with(b"git@github.com:VitruvianSoftware/"), "{n}");
    }
}

#[test]
fn only_a_single_unlabelled_commit_is_unseeded() {
    let one = |m: &str| vec![m.as_bytes().to_vec()];
    assert!(is_unseeded_mirror(&one("Initial commit")));
    assert!(!is_unseeded_mirror(&one(
        "Project import\n\nMONOREPO_REV_ID: abc"
    )));
    assert!(!is_unseeded_mirror(&[
        b"a".to_vec(),
        b"Initial commit".to_vec()
    ]));
    assert!(!is_unseeded_mirror(&[]));
}

#[test]
fn seed_options_add_only_what_is_missing() {
    assert_eq!(
        seed_options(b"--force --ignore-noop"),
        b"--force --ignore-noop --init-history"
    );
    assert_eq!(
        seed_options(b"--ignore-noop"),
        b"--ignore-noop --force --init-history"
    );
    assert_eq!(seed_options(b""), b"--force --init-history");
}

#[test]
fn first_export_of_a_new_mirror_seeds_itself() {
    let ws = sky_workspace();
    let mut fr = FakeRunner::new(&[2, 0]);
    fr.mirror = Some(vec![b"Initial commit".to_vec()]);
    let (code, out, err) = go1_env(
        &ws.env(),
        &["export", "mcp-slack", "--options", "--force --ignore-noop"],
        &mut fr,
    );
    assert_eq!(code, 0, "out={out} err={err}");
    assert_eq!(fr.calls, 2);
    assert_eq!(
        fr.probed,
        vec![b"git@github.com:VitruvianSoftware/vitruvian-slack-mcp.git".to_vec()]
    );
    assert_eq!(options_of(&fr, 0), "COPYBARA_OPTIONS=--force --ignore-noop");
    assert_eq!(
        options_of(&fr, 1),
        "COPYBARA_OPTIONS=--force --ignore-noop --init-history"
    );
    assert!(out.contains("first export"), "{out}");
    assert!(out.ends_with("baseline seeded\n"), "{out}");
    assert_eq!(err, "");
}

#[test]
fn a_failed_seed_reports_its_own_exit_code() {
    let ws = sky_workspace();
    let mut fr = FakeRunner::new(&[2, 3]);
    fr.mirror = Some(vec![b"Initial commit".to_vec()]);
    let (code, _, err) = go1_env(&ws.env(), &["export", "mcp-slack"], &mut fr);
    assert_eq!(code, 3);
    assert_eq!(fr.calls, 2);
    assert_eq!(err, "Copybara failed (exit 3) seeding a new mirror\n");
}

#[test]
fn a_mirror_with_history_is_never_seeded() {
    let ws = sky_workspace();
    let env = ws.env();
    for mirror in [
        Some(vec![b"x\n\nMONOREPO_REV_ID: 1".to_vec()]),
        Some(vec![b"b".to_vec(), b"a".to_vec()]),
        None, // unreadable
    ] {
        let mut fr = FakeRunner::new(&[2]);
        fr.mirror = mirror;
        let (code, _, err) = go1_env(&env, &["export", "mcp-slack"], &mut fr);
        assert_eq!((code, fr.calls), (2, 1));
        assert_eq!(err, "Copybara failed (exit 2)\n");
    }
}

#[test]
fn seed_is_not_tried_when_options_pick_a_baseline_or_for_imports() {
    let ws = sky_workspace();
    let env = ws.env();
    for opts in ["--init-history --force", "--last-rev=abc"] {
        let mut fr = FakeRunner::new(&[2]);
        fr.mirror = Some(vec![b"Initial commit".to_vec()]);
        go1_env(&env, &["export", "mcp-slack", "--options", opts], &mut fr);
        assert!(fr.probed.is_empty(), "{opts}");
        assert_eq!(fr.calls, 1);
    }
    // Unknown component: nothing to probe.
    let mut fr = FakeRunner::new(&[2]);
    fr.mirror = Some(vec![b"Initial commit".to_vec()]);
    assert_eq!(go1_env(&env, &["export", "nope"], &mut fr).0, 2);
    assert!(fr.probed.is_empty());
    // Import keeps its own retry loop and never seeds.
    let mut fr = FakeRunner::new(&[2]);
    fr.mirror = Some(vec![b"Initial commit".to_vec()]);
    go_env(&env, &["import", "mcp-slack"], &mut fr, &mut vec![]);
    assert!(fr.probed.is_empty());
    assert_eq!(fr.calls, MAX_ATTEMPTS as usize);
}

/// DockerRunner's real probe, against a local repository standing in for the
/// mirror (git clones a path as it does an SSH URL).
#[test]
fn docker_runner_reads_the_mirror_commits() {
    let ws = setup_workspace();
    let repo = ws.0.join("mirror");
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    };
    std::fs::create_dir_all(&repo).unwrap();
    git(&["init", "--quiet", "--initial-branch=main"]);
    git(&["commit", "--quiet", "--allow-empty", "-m", "Initial commit"]);
    let url = format!("file://{}", repo.to_str().unwrap());
    let url = url.as_bytes();
    let commits = DockerRunner.mirror_commits(url).unwrap();
    assert_eq!(commits, vec![b"Initial commit\n".to_vec()]);
    assert!(is_unseeded_mirror(&commits));

    git(&[
        "commit",
        "--quiet",
        "--allow-empty",
        "-m",
        "Project import\n\nMONOREPO_REV_ID: abc",
    ]);
    git(&["commit", "--quiet", "--allow-empty", "-m", "third"]);
    let commits = DockerRunner.mirror_commits(url).unwrap();
    assert_eq!(commits.len(), 2, "a depth-2 clone reads two: {commits:?}");
    assert!(!is_unseeded_mirror(&commits));

    assert_eq!(DockerRunner.mirror_commits(b"/nonexistent/mirror"), None);
}
