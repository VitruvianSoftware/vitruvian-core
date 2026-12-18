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

//! `gitops-cli prom-query` run as a process against a stub kubectl (never a
//! real cluster): the one request it makes, what it prints and its exit
//! status, for each kind of answer kubectl can bring back.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The body the live Prometheus gave on 17 Dec 2026, trimmed to two series.
const VECTOR: &str = r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{"__name__":"cicd_pool_calls_total"},"value":[1797544242.812,"256"]},{"metric":{"ci_runner":"mac_hosted"},"value":[1797544242.812,"18"]}]}}"#;

const STUB: &str = r#"#!/bin/sh
printf '%s\n' "$@" > "$KUBECTL_ARGS"
case "$FAKE" in
  vector) printf '%s' "$FAKE_BODY" ;;
  empty) printf '%s' '{"status":"success","data":{"resultType":"vector","result":[]}}' ;;
  badrequest)
    echo 'Error from server (BadRequest): the server rejected our request for an unknown reason' >&2
    exit 1 ;;
  unreachable)
    echo 'Unable to connect to the server: dial tcp 10.0.0.1:6443: i/o timeout' >&2
    exit 7 ;;
  html) printf '%s' '<html>502 Bad Gateway</html>' ;;
  *) echo "stub kubectl: no FAKE set" >&2; exit 99 ;;
esac
"#;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct Env {
    dir: PathBuf,
    cli: PathBuf,
}

impl Env {
    /// A folder of this call's own: TEST_TMPDIR, the process id and a counter.
    fn new() -> Self {
        let base = PathBuf::from(std::env::var("TEST_TMPDIR").expect("TEST_TMPDIR"));
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = base.join(format!("prom-query-{}-{}", std::process::id(), n));
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let stub = bin.join("kubectl");
        fs::write(&stub, STUB).unwrap();
        fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(dir.join("kube.yaml"), "apiVersion: v1\n").unwrap();
        let rel = std::env::var("GITOPS_CLI_BIN").expect("GITOPS_CLI_BIN");
        let cli = fs::canonicalize(std::env::current_dir().unwrap().join(rel)).unwrap();
        Env { dir, cli }
    }

    fn run(&self, fake: &str, args: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(&self.cli)
            .arg("prom-query")
            .args(args)
            .env("PATH", path)
            .env("KUBECONFIG", self.dir.join("kube.yaml"))
            .env("KUBE_CONTEXT", "default")
            .env("KUBECTL_ARGS", self.args_file())
            .env("FAKE", fake)
            .env("FAKE_BODY", VECTOR)
            .output()
            .expect("run gitops-cli")
    }

    fn args_file(&self) -> PathBuf {
        self.dir.join("kubectl-args")
    }

    /// The arguments the stub kubectl was called with, one per element.
    fn kubectl_args(&self) -> Vec<String> {
        fs::read_to_string(self.args_file())
            .expect("kubectl was called")
            .lines()
            .map(str::to_string)
            .collect()
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn asks_the_prometheus_service_through_the_api_server_and_prints_each_series() {
    let env = Env::new();
    let out = env.run(
        "vector",
        &[r#"count by (__name__)({__name__=~"cicd_pool.*"})"#],
    );
    assert_eq!(out.status.code(), Some(0), "stderr: {}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "cicd_pool_calls_total 256\n{ci_runner=\"mac_hosted\"} 18\n"
    );
    assert!(
        text(&out.stderr).contains("prom-query: 2 series"),
        "{}",
        text(&out.stderr)
    );
    // One read: `kubectl get --raw` on the service proxy, the query encoded.
    assert_eq!(
        env.kubectl_args(),
        vec![
            "--context",
            "default",
            "get",
            "--raw",
            "/api/v1/namespaces/monitoring/services/prometheus-server:80/proxy/api/v1/query\
             ?query=count%20by%20%28__name__%29%28%7B__name__%3D~%22cicd_pool.%2A%22%7D%29",
        ]
    );
}

#[test]
fn json_prints_the_answer_as_it_came() {
    let env = Env::new();
    let out = env.run("vector", &["--json", "up"]);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", text(&out.stderr));
    assert_eq!(text(&out.stdout), format!("{VECTOR}\n"));
}

#[test]
fn an_empty_result_is_an_answer() {
    let env = Env::new();
    let out = env.run("empty", &["absent_metric"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(text(&out.stdout), "");
    assert!(text(&out.stderr).contains("prom-query: 0 series"));
}

#[test]
fn a_refused_query_exits_1_with_a_hint() {
    let env = Env::new();
    let out = env.run("badrequest", &["sum("]);
    assert_eq!(out.status.code(), Some(1));
    let err = text(&out.stderr);
    assert!(
        err.contains("(BadRequest)") && err.contains("PromQL syntax error"),
        "{err}"
    );
    assert_eq!(text(&out.stdout), "");
}

#[test]
fn an_unreachable_cluster_keeps_kubectls_status_and_message() {
    let env = Env::new();
    let out = env.run("unreachable", &["up"]);
    assert_eq!(out.status.code(), Some(7));
    assert!(text(&out.stderr).contains("Unable to connect to the server"));
}

#[test]
fn an_answer_that_is_not_prometheus_json_exits_1() {
    for args in [&["up"][..], &["--json", "up"][..]] {
        let env = Env::new();
        let out = env.run("html", args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(
            text(&out.stderr).contains("not Prometheus' JSON"),
            "{args:?}"
        );
    }
}

#[test]
fn usage_errors_exit_2_without_asking_the_cluster() {
    for args in [
        &[][..],
        &["sum", "(up)"][..],
        &["--bogus", "up"][..],
        &["-up"][..],
    ] {
        let env = Env::new();
        let out = env.run("vector", args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(text(&out.stderr).contains("usage: bazel run //tools/gitops:prom-query"));
        assert!(!env.args_file().exists(), "kubectl ran for {args:?}");
    }
}

#[test]
fn help_prints_the_usage() {
    let env = Env::new();
    let out = env.run("vector", &["--help"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(text(&out.stdout).starts_with("usage: bazel run //tools/gitops:prom-query"));
    assert!(!env.args_file().exists());
}
