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

//! agent-app: the Rust replacement for the deleted agent-app.sh script. It
//! kept the script's command line, its calls to curl, openssl, gh, git and the
//! landed gate (argument for argument), its output, exit codes and files.
//!
//! What the script does with jq on its own machine (convert, installations,
//! repos, token) is done here with `vitruvian_jq` (see jq.rs); the filters it
//! hands to `gh --jq` are handed to gh unchanged.

pub mod jq;
pub mod pr_view_rest;

#[cfg(test)]
mod tests;

use shell_compat as sh;
use std::ffi::c_int;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

pub const HOLD_LABEL: &str = "do-not-automerge";
pub const RELEASE_HOLD_LABEL: &str = "dev-deploy-red";
pub const BETA_GATE_LABEL: &str = "beta-not-built";

/// The lines of the script a diagnostic names (bash says `<script>: line N:`).
mod line {
    pub const SIGN: u32 = 106;
    pub const API_CALL: u32 = 114;
    pub const CONVERT_CURL: u32 = 128;
    pub const CONVERT_PEM: u32 = 135;
    pub const KEY_DIR_GIT: u32 = 192;
    pub const CD: u32 = 282;
    pub const GH_AS: u32 = 289;
    pub const EXEC_GH: u32 = 292;
    pub const SLEEP: u32 = 747;
    pub const LANDED: u32 = 1033;
    pub const GIT_SHA: u32 = 1039;
}

const HOLD_QUERY: &str = "
    query($id: ID!) { node(id: $id) { ... on PullRequest {
      state
      autoMergeRequest { enabledAt }
      mergeQueueEntry { id }
      labels(first: 100) { nodes { name } }
    } } }";

fn hold_jq() -> String {
    format!(
        ".data.node |
      [.labels.nodes[].name] as $labels |
      \"\\(.autoMergeRequest != null) \\(.mergeQueueEntry != null) \\($labels | index(\"{}\") != null) \\(.state) \\(first($labels[] | select(. == \"{}\" or . == \"{}\")) // \"-\")\"",
        HOLD_LABEL, RELEASE_HOLD_LABEL, BETA_GATE_LABEL
    )
}

const ENQUEUE_QUERY: &str = "
      query($id: ID!) { node(id: $id) { ... on PullRequest {
        state
        autoMergeRequest { mergeMethod enabledBy { login } }
        mergeQueueEntry { position state }
      } } }";

const ENQUEUE_JQ: &str = ".data.node |
        if .mergeQueueEntry then \"queue \\(.mergeQueueEntry.position) \\(.mergeQueueEntry.state)\"
        elif .autoMergeRequest then \"auto \\(.autoMergeRequest.enabledBy.login // \"unknown\") \\(.autoMergeRequest.mergeMethod)\"
        else \"none \\(.state)\" end";

const DEQUEUE_MUTATION: &str = "
      mutation($id: ID!) { dequeuePullRequest(input: {id: $id}) { mergeQueueEntry { id } } }";

/// The PR's base-branch merge queue, for the dequeue guard (`dequeue_check`).
const QUEUE_QUERY: &str = "
      query($id: ID!) { node(id: $id) { ... on PullRequest {
        number
        mergeQueueEntry { position state headCommit { statusCheckRollup { contexts(first: 100) { nodes {
          ... on CheckRun { name conclusion isRequired(pullRequestId: $id) }
          ... on StatusContext { context state isRequired(pullRequestId: $id) }
        } } } } }
        mergeQueue { entries(first: 100) { totalCount nodes { position state pullRequest { number } } } }
      } } }";

const PR_ENRICH_QUERY: &str = "
      query($id: ID!) { node(id: $id) { ... on PullRequest {
        mergeQueueEntry { position state }
        latestReviews(last: 20) { nodes { author { login } state } }
      } } }";

const USAGE: &str = r"agent-app — the API half of standing up a per-agent GitHub App identity.

App CREATION is not scriptable: GitHub's Apps REST API has fourteen endpoints
and none of them creates an App. The only creation path is the App-manifest
flow, whose final step IS an API call -- but the `code` it consumes exists only
after a signed-in human approves the handshake in a browser. So the manual part
is two clicks per agent; everything either side of them is here.

  bazel run //tools/agent-app -- convert <manifest-code> <out.pem> [<out.creds.json>]
  bazel run //tools/agent-app -- installations <app-id> <key.pem>
  bazel run //tools/agent-app -- repos <app-id> <key.pem> <installation-id>
  bazel run //tools/agent-app -- token <app-id> <key.pem> <installation-id>
  bazel run //tools/agent-app -- env <agent>        # the one agents actually use
  bazel run //tools/agent-app -- login <agent>      # token only
  bazel run //tools/agent-app -- pr-create [--agent <agent>] [gh pr create args]
                                  # open a PR as the agent
  bazel run //tools/agent-app -- pr-edit [--agent <agent>] <pr> [gh pr edit args]
  bazel run //tools/agent-app -- pr-comment [--agent <agent>] <pr> --body-file <f> | --body <s>
  bazel run //tools/agent-app -- pr-review [--agent <agent>] <pr> (--approve | --comment | --request-changes) [--body-file <f> | --body <s>]
  bazel run //tools/agent-app -- pr-ready [--agent <agent>] <pr> [gh pr ready args]
  bazel run //tools/agent-app -- pr-update-branch [--agent <agent>] <pr> [--rebase] [--force --reason <s>]
                                  # refuses a healthy PR waiting behind the merge queue's head
  bazel run //tools/agent-app -- pr-close [--agent <agent>] <pr> [--comment <s>] [--delete-branch]
  bazel run //tools/agent-app -- pr-enqueue [--agent <agent>] <pr> [gh pr merge args]
                                  # arm auto-merge into the merge queue; never --admin
  bazel run //tools/agent-app -- pr-hold [--agent <agent>] <pr> [--reason <s>] [--force]
                                  # do-not-automerge on, auto-merge off, out of the queue;
                                  # refuses a healthy PR waiting behind the queue's head;
                                  # a fix that must not land as is: pr-hold --force --reason
                                  # 'fix: ...', push, pr-unhold, pr-enqueue (reason posted on the PR)
  bazel run //tools/agent-app -- pr-unhold [--agent <agent>] <pr>
                                  # label off only; run pr-enqueue to re-arm
  bazel run //tools/agent-app -- pr-status [--agent <agent>] <pr> [--repo <owner/repo>] [--json]
                                  # unambiguous PR status (includes mergeQueueEntry & ruleset approvals)
  bazel run //tools/agent-app -- run-rerun [--agent <agent>] <run-id> [--failed] [--job <id>]
  bazel run //tools/agent-app -- run-cancel [--agent <agent>] <run-id>
  bazel run //tools/agent-app -- workflow-run [--agent <agent>] <workflow.yaml> [-f k=v ...] [--ref main]
                                  # only workflows in workflow-allowlist.txt, only from main,
                                  # only the input keys its line declares (-F is refused)
  bazel run //tools/agent-app -- issue-create [--agent <agent>] --title <s> --body-file <f> [gh issue create args]
  bazel run //tools/agent-app -- issue-edit [--agent <agent>] <issue> [gh issue edit args]
  bazel run //tools/agent-app -- issue-comment [--agent <agent>] <issue> --body-file <f> | --body <s>
  bazel run //tools/agent-app -- issue-close [--agent <agent>] <issue> [--comment <s>] [--reason <r>]
  bazel run //tools/agent-app -- label-create [--agent <agent>] <name> [--description <s>] [--color <hex>] [--force]
  bazel run //tools/agent-app -- branch-delete [--agent <agent>] [--abandoned <pr>] <branch>...
                                  # delete branches on GitHub, only ones already on main;
                                  # --abandoned <pr>: one branch whose PR closed unmerged,
                                  # still at that PR's last commit
  bazel run //tools/agent-app -- secret-alert-resolve [--agent <agent>] <alert> --resolution <r> --comment <s>
  bazel run //tools/agent-app -- dependabot-alert-dismiss [--agent <agent>] <alert> --reason <r> --comment <s>
  bazel run //tools/agent-app -- read [--agent <agent>] <gh read command>
                                  # GitHub reads (pr view/checks, run list/view, api GET, ...);
                                  # agent-guard sends raw gh reads here

Every pr-* and run command acts AS the agent app (default wren, or
$AGENT_APP_AGENT): the token reaches gh through its environment only, and if
it cannot be minted nothing runs. pr-enqueue too: the agent apps can arm
auto-merge themselves (scout did on #3421), so it never needs your login;
it refuses a PR held with do-not-automerge (pr-unhold first) or by a
release gate's own label (the gate re-arms it when its condition clears).
run-rerun, run-cancel and workflow-run need Actions write, which only wren
has (permissions.tsv); they refuse for an agent without it.

See docs/guides/creating-an-agent-github-app.md for the SOP these implement,
and docs/guides/agent-github-identities.md for why per-agent Apps at all.

";

/// What ends a command early: the exit status (die is 1).
type Res<T = ()> = Result<T, i32>;

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    sh::cat(parts)
}

fn s(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn out(b: &[u8]) {
    sh::out(b);
}

fn err(b: &[u8]) {
    sh::err(b);
}

/// `die`: `agent-app: <message>` on stderr; the caller exits 1.
fn die(msg: &[u8]) -> i32 {
    err(&cat(&[b"agent-app: ", msg, b"\n"]));
    1
}

/// A refusal decided from the arguments alone: the message `die` prints.
#[derive(Debug, PartialEq)]
pub struct Refusal(pub Vec<u8>);

fn refuse(parts: &[&[u8]]) -> Refusal {
    Refusal(cat(parts))
}

impl From<Refusal> for i32 {
    fn from(r: Refusal) -> i32 {
        die(&r.0)
    }
}

// ---------------------------------------------------------------------------
// running things
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Io {
    Inherit,
    Null,
    Capture,
}

fn stdio(io: Io) -> Stdio {
    match io {
        Io::Inherit => Stdio::inherit(),
        Io::Null => Stdio::null(),
        Io::Capture => Stdio::piped(),
    }
}

/// Run `cmd` (stdin inherited) with stdout and stderr as given; its status
/// and captured stdout. A command that cannot start reports what bash would
/// (`line`), unless its stderr goes to /dev/null.
fn run(line: u32, cmd: &mut Command, o: Io, e: Io) -> (i32, Vec<u8>) {
    let _ = std::io::stdout().flush();
    cmd.stdout(stdio(o)).stderr(stdio(e));
    match cmd.spawn() {
        Ok(child) => match child.wait_with_output() {
            Ok(r) => (sh::status_code(r.status), r.stdout),
            Err(_) => (1, Vec::new()),
        },
        Err(x) => {
            if e != Io::Null {
                err(&sh::spawn_diag(line, cmd, &x));
            }
            (sh::spawn_failure_status(&x), Vec::new())
        }
    }
}

/// Run `cmd` with `input` on stdin, stdout captured, stderr passed through.
fn run_with_input(line: u32, cmd: &mut Command, input: &[u8]) -> (i32, Vec<u8>) {
    let _ = std::io::stdout().flush();
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(x) => {
            err(&sh::spawn_diag(line, cmd, &x));
            return (sh::spawn_failure_status(&x), Vec::new());
        }
    };
    let mut sin = child.stdin.take().expect("piped stdin");
    let data = input.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = sin.write_all(&data);
    });
    let r = child.wait_with_output();
    let _ = writer.join();
    match r {
        Ok(r) => (sh::status_code(r.status), r.stdout),
        Err(_) => (1, Vec::new()),
    }
}

extern "C" {
    fn pipe(fds: *mut c_int) -> c_int;
    fn dup2(old: c_int, new: c_int) -> c_int;
    fn close(fd: c_int) -> c_int;
}

/// A pipe: (read end, write end), neither close-on-exec.
fn os_pipe() -> Option<(c_int, c_int)> {
    let mut fds = [0 as c_int; 2];
    // SAFETY: fds has room for the two descriptors pipe(2) writes.
    if unsafe { pipe(fds.as_mut_ptr()) } != 0 {
        return None;
    }
    Some((fds[0], fds[1]))
}

fn write_fd(fd: c_int, data: &[u8]) {
    use std::os::unix::io::FromRawFd;
    // SAFETY: fd is a pipe end this process owns; the File closes it.
    let mut f = unsafe { std::fs::File::from_raw_fd(fd) };
    let _ = f.write_all(data);
}

/// Run `cmd` with stdout and stderr in ONE capture, in the order written, as
/// `$(cmd 2>&1)` has them.
fn run_merged(line: u32, mut cmd: Command) -> (i32, Vec<u8>) {
    use std::io::Read;
    use std::os::unix::io::FromRawFd;
    let _ = std::io::stdout().flush();
    let (r, w) = match os_pipe() {
        Some(p) => p,
        None => return (1, Vec::new()),
    };
    // SAFETY: r and w are the fresh pipe ends from os_pipe, owned here.
    let (mut rf, wf) = unsafe { (std::fs::File::from_raw_fd(r), std::fs::File::from_raw_fd(w)) };
    let wf2 = match wf.try_clone() {
        Ok(f) => f,
        Err(_) => return (1, Vec::new()),
    };
    cmd.stdout(Stdio::from(wf)).stderr(Stdio::from(wf2));
    let spawned = cmd.spawn();
    let diag = match &spawned {
        Err(x) => sh::spawn_diag(line, &cmd, x),
        Ok(_) => Vec::new(),
    };
    // The Command holds our copies of the write end: drop it, so the read
    // sees EOF once the child is done.
    drop(cmd);
    let mut child = match spawned {
        Ok(c) => c,
        Err(x) => return (sh::spawn_failure_status(&x), diag),
    };
    let mut buf = Vec::new();
    let _ = rf.read_to_end(&mut buf);
    let st = child.wait().map(sh::status_code).unwrap_or(1);
    (st, buf)
}

/// What the Claude Code cloud proxy answers for GitHub's App endpoints.
const CLOUD_PROXY_REFUSAL: &[u8] = b"not permitted through this proxy";

/// explain_mint_failure: say what refused a token mint, from the error body.
///
/// curl alone prints only "The requested URL returned error: 403", which
/// reads as GitHub refusing the key. Behind a Claude Code cloud session's
/// proxy it is the proxy instead: it refuses every /app/... path, so no App
/// token can be minted from that session at all (2026-12-05).
fn explain_mint_failure(body: &[u8]) {
    let r = jq::run(&jq::Prog::Field("message"), body, true);
    let msg = sh::subst(r.stdout);
    if msg.is_empty() {
        return;
    }
    err(&cat(&[
        b"agent-app: the token request was refused: ",
        &msg,
        b"\n",
    ]));
    if sh::contains(&msg, CLOUD_PROXY_REFUSAL) {
        err(
            b"agent-app: this is a Claude Code cloud session: its proxy blocks GitHub's App \
endpoints, so no agent token can be minted here. Reads fall back to GH_TOKEN; a write \
must run where GitHub is reachable directly (a pull request: push a claude/** branch \
and agent-pr-open.yaml opens it).\n",
        );
    }
}

/// `-H @<(printf 'Authorization: Bearer %s\n' "$token")`: the header goes to
/// curl through a pipe at /dev/fd/63, as bash's process substitution hands
/// it over, so the token is never in argv.
fn api_call(api: &[u8], method: &str, path: &[u8], token: &[u8]) -> (i32, Vec<u8>) {
    let header = cat(&[b"Authorization: Bearer ", token, b"\n"]);
    const FD: c_int = 63;
    let piped = os_pipe().map(|(r, w)| {
        write_fd(w, &header);
        if r != FD {
            // SAFETY: r is our pipe's read end; FD is unused by this process.
            unsafe {
                dup2(r, FD);
                close(r);
            }
        }
    });
    let mut c = Command::new("curl");
    // --fail-with-body, not -f: still a non-zero exit on an HTTP error, but
    // the error's body is kept, so explain_mint_failure can say what refused.
    c.arg("-sS")
        .arg("--fail-with-body")
        .arg("-X")
        .arg(method)
        .arg(sh::os(&cat(&[api, path])))
        .arg("-H")
        .arg("@/dev/fd/63")
        .arg("-H")
        .arg("Accept: application/vnd.github+json")
        .arg("-H")
        .arg("X-GitHub-Api-Version: 2022-11-28");
    let r = run(line::API_CALL, &mut c, Io::Capture, Io::Inherit);
    if piped.is_some() {
        // SAFETY: FD is the read end placed above; nothing else uses it.
        unsafe {
            close(FD);
        }
    }
    r
}

