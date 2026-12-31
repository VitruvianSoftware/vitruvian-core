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

//! `gitops-cli gitops-cmd exec` run as a process against a stub kubectl
//! (never a real cluster): verifies exact argument forwarding and exit code
//! propagation.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const STUB: &str = r#"#!/bin/sh
printf '%s\n' "$@" > "$KUBECTL_ARGS"
exit "${FAKE_EXIT:-0}"
"#;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct Env {
    dir: PathBuf,
    cli: PathBuf,
}

impl Env {
    fn new() -> Self {
        let base = PathBuf::from(std::env::var("TEST_TMPDIR").expect("TEST_TMPDIR"));
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = base.join(format!("gitops-exec-{}-{}", std::process::id(), n));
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

    fn run(&self, fake_exit: &str, args: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(&self.cli)
            .args(["gitops-cmd", "exec"])
            .args(args)
            .env("PATH", path)
            .env("KUBECONFIG", self.dir.join("kube.yaml"))
            .env("KUBE_CONTEXT", "default")
            .env("BUILD_WORKSPACE_DIRECTORY", &self.dir)
            .env("KUBECTL_ARGS", self.args_file())
            .env("FAKE_EXIT", fake_exit)
            .output()
            .expect("run gitops-cli")
    }

    fn args_file(&self) -> PathBuf {
        self.dir.join("kubectl-args")
    }

    fn kubectl_args(&self) -> Vec<String> {
        fs::read_to_string(self.args_file())
            .expect("kubectl was called")
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

#[test]
fn exec_forwards_context_verb_and_arguments() {
    let env = Env::new();
    let out = env.run("0", &["-n", "sentry", "sentry-kafka-0", "--", "echo", "ok"]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        env.kubectl_args(),
        vec![
            "--context",
            "default",
            "exec",
            "-n",
            "sentry",
            "sentry-kafka-0",
            "--",
            "echo",
            "ok",
        ]
    );
}

#[test]
fn exec_propagates_nonzero_exit_code() {
    let env = Env::new();
    let out = env.run("42", &["-n", "sentry", "sentry-kafka-0", "--", "false"]);
    assert_eq!(out.status.code(), Some(42));
}