/// base64url without padding, what `openssl base64 -A | tr '+/' '-_' | tr -d '='`
/// gives once `$(...)` has dropped the newline.
pub fn b64url(data: &[u8]) -> Vec<u8> {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut o = Vec::with_capacity(data.len() * 4 / 3 + 4);
    for ch in data.chunks(3) {
        let b = [ch[0], *ch.get(1).unwrap_or(&0), *ch.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        o.push(T[(n >> 18) as usize & 63]);
        o.push(T[(n >> 12) as usize & 63]);
        if ch.len() > 1 {
            o.push(T[(n >> 6) as usize & 63]);
        }
        if ch.len() > 2 {
            o.push(T[n as usize & 63]);
        }
    }
    o
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `app_jwt` as `$(app_jwt ...)` sees it: what it printed. An unreadable key
/// is reported and gives nothing (the caller carries on, as the script's
/// does: a failed substitution in an argument stops nothing).
fn app_jwt(app_id: &[u8], key: &[u8]) -> Vec<u8> {
    if !sh::is_readable(key) {
        die(&cat(&[b"cannot read private key: ", key]));
        return Vec::new();
    }
    let now = unix_now();
    let header = b64url(br#"{"alg":"RS256","typ":"JWT"}"#);
    let payload = b64url(&cat(&[
        format!("{{\"iat\":{},\"exp\":{},\"iss\":\"", now - 60, now + 540).as_bytes(),
        app_id,
        b"\"}",
    ]));
    let signing_input = cat(&[&header, b".", &payload]);
    let mut c = Command::new("openssl");
    c.args(["dgst", "-sha256", "-sign"])
        .arg(sh::os(key))
        .arg("-binary");
    let (_, sig) = run_with_input(line::SIGN, &mut c, &signing_input);
    cat(&[&signing_input, b".", &b64url(&sig)])
}

/// Run a jq program on `input`, printing its stderr; (stdout, status).
fn jq(prog: &jq::Prog, input: &[u8], exit_status: bool) -> (Vec<u8>, i32) {
    let r = jq::run(prog, input, exit_status);
    err(&r.stderr);
    (r.stdout, r.status)
}

/// pipefail: the last failing status in a pipeline, else 0.
fn pipe_status(left: i32, right: i32) -> i32 {
    if right != 0 {
        right
    } else {
        left
    }
}

// ---------------------------------------------------------------------------
// awk over the committed tables
// ---------------------------------------------------------------------------

/// The value awk's `-v a=VALUE` assigns: its escape sequences processed.
pub fn awk_v(v: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        let c = v[i];
        if c != b'\\' || i + 1 >= v.len() {
            o.push(c);
            i += 1;
            continue;
        }
        let n = v[i + 1];
        i += 2;
        match n {
            b'\\' => o.push(b'\\'),
            b'"' => o.push(b'"'),
            b'/' => o.push(b'/'),
            b'n' => o.push(b'\n'),
            b't' => o.push(b'\t'),
            b'r' => o.push(b'\r'),
            b'a' => o.push(7),
            b'b' => o.push(8),
            b'f' => o.push(12),
            b'v' => o.push(11),
            b'0'..=b'7' => {
                let mut val = (n - b'0') as u32;
                let mut k = 0;
                while k < 2 && i < v.len() && (b'0'..=b'7').contains(&v[i]) {
                    val = val * 8 + (v[i] - b'0') as u32;
                    i += 1;
                    k += 1;
                }
                o.push(val as u8);
            }
            other => {
                o.push(b'\\');
                o.push(other);
            }
        }
    }
    o
}

/// The records of a tab-separated table awk reads (`-F'\t'`), comment lines
/// (`/^#/`) left out. None when the file cannot be read, after awk's
/// complaint.
fn table(path: &[u8]) -> Option<Vec<Vec<Vec<u8>>>> {
    match std::fs::read(sh::path(path)) {
        Ok(data) => Some(
            sh::lines(&data)
                .into_iter()
                .filter(|l| !l.starts_with(b"#"))
                .map(|l| {
                    if l.is_empty() {
                        Vec::new()
                    } else {
                        l.split(|&c| c == b'\t').map(<[u8]>::to_vec).collect()
                    }
                })
                .collect(),
        ),
        Err(_) => {
            if cfg!(target_os = "macos") {
                err(&cat(&[
                    b"awk: can't open file ",
                    path,
                    b"\n source line number 1\n",
                ]));
            } else {
                err(&cat(&[
                    b"awk: cannot open ",
                    path,
                    b" (No such file or directory)\n",
                ]));
            }
            None
        }
    }
}

fn field(rec: &[Vec<u8>], n: usize) -> &[u8] {
    rec.get(n - 1).map(Vec::as_slice).unwrap_or(b"")
}

/// `awk -F'\t' -v a="$agent" '!/^#/ && $1==a {print $N}' FILE` as `$(...)`
/// captures it; None when awk could not read the file (it exits 2).
fn column_or_fail(path: &[u8], agent: &[u8], n: usize) -> Option<Vec<u8>> {
    let a = awk_v(agent);
    let mut o = Vec::new();
    for rec in table(path)? {
        if field(&rec, 1) == a.as_slice() {
            o.extend_from_slice(field(&rec, n));
            o.push(b'\n');
        }
    }
    Some(sh::subst(o))
}

fn column(path: &[u8], agent: &[u8], n: usize) -> Vec<u8> {
    let a = awk_v(agent);
    let mut o = Vec::new();
    for rec in table(path).unwrap_or_default() {
        if field(&rec, 1) == a.as_slice() {
            o.extend_from_slice(field(&rec, n));
            o.push(b'\n');
        }
    }
    sh::subst(o)
}

// ---------------------------------------------------------------------------
// the tool
// ---------------------------------------------------------------------------

pub struct Tool {
    api: Vec<u8>,
    registry: Vec<u8>,
    key_dir: Vec<u8>,
    permissions: Vec<u8>,
    allowlist: Vec<u8>,
    landed: Vec<u8>,
    gh: Vec<u8>,
}

/// `${BASH_SOURCE[0]}` for this program: the path it was started by, or,
/// for a bare name, where `$PATH` finds it.
fn source_path(argv0: &[u8]) -> Vec<u8> {
    if argv0.contains(&b'/') {
        return argv0.to_vec();
    }
    match sh::which(argv0) {
        Some(p) => sh::path_bytes(&p),
        None => argv0.to_vec(),
    }
}

/// Where branch-delete's landed gate may be. It is `//tools/landed`, a build
/// output (this binary's data dep), so it is looked for beside this program,
/// never in the source checkout: under `bazel run` that is bazel-bin
/// (`tools/agent-app/agent-app` -> `tools/landed/landed`), from another tool's
/// runfiles it is the same sibling there, and failing both, this program's
/// runfiles tree. (`$BUILD_WORKSPACE_DIRECTORY/tools/landed/landed.sh` was the
/// shell gate's path; a checkout has had no gate since landed became Rust.)
pub(crate) fn landed_candidates(here: &[u8], argv0: &[u8], runfiles_dir: &[u8]) -> Vec<Vec<u8>> {
    const REL: &[u8] = b"_main/tools/landed/landed";
    let mut c = vec![cat(&[here, b"/../landed/landed"])];
    if !runfiles_dir.is_empty() {
        c.push(cat(&[runfiles_dir, b"/", REL]));
    }
    c.push(cat(&[argv0, b".runfiles/", REL]));
    c
}

/// The first candidate that is a file this user may run.
pub(crate) fn find_landed(candidates: &[Vec<u8>]) -> Option<Vec<u8>> {
    candidates.iter().find(|p| is_runnable(p)).cloned()
}

fn is_runnable(p: &[u8]) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(sh::path(p)).map_or(false, |m| {
        m.is_file() && m.permissions().mode() & 0o111 != 0
    })
}

/// The landed gate's command for one branch: the binary run directly (it is
/// not a script, so `bash <it>` would refuse it), as the agent.
pub(crate) fn landed_gate(landed: &[u8], branch: &[u8], token: &[u8]) -> Command {
    let mut c = Command::new(sh::os(landed));
    c.arg("--remote-branch")
        .arg(sh::os(branch))
        .env("GH_TOKEN", sh::os(token))
        .env("GITHUB_TOKEN", "");
    c
}

impl Tool {
    /// Everything the script resolves before `main`: the registry, the key
    /// folder (a worktree borrows the main checkout's), and the committed
    /// permissions, allowlist and landed gate, which an environment variable
    /// may replace only under `bazel test`.
    pub fn new(argv0: &[u8]) -> Tool {
        let here = sh::dirname(&source_path(argv0));
        let bwd = sh::env_or_empty("BUILD_WORKSPACE_DIRECTORY");
        let base = |ws: &[u8], rel: &[u8]| -> Vec<u8> {
            if bwd.is_empty() {
                cat(&[&here, b"/", rel])
            } else {
                cat(&[&bwd, b"/tools/", ws])
            }
        };
        let registry = sh::env_or(
            "AGENT_REGISTRY",
            &base(b"agent-app/agents.tsv", b"agents.tsv"),
        );
        let mut default_key_dir = base(
            b"sync-env-secrets/agent-keys",
            b"../sync-env-secrets/agent-keys",
        );
        if !sh::env_set_nonempty("AGENT_KEY_DIR") && !sh::is_dir(&default_key_dir) {
            let mut c = Command::new("git");
            c.arg("-C")
                .arg(sh::os(&sh::dirname(&default_key_dir)))
                .args(["rev-parse", "--path-format=absolute", "--git-common-dir"]);
            let (st, o) = run(line::KEY_DIR_GIT, &mut c, Io::Capture, Io::Null);
            if st == 0 {
                let cand = cat(&[
                    &sh::dirname(&sh::subst(o)),
                    b"/tools/sync-env-secrets/agent-keys",
                ]);
                if sh::is_dir(&cand) {
                    default_key_dir = cand;
                }
            }
        }
        let key_dir = sh::env_or("AGENT_KEY_DIR", &default_key_dir);
        let in_test = sh::env_set_nonempty("TEST_SRCDIR") || sh::env_set_nonempty("TEST_TMPDIR");
        let over = |name: &str, default: Vec<u8>| -> Vec<u8> {
            if in_test {
                sh::env_or(name, &default)
            } else {
                default
            }
        };
        Tool {
            api: sh::env_or("GITHUB_API_URL", b"https://api.github.com"),
            registry,
            key_dir,
            permissions: over(
                "AGENT_PERMISSIONS",
                base(b"agent-app/permissions.tsv", b"permissions.tsv"),
            ),
            allowlist: over(
                "WORKFLOW_ALLOWLIST",
                base(
                    b"agent-app/workflow-allowlist.txt",
                    b"workflow-allowlist.txt",
                ),
            ),
            landed: over(
                "AGENT_APP_LANDED",
                find_landed(&landed_candidates(
                    &here,
                    argv0,
                    &sh::env_or_empty("RUNFILES_DIR"),
                ))
                .unwrap_or_default(),
            ),
            gh: sh::env_or("GH_BIN", b"gh"),
        }
    }

    // --- the App API ------------------------------------------------------

    fn convert(&self, args: &[Vec<u8>]) -> Res {
        let code = arg(args, 0);
        let outp = arg(args, 1);
        let credp = arg(args, 2);
        if code.is_empty() || outp.is_empty() {
            return Err(die(
                b"usage: convert <manifest-code> <out.pem> [<out.creds.json>]",
            ));
        }
        if sh::exists(outp) {
            return Err(die(&cat(&[b"refusing to overwrite existing key: ", outp])));
        }
        // Checked before the call: the code is single-use, so a refusal after
        // it would lose the client secret for good.
        if !credp.is_empty() && sh::exists(credp) {
            return Err(die(&cat(&[
                b"refusing to overwrite existing credentials: ",
                credp,
            ])));
        }
        let mut c = Command::new("curl");
        c.args(["-sSf", "-X", "POST"])
            .arg(sh::os(&cat(&[
                &self.api,
                b"/app-manifests/",
                code,
                b"/conversions",
            ])))
            .args(["-H", "Accept: application/vnd.github+json"])
            .args(["-H", "X-GitHub-Api-Version: 2022-11-28"]);
        let (st, o) = run(line::CONVERT_CURL, &mut c, Io::Capture, Io::Inherit);
        if st != 0 {
            return Err(die(b"manifest conversion failed -- the code is single-use and expires in 1h; redo the browser step"));
        }
        let resp = sh::subst(o);
        let (pem, pst) = jq(&jq::Prog::Field("pem"), &resp, true);
        if let Err(e) = sh::write_secret_file_new(outp, &pem) {
            sh::redirect_error(line::CONVERT_PEM, outp, &e);
            return Err(die(b"response contained no pem"));
        }
        if pst != 0 {
            return Err(die(b"response contained no pem"));
        }
        if !credp.is_empty() {
            write_client_creds(credp, &resp)?;
        }
        let outs = s(outp);
        let (summary, sst) = jq(&jq::Prog::Convert(&outs), &resp, false);
        out(&summary);
        if sst != 0 {
            return Err(sst);
        }
        err(&cat(&[
            b"agent-app: key written to ",
            outp,
            b" (mode 600). GitHub will not issue it again.\n",
        ]));
        Ok(())
    }

    fn installations(&self, args: &[Vec<u8>]) -> Res {
        let (app_id, key) = (arg(args, 0), arg(args, 1));
        if app_id.is_empty() || key.is_empty() {
            return Err(die(b"usage: installations <app-id> <key.pem>"));
        }
        let jwt = app_jwt(app_id, key);
        let (st, o) = api_call(&self.api, "GET", b"/app/installations", &jwt);
        let (j, jst) = jq(&jq::Prog::Installations, &o, false);
        out(&j);
        status(pipe_status(st, jst))
    }

    fn repos(&self, args: &[Vec<u8>]) -> Res {
        let (app_id, key, inst) = (arg(args, 0), arg(args, 1), arg(args, 2));
        if app_id.is_empty() || key.is_empty() || inst.is_empty() {
            return Err(die(b"usage: repos <app-id> <key.pem> <installation-id>"));
        }
        let (tok, tst) = self.token(app_id, key, inst);
        if tst != 0 {
            return Err(tst);
        }
        let tok = sh::subst(tok);
        let (st, o) = api_call(&self.api, "GET", b"/installation/repositories", &tok);
        let (j, jst) = jq(&jq::Prog::Repos, &o, false);
        out(&j);
        status(pipe_status(st, jst))
    }

    /// `cmd_token`: (what it prints, its status).
    fn token(&self, app_id: &[u8], key: &[u8], inst: &[u8]) -> (Vec<u8>, i32) {
        if app_id.is_empty() || key.is_empty() || inst.is_empty() {
            return (
                Vec::new(),
                die(b"usage: token <app-id> <key.pem> <installation-id>"),
            );
        }
        let jwt = app_jwt(app_id, key);
        let path = cat(&[b"/app/installations/", inst, b"/access_tokens"]);
        let (st, o) = api_call(&self.api, "POST", &path, &jwt);
        if st != 0 {
            explain_mint_failure(&o);
            return (Vec::new(), st);
        }
        let (j, jst) = jq(&jq::Prog::Field("token"), &o, true);
        (j, pipe_status(st, jst))
    }

    // --- agents -----------------------------------------------------------

    fn known_agents(&self) -> Vec<u8> {
        let mut o = Vec::new();
        for rec in table(&self.registry).unwrap_or_default() {
            if rec.len() >= 3 {
                o.extend_from_slice(&rec[0]);
                o.push(b' ');
            }
        }
        o
    }

    /// `cmd_login`: (what it prints, its status).
    fn login(&self, agent: &[u8]) -> (Vec<u8>, i32) {
        if agent.is_empty() {
            let k = self.known_agents();
            return (
                Vec::new(),
                die(&cat(&[b"usage: login <agent>   (one of: ", &k, b")"])),
            );
        }
        if !sh::is_readable(&self.registry) {
            return (
                Vec::new(),
                die(&cat(&[b"cannot read agent registry: ", &self.registry])),
            );
        }
        let app_id = column(&self.registry, agent, 2);
        let inst = column(&self.registry, agent, 3);
        if app_id.is_empty() || inst.is_empty() {
            let k = self.known_agents();
            return (
                Vec::new(),
                die(&cat(&[b"unknown agent '", agent, b"' -- known: ", &k])),
            );
        }
        let key = cat(&[&self.key_dir, b"/", agent, b".pem"]);
        if !sh::is_readable(&key) {
            return (
                Vec::new(),
                die(&cat(&[
                    b"no key at ",
                    &key,
                    b" -- run: bazel run //tools/sync-env-secrets:agent-keys-pull",
                ])),
            );
        }
        self.token(&app_id, &key, &inst)
    }

    fn env(&self, args: &[Vec<u8>]) -> Res {
        let agent = arg(args, 0);
        if agent.is_empty() {
            let k = self.known_agents();
            return Err(die(&cat(&[b"usage: env <agent>   (one of: ", &k, b")"])));
        }
        let slug = cat(&[b"vitruvian-", agent, b"-agent"]);
        // Under set -e a failed awk ends the script with awk's status.
        let bot_id = column_or_fail(&self.registry, agent, 4).ok_or(2)?;
        if bot_id.is_empty() {
            return Err(die(&cat(&[
                b"no bot_user_id for '",
                agent,
                b"' in ",
                &self.registry,
            ])));
        }
        let (o, st) = self.login(agent);
        if st != 0 {
            return Err(1);
        }
        let token = sh::subst(o);
        let email = cat(&[
            b"'",
            &bot_id,
            b"+",
            &slug,
            b"[bot]@users.noreply.github.com'",
        ]);
        let name = cat(&[b"'", &slug, b"[bot]'"]);
        out(&cat(&[
            b"export GH_TOKEN=",
            &token,
            b"\nexport GIT_AUTHOR_NAME=",
            &name,
            b"\nexport GIT_AUTHOR_EMAIL=",
            &email,
            b"\nexport GIT_COMMITTER_NAME=",
            &name,
            b"\nexport GIT_COMMITTER_EMAIL=",
            &email,
            b"\n",
        ]));
        Ok(())
    }

    /// `mint_token`: the agent's token, or die saying `<not_done>`.
    fn mint_token(&self, agent: &[u8], not_done: &[u8]) -> Res<Vec<u8>> {
        let (o, st) = self.login(agent);
        let tok = sh::subst(o);
        if st != 0 || tok.is_empty() {
            return Err(die(&cat(&[
                b"could not mint a token for the ",
                agent,
                b" app; ",
                not_done,
            ])));
        }
        Ok(tok)
    }

    /// The token a READ runs with: the agent's App token, or the caller's own
    /// GitHub credential (`GH_TOKEN`, `GITHUB_TOKEN`, then `gh auth token`)
    /// when this machine cannot get one: it holds no key for that agent, or
    /// it holds the key but minting fails.
    ///
    /// The second case is a cloud session: the bootstrap writes wren's key from
    /// Secret Manager, but the Claude Code proxy refuses GitHub's
    /// installation-token endpoint ("Access to this GitHub API path is not
    /// permitted through this proxy"), so every mint fails there. Treating that
    /// as an error left cloud sessions unable to read at all, though they hold
    /// a working GH_TOKEN (2026-12-03).
    ///
    /// Reads only. It grants nothing new: the caller already holds that
    /// credential, and the read checks have refused anything but a read before
    /// this runs. Writes keep `mint_token`, which never falls back, so they
    /// stay attributed to an agent's App. An agent the registry does not know
    /// is still an error.
    fn read_token(&self, agent: &[u8]) -> Res<Vec<u8>> {
        let known = sh::is_readable(&self.registry)
            && !column(&self.registry, agent, 2).is_empty()
            && !column(&self.registry, agent, 3).is_empty();
        if !known {
            return self.mint_token(agent, b"nothing was read");
        }
        let key = cat(&[&self.key_dir, b"/", agent, b".pem"]);
        if !sh::is_readable(&key) {
            return self.read_fallback(
                agent,
                &cat(&[b"no ", agent, b" key on this machine"]),
                &key,
            );
        }
        let (o, st) = self.login(agent);
        let tok = sh::subst(o);
        if st == 0 && !tok.is_empty() {
            return Ok(tok);
        }
        self.read_fallback(
            agent,
            &cat(&[b"could not mint a token for the ", agent, b" app"]),
            &key,
        )
    }

    /// `read_token`'s fallback to the caller's credential, announced on stderr
    /// with `why` (no key, or a failed mint).
    fn read_fallback(&self, _agent: &[u8], why: &[u8], key: &[u8]) -> Res<Vec<u8>> {
        match crate::token() {
            Ok((tok, from)) => {
                err(&cat(&[
                    b"agent-app: ",
                    why,
                    b"; reading with ",
                    from.as_bytes(),
                    b" instead (reads only)\n",
                ]));
                Ok(tok.into_bytes())
            }
            Err(crate::TokenFail::Read(m)) => Err(die(&cat(&[
                why,
                b" (key: ",
                key,
                b") and no fallback credential (",
                m.as_bytes(),
                b"); nothing was read",
            ]))),
            Err(crate::TokenFail::Crash(_)) => Err(die(&cat(&[
                why,
                b" (key: ",
                key,
                b") and reading the fallback credential failed; nothing was read",
            ]))),
        }
    }

    // --- gh as the agent ----------------------------------------------------

    fn gh_cmd(&self, token: &[u8], args: &[&[u8]]) -> Command {
        let mut c = Command::new(sh::os(&self.gh));
        for a in args {
            c.arg(sh::os(a));
        }
        c.env("GH_TOKEN", sh::os(token)).env("GITHUB_TOKEN", "");
        c
    }

    fn gh(&self, token: &[u8], args: &[&[u8]], o: Io, e: Io) -> (i32, Vec<u8>) {
        let mut c = self.gh_cmd(token, args);
        run(line::GH_AS, &mut c, o, e)
    }

    /// `exec_gh_as`: only returns when gh could not be started.
    fn exec_gh(&self, token: &[u8], args: &[&[u8]]) -> i32 {
        let _ = std::io::stdout().flush();
        let mut c = self.gh_cmd(token, args);
        let e = c.exec();
        let prog = std::env::args_os()
            .next()
            .map(|a| a.as_bytes().to_vec())
            .unwrap_or_default();
        let what = if !self.gh.contains(&b'/') && e.kind() == std::io::ErrorKind::NotFound {
            cat(&[b"exec: ", &self.gh, b": not found"])
        } else {
            cat(&[&self.gh, b": ", sh::strerror(&e).as_bytes()])
        };
        err(&cat(&[
            &prog,
            format!(": line {}: ", line::EXEC_GH).as_bytes(),
            &what,
            b"\n",
        ]));
        sh::spawn_failure_status(&e)
    }

    fn pass(&self, token: &[u8], head: &[&[u8]], rest: &[Vec<u8>]) -> Res {
        let mut v: Vec<&[u8]> = head.to_vec();
        v.extend(rest.iter().map(Vec::as_slice));
        Err(self.exec_gh(token, &v))
    }

    // --- pull requests ------------------------------------------------------

    fn pr_create(&self, args: &[Vec<u8>]) -> Res {
        let (agent, rest) = take_agent(args)
            .ok_or_else(|| die(b"usage: pr-create [--agent <agent>] [gh pr create args]"))?;
        let tok = self.mint_token(&agent, b"the PR was NOT opened")?;
        to_caller_dir()?;
        self.pass(&tok, &[b"pr", b"create"], rest)
    }

    fn pr_passthrough(&self, verb: &[u8], usage: &str, args: &[Vec<u8>]) -> Res {
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        need_target("pr", usage, arg(rest, 0))?;
        let tok = self.mint_token(&agent, b"the PR was NOT changed")?;
        to_caller_dir()?;
        self.pass(&tok, &[b"pr", verb], rest)
    }

    fn pr_comment(&self, args: &[Vec<u8>]) -> Res {
        let usage = "pr-comment [--agent <agent>] <pr> --body-file <f> | --body <s>";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        need_target("pr", usage, arg(rest, 0))?;
        if !has_body(rest.get(1..).unwrap_or(&[])) {
            return Err(die(&cat(&[
                b"usage: ",
                usage.as_bytes(),
                b"   (give the body: without it gh waits for an editor)",
            ])));
        }
        let tok = self.mint_token(&agent, b"the comment was NOT posted")?;
        to_caller_dir()?;
        self.pass(&tok, &[b"pr", b"comment"], rest)
    }

    fn pr_review(&self, args: &[Vec<u8>]) -> Res {
        let usage = "pr-review [--agent <agent>] <pr> (--approve | --comment | --request-changes) [--body-file <f> | --body <s>]";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        need_target("pr", usage, arg(rest, 0))?;
        review_args(usage, rest.get(1..).unwrap_or(&[]))?;
        let tok = self.mint_token(&agent, b"the review was NOT posted")?;
        to_caller_dir()?;
        self.pass(&tok, &[b"pr", b"review"], rest)
    }

    fn pr_node_id(&self, tok: &[u8], pr: &[u8], repo: &Option<Vec<u8>>) -> Option<Vec<u8>> {
        let mut v: Vec<&[u8]> = vec![b"pr", b"view", pr];
        if let Some(r) = repo {
            v.push(b"--repo");
            v.push(r);
        }
        v.extend_from_slice(&[b"--json", b"id", b"--jq", b".id"]);
        let (st, o) = self.gh(tok, &v, Io::Capture, Io::Inherit);
        let id = sh::subst(o);
        if st == 0 && !id.is_empty() {
            Some(id)
        } else {
            None
        }
    }

    /// `hold_state`: Some(its answer) when gh succeeded.
    fn hold_state(&self, tok: &[u8], id: &[u8]) -> Option<Vec<u8>> {
        let idarg = cat(&[b"id=", id]);
        let q = cat(&[b"query=", HOLD_QUERY.as_bytes()]);
        let j = hold_jq();
        let (st, o) = self.gh(
            tok,
            &[
                b"api",
                b"graphql",
                b"-f",
                &idarg,
                b"-f",
                &q,
                b"--jq",
                j.as_bytes(),
            ],
            Io::Capture,
            Io::Inherit,
        );
        if st == 0 {
            Some(sh::subst(o))
        } else {
            None
        }
    }

    /// The dequeue guard's reading of the PR's merge queue (QUEUE_QUERY);
    /// Err(why) when GitHub could not be asked or its answer not read.
    fn queue_spot(&self, tok: &[u8], id: &[u8]) -> Result<Dequeue, String> {
        let idarg = cat(&[b"id=", id]);
        let q = cat(&[b"query=", QUEUE_QUERY.as_bytes()]);
        let (st, o) = self.gh(
            tok,
            &[b"api", b"graphql", b"-f", &idarg, b"-f", &q],
            Io::Capture,
            Io::Inherit,
        );
        if st != 0 {
            return Err(format!("gh api graphql exited {st}"));
        }
        dequeue_check(&o)
    }

    /// The dequeue guard (pr-hold, pr-update-branch), read just before the
    /// change it guards. Ok(note): go ahead; `note` is empty unless --force
    /// overrode a refusal, and is then posted on the PR. When the queue
    /// cannot be read it decides from the PR's own mergeQueueEntry: a PR
    /// not in the queue is never refused.
    fn dequeue_guard(
        &self,
        tok: &[u8],
        id: &[u8],
        pr: &[u8],
        force: bool,
        not_done: &[u8],
        hint: &[u8],
    ) -> Res<Vec<u8>> {
        let why = match self.queue_spot(tok, id) {
            Ok(d) if d.allowed() => return Ok(Vec::new()),
            Ok(d) if force => return Ok(forced_dequeue_note(&d)),
            Ok(d) => return Err(die(&dequeue_refusal(pr, &d, not_done, hint))),
            Err(why) => why,
        };
        let queued = self.hold_state(tok, id).map(|st| read5(&st)[1].clone());
        match queued {
            Some(q) if q.as_slice() == b"false" => Ok(Vec::new()),
            _ if force => Ok(UNREAD_QUEUE_NOTE.to_vec()),
            q => {
                let known: &[u8] = if q.is_some() {
                    b"it is in the queue"
                } else {
                    b"nor whether it is in the queue"
                };
                Err(die(&cat(&[
                    b"could not read the merge queue for ",
                    pr,
                    b" (",
                    why.as_bytes(),
                    b"), ",
                    known,
                    b"; ",
                    not_done,
                    b". ",
                    hint,
                ])))
            }
        }
    }

    fn pr_update_branch(&self, args: &[Vec<u8>]) -> Res {
        let usage = "pr-update-branch [--agent <agent>] <pr> [--rebase] [--force --reason <s>]";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        need_target("pr", usage, arg(rest, 0))?;
        let pr = rest[0].clone();
        let u = update_branch_args(usage, &rest[1..])?;
        let repo = repo_arg(&u.pass);
        let tok = self.mint_token(&agent, b"the branch was NOT updated")?;
        to_caller_dir()?;
        let id = self.pr_node_id(&tok, &pr, &repo).ok_or_else(|| {
            die(&cat(&[
                b"could not look ",
                &pr,
                b" up; the branch was NOT updated",
            ]))
        })?;
        let note = self.dequeue_guard(
            &tok,
            &id,
            &pr,
            u.force,
            b"the branch was NOT updated. A queued PR is already tested on top of the latest main, so it needs no update",
            &dequeue_hint(&pr, b"pr-update-branch"),
        )?;
        let mut v: Vec<&[u8]> = vec![b"pr", b"update-branch", &pr];
        v.extend(u.pass.iter().map(Vec::as_slice));
        let (st, _) = self.gh(&tok, &v, Io::Inherit, Io::Inherit);
        if st != 0 {
            return Err(st);
        }
        if !note.is_empty() {
            let body = cat(&[
                b"Branch updated by the ",
                &agent,
                b" agent while in the merge queue: ",
                &u.reason,
                &note,
            ]);
            let mut v: Vec<&[u8]> = vec![b"pr", b"comment", &pr];
            if let Some(r) = &repo {
                v.push(b"--repo");
                v.push(r);
            }
            v.push(b"--body");
            v.push(&body);
            if self.gh(&tok, &v, Io::Null, Io::Inherit).0 != 0 {
                return Err(die(&cat(&[
                    &pr,
                    b"'s branch was updated, but the --force reason was NOT posted",
                ])));
            }
        }
        Ok(())
    }

    fn pr_enqueue(&self, args: &[Vec<u8>]) -> Res {
        let usage = "pr-enqueue [--agent <agent>] <pr> [gh pr merge args, never --admin]";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        let flags = enqueue_args(rest)?;
        need_target("pr", usage, arg(rest, 0))?;
        let pr = arg(rest, 0).to_vec();
        let tok = self.mint_token(&agent, b"auto-merge was NOT armed")?;
        to_caller_dir()?;
        let id = self.pr_node_id(&tok, &pr, &flags.repo).ok_or_else(|| {
            die(&cat(&[
                b"could not look ",
                &pr,
                b" up; auto-merge was NOT armed",
            ]))
        })?;
        let st = self.hold_state(&tok, &id).ok_or_else(|| {
            die(&cat(&[
                b"could not read ",
                &pr,
                b" from GitHub; auto-merge was NOT armed",
            ]))
        })?;
        let f = read5(&st);
        let (labelled, pr_state, gate) = (&f[2], &f[3], &f[4]);
        if labelled.as_slice() == b"true" {
            return Err(die(&cat(&[
                &pr,
                b" is held (",
                HOLD_LABEL.as_bytes(),
                b"); auto-merge was NOT armed. If the hold should end, run pr-unhold ",
                &pr,
                b" first",
            ])));
        }
        if gate.as_slice() == RELEASE_HOLD_LABEL.as_bytes() {
            return Err(die(&cat(&[&pr, b" is held by release-hold (", gate, b": its development deploy is red); auto-merge was NOT armed. The gate re-arms the PR itself once development is green again, so leave it to the gate"])));
        } else if gate.as_slice() == BETA_GATE_LABEL.as_bytes() {
            return Err(die(&cat(&[&pr, b" is held by release-beta-gate (", gate, b": its beta build is not green); auto-merge was NOT armed. The gate re-arms the PR itself once the beta is built, so leave it to the gate"])));
        } else if !(gate.as_slice() == b"-" || gate.is_empty()) {
            return Err(die(&cat(&[
                &pr,
                b" carries an unknown hold (",
                gate,
                b"); auto-merge was NOT armed",
            ])));
        }
        match pr_state.as_slice() {
            b"OPEN" => {}
            b"MERGED" => {
                out(&cat(&[b"agent-app: ", &pr, b" is already merged\n"]));
                return Ok(());
            }
            other => {
                let shown: &[u8] = if other.is_empty() { b"unknown" } else { other };
                return Err(die(&cat(&[
                    &pr,
                    b" is ",
                    shown,
                    b", not open; auto-merge was NOT armed",
                ])));
            }
        }
        let mut v: Vec<&[u8]> = vec![b"pr", b"merge"];
        v.extend(rest.iter().map(Vec::as_slice));
        if !flags.auto {
            v.push(b"--auto");
        }
        if !flags.method {
            v.push(b"--squash");
        }
        let (mst, _) = self.gh(&tok, &v, Io::Inherit, Io::Inherit);
        if mst != 0 {
            return Err(die(&cat(&[
                b"gh pr merge failed; auto-merge was NOT armed on ",
                &pr,
            ])));
        }
        let tries = arith(&sh::env_or("AGENT_APP_VERIFY_TRIES", b"5"));
        let idarg = cat(&[b"id=", &id]);
        let q = cat(&[b"query=", ENQUEUE_QUERY.as_bytes()]);
        let mut state: Vec<u8> = Vec::new();
        let mut i: i64 = 1;
        while i <= tries {
            let (gst, o) = self.gh(
                &tok,
                &[
                    b"api",
                    b"graphql",
                    b"-f",
                    &idarg,
                    b"-f",
                    &q,
                    b"--jq",
                    ENQUEUE_JQ.as_bytes(),
                ],
                Io::Capture,
                Io::Inherit,
            );
            state = if gst == 0 { sh::subst(o) } else { Vec::new() };
            if state.starts_with(b"queue ") {
                let f = sh::read_fields(first_line(&state), b" \t\n", 3);
                out(&cat(&[
                    b"agent-app: ",
                    &pr,
                    b" is in the merge queue (mergeQueueEntry: position ",
                    &f[1],
                    b", ",
                    &f[2],
                    b")\n",
                ]));
                return Ok(());
            }
            if state.starts_with(b"auto ") {
                let f = sh::read_fields(first_line(&state), b" \t\n", 3);
                out(&cat(&[
                    b"agent-app: ",
                    &pr,
                    b" has auto-merge armed by ",
                    &f[1],
                    b" (autoMergeRequest: ",
                    &f[2],
                    b"); it joins the merge queue when its checks pass\n",
                ]));
                return Ok(());
            }
            if state.as_slice() == b"none MERGED" {
                out(&cat(&[b"agent-app: ", &pr, b" is already merged\n"]));
                return Ok(());
            }
            if test_lt(i, &sh::env_or("AGENT_APP_VERIFY_TRIES", b"5")) {
                let mut c = Command::new("sleep");
                c.arg(sh::os(&sh::env_or("AGENT_APP_VERIFY_SLEEP", b"2")));
                let (sst, _) = run(line::SLEEP, &mut c, Io::Inherit, Io::Inherit);
                if sst != 0 {
                    return Err(sst);
                }
            }
            i += 1;
        }
        let shown: &[u8] = if state.is_empty() {
            b"no answer"
        } else {
            &state
        };
        Err(die(&cat(&[
            b"gh reported success, but GitHub shows neither autoMergeRequest nor mergeQueueEntry on ",
            &pr,
            b" (",
            shown,
            b"); it is NOT queued",
        ])))
    }

    fn pr_hold(&self, args: &[Vec<u8>]) -> Res {
        let usage = "pr-hold [--agent <agent>] <pr> [--reason <s> [--force]]";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        need_target("pr", usage, arg(rest, 0))?;
        let pr = rest[0].clone();
        let h = hold_args(usage, true, &rest[1..])?;
        let tok = self.mint_token(&agent, b"the PR was NOT held")?;
        to_caller_dir()?;
        let id = self.pr_node_id(&tok, &pr, &h.repo).ok_or_else(|| {
            die(&cat(&[
                b"could not look ",
                &pr,
                b" up; the PR was NOT held",
            ]))
        })?;
        let st = self.hold_state(&tok, &id).ok_or_else(|| {
            die(&cat(&[
                b"could not read ",
                &pr,
                b" from GitHub; the PR was NOT held",
            ]))
        })?;
        let f = read5(&st);
        if f[3].as_slice() != b"OPEN" {
            let shown: &[u8] = if f[3].is_empty() { b"unknown" } else { &f[3] };
            return Err(die(&cat(&[
                &pr,
                b" is ",
                shown,
                b", not open; nothing to hold",
            ])));
        }
        // The dequeue guard, before anything changes: holding a queued PR
        // takes it out of the queue.
        let hint = dequeue_hint(&pr, b"pr-hold");
        let mut forced_note = if f[1].as_slice() == b"true" {
            self.dequeue_guard(
                &tok,
                &id,
                &pr,
                h.force,
                b"the PR was NOT held and nothing was changed",
                &hint,
            )?
        } else {
            Vec::new()
        };
        let added_label = f[2].as_slice() != b"true";
        let with_repo = |head: &[&[u8]], tail: &[&[u8]]| -> Vec<Vec<u8>> {
            let mut v: Vec<Vec<u8>> = head.iter().map(|x| x.to_vec()).collect();
            if let Some(r) = &h.repo {
                v.push(b"--repo".to_vec());
                v.push(r.clone());
            }
            v.extend(tail.iter().map(|x| x.to_vec()));
            v
        };
        let gh_v = |v: Vec<Vec<u8>>| -> i32 {
            let refs: Vec<&[u8]> = v.iter().map(Vec::as_slice).collect();
            self.gh(&tok, &refs, Io::Null, Io::Inherit).0
        };
        if f[2].as_slice() != b"true" {
            let v = with_repo(
                &[b"pr", b"edit", &pr],
                &[b"--add-label", HOLD_LABEL.as_bytes()],
            );
            if gh_v(v) != 0 {
                return Err(die(&cat(&[
                    b"could not add ",
                    HOLD_LABEL.as_bytes(),
                    b" to ",
                    &pr,
                    b"; nothing was changed and the PR is NOT held",
                ])));
            }
        }
        let mut disable_failed = false;
        if f[0].as_slice() == b"true" {
            let v = with_repo(&[b"pr", b"merge", &pr], &[b"--disable-auto"]);
            if gh_v(v) != 0 {
                disable_failed = true;
            }
        }
        let st = self.hold_state(&tok, &id).ok_or_else(|| {
            die(&cat(&[
                b"could not read ",
                &pr,
                b" back from GitHub; it is labelled, but check the hold by hand",
            ]))
        })?;
        let f = read5(&st);
        let mut dequeued: &[u8] = b"";
        if f[1].as_slice() == b"true" {
            // The guard again, just before the mutation: the PR may have
            // joined the queue, or moved in it, since the first read.
            match self.dequeue_guard(
                &tok,
                &id,
                &pr,
                h.force,
                b"it was NOT taken out of the merge queue",
                &hint,
            ) {
                Ok(n) if !n.is_empty() => forced_note = n,
                Ok(_) => {}
                Err(st) => {
                    let mut undone: &[u8] = b"";
                    if added_label {
                        let v = with_repo(
                            &[b"pr", b"edit", &pr],
                            &[b"--remove-label", HOLD_LABEL.as_bytes()],
                        );
                        if gh_v(v) == 0 {
                            undone = b"; the label it added was removed again";
                        }
                    }
                    err(&cat(&[
                        b"agent-app: ",
                        &pr,
                        b" is NOT held: it joined or moved in the merge queue while being held, auto-merge is off but the entry stays queued and can still merge",
                        undone,
                        b"\n",
                    ]));
                    return Err(st);
                }
            }
            let idarg = cat(&[b"id=", &id]);
            let q = cat(&[b"query=", DEQUEUE_MUTATION.as_bytes()]);
            let (dst, _) = self.gh(
                &tok,
                &[b"api", b"graphql", b"-f", &idarg, b"-f", &q],
                Io::Null,
                Io::Inherit,
            );
            if dst != 0 {
                return Err(die(&cat(&[
                    b"could not take ",
                    &pr,
                    b" out of the merge queue; it is labelled but NOT held",
                ])));
            }
            dequeued = b" and taken out of the merge queue";
        }
        if disable_failed {
            return Err(die(&cat(&[
                b"could not turn auto-merge off on ",
                &pr,
                b"; it is labelled",
                dequeued,
                b", but NOT held: it can still merge",
            ])));
        }
        let st = self.hold_state(&tok, &id).ok_or_else(|| {
            die(&cat(&[
                b"could not read ",
                &pr,
                b" back from GitHub; check the hold by hand",
            ]))
        })?;
        let f = read5(&st);
        if !(f[0].as_slice() == b"false"
            && f[1].as_slice() == b"false"
            && f[2].as_slice() == b"true")
        {
            return Err(die(&cat(&[
                b"GitHub still shows auto-merge armed: ",
                &f[0],
                b", in the merge queue: ",
                &f[1],
                b", ",
                HOLD_LABEL.as_bytes(),
                b": ",
                &f[2],
                b"; ",
                &pr,
                b" is NOT held",
            ])));
        }
        out(&cat(&[
            b"agent-app: ",
            &pr,
            b" is held: ",
            HOLD_LABEL.as_bytes(),
            b" on, auto-merge off, not in the merge queue\n",
        ]));
        if !h.reason.is_empty() {
            let body = cat(&[
                b"Held by the ",
                &agent,
                b" agent: ",
                &h.reason,
                &forced_note,
                b"\n\nThe `",
                HOLD_LABEL.as_bytes(),
                b"` label is on and auto-merge is off. To release it: `bazel run //tools/agent-app -- pr-unhold ",
                &pr,
                b"`, then `pr-enqueue ",
                &pr,
                b"` when it should land.",
            ]);
            let v = with_repo(&[b"pr", b"comment", &pr], &[b"--body", &body]);
            if gh_v(v) != 0 {
                return Err(die(&cat(&[
                    &pr,
                    b" is held, but the reason was NOT posted",
                ])));
            }
        }
        Ok(())
    }

    fn pr_unhold(&self, args: &[Vec<u8>]) -> Res {
        let usage = "pr-unhold [--agent <agent>] <pr>";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        need_target("pr", usage, arg(rest, 0))?;
        let pr = rest[0].clone();
        let h = hold_args(usage, false, &rest[1..])?;
        let tok = self.mint_token(&agent, b"the hold was NOT released")?;
        to_caller_dir()?;
        let id = self.pr_node_id(&tok, &pr, &h.repo).ok_or_else(|| {
            die(&cat(&[
                b"could not look ",
                &pr,
                b" up; the hold was NOT released",
            ]))
        })?;
        let mut v: Vec<&[u8]> = vec![b"pr", b"edit", &pr];
        if let Some(r) = &h.repo {
            v.push(b"--repo");
            v.push(r);
        }
        v.push(b"--remove-label");
        v.push(HOLD_LABEL.as_bytes());
        if self.gh(&tok, &v, Io::Null, Io::Inherit).0 != 0 {
            return Err(die(&cat(&[
                b"could not remove ",
                HOLD_LABEL.as_bytes(),
                b" from ",
                &pr,
                b"; the hold was NOT released",
            ])));
        }
        let st = self.hold_state(&tok, &id).ok_or_else(|| {
            die(&cat(&[
                b"could not read ",
                &pr,
                b" back from GitHub; check the label by hand",
            ]))
        })?;
        let f = read5(&st);
        if f[2].as_slice() != b"false" {
            return Err(die(&cat(&[
                b"GitHub still shows ",
                HOLD_LABEL.as_bytes(),
                b" on ",
                &pr,
                b"; the hold was NOT released",
            ])));
        }
        out(&cat(&[
            b"agent-app: ",
            &pr,
            b": ",
            HOLD_LABEL.as_bytes(),
            b" removed. Auto-merge was NOT re-armed; run pr-enqueue ",
            &pr,
            b" when it should land\n",
        ]));
        Ok(())
    }

    // --- Actions ------------------------------------------------------------

    fn need_perm_write(&self, agent: &[u8], perm: &[u8], label: &[u8]) -> Res {
        if !sh::is_readable(&self.permissions) {
            return Err(die(&cat(&[
                b"cannot read ",
                &self.permissions,
                b"; nothing was run",
            ])));
        }
        let a = awk_v(agent);
        let rows = table(&self.permissions).unwrap_or_default();
        let mut level = Vec::new();
        for r in &rows {
            if field(r, 1) == a.as_slice() && field(r, 2) == perm {
                level.extend_from_slice(field(r, 3));
                level.push(b'\n');
            }
        }
        let level = sh::subst(level);
        if level.as_slice() == b"write" || level.as_slice() == b"admin" {
            return Ok(());
        }
        let mut who = Vec::new();
        for r in &rows {
            if field(r, 2) == perm && (field(r, 3) == b"write" || field(r, 3) == b"admin") {
                who.extend_from_slice(field(r, 1));
                who.push(b' ');
            }
        }
        if who.is_empty() {
            return Err(die(&cat(&[
                b"the ",
                agent,
                b" app has no ",
                label,
                b" write, and no agent App does (permissions.tsv); nothing was run",
            ])));
        }
        let first = match who.iter().position(|&c| c == b' ') {
            Some(i) => &who[..i],
            None => &who[..],
        };
        let all = who.strip_suffix(b" ").unwrap_or(&who);
        Err(die(&cat(&[
            b"the ",
            agent,
            b" app has no ",
            label,
            b" write (permissions.tsv), so GitHub would refuse; use --agent ",
            first,
            b" (has it: ",
            all,
            b")",
        ])))
    }

    fn need_actions_write(&self, agent: &[u8]) -> Res {
        self.need_perm_write(agent, b"actions", b"Actions")
    }

    fn run_passthrough(&self, verb: &[u8], usage: &str, not_done: &[u8], args: &[Vec<u8>]) -> Res {
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        let id = arg(rest, 0);
        if id.is_empty() || !id.iter().all(u8::is_ascii_digit) {
            return Err(die(&cat(&[
                b"usage: ",
                usage.as_bytes(),
                b"   (<run-id> is the number in the run's URL)",
            ])));
        }
        self.need_actions_write(&agent)?;
        let tok = self.mint_token(&agent, not_done)?;
        to_caller_dir()?;
        self.pass(&tok, &[b"run", verb], rest)
    }

    /// `read`: a GitHub read (PR, run, workflow, issue, repo, release state,
    /// or a GET/GraphQL query) as the agent app. agent-guard sends every raw
    /// `gh` read in this repo here, so reads go through a Bazel target too.
    /// Only read forms pass `read_args`; anything that could write is refused
    /// before a token is minted.
    fn gh_read(&self, args: &[Vec<u8>]) -> Res {
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", READ_USAGE.as_bytes()])))?;
        read_args(rest)?;
        let tok = self.read_token(&agent)?;
        to_caller_dir()?;
        if is_pr_view(rest) {
            return self.pr_view(&tok, rest);
        }
        self.pass(&tok, &[], rest)
    }

    /// `read pr view`: gh's GraphQL view, enriched when `--json` asks for
    /// queue or review state; and, where GitHub GraphQL is refused (Claude
    /// Code cloud sessions), the same view built from REST instead
    /// (pr_view_rest.rs). Any other failure surfaces as gh reported it.
    fn pr_view(&self, tok: &[u8], rest: &[Vec<u8>]) -> Res {
        let rw = rewrite_pr_view_json_args(rest);
        let gh_args: Vec<&[u8]> = match &rw {
            Some(rw) => rw.gh_args.iter().map(Vec::as_slice).collect(),
            None => rest.iter().map(Vec::as_slice).collect(),
        };
        let (st, o, e) = self.gh_both(tok, &gh_args);
        if st != 0 {
            if pr_view_rest::graphql_refused(&e) {
                err(b"agent-app: GitHub GraphQL is refused here; showing the PR from the REST API instead\n");
                return self.pr_view_rest(tok, rest);
            }
            err(&e);
            out(&o);
            return Err(st);
        }
        err(&e);
        let Some(rw) = rw else {
            out(&o);
            return Ok(());
        };
        let enrichment =
            extract_json_str(&o, "id").and_then(|id| self.pr_enrichment(tok, id.as_bytes()));
        if let Some(enriched) = enrich_pr_view_json(
            &o,
            &rw.requested_fields,
            rw.id_was_requested,
            enrichment.as_ref(),
        ) {
            out(&enriched);
        } else {
            out(&o);
        }
        Ok(())
    }

    /// gh with stdout and stderr both captured: (status, stdout, stderr).
    fn gh_both(&self, token: &[u8], args: &[&[u8]]) -> (i32, Vec<u8>, Vec<u8>) {
        let _ = std::io::stdout().flush();
        let mut c = self.gh_cmd(token, args);
        c.stdin(Stdio::null());
        match c.output() {
            Ok(r) => (sh::status_code(r.status), r.stdout, r.stderr),
            Err(x) => (
                sh::spawn_failure_status(&x),
                Vec::new(),
                sh::spawn_diag(line::GH_AS, &c, &x),
            ),
        }
    }

    /// GET one REST path with `gh api`, parsed. gh's own error goes to stderr.
    fn rest_get(&self, tok: &[u8], path: &str) -> Res<serde_json::Value> {
        let (st, o) = self.gh(
            tok,
            &[
                b"api",
                b"-H",
                b"Accept: application/vnd.github+json",
                path.as_bytes(),
            ],
            Io::Capture,
            Io::Inherit,
        );
        if st != 0 {
            return Err(st);
        }
        serde_json::from_slice(&o)
            .map_err(|e| die(format!("GitHub's answer for {path} is not JSON: {e}").as_bytes()))
    }

    /// `pr view` from REST: the pull request, then reviews, comments and check
    /// runs only when the view needs them (one page of 100 each).
    fn pr_view_rest(&self, tok: &[u8], rest: &[Vec<u8>]) -> Res {
        use pr_view_rest as rv;
        let words: Vec<String> = rest[2..]
            .iter()
            .map(|a| String::from_utf8_lossy(a).into_owned())
            .collect();
        let a = rv::parse_args(&words).map_err(|m| die(m.as_bytes()))?;
        let t = rv::target(&a, || {
            let mut c = Command::new("git");
            c.args(["branch", "--show-current"]);
            let (st, o) = run(line::GH_AS, &mut c, Io::Capture, Io::Null);
            (st == 0).then(|| String::from_utf8_lossy(&sh::subst(o)).into_owned())
        })
        .map_err(|m| die(m.as_bytes()))?;
        let repo = rv::repo_path(&t);
        let number = match &t.sel {
            rv::Selector::Number(n) => *n,
            rv::Selector::Branch(b) => {
                let found = self.rest_get(tok, &rv::branch_lookup_path(&t, b))?;
                found[0]["number"].as_u64().ok_or_else(|| {
                    die(format!("no pull requests found for branch \"{b}\"").as_bytes())
                })?
            }
        };
        let base = format!("repos/{repo}");
        let mut f = rv::Fetched {
            pr: self.rest_get(tok, &format!("{base}/pulls/{number}"))?,
            ..Default::default()
        };
        let need = rv::needs(&a);
        if need.reviews {
            f.reviews =
                Some(self.rest_get(tok, &format!("{base}/pulls/{number}/reviews?per_page=100"))?);
        }
        if need.comments {
            f.comments = Some(self.rest_get(
                tok,
                &format!("{base}/issues/{number}/comments?per_page=100"),
            )?);
        }
        if need.checks {
            let sha = f.pr["head"]["sha"].as_str().unwrap_or("").to_string();
            f.checks = Some(self.rest_get(
                tok,
                &format!("{base}/commits/{sha}/check-runs?per_page=100"),
            )?);
        }
        let Some(fields) = &a.json else {
            out(rv::render_text(&f).as_bytes());
            return Ok(());
        };
        let v = rv::render_json(fields, &f).map_err(|m| die(m.as_bytes()))?;
        let Some(expr) = &a.jq else {
            let pretty = serde_json::to_string_pretty(&v).unwrap_or_default();
            out(format!("{pretty}\n").as_bytes());
            return Ok(());
        };
        // gh applies --jq with its built-in jq: strings raw, other values as
        // compact JSON when not on a terminal. With no gh to do that here,
        // the jq on PATH does the same (-r -c).
        let compact = serde_json::to_vec(&v).unwrap_or_default();
        let mut c = Command::new("jq");
        c.args(["-r", "-c"]).arg(expr);
        let (st, o) = run_with_input(line::GH_AS, &mut c, &compact);
        out(&o);
        if st != 0 {
            return Err(st);
        }
        Ok(())
    }

    /// Fetch `mergeQueueEntry` and `latestReviews` for a PR node ID via GraphQL.
    fn pr_enrichment(&self, tok: &[u8], id: &[u8]) -> Option<PrEnrichment> {
        let idarg = cat(&[b"id=", id]);
        let q = cat(&[b"query=", PR_ENRICH_QUERY.as_bytes()]);
        let (st, o) = self.gh(
            tok,
            &[b"api", b"graphql", b"-f", &idarg, b"-f", &q],
            Io::Capture,
            Io::Null,
        );
        if st != 0 {
            return None;
        }
        parse_pr_enrichment(&o)
    }

    /// Print unambiguous PR status including `mergeQueueEntry` and ruleset approvals.
    fn pr_status(&self, args: &[Vec<u8>]) -> Res {
        let usage = "pr-status [--agent <agent>] <pr> [--repo <owner/repo>] [--json]";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        need_target("pr", usage, arg(rest, 0))?;
        let pr = rest[0].clone();
        let opts = pr_status_args(usage, &rest[1..])?;
        let tok = self.read_token(&agent)?;
        to_caller_dir()?;
        let mut gh_args: Vec<&[u8]> = vec![b"pr", b"view", &pr];
        if let Some(r) = &opts.repo {
            gh_args.push(b"--repo");
            gh_args.push(r);
        }
        let fields = "id,number,title,url,state,isDraft,mergeStateStatus,reviewDecision,autoMergeRequest,labels";
        gh_args.extend_from_slice(&[b"--json", fields.as_bytes()]);
        let (st, o) = self.gh(&tok, &gh_args, Io::Capture, Io::Inherit);
        if st != 0 {
            out(&o);
            return Err(st);
        }
        let enrichment =
            extract_json_str(&o, "id").and_then(|id| self.pr_enrichment(&tok, id.as_bytes()));
        if opts.json {
            let requested: Vec<String> = fields
                .split(',')
                .map(str::to_string)
                .chain(std::iter::once("mergeQueueEntry".to_string()))
                .collect();
            if let Some(enriched) = enrich_pr_view_json(&o, &requested, false, enrichment.as_ref())
            {
                out(&enriched);
            } else {
                out(&o);
            }
            return Ok(());
        }
        if let Some(formatted) = format_pr_status(&o, enrichment.as_ref()) {
            out(&formatted);
        } else {
            out(&o);
        }
        Ok(())
    }

    fn workflow_run(&self, args: &[Vec<u8>]) -> Res {
        let usage = "workflow-run [--agent <agent>] <workflow.yaml> [-f k=v ...] [--ref main]";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        need_target("workflow", usage, arg(rest, 0))?;
        let wf = rest[0].clone();
        let inputs = &rest[1..];
        workflow_args(usage, inputs)?;
        if !sh::is_readable(&self.allowlist) {
            return Err(die(&cat(&[
                b"cannot read ",
                &self.allowlist,
                b"; nothing was run",
            ])));
        }
        let list = std::fs::read(sh::path(&self.allowlist)).unwrap_or_default();
        let allowed = allowlist(&list);
        let declared = allowlist_entry(&list, &wf);
        if !allowed_has(&allowed, &wf) || declared.is_none() {
            let shown: Vec<u8> = allowed
                .split(|&c| c == b'\n')
                .collect::<Vec<_>>()
                .join(&b", "[..]);
            return Err(die(&cat(&[
                b"refusing to start '",
                &wf,
                b"': not in ",
                &sh::basename(&self.allowlist),
                b" (allowed: ",
                &shown,
                b")",
            ])));
        }
        workflow_inputs_ok(&wf, &declared.unwrap_or_default(), inputs)?;
        self.need_actions_write(&agent)?;
        let tok = self.mint_token(&agent, b"the workflow was NOT started")?;
        to_caller_dir()?;
        let mut v: Vec<Vec<u8>> = vec![wf];
        v.extend_from_slice(inputs);
        self.pass(&tok, &[b"workflow", b"run"], &v)
    }

    // --- branches -----------------------------------------------------------

    fn remote_sha(&self, tok: &[u8], br: &[u8]) -> Option<Vec<u8>> {
        let path = cat(&[b"repos/{owner}/{repo}/git/ref/heads/", br]);
        let (st, o) = self.gh(
            tok,
            &[b"api", &path, b"--jq", b".object.sha"],
            Io::Capture,
            Io::Null,
        );
        if st != 0 {
            return None;
        }
        let sha = sh::subst(o);
        if sha.len() == 40 && sha.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
            Some(sha)
        } else {
            None
        }
    }

    fn branch_delete(&self, args: &[Vec<u8>]) -> Res {
        let usage = "branch-delete [--agent <agent>] [--abandoned <pr>] <branch>...";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        let (abandoned, rest) =
            take_abandoned(rest).map_err(|e| die(&cat(&[e, b"; usage: ", usage.as_bytes()])))?;
        need_target("branch", usage, arg(rest, 0))?;
        if self.landed.is_empty() {
            return Err(die(
                b"cannot find the landed gate (//tools/landed) beside this program or in its runfiles; nothing was deleted",
            ));
        }
        if !is_runnable(&self.landed) {
            return Err(die(&cat(&[
                b"cannot run ",
                &self.landed,
                b"; nothing was deleted",
            ])));
        }
        let tok = self.mint_token(&agent, b"nothing was deleted")?;
        to_caller_dir()?;
        let mut kept = 0;
        let keep = |kept: &mut i32, br: &[u8], why: &[u8]| {
            err(&cat(&[b"kept ", br, b": ", why, b"\n"]));
            *kept += 1;
        };
        for br in rest {
            let br = br.as_slice();
            if !plain_branch_name(br) {
                keep(&mut kept, br, b"not a plain branch name");
                continue;
            }
            if matches!(br, b"main" | b"master" | b"HEAD") {
                keep(&mut kept, br, b"never deleted");
                continue;
            }
            let (ost, o) = self.gh(
                &tok,
                &[
                    b"pr",
                    b"list",
                    b"--head",
                    br,
                    b"--state",
                    b"open",
                    b"--json",
                    b"number",
                    b"--jq",
                    b".[].number",
                ],
                Io::Capture,
                Io::Inherit,
            );
            if ost != 0 {
                keep(
                    &mut kept,
                    br,
                    b"could not ask GitHub for its open pull requests",
                );
                continue;
            }
            let open = sh::subst(o);
            if !open.is_empty() {
                let list: Vec<u8> = open
                    .split(|&c| c == b'\n')
                    .collect::<Vec<_>>()
                    .join(&b", #"[..]);
                let first = open.split(|&c| c == b'\n').next().unwrap_or(b"");
                keep(
                    &mut kept,
                    br,
                    &cat(&[
                        b"PR #",
                        &list,
                        b" is open on it; to close it and delete the branch: pr-close ",
                        first,
                        b" --delete-branch",
                    ]),
                );
                continue;
            }
            let sha: Vec<u8>;
            if let Some(pr) = &abandoned {
                let (vst, o) = self.gh(
                    &tok,
                    &[
                        b"pr",
                        b"view",
                        pr,
                        b"--json",
                        b"state,headRefName,headRefOid,isCrossRepository",
                        b"--jq",
                        b"\"\\(.state) \\(.headRefName) \\(.headRefOid) \\(.isCrossRepository)\"",
                    ],
                    Io::Capture,
                    Io::Null,
                );
                let view = if vst == 0 { sh::subst(o) } else { Vec::new() };
                let now = match self.remote_sha(&tok, br) {
                    Some(x) => x,
                    None => {
                        keep(&mut kept, br, b"could not read its SHA on GitHub");
                        continue;
                    }
                };
                if let Some(why) = abandoned_refusal(pr, br, &view, &now) {
                    keep(&mut kept, br, &why);
                    continue;
                }
                sha = now;
            } else if let Some(pr) = queue_pr(br) {
                let (_, o) = self.gh(
                    &tok,
                    &[b"pr", b"view", &pr, b"--json", b"state", b"--jq", b".state"],
                    Io::Capture,
                    Io::Null,
                );
                let state = sh::subst(o);
                if !matches!(state.as_slice(), b"MERGED" | b"CLOSED") {
                    let shown: &[u8] = if state.is_empty() {
                        b"unreadable"
                    } else {
                        &state
                    };
                    keep(
                        &mut kept,
                        br,
                        &cat(&[
                            b"the merge-queue branch of PR #",
                            &pr,
                            b", which is ",
                            shown,
                        ]),
                    );
                    continue;
                }
                match self.remote_sha(&tok, br) {
                    Some(x) => sha = x,
                    None => {
                        keep(&mut kept, br, b"could not read its SHA on GitHub");
                        continue;
                    }
                }
            } else {
                let c = landed_gate(&self.landed, br, &tok);
                let (gst, gate) = run_merged(line::LANDED, c);
                if gst != 0 {
                    let gate = sh::subst(gate);
                    keep(&mut kept, br, b"not landed");
                    let mut ind = b"    ".to_vec();
                    for &ch in &gate {
                        ind.push(ch);
                        if ch == b'\n' {
                            ind.extend_from_slice(b"    ");
                        }
                    }
                    ind.push(b'\n');
                    err(&ind);
                    continue;
                }
                let mut c = Command::new("git");
                c.args(["rev-parse", "--verify", "-q"]).arg(sh::os(&cat(&[
                    b"refs/remotes/origin/",
                    br,
                    b"^{commit}",
                ])));
                let (_, o) = run(line::GIT_SHA, &mut c, Io::Capture, Io::Inherit);
                sha = sh::subst(o);
            }
            let now = match self.remote_sha(&tok, br) {
                Some(x) => x,
                None => {
                    keep(&mut kept, br, b"could not read its SHA on GitHub");
                    continue;
                }
            };
            if sha.is_empty() || now != sha {
                keep(
                    &mut kept,
                    br,
                    &cat(&[
                        b"it moved since it was checked (",
                        &sha[..sha.len().min(8)],
                        b" -> ",
                        &now[..now.len().min(8)],
                        b"); run again",
                    ]),
                );
                continue;
            }
            let path = cat(&[b"repos/{owner}/{repo}/git/refs/heads/", br]);
            let (dst, _) = self.gh(
                &tok,
                &[b"api", b"-X", b"DELETE", &path],
                Io::Null,
                Io::Inherit,
            );
            if dst == 0 {
                out(&cat(&[
                    b"deleted ",
                    br,
                    b" (",
                    &sha[..sha.len().min(8)],
                    b")\n",
                ]));
            } else {
                keep(&mut kept, br, b"GitHub refused the delete");
            }
        }
        if kept != 0 {
            return Err(die(
                format!("{} branch(es) kept; see above", kept).as_bytes()
            ));
        }
        Ok(())
    }

    // --- issues -------------------------------------------------------------

    fn issue_create(&self, args: &[Vec<u8>]) -> Res {
        let usage = "issue-create [--agent <agent>] --title <s> --body-file <f> | --body <s> [gh issue create args]";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        issue_args_ok(usage, rest)?;
        let titled = rest.iter().any(|a| {
            let a = a.as_slice();
            a == b"--title"
                || a.starts_with(b"--title=")
                || a == b"-t"
                || (a.starts_with(b"-t") && a.len() > 2)
        });
        if !titled {
            return Err(die(&cat(&[
                b"usage: ",
                usage.as_bytes(),
                b"   (give the title: without it gh prompts)",
            ])));
        }
        if !has_body(rest) {
            return Err(die(&cat(&[
                b"usage: ",
                usage.as_bytes(),
                b"   (give the body: without it gh waits for an editor)",
            ])));
        }
        let tok = self.mint_token(&agent, b"the issue was NOT opened")?;
        to_caller_dir()?;
        self.pass(&tok, &[b"issue", b"create"], rest)
    }

    fn issue_comment(&self, args: &[Vec<u8>]) -> Res {
        let usage = "issue-comment [--agent <agent>] <issue> --body-file <f> | --body <s>";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        need_target("issue", usage, arg(rest, 0))?;
        issue_args_ok(usage, rest)?;
        if !has_body(rest.get(1..).unwrap_or(&[])) {
            return Err(die(&cat(&[
                b"usage: ",
                usage.as_bytes(),
                b"   (give the body: without it gh waits for an editor)",
            ])));
        }
        let tok = self.mint_token(&agent, b"the comment was NOT posted")?;
        to_caller_dir()?;
        self.pass(&tok, &[b"issue", b"comment"], rest)
    }

    fn issue_close(&self, args: &[Vec<u8>]) -> Res {
        let usage = "issue-close [--agent <agent>] <issue> [--comment <s>] [--reason completed|\"not planned\"]";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        need_target("issue", usage, arg(rest, 0))?;
        issue_args_ok(usage, rest)?;
        let tok = self.mint_token(&agent, b"the issue was NOT closed")?;
        to_caller_dir()?;
        self.pass(&tok, &[b"issue", b"close"], rest)
    }

    fn issue_edit(&self, args: &[Vec<u8>]) -> Res {
        let usage = "issue-edit [--agent <agent>] <issue> [gh issue edit args]";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        need_target("issue", usage, arg(rest, 0))?;
        issue_args_ok(usage, rest)?;
        let tok = self.mint_token(&agent, b"the issue was NOT edited")?;
        to_caller_dir()?;
        self.pass(&tok, &[b"issue", b"edit"], rest)
    }

    fn label_create(&self, args: &[Vec<u8>]) -> Res {
        let usage =
            "label-create [--agent <agent>] <name> [--description <s>] [--color <hex>] [--force]";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        need_target("label", usage, arg(rest, 0))?;
        issue_args_ok(usage, rest)?;
        let tok = self.mint_token(&agent, b"the label was NOT created")?;
        to_caller_dir()?;
        self.pass(&tok, &[b"label", b"create"], rest)
    }

    // --- security alerts (aegis) -------------------------------------------

    fn secret_alert_resolve(&self, args: &[Vec<u8>]) -> Res {
        let usage = "secret-alert-resolve [--agent <agent>] <alert> --resolution false_positive|wont_fix|revoked|used_in_tests --comment <s>";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        let (num, resolution, comment) = parse_alert_dismiss(
            usage,
            rest,
            b"--resolution",
            &[b"false_positive", b"wont_fix", b"revoked", b"used_in_tests"],
        )?;
        self.need_perm_write(&agent, b"secret_scanning_alerts", b"Secret scanning alerts")?;
        let tok = self.mint_token(&agent, b"the secret scanning alert was NOT resolved")?;
        to_caller_dir()?;
        let path = cat(&[b"repos/{owner}/{repo}/secret-scanning/alerts/", &num]);
        let res_f = cat(&[b"resolution=", &resolution]);
        let com_f = cat(&[b"resolution_comment=", &comment]);
        let api_args = vec![
            path,
            b"-f".to_vec(),
            b"state=resolved".to_vec(),
            b"-f".to_vec(),
            res_f,
            b"-f".to_vec(),
            com_f,
            b"--jq".to_vec(),
            b"{number, state, resolution, resolution_comment}".to_vec(),
        ];
        self.pass(&tok, &[b"api", b"-X", b"PATCH"], &api_args)
    }

    fn dependabot_alert_dismiss(&self, args: &[Vec<u8>]) -> Res {
        let usage = "dependabot-alert-dismiss [--agent <agent>] <alert> --reason fix_started|inaccurate|no_bandwidth|not_used|tolerable_risk --comment <s>";
        let (agent, rest) =
            take_agent(args).ok_or_else(|| die(&cat(&[b"usage: ", usage.as_bytes()])))?;
        let (num, reason, comment) = parse_alert_dismiss(
            usage,
            rest,
            b"--reason",
            &[
                b"fix_started",
                b"inaccurate",
                b"no_bandwidth",
                b"not_used",
                b"tolerable_risk",
            ],
        )?;
        self.need_perm_write(&agent, b"vulnerability_alerts", b"Dependabot alerts")?;
        let tok = self.mint_token(&agent, b"the Dependabot alert was NOT dismissed")?;
        to_caller_dir()?;
        let path = cat(&[b"repos/{owner}/{repo}/dependabot/alerts/", &num]);
        let rsn_f = cat(&[b"dismissed_reason=", &reason]);
        let com_f = cat(&[b"dismissed_comment=", &comment]);
        let api_args = vec![
            path,
            b"-f".to_vec(),
            b"state=dismissed".to_vec(),
            b"-f".to_vec(),
            rsn_f,
            b"-f".to_vec(),
            com_f,
            b"--jq".to_vec(),
            b"{number, state, dismissed_reason, dismissed_comment}".to_vec(),
        ];
        self.pass(&tok, &[b"api", b"-X", b"PATCH"], &api_args)
    }

    /// `main`: the exit status.
    pub fn main(&self, args: &[Vec<u8>]) -> i32 {
        let cmd = arg(args, 0).to_vec();
        if cmd.is_empty() {
            return usage(1);
        }
        let rest = &args[1..];
        let r = match cmd.as_slice() {
            b"convert" => self.convert(rest),
            b"installations" => self.installations(rest),
            b"repos" => self.repos(rest),
            b"token" => {
                let (o, st) = self.token(arg(rest, 0), arg(rest, 1), arg(rest, 2));
                out(&o);
                status(st)
            }
            b"login" => {
                let (o, st) = self.login(arg(rest, 0));
                out(&o);
                status(st)
            }
            b"env" => self.env(rest),
            b"pr-create" => self.pr_create(rest),
            b"pr-edit" => self.pr_passthrough(
                b"edit",
                "pr-edit [--agent <agent>] <pr> [gh pr edit args]",
                rest,
            ),
            b"pr-comment" => self.pr_comment(rest),
            b"pr-review" => self.pr_review(rest),
            b"pr-ready" => self.pr_passthrough(
                b"ready",
                "pr-ready [--agent <agent>] <pr> [gh pr ready args]",
                rest,
            ),
            b"pr-update-branch" => self.pr_update_branch(rest),
            b"pr-close" => self.pr_passthrough(
                b"close",
                "pr-close [--agent <agent>] <pr> [--comment <s>] [--delete-branch]",
                rest,
            ),
            b"pr-enqueue" => self.pr_enqueue(rest),
            b"pr-hold" => self.pr_hold(rest),
            b"pr-unhold" => self.pr_unhold(rest),
            b"pr-status" => self.pr_status(rest),
            b"run-rerun" => self.run_passthrough(
                b"rerun",
                "run-rerun [--agent <agent>] <run-id> [--failed] [--job <id>]",
                b"the run was NOT re-run",
                rest,
            ),
            b"run-cancel" => self.run_passthrough(
                b"cancel",
                "run-cancel [--agent <agent>] <run-id>",
                b"the run was NOT cancelled",
                rest,
            ),
            b"workflow-run" => self.workflow_run(rest),
            b"issue-create" => self.issue_create(rest),
            b"issue-edit" => self.issue_edit(rest),
            b"issue-comment" => self.issue_comment(rest),
            b"issue-close" => self.issue_close(rest),
            b"label-create" => self.label_create(rest),
            b"branch-delete" => self.branch_delete(rest),
            b"secret-alert-resolve" => self.secret_alert_resolve(rest),
            b"dependabot-alert-dismiss" => self.dependabot_alert_dismiss(rest),
            b"read" => self.gh_read(rest),
            b"-h" | b"--help" | b"help" => return usage(0),
            _ => Err(die(&cat(&[b"unknown command: ", &cmd, b" (try --help)"]))),
        };
        match r {
            Ok(()) => 0,
            Err(code) => code,
        }
    }
}

fn status(st: i32) -> Res {
    if st == 0 {
        Ok(())
    } else {
        Err(st)
    }
}

fn arg(args: &[Vec<u8>], i: usize) -> &[u8] {
    args.get(i).map(Vec::as_slice).unwrap_or(b"")
}

fn first_line(b: &[u8]) -> &[u8] {
    match b.iter().position(|&c| c == b'\n') {
        Some(i) => &b[..i],
        None => b,
    }
}

/// `read -r v1 v2 v3 v4 v5 <<<"$st"`.
fn read5(st: &[u8]) -> Vec<Vec<u8>> {
    sh::read_fields(first_line(st), b" \t\n", 5)
}

/// The value of `$((NAME))` for a number as the environment gives it: a
/// decimal, 0x hex or 0 octal integer; anything else is taken as 0.
pub fn arith(v: &[u8]) -> i64 {
    let t = std::str::from_utf8(v).unwrap_or("").trim();
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let n = if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        i64::from_str_radix(h, 16).unwrap_or(0)
    } else if t.len() > 1 && t.starts_with('0') {
        i64::from_str_radix(&t[1..], 8).unwrap_or(0)
    } else {
        t.parse::<i64>().unwrap_or(0)
    };
    if neg {
        -n
    } else {
        n
    }
}

/// `[ "$i" -lt "$tries" ]` (a non-number is not less).
fn test_lt(i: i64, tries: &[u8]) -> bool {
    match std::str::from_utf8(tries)
        .ok()
        .and_then(|t| t.trim().parse::<i64>().ok())
    {
        Some(t) => i < t,
        None => false,
    }
}

fn usage(code: i32) -> i32 {
    out(USAGE.as_bytes());
    code
}

/// `take_agent`: (the agent, the arguments after `--agent <agent>`), or None
/// for a `--agent` without a name.
pub fn take_agent(args: &[Vec<u8>]) -> Option<(Vec<u8>, &[Vec<u8>])> {
    if arg(args, 0) == b"--agent" {
        let a = arg(args, 1);
        if a.is_empty() {
            return None;
        }
        return Some((a.to_vec(), &args[2..]));
    }
    Some((sh::env_or("AGENT_APP_AGENT", b"wren"), args))
}

/// `need_target`: a target that is there and is not a flag.
pub fn need_target(what: &str, usage: &str, target: &[u8]) -> Result<(), Refusal> {
    if !target.is_empty() && !target.starts_with(b"-") {
        return Ok(());
    }
    Err(refuse(&[
        b"usage: ",
        usage.as_bytes(),
        b"   (missing <",
        what.as_bytes(),
        b">)",
    ]))
}

/// `has_body`: do these arguments give gh a body?
pub fn has_body(args: &[Vec<u8>]) -> bool {
    args.iter().any(|a| {
        let a = a.as_slice();
        a == b"--body"
            || a.starts_with(b"--body=")
            || a == b"-b"
            || (a.starts_with(b"-b") && a.len() > 2)
            || a == b"--body-file"
            || a.starts_with(b"--body-file=")
            || a == b"-F"
            || (a.starts_with(b"-F") && a.len() > 2)
    })
}

/// pr-review's checks on what follows the PR.
pub fn review_args(usage: &str, args: &[Vec<u8>]) -> Result<(), Refusal> {
    let browser = |a: &[u8]| {
        refuse(&[
            b"refusing ",
            a,
            b": it opens a browser and waits; usage: ",
            usage.as_bytes(),
        ])
    };
    let mut value_for = false;
    let (mut actions, mut need_body, mut body) = (0, false, false);
    for a in args {
        let a = a.as_slice();
        if value_for {
            value_for = false;
            continue;
        }
        if a == b"--approve" || a.starts_with(b"--approve=") {
            actions += 1;
        } else if a == b"--comment"
            || a.starts_with(b"--comment=")
            || a == b"--request-changes"
            || a.starts_with(b"--request-changes=")
        {
            actions += 1;
            need_body = true;
        } else if a == b"--body" || a == b"--body-file" {
            body = true;
            value_for = true;
        } else if a.starts_with(b"--body=") || a.starts_with(b"--body-file=") {
            body = true;
        } else if a == b"--repo" {
            value_for = true;
        } else if a.starts_with(b"--repo=") {
        } else if a == b"--web" || a.starts_with(b"--web=") {
            return Err(browser(a));
        } else if a.starts_with(b"--") {
        } else if a.starts_with(b"-") && a.len() >= 2 {
            for i in 1..a.len() {
                match a[i] {
                    b'a' => actions += 1,
                    b'c' | b'r' => {
                        actions += 1;
                        need_body = true;
                    }
                    b'b' | b'F' => {
                        body = true;
                        if i + 1 >= a.len() {
                            value_for = true;
                        }
                        break;
                    }
                    b'R' => {
                        if i + 1 >= a.len() {
                            value_for = true;
                        }
                        break;
                    }
                    b'w' => return Err(browser(a)),
                    _ => {}
                }
            }
        }
    }
    let u = usage.as_bytes();
    if value_for {
        return Err(refuse(&[b"usage: ", u]));
    }
    if actions != 1 {
        return Err(refuse(&[
            b"usage: ",
            u,
            b"   (pass one of --approve, --comment or --request-changes: without it gh prompts)",
        ]));
    }
    if need_body && !body {
        return Err(refuse(&[
            b"usage: ",
            u,
            b"   (give the body with --body or --body-file: without it gh waits for an editor)",
        ]));
    }
    Ok(())
}

/// What pr-enqueue reads from its arguments.
#[derive(Debug, Default, PartialEq)]
pub struct Enqueue {
    pub auto: bool,
    pub method: bool,
    pub repo: Option<Vec<u8>>,
}

/// pr-enqueue's checks: never --admin, never off, never a merge commit or a
/// rebase; whether --auto and a method were given, and any --repo.
pub fn enqueue_args(args: &[Vec<u8>]) -> Result<Enqueue, Refusal> {
    #[derive(PartialEq)]
    enum V {
        No,
        Repo,
        Other,
    }
    let mut e = Enqueue::default();
    let mut value_for = V::No;
    for a in args {
        let a = a.as_slice();
        if value_for != V::No {
            if value_for == V::Repo {
                e.repo = Some(a.to_vec());
            }
            value_for = V::No;
            continue;
        }
        if a == b"--admin" || a.starts_with(b"--admin=") {
            return Err(refuse(&[b"refusing --admin: it merges past the merge queue. That is the maintainer's break-glass, not an agent's; nothing was run"]));
        } else if a == b"--disable-auto" || a.starts_with(b"--disable-auto=") {
            return Err(refuse(&[b"--disable-auto turns auto-merge OFF; pr-enqueue only turns it on (to hold a PR: pr-hold). Nothing was run"]));
        } else if a == b"--merge"
            || a.starts_with(b"--merge=")
            || a == b"--rebase"
            || a.starts_with(b"--rebase=")
        {
            return Err(refuse(&[
                b"refusing ",
                a,
                b": main's ruleset allows only squash merges; nothing was run",
            ]));
        } else if a == b"--auto" || a.starts_with(b"--auto=") {
            e.auto = true;
        } else if a == b"--squash" || a.starts_with(b"--squash=") {
            e.method = true;
        } else if a == b"--repo" {
            value_for = V::Repo;
        } else if let Some(r) = a.strip_prefix(b"--repo=") {
            e.repo = Some(r.to_vec());
        } else if matches!(
            a,
            b"--body" | b"--body-file" | b"--subject" | b"--author-email" | b"--match-head-commit"
        ) {
            value_for = V::Other;
        } else if a.starts_with(b"--") {
        } else if a.starts_with(b"-") && a.len() >= 2 {
            for i in 1..a.len() {
                match a[i] {
                    b'm' | b'r' => {
                        return Err(refuse(&[
                            b"refusing ",
                            a,
                            b": it asks for a merge commit or a rebase, and main's ruleset allows only squash merges; nothing was run",
                        ]))
                    }
                    b's' => e.method = true,
                    b'R' => {
                        if i + 1 < a.len() {
                            e.repo = Some(a[i + 1..].to_vec());
                        } else {
                            value_for = V::Repo;
                        }
                        break;
                    }
                    b'b' | b't' | b'A' | b'F' => {
                        if i + 1 >= a.len() {
                            value_for = V::Other;
                        }
                        break;
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(e)
}

/// Where a PR stands in its base branch's merge queue, and whether taking it
/// out is allowed (`dequeue_check`).
#[derive(Debug, PartialEq)]
pub enum Dequeue {
    /// Not in the queue: nothing behind it to rebuild.
    NotQueued,
    /// Position 1: nothing is waiting on a group in front of it.
    Head { state: String },
    /// Its own merge group failed: the entry is UNMERGEABLE, or a required
    /// check on its merge-group commit concluded failure, cancelled or timed
    /// out. GitHub removes it anyway, and the groups behind it rebuild
    /// regardless. `why` says which.
    OwnGroupFailed { position: u64, why: String },
    /// Behind the head with its own group not failed: refused without --force.
    Behind {
        position: u64,
        state: String,
        /// Entries behind it, each of whose merge groups GitHub would rebuild.
        behind: u64,
        total: u64,
    },
}

impl Dequeue {
    pub fn allowed(&self) -> bool {
        !matches!(self, Dequeue::Behind { .. })
    }
}

/// Check-run conclusions and status states that count as a failed group.
const FAILED_CONCLUSIONS: &[&str] = &["FAILURE", "CANCELLED", "TIMED_OUT", "STARTUP_FAILURE"];
const FAILED_STATUSES: &[&str] = &["FAILURE", "ERROR"];

/// The first required check on the entry's merge-group commit that failed,
/// as "<name>: <conclusion>".
fn failed_required_check(entry: &serde_json::Value) -> Option<String> {
    let nodes = entry
        .pointer("/headCommit/statusCheckRollup/contexts/nodes")?
        .as_array()?;
    nodes.iter().find_map(|c| {
        if c.get("isRequired").and_then(serde_json::Value::as_bool) != Some(true) {
            return None;
        }
        let s = |k: &str| c.get(k).and_then(|v| v.as_str());
        let (name, result, failed) = match s("conclusion") {
            Some(conc) => (s("name"), conc, FAILED_CONCLUSIONS),
            None => (s("context"), s("state")?, FAILED_STATUSES),
        };
        failed
            .contains(&result)
            .then(|| format!("{}: {result}", name.unwrap_or("unnamed check")))
    })
}

/// The dequeue guard's decision, from QUEUE_QUERY's answer. A PR behind
/// position 1 whose own merge group has not failed must not be taken out:
/// GitHub rebuilds every merge group behind it, and a failure in a group
/// behind a pending head ejects nothing by itself (the queue acts on it when
/// the entry reaches the head or its own group fails). Err when the answer
/// cannot be read.
pub fn dequeue_check(answer: &[u8]) -> Result<Dequeue, String> {
    let v: serde_json::Value =
        serde_json::from_slice(answer).map_err(|e| format!("not JSON: {e}"))?;
    let node = v
        .pointer("/data/node")
        .filter(|n| n.is_object())
        .ok_or_else(|| "no pull request in GitHub's answer".to_string())?;
    let number = node
        .get("number")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| "no PR number in GitHub's answer".to_string())?;
    let entries = node
        .pointer("/mergeQueue/entries/nodes")
        .and_then(|n| n.as_array())
        .cloned()
        .unwrap_or_default();
    let total = node
        .pointer("/mergeQueue/entries/totalCount")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(entries.len() as u64);
    // The PR's own entry carries its merge-group checks; the queue's list
    // is the fallback.
    let own = node
        .get("mergeQueueEntry")
        .filter(|e| e.is_object())
        .or_else(|| {
            entries.iter().find(|e| {
                e.pointer("/pullRequest/number")
                    .and_then(serde_json::Value::as_u64)
                    == Some(number)
            })
        });
    let Some(own) = own else {
        return Ok(Dequeue::NotQueued);
    };
    let position = own
        .get("position")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| "a merge-queue entry without a position".to_string())?;
    let state = own
        .get("state")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    if position <= 1 {
        return Ok(Dequeue::Head { state });
    }
    if state == "UNMERGEABLE" {
        return Ok(Dequeue::OwnGroupFailed {
            position,
            why: "UNMERGEABLE".into(),
        });
    }
    if let Some(check) = failed_required_check(own) {
        return Ok(Dequeue::OwnGroupFailed {
            position,
            why: format!("required check {check}"),
        });
    }
    let behind = total.saturating_sub(position);
    Ok(Dequeue::Behind {
        position,
        state,
        behind,
        total: total.max(position),
    })
}

/// The advice in every refusal. GitHub refuses a push to a queued PR's
/// branch (GH006), so a fix cannot simply be pushed over a queued PR.
pub const DEQUEUE_ADVICE: &str = "If the fix can wait, let the queue land or eject it, then push a follow-up. If it must not land as is, `pr-hold --force --reason 'fix: …'`, push, `pr-unhold`, `pr-enqueue`.";

/// What a refusal tells the agent to do instead: the fix advice, then the
/// command's own override.
pub fn dequeue_hint(pr: &[u8], cmd: &[u8]) -> Vec<u8> {
    cat(&[
        DEQUEUE_ADVICE.as_bytes(),
        b" To override the guard for anything else: ",
        cmd,
        b" ",
        pr,
        b" --force --reason \"<why>\" (the reason is posted on the PR)",
    ])
}

/// Why the guard refused: what it would cost, what to do instead, and how
/// to override it when the PR really must come out.
pub fn dequeue_refusal(pr: &[u8], d: &Dequeue, what: &[u8], hint: &[u8]) -> Vec<u8> {
    let Dequeue::Behind {
        position,
        state,
        behind,
        total,
    } = d
    else {
        return Vec::new();
    };
    cat(&[
        pr,
        format!(
            " is at position {position} of {total} in the merge queue ({state}) and its own merge group has not failed. Taking it out now makes GitHub rebuild every merge group behind it ({behind}) and gains nothing: the queue acts on it when it reaches the head or its own group fails. Let the queue decide; "
        )
        .as_bytes(),
        what,
        b". ",
        hint,
    ])
}

/// The comment line when --force overrode the guard.
pub fn forced_dequeue_note(d: &Dequeue) -> Vec<u8> {
    match d {
        Dequeue::Behind {
            position,
            state,
            behind,
            total,
        } => format!(
            "\n\nTaken out of the merge queue with `--force`, past the queue guard: it was at position {position} of {total} ({state}), so GitHub rebuilds the {behind} merge group(s) behind it."
        )
        .into_bytes(),
        _ => Vec::new(),
    }
}

/// The comment line when --force went ahead without reading the queue.
pub const UNREAD_QUEUE_NOTE: &[u8] =
    b"\n\nTaken out of the merge queue with `--force`; the queue could not be read to check its position.";

/// What pr-update-branch takes after the PR: --force and --reason are the
/// guard's, the rest goes to gh.
#[derive(Debug, Default, PartialEq)]
pub struct UpdateBranch {
    pub force: bool,
    pub reason: Vec<u8>,
    pub pass: Vec<Vec<u8>>,
}

pub fn update_branch_args(usage: &str, args: &[Vec<u8>]) -> Result<UpdateBranch, Refusal> {
    let mut u = UpdateBranch::default();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_slice();
        if a == b"--force" {
            u.force = true;
        } else if a == b"--reason" {
            if i + 1 >= args.len() {
                return Err(refuse(&[b"usage: ", usage.as_bytes()]));
            }
            u.reason = args[i + 1].clone();
            i += 1;
        } else if let Some(r) = a.strip_prefix(b"--reason=") {
            u.reason = r.to_vec();
        } else {
            u.pass.push(a.to_vec());
        }
        i += 1;
    }
    if u.force && u.reason.is_empty() {
        return Err(refuse(&[
            b"usage: ",
            usage.as_bytes(),
            b"   (--force needs --reason: it is posted on the PR)",
        ]));
    }
    if !u.force && !u.reason.is_empty() {
        return Err(refuse(&[
            b"usage: ",
            usage.as_bytes(),
            b"   (--reason goes with --force)",
        ]));
    }
    Ok(u)
}

/// `-R`/`--repo` from a gh command's arguments, if given.
pub fn repo_arg(args: &[Vec<u8>]) -> Option<Vec<u8>> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let a = a.as_slice();
        if a == b"-R" || a == b"--repo" {
            return it.next().cloned();
        } else if let Some(r) = a.strip_prefix(b"--repo=") {
            return Some(r.to_vec());
        } else if a.len() > 2 && a.starts_with(b"-R") {
            return Some(a[2..].to_vec());
        }
    }
    None
}

/// What pr-hold and pr-unhold take after the PR.
#[derive(Debug, Default, PartialEq)]
pub struct Hold {
    pub reason: Vec<u8>,
    pub repo: Option<Vec<u8>>,
    /// pr-hold only: take the PR out of the queue even behind the head.
    pub force: bool,
}

pub fn hold_args(usage: &str, allow_reason: bool, args: &[Vec<u8>]) -> Result<Hold, Refusal> {
    let h = hold_args_inner(usage, allow_reason, args)?;
    if h.force && h.reason.is_empty() {
        return Err(refuse(&[
            b"usage: ",
            usage.as_bytes(),
            b"   (--force needs --reason: it is posted on the PR)",
        ]));
    }
    Ok(h)
}

fn hold_args_inner(usage: &str, allow_reason: bool, args: &[Vec<u8>]) -> Result<Hold, Refusal> {
    let u = usage.as_bytes();
    let mut h = Hold::default();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_slice();
        if a == b"--force" {
            if !allow_reason {
                return Err(refuse(&[b"usage: ", u, b"   (unexpected '", a, b"')"]));
            }
            h.force = true;
        } else if a == b"--reason" || a.starts_with(b"--reason=") {
            if !allow_reason {
                return Err(refuse(&[b"usage: ", u, b"   (unexpected '", a, b"')"]));
            }
            if a == b"--reason" {
                if i + 1 >= args.len() {
                    return Err(refuse(&[b"usage: ", u]));
                }
                h.reason = args[i + 1].clone();
                i += 1;
            } else {
                h.reason = a[b"--reason=".len()..].to_vec();
            }
        } else if a == b"-R" || a == b"--repo" {
            if i + 1 >= args.len() {
                return Err(refuse(&[b"usage: ", u]));
            }
            h.repo = Some(args[i + 1].clone());
            i += 1;
        } else if let Some(r) = a.strip_prefix(b"--repo=") {
            h.repo = Some(r.to_vec());
        } else {
            return Err(refuse(&[b"usage: ", u, b"   (unexpected '", a, b"')"]));
        }
        i += 1;
    }
    Ok(h)
}

/// `issue_args_ok`: no --repo, no --web.
pub fn issue_args_ok(usage: &str, args: &[Vec<u8>]) -> Result<(), Refusal> {
    for a in args {
        let a = a.as_slice();
        if a == b"-R" || a.starts_with(b"-R") || a == b"--repo" || a.starts_with(b"--repo=") {
            return Err(refuse(&[
                b"refusing ",
                a,
                b": issues in this repository only; nothing was changed",
            ]));
        }
        if a == b"-w" || a == b"--web" {
            return Err(refuse(&[
                b"refusing ",
                a,
                b": it opens a browser and waits; usage: ",
                usage.as_bytes(),
            ]));
        }
    }
    Ok(())
}

pub const READ_USAGE: &str =
    "read [--agent <agent>] <gh read command>   e.g. read pr view 4446 --json state";

/// The gh commands `read` runs: (group, subcommands). An empty list means
/// any subcommand of that group is a read.
const READ_FORMS: &[(&str, &[&str])] = &[
    ("pr", &["view", "list", "checks", "diff", "status"]),
    ("run", &["view", "list", "watch", "download"]),
    ("workflow", &["view", "list"]),
    ("issue", &["view", "list", "status"]),
    ("repo", &["view", "list"]),
    ("release", &["view", "list", "download"]),
    ("variable", &["list", "get"]),
    ("secret", &["list"]),
    ("label", &["list"]),
    ("cache", &["list"]),
    ("ruleset", &["list", "view", "check"]),
    ("search", &[]),
    ("status", &[]),
];

/// `read_args`: the arguments are one gh read. For `gh api`, the method must
/// be GET or HEAD (fields only with an explicit `-X GET`, never `--input`),
/// and a GraphQL call must be an inline `-f query=...` with no mutation.
pub fn read_args(args: &[Vec<u8>]) -> Result<(), Refusal> {
    let s: Vec<String> = args
        .iter()
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    let usage = || refuse(&[b"usage: ", READ_USAGE.as_bytes()]);
    let group = s.first().ok_or_else(usage)?.as_str();
    if group.starts_with('-') {
        return Err(usage());
    }
    if group == "api" {
        return api_read(&s[1..]);
    }
    let Some((_, subs)) = READ_FORMS.iter().find(|(g, _)| *g == group) else {
        return Err(refuse(&[
            b"refusing 'gh ",
            group.as_bytes(),
            b"': read runs only pr/run/workflow/issue/repo/release/variable/secret/label/cache/ruleset reads, search, status and api GET/GraphQL queries. Nothing was run",
        ]));
    };
    if !subs.is_empty() {
        let sub = s.get(1).map(String::as_str).unwrap_or("");
        if !subs.contains(&sub) {
            return Err(refuse(&[
                b"refusing 'gh ",
                group.as_bytes(),
                b" ",
                sub.as_bytes(),
                b"': not a read. Nothing was run",
            ]));
        }
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
pub struct PrViewJsonRewrite {
    pub gh_args: Vec<Vec<u8>>,
    pub requested_fields: Vec<String>,
    pub id_was_requested: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MergeQueueEntry {
    pub position: u64,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PrEnrichment {
    pub merge_queue_entry: Option<MergeQueueEntry>,
    pub approved_by: Vec<String>,
    pub changes_requested_by: Vec<String>,
}

pub struct PrStatusArgs {
    pub repo: Option<Vec<u8>>,
    pub json: bool,
}

pub fn pr_status_args(usage: &str, args: &[Vec<u8>]) -> Result<PrStatusArgs, Refusal> {
    let mut repo = None;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_slice();
        if a == b"--json" {
            json = true;
            i += 1;
        } else if a == b"--repo" || a == b"-R" {
            let val = args
                .get(i + 1)
                .filter(|v| !v.is_empty())
                .ok_or_else(|| refuse(&[b"usage: ", usage.as_bytes()]))?;
            repo = Some(val.clone());
            i += 2;
        } else if let Some(val) = a
            .strip_prefix(b"--repo=")
            .or_else(|| a.strip_prefix(b"-R="))
        {
            if val.is_empty() {
                return Err(refuse(&[b"usage: ", usage.as_bytes()]));
            }
            repo = Some(val.to_vec());
            i += 1;
        } else {
            return Err(refuse(&[b"usage: ", usage.as_bytes()]));
        }
    }
    Ok(PrStatusArgs { repo, json })
}

const PR_VIEW_ENRICH_TRIGGERS: &[&str] = &[
    "mergeQueueEntry",
    "autoMergeRequest",
    "mergeStateStatus",
    "reviewDecision",
    "state",
    "latestReviews",
    "reviews",
];

/// `pr view ...` other than `--web` (which opens a browser, and goes to gh
/// as it is).
pub fn is_pr_view(args: &[Vec<u8>]) -> bool {
    args.len() >= 2
        && args[0] == b"pr"
        && args[1] == b"view"
        && !args[2..].iter().any(|a| a == b"--web" || a == b"-w")
}

/// Rewrite `pr view ... --json <fields>` so `mergeQueueEntry` does not fail
/// `gh pr view` and `id` is fetched when GraphQL enrichment is needed.
pub fn rewrite_pr_view_json_args(args: &[Vec<u8>]) -> Option<PrViewJsonRewrite> {
    if args.len() < 3 || args[0] != b"pr" || args[1] != b"view" {
        return None;
    }
    let has_formatter = args[2..].iter().any(|a| {
        let s = String::from_utf8_lossy(a);
        matches!(
            s.as_ref(),
            "--jq" | "-q" | "--template" | "-t" | "--web" | "-w"
        ) || s.starts_with("--jq=")
            || s.starts_with("-q=")
            || s.starts_with("--template=")
            || s.starts_with("-t=")
    });
    if has_formatter {
        return None;
    }
    let mut json_idx: Option<(usize, bool, String)> = None;
    let mut i = 2;
    while i < args.len() {
        let s = String::from_utf8_lossy(&args[i]);
        if s == "--json" {
            let val = args.get(i + 1)?;
            json_idx = Some((i, false, String::from_utf8_lossy(val).into_owned()));
            break;
        } else if let Some(val) = s.strip_prefix("--json=") {
            json_idx = Some((i, true, val.to_string()));
            break;
        }
        i += 1;
    }
    let (idx, inline, raw_fields) = json_idx?;
    let requested_fields: Vec<String> = raw_fields
        .split(',')
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect();
    if requested_fields.is_empty()
        || !requested_fields
            .iter()
            .any(|f| PR_VIEW_ENRICH_TRIGGERS.contains(&f.as_str()))
    {
        return None;
    }
    let id_was_requested = requested_fields.iter().any(|f| f == "id");
    let mut gh_fields: Vec<String> = requested_fields
        .iter()
        .filter(|f| f.as_str() != "mergeQueueEntry")
        .cloned()
        .collect();
    if !id_was_requested {
        gh_fields.push("id".to_string());
    }
    let joined = gh_fields.join(",");
    let mut gh_args = args.to_vec();
    if inline {
        gh_args[idx] = format!("--json={}", joined).into_bytes();
    } else {
        gh_args[idx + 1] = joined.into_bytes();
    }
    Some(PrViewJsonRewrite {
        gh_args,
        requested_fields,
        id_was_requested,
    })
}

pub fn extract_json_str(json: &[u8], key: &str) -> Option<String> {
    let v = vitruvian_jq::parse_one(json).ok()?;
    v.index(key)
        .ok()?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub fn parse_pr_enrichment(graphql_json: &[u8]) -> Option<PrEnrichment> {
    use vitruvian_jq::Value;
    let root = vitruvian_jq::parse_one(graphql_json).ok()?;
    let node = root.index("data").ok()?.index("node").ok()?;
    if node.is_null() {
        return None;
    }
    let merge_queue_entry = match node.index("mergeQueueEntry").ok()? {
        mq @ Value::Object(_) => {
            let pos = mq.index("position").ok()?.as_u64().unwrap_or(0);
            let state = mq
                .index("state")
                .ok()?
                .as_str()
                .unwrap_or("UNKNOWN")
                .to_string();
            Some(MergeQueueEntry {
                position: pos,
                state,
            })
        }
        _ => None,
    };
    let mut approved_by = Vec::new();
    let mut changes_requested_by = Vec::new();
    if let Ok(nodes) = node.index("latestReviews").and_then(|r| r.index("nodes")) {
        if let Ok(items) = nodes.iterate_redacted() {
            for item in items {
                let Some(state) = item
                    .index("state")
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                else {
                    continue;
                };
                let Some(login) = item
                    .index("author")
                    .and_then(|a| a.index("login"))
                    .ok()
                    .and_then(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_string))
                else {
                    continue;
                };
                if state == "APPROVED" && !approved_by.contains(&login) {
                    approved_by.push(login);
                } else if state == "CHANGES_REQUESTED" && !changes_requested_by.contains(&login) {
                    changes_requested_by.push(login);
                }
            }
        }
    }
    Some(PrEnrichment {
        merge_queue_entry,
        approved_by,
        changes_requested_by,
    })
}

fn upsert_kv(kvs: &mut Vec<(String, vitruvian_jq::Value)>, key: &str, val: vitruvian_jq::Value) {
    if let Some((_, slot)) = kvs.iter_mut().find(|(k, _)| k == key) {
        *slot = val;
    } else {
        kvs.push((key.to_string(), val));
    }
}

pub fn enrich_pr_view_json(
    gh_json: &[u8],
    requested_fields: &[String],
    id_was_requested: bool,
    enrichment: Option<&PrEnrichment>,
) -> Option<Vec<u8>> {
    use vitruvian_jq::Value;
    let mut root = vitruvian_jq::parse_one(gh_json).ok()?;
    let Some(kvs) = root.as_object_mut() else {
        return None;
    };
    if !id_was_requested {
        kvs.retain(|(k, _)| k != "id");
    }
    if let Some(enr) = enrichment {
        let wants_queue = requested_fields.iter().any(|f| f == "mergeQueueEntry");
        if wants_queue || enr.merge_queue_entry.is_some() {
            let mq_val = match &enr.merge_queue_entry {
                Some(entry) => Value::Object(vec![
                    ("position".to_string(), Value::uint(entry.position)),
                    ("state".to_string(), Value::String(entry.state.clone())),
                ]),
                None => Value::Null,
            };
            upsert_kv(kvs, "mergeQueueEntry", mq_val);
        }
        let empty_review_decision = kvs
            .iter()
            .any(|(k, v)| k == "reviewDecision" && matches!(v, Value::String(s) if s.is_empty()));
        if empty_review_decision {
            let approved = enr
                .approved_by
                .iter()
                .map(|l| Value::String(l.clone()))
                .collect();
            upsert_kv(kvs, "approvedBy", Value::Array(approved));
            if !enr.changes_requested_by.is_empty() {
                let cr = enr
                    .changes_requested_by
                    .iter()
                    .map(|l| Value::String(l.clone()))
                    .collect();
                upsert_kv(kvs, "changesRequestedBy", Value::Array(cr));
            }
            upsert_kv(
                kvs,
                "reviewDecisionNote",
                Value::String(
                    "gh pr view returns empty reviewDecision under GitHub Rulesets; see approvedBy"
                        .to_string(),
                ),
            );
        }
    }
    Some(format!("{}\n", vitruvian_jq::raw(&root)).into_bytes())
}

pub fn format_pr_status(gh_json: &[u8], enrichment: Option<&PrEnrichment>) -> Option<Vec<u8>> {
    use vitruvian_jq::Value;
    let v = vitruvian_jq::parse_one(gh_json).ok()?;
    let number_val = v.index("number").ok()?;
    let number = match &number_val {
        Value::Number(n) => n
            .as_i64()
            .map(|i| i.to_string())
            .or_else(|| n.as_u64().map(|u| u.to_string()))
            .unwrap_or_else(|| "?".to_string()),
        _ => "?".to_string(),
    };
    let title = v.index("title").ok()?.as_str().unwrap_or("").to_string();
    let state = v
        .index("state")
        .ok()?
        .as_str()
        .unwrap_or("UNKNOWN")
        .to_string();
    let is_draft = matches!(v.index("isDraft"), Ok(Value::Bool(true)));
    let merge_state = v
        .index("mergeStateStatus")
        .ok()?
        .as_str()
        .unwrap_or("UNKNOWN")
        .to_string();
    let review_decision = v
        .index("reviewDecision")
        .ok()?
        .as_str()
        .unwrap_or("")
        .to_string();
    let url = v.index("url").ok()?.as_str().unwrap_or("").to_string();
    let queue_line = if let Some(mq) = enrichment.and_then(|e| e.merge_queue_entry.as_ref()) {
        format!(
            "IN MERGE QUEUE (position {}, state {})",
            mq.position, mq.state
        )
    } else if let Some(am) = v
        .index("autoMergeRequest")
        .ok()
        .filter(|val| val.as_object().is_some())
    {
        let method = am
            .index("mergeMethod")
            .ok()
            .and_then(|m| m.as_str().map(str::to_string))
            .unwrap_or_else(|| "SQUASH".to_string());
        format!("auto-merge armed ({})", method)
    } else {
        "not queued".to_string()
    };
    let approval_line = match enrichment {
        Some(enr) => {
            let mut parts = Vec::new();
            if !enr.approved_by.is_empty() {
                parts.push(format!("approved by {}", enr.approved_by.join(", ")));
            }
            if !enr.changes_requested_by.is_empty() {
                parts.push(format!(
                    "changes requested by {}",
                    enr.changes_requested_by.join(", ")
                ));
            }
            if parts.is_empty() {
                if review_decision.is_empty() {
                    "none (gh reviewDecision is empty under rulesets)".to_string()
                } else {
                    review_decision.clone()
                }
            } else if review_decision.is_empty() {
                format!(
                    "{} (gh reviewDecision is empty under rulesets)",
                    parts.join("; ")
                )
            } else {
                format!("{} (reviewDecision={})", parts.join("; "), review_decision)
            }
        }
        None => {
            if review_decision.is_empty() {
                "unknown".to_string()
            } else {
                review_decision.clone()
            }
        }
    };
    let draft_note = if is_draft { " (DRAFT)" } else { "" };
    let out = format!(
        "PR #{}: {}\nState:    {}{}\nQueue:    {}\nApproval: {}\nMerge:    mergeStateStatus={}\nURL:      {}\n",
        number, title, state, draft_note, queue_line, approval_line, merge_state, url
    );
    Some(out.into_bytes())
}

fn api_read(args: &[String]) -> Result<(), Refusal> {
    let mut method: Option<String> = None;
    let mut fields: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let next = args.get(i + 1).cloned();
        if a == "-X" || a == "--method" {
            method = next.map(|m| m.to_ascii_uppercase());
            i += 2;
            continue;
        }
        if let Some(m) = a.strip_prefix("--method=") {
            method = Some(m.to_ascii_uppercase());
        } else if a.starts_with("-X") && a.len() > 2 {
            method = Some(a[2..].to_ascii_uppercase());
        } else if a == "--input" || a.starts_with("--input=") {
            return Err(refuse(&[b"refusing --input: a body read from a file can't be checked as a read. Nothing was run"]));
        } else if matches!(a, "-f" | "-F" | "--field" | "--raw-field") {
            fields.push(next.unwrap_or_default());
            i += 2;
            continue;
        } else if let Some(v) = a
            .strip_prefix("--field=")
            .or_else(|| a.strip_prefix("--raw-field="))
        {
            fields.push(v.to_string());
        } else if (a.starts_with("-f") || a.starts_with("-F")) && a.len() > 2 {
            fields.push(a[2..].to_string());
        }
        i += 1;
    }
    let endpoint = args
        .iter()
        .find(|a| !a.starts_with('-') && !fields.contains(a))
        .map(String::as_str)
        .unwrap_or("");
    if endpoint == "graphql" {
        let query = fields.iter().find_map(|f| f.strip_prefix("query="));
        return match query {
            None => Err(refuse(&[b"refusing gh api graphql without an inline -f query=...: it can't be checked as a read. Nothing was run"])),
            Some(q) if q.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "mutation") => {
                Err(refuse(&[b"refusing a GraphQL mutation: read runs queries only. Nothing was run"]))
            }
            Some(_) => Ok(()),
        };
    }
    match method.as_deref() {
        None if fields.is_empty() => Ok(()),
        None => Err(refuse(&[b"refusing gh api with fields and no -X GET: gh sends that as a POST. Add -X GET for a query string. Nothing was run"])),
        Some("GET") | Some("HEAD") => Ok(()),
        Some(m) => Err(refuse(&[b"refusing gh api -X ", m.as_bytes(), b": read runs GET and HEAD only. Nothing was run"])),
    }
}

/// workflow-run's checks on what follows the workflow: inputs and --ref
/// main, nothing else. Which inputs, and their values, workflow_inputs_ok
/// checks once the workflow is known.
pub fn workflow_args(usage: &str, args: &[Vec<u8>]) -> Result<(), Refusal> {
    let u = usage.as_bytes();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_slice();
        if matches!(a, b"-f" | b"--raw-field") {
            if i + 1 >= args.len() {
                return Err(refuse(&[b"usage: ", u]));
            }
            i += 1;
        } else if (a.starts_with(b"-f") && a.len() > 2) || a.starts_with(b"--raw-field=") {
        } else if a.starts_with(b"-F") || a == b"--field" || a.starts_with(b"--field=") {
            // gh's typed form: a value starting with @ is read from a file,
            // and true/false/numbers are converted, so what runs is not what
            // the command line shows. Nothing listed needs it.
            return Err(refuse(&[
                b"refusing ",
                a,
                b": pass inputs as -f k=v (a literal string; -F reads @file values). Nothing was run",
            ]));
        } else if a == b"--ref"
            || a == b"-r"
            || a.starts_with(b"--ref=")
            || (a.starts_with(b"-r") && a.len() > 2)
        {
            let r: Vec<u8> = if a == b"--ref" || a == b"-r" {
                if i + 1 >= args.len() {
                    return Err(refuse(&[b"usage: ", u]));
                }
                i += 1;
                args[i].clone()
            } else if let Some(r) = a.strip_prefix(b"--ref=") {
                r.to_vec()
            } else {
                a[2..].to_vec()
            };
            if r.as_slice() != b"main" {
                return Err(refuse(&[
                    b"refusing --ref ",
                    &r,
                    b": another ref runs that branch's copy of the workflow. Only main; nothing was run",
                ]));
            }
        } else if a == b"-R" || a.starts_with(b"-R") || a == b"--repo" || a.starts_with(b"--repo=")
        {
            return Err(refuse(&[
                b"refusing ",
                a,
                b": workflow-run starts workflows in this repository only; nothing was run",
            ]));
        } else {
            return Err(refuse(&[b"usage: ", u, b"   (unexpected '", a, b"')"]));
        }
        i += 1;
    }
    Ok(())
}

/// The words of an allow-list line, up to a `#` comment.
fn allowlist_words(l: &[u8]) -> Vec<&[u8]> {
    l.split(|&c| c == b' ' || c == b'\t')
        .filter(|w| !w.is_empty())
        .take_while(|w| !w.starts_with(b"#"))
        .collect()
}

/// The workflow names in the allowlist, one per line: the first word of each
/// line that is not a comment.
pub fn allowlist(data: &[u8]) -> Vec<u8> {
    let mut o = Vec::new();
    for l in sh::lines(data) {
        if let Some(w) = allowlist_words(&l).first() {
            o.extend_from_slice(w);
            o.push(b'\n');
        }
    }
    sh::subst(o)
}

/// The input keys `wf`'s allowlist line declares (`<file> [key ...]`), or
/// None when it is not listed. A line with the name alone accepts no inputs.
pub fn allowlist_entry(data: &[u8], wf: &[u8]) -> Option<Vec<Vec<u8>>> {
    sh::lines(data).into_iter().find_map(|l| {
        let w = allowlist_words(&l);
        match w.split_first() {
            Some((name, keys)) if *name == wf => Some(keys.iter().map(|k| k.to_vec()).collect()),
            _ => None,
        }
    })
}

/// The one workflow that may be started with `allow-destructive`: it lets a
/// foundation projects leaf apply a plan that deletes or replaces resources.
pub const DESTRUCTIVE_WORKFLOW: &[u8] = b"foundation-proj-deploy.yaml";

/// The `k=v` of each -f / --raw-field, in order (workflow_args has already
/// refused every other form).
fn workflow_fields(args: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let mut o = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_slice();
        if matches!(a, b"-f" | b"--raw-field") {
            if let Some(n) = args.get(i + 1) {
                o.push(n.clone());
            }
            i += 1;
        } else if let Some(kv) = a.strip_prefix(b"--raw-field=") {
            o.push(kv.to_vec());
        } else if a.starts_with(b"-f") && a.len() > 2 {
            o.push(a[2..].to_vec());
        } else if matches!(a, b"--ref" | b"-r") {
            i += 1;
        }
        i += 1;
    }
    o
}

/// Lower case, `_` as `-`: how a key is compared with the names these rules
/// hold fixed, so `Allow_Destructive` is caught too.
fn input_key_norm(k: &[u8]) -> Vec<u8> {
    k.iter()
        .map(|&c| {
            if c == b'_' {
                b'-'
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect()
}

/// workflow-run's checks on the inputs once the workflow is known. Every
/// key must be one the workflow's allowlist line declares, once. Three rules
/// hold whatever the list says (guardrails, not a security boundary):
/// allow-destructive only for DESTRUCTIVE_WORKFLOW, and only true or false;
/// no working-directory for a foundation-* workflow (it picks the Pulumi
/// project the run applies); and a foundation-* workflow's environment and
/// business-unit only name a real leaf (business-unit is joined into that
/// path too, so `..` must not get through; foundation-app-* has no shared
/// leaf).
pub fn workflow_inputs_ok(
    wf: &[u8],
    declared: &[Vec<u8>],
    args: &[Vec<u8>],
) -> Result<(), Refusal> {
    let foundation = wf.starts_with(b"foundation-");
    let mut seen: Vec<Vec<u8>> = Vec::new();
    for kv in workflow_fields(args) {
        let Some(eq) = kv.iter().position(|&c| c == b'=') else {
            return Err(refuse(&[
                b"refusing input '",
                &kv,
                b"': write it as key=value; nothing was run",
            ]));
        };
        let (k, v) = (&kv[..eq], &kv[eq + 1..]);
        let norm = input_key_norm(k);
        if norm == b"allow-destructive" && wf != DESTRUCTIVE_WORKFLOW {
            return Err(refuse(&[
                b"refusing ",
                k,
                b" for ",
                wf,
                b": only ",
                DESTRUCTIVE_WORKFLOW,
                b" may be started with allow-destructive; nothing was run",
            ]));
        }
        if foundation && norm == b"working-directory" {
            return Err(refuse(&[
                b"refusing ", k, b" for ", wf,
                b": it chooses which Pulumi project the run applies; a re-run uses the default. Nothing was run",
            ]));
        }
        if !declared.iter().any(|d| d.as_slice() == k) {
            let shown = if declared.is_empty() {
                b"none".to_vec()
            } else {
                declared.join(&b", "[..])
            };
            return Err(refuse(&[
                b"refusing input '",
                k,
                b"' for ",
                wf,
                b": not declared for it in workflow-allowlist.txt (accepted: ",
                &shown,
                b"); nothing was run",
            ]));
        }
        if seen.iter().any(|s| s.as_slice() == k) {
            return Err(refuse(&[
                b"refusing input '",
                k,
                b"': given twice; nothing was run",
            ]));
        }
        seen.push(k.to_vec());
        let bad_value = if norm == b"allow-destructive" {
            !matches!(v, b"true" | b"false")
        } else if foundation && norm == b"environment" {
            // app-infra has no shared leaf, and no foundation-app-*shared
            // Environment: a run would create one with no rules.
            let shared_ok = !wf.starts_with(b"foundation-app-");
            !(matches!(v, b"development" | b"nonproduction" | b"production")
                || (shared_ok && v == b"shared"))
        } else if foundation && norm == b"business-unit" {
            !business_unit_name(v)
        } else {
            false
        };
        if bad_value {
            return Err(refuse(&[
                b"refusing ", k, b"=", v, b" for ", wf,
                b": not an accepted value (allow-destructive: true or false; environment: development, nonproduction or production, or shared for foundation-proj-deploy; business-unit: business_unit_<n>). Nothing was run",
            ]));
        }
    }
    Ok(())
}

/// `business_unit_<n>`, n a positive number with no leading zero: the leaf
/// directories under each foundation stage root.
pub fn business_unit_name(v: &[u8]) -> bool {
    match v.strip_prefix(b"business_unit_") {
        Some(n) => !n.is_empty() && n[0] != b'0' && n.iter().all(|c| c.is_ascii_digit()),
        None => false,
    }
}

/// `grep -qxF -- "$wf" <<<"$allowed"`: a line of the workflow name (each
/// line of it is a pattern) is a whole line of the list.
pub fn allowed_has(allowed: &[u8], wf: &[u8]) -> bool {
    let lines: Vec<&[u8]> = allowed.split(|&c| c == b'\n').collect();
    wf.split(|&c| c == b'\n')
        .any(|p| lines.iter().any(|l| *l == p))
}

/// `[[ "$br" =~ ^[A-Za-z0-9._][A-Za-z0-9._/-]*$ ]]`, not refs/..., no "..".
pub fn plain_branch_name(br: &[u8]) -> bool {
    let ok_first = |c: u8| c.is_ascii_alphanumeric() || c == b'.' || c == b'_';
    let ok = |c: u8| ok_first(c) || c == b'/' || c == b'-';
    match br.split_first() {
        Some((&f, rest)) if ok_first(f) && rest.iter().all(|&c| ok(c)) => {}
        _ => return false,
    }
    !br.starts_with(b"refs/") && !sh::contains(br, b"..")
}

/// `^gh-readonly-queue/[^/]+/pr-([0-9]+)-`: the PR a merge-queue branch is for.
pub fn queue_pr(br: &[u8]) -> Option<Vec<u8>> {
    let r = br.strip_prefix(b"gh-readonly-queue/")?;
    let slash = r.iter().position(|&c| c == b'/')?;
    if slash == 0 {
        return None;
    }
    let r = r[slash..].strip_prefix(b"/pr-")?;
    let n = r.iter().take_while(|c| c.is_ascii_digit()).count();
    if n == 0 || r.get(n) != Some(&b'-') {
        return None;
    }
    Some(r[..n].to_vec())
}

/// `[--abandoned <pr>] <branch>...` for branch-delete: the PR number when the
/// flag leads, and the branches after it. With the flag there must be exactly
/// one branch, so one closed PR can never vouch for another branch.
pub fn take_abandoned(args: &[Vec<u8>]) -> Result<(Option<Vec<u8>>, &[Vec<u8>]), &'static [u8]> {
    match args.first().map(Vec::as_slice) {
        Some(b"--abandoned") => {
            let pr = args.get(1).map(Vec::as_slice).unwrap_or(b"");
            if pr.is_empty() || !pr.iter().all(u8::is_ascii_digit) {
                return Err(b"--abandoned takes the number of the closed pull request");
            }
            if args.len() != 3 {
                return Err(b"--abandoned deletes exactly one branch: the closed PR's own");
            }
            Ok((Some(pr.to_vec()), &args[2..]))
        }
        _ => Ok((None, args)),
    }
}

/// Why `--abandoned <pr>` must keep `br`, or None when it may delete it.
/// `view` is `pr view <pr>` reduced to `state headRefName headRefOid
/// isCrossRepository`; `now` is the branch's SHA on GitHub. It may delete only
/// a branch whose PR was closed without merging, was opened from this
/// repository's `br`, and still points at the PR's last commit. Then nothing
/// is lost: GitHub keeps every closed PR's commits (refs/pull/<pr>/head), so
/// the branch can be restored from the PR page.
pub fn abandoned_refusal(pr: &[u8], br: &[u8], view: &[u8], now: &[u8]) -> Option<Vec<u8>> {
    let f: Vec<&[u8]> = view.split(|&c| c == b' ').collect();
    let [state, head, oid, cross] = f.as_slice() else {
        return Some(cat(&[b"could not read PR #", pr, b" on GitHub"]));
    };
    match *state {
        b"CLOSED" => {}
        b"MERGED" => {
            return Some(cat(&[
                b"PR #",
                pr,
                b" merged; drop --abandoned and let the landed gate decide",
            ]));
        }
        _ => return Some(cat(&[b"PR #", pr, b" is ", state, b", not closed"])),
    }
    if *cross != b"false" || *head != br {
        return Some(cat(&[
            b"PR #",
            pr,
            b" was not opened from this repository's ",
            br,
        ]));
    }
    if *oid != now {
        return Some(cat(&[
            b"it has commits PR #",
            pr,
            b" never had (PR ends at ",
            &oid[..oid.len().min(8)],
            b", branch is at ",
            &now[..now.len().min(8)],
            b")",
        ]));
    }
    None
}

/// Parse `<alert> --resolution|--reason <val> --comment <text>` for
/// `secret-alert-resolve` and `dependabot-alert-dismiss`.
pub fn parse_alert_dismiss(
    usage: &str,
    args: &[Vec<u8>],
    kind_flag: &[u8],
    valid_kinds: &[&[u8]],
) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>), Refusal> {
    let num = arg(args, 0);
    if num.is_empty() || num[0] == b'0' || !num.iter().all(u8::is_ascii_digit) {
        return Err(refuse(&[
            b"usage: ",
            usage.as_bytes(),
            b"   (<alert> is a positive alert number)",
        ]));
    }
    let eq_prefix = cat(&[kind_flag, b"="]);
    let mut kind: Option<Vec<u8>> = None;
    let mut comment: Option<Vec<u8>> = None;
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_slice();
        if a == kind_flag {
            let Some(v) = args.get(i + 1) else {
                return Err(refuse(&[
                    b"usage: ",
                    usage.as_bytes(),
                    b"   (missing value after ",
                    kind_flag,
                    b")",
                ]));
            };
            kind = Some(v.clone());
            i += 2;
        } else if let Some(v) = a.strip_prefix(eq_prefix.as_slice()) {
            kind = Some(v.to_vec());
            i += 1;
        } else if a == b"--comment" {
            let Some(v) = args.get(i + 1) else {
                return Err(refuse(&[
                    b"usage: ",
                    usage.as_bytes(),
                    b"   (missing value after --comment)",
                ]));
            };
            comment = Some(v.clone());
            i += 2;
        } else if let Some(v) = a.strip_prefix(b"--comment=") {
            comment = Some(v.to_vec());
            i += 1;
        } else {
            return Err(refuse(&[
                b"refusing argument '",
                a,
                b"'; usage: ",
                usage.as_bytes(),
            ]));
        }
    }
    let Some(k) = kind.filter(|v| !v.is_empty()) else {
        return Err(refuse(&[
            b"usage: ",
            usage.as_bytes(),
            b"   (pass ",
            kind_flag,
            b")",
        ]));
    };
    if !valid_kinds.iter().any(|&ok| ok == k.as_slice()) {
        let joined = valid_kinds.join(&b", "[..]);
        return Err(refuse(&[
            b"refusing ",
            kind_flag,
            b" '",
            &k,
            b"' (accepted: ",
            &joined,
            b")",
        ]));
    }
    let Some(c) = comment.filter(|v| !v.iter().all(u8::is_ascii_whitespace)) else {
        return Err(refuse(&[
            b"usage: ",
            usage.as_bytes(),
            b"   (pass a non-empty --comment explaining why)",
        ]));
    };
    Ok((num.to_vec(), k, c))
}

/// `to_caller_dir`.
fn to_caller_dir() -> Res {
    let d = sh::env_or("BUILD_WORKING_DIRECTORY", b".");
    if let Err(e) = std::env::set_current_dir(sh::path(&d)) {
        let prog = std::env::args_os()
            .next()
            .map(|a| a.as_bytes().to_vec())
            .unwrap_or_default();
        err(&cat(&[
            &prog,
            format!(": line {}: cd: ", line::CD).as_bytes(),
            &d,
            b": ",
            sh::strerror(&e).as_bytes(),
            b"\n",
        ]));
        return Err(die(&cat(&[b"cannot enter ", &d])));
    }
    Ok(())
}

/// The program: argv in, exit status out.
pub fn run_main() -> i32 {
    let argv = sh::args();
    let argv0 = std::env::args_os()
        .next()
        .map(|a| a.as_bytes().to_vec())
        .unwrap_or_default();
    let tool = Tool::new(&argv0);
    let code = tool.main(&argv);
    let _ = std::io::stdout().flush();
    code
}

/// The App's OAuth client id and secret (and webhook secret, if any) from a
/// manifest conversion. GitHub returns the client secret only here, and some
/// consumers (Backstage's `integrations.github[].apps`) require it, so
/// `convert` keeps it when asked rather than dropping it on the floor. Written
/// mode 600, never printed.
pub fn client_creds_json(resp: &[u8]) -> Result<Vec<u8>, String> {
    let v: serde_json::Value = serde_json::from_slice(resp)
        .map_err(|e| format!("conversion response is not JSON: {e}"))?;
    let field = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_owned);
    let client_id = field("client_id").ok_or("conversion response has no client_id")?;
    let client_secret = field("client_secret").ok_or("conversion response has no client_secret")?;
    let mut m = serde_json::Map::new();
    m.insert("client_id".into(), client_id.into());
    m.insert("client_secret".into(), client_secret.into());
    if let Some(w) = field("webhook_secret") {
        m.insert("webhook_secret".into(), w.into());
    }
    let mut out =
        serde_json::to_vec_pretty(&serde_json::Value::Object(m)).map_err(|e| e.to_string())?;
    out.push(b'\n');
    Ok(out)
}

fn write_client_creds(path: &[u8], resp: &[u8]) -> Res {
    let body = client_creds_json(resp).map_err(|e| die(e.as_bytes()))?;
    sh::write_secret_file_new(path, &body)
        .map_err(|e| die(format!("cannot write credentials: {e}").as_bytes()))?;
    err(&cat(&[
        b"agent-app: client id and secret written to ",
        path,
        b" (mode 600).\n",
    ]));
    Ok(())
}
