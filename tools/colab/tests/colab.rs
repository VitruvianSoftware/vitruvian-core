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

//! End-to-end tests for `//tools/colab` against fake `colab`, `ssh-keygen`,
//! `Vitruvian Scribe`, and `Vitruvian Speaker` binaries in scratch directories.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

fn colab_tool_bin() -> PathBuf {
    let rel = std::env::var("COLAB_TOOL_BIN").expect("COLAB_TOOL_BIN is set by BUILD");
    std::env::current_dir().unwrap().join(rel)
}

struct ScratchSandbox {
    root: PathBuf,
    home: PathBuf,
    bin_dir: PathBuf,
    tools_dir: PathBuf,
    log_file: PathBuf,
}

impl ScratchSandbox {
    fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "colab-tool-test-{name}-{}-{nanos}",
            std::process::id()
        ));
        let home = root.join("home");
        let bin_dir = root.join("bin");
        let tools_dir = root.join("Tools");
        let log_file = root.join("calls.log");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&bin_dir).unwrap();
        std::fs::create_dir_all(&tools_dir).unwrap();
        ScratchSandbox {
            root,
            home,
            bin_dir,
            tools_dir,
            log_file,
        }
    }

    fn write_exec(&self, path: &Path, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn run(&self, args: &[&str], extra_env: &[(&str, &str)]) -> Output {
        let path_env = format!("{}:/usr/bin:/bin", self.bin_dir.display());
        let mut cmd = Command::new(colab_tool_bin());
        cmd.args(args)
            .env("HOME", &self.home)
            .env("PATH", path_env)
            .env("VITRUVIAN_TOOLS_DIR", &self.tools_dir)
            .env("TEST_LOG", &self.log_file);
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        cmd.output().unwrap()
    }
}

impl Drop for ScratchSandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

const FAKE_COLAB: &str = r#"#!/bin/sh
echo "colab $*" >> "$TEST_LOG"
# Strip leading --auth <mode>
if [ "$1" = "--auth" ]; then
  shift 2
fi
case "$1" in
  version)
    echo "Version: 0.8.1"
    ;;
  usage)
    if [ -n "$FAKE_UNAUTH" ]; then
      echo "To authorize colab-cli, visit this URL:"
      echo "Enter the authorization code: [colab] Warning: failed to fetch compute-unit info: EOF"
      exit 1
    fi
    echo "Current balance: 150.0 compute units"
    echo "Usage rate: 1.96/hr"
    ;;
  sessions)
    echo "No active sessions."
    ;;
  stop)
    echo "Stopped $*"
    ;;
  logout)
    echo "Logged out."
    ;;
  *)
    echo "unknown fake colab arg: $1" >&2
    exit 2
    ;;
esac
"#;

const FAKE_SSH_KEYGEN: &str = r#"#!/bin/sh
echo "ssh-keygen $*" >> "$TEST_LOG"
keyfile=""
prev=""
for a in "$@"; do
  [ "$prev" = "-f" ] && keyfile="$a"
  prev="$a"
done
printf "PRIVATE" > "$keyfile"
printf "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFakeKey test@local\n" > "${keyfile}.pub"
"#;

const FAKE_SCRIBE: &str = r#"#!/bin/sh
echo "scribe $*" >> "$TEST_LOG"
if [ "$VITRUVIAN_SCRIBE_DRY_RUN" = "1" ]; then
  echo '{"diarized":true,"modelID":"colab:large-v3-turbo+diarize","formattedText":"[00:00] Speaker 1: Dry run."}'
  exit 0
fi
echo '{"diarized":false,"modelID":"colab:large-v3-turbo","rawText":"Testing Vitruvian Scribe.","formattedText":"Testing Vitruvian Scribe."}'
"#;

const FAKE_SPEAKER: &str = r#"#!/bin/sh
echo "speaker $*" >> "$TEST_LOG"
case "$1 $2" in
  "--colab-tts status")
    if [ -n "$FAKE_TTS_ACTIVE" ]; then
      echo '{"active":true,"port":54321}'
    else
      echo '{"active":false}'
    fi
    ;;
  "--colab-tts start")
    echo "Started Colab TTS."
    ;;
  "--colab-tts stop")
    echo "Stopped Colab TTS."
    ;;
  "--voice-lab eval")
    outdir=""
    prev=""
    for a in "$@"; do
      [ "$prev" = "--output" ] && outdir="$a"
      prev="$a"
    done
    mkdir -p "$outdir"
    echo '{"results":[]}' > "$outdir/report.json"
    echo '<html></html>' > "$outdir/index.html"
    ;;
  *)
    exit 2
    ;;
esac
"#;

#[test]
fn status_reports_missing_login_and_ssh_key_and_exits_1() {
    let sb = ScratchSandbox::new("status-needs-setup");
    sb.write_exec(&sb.bin_dir.join("colab"), FAKE_COLAB);
    let out = sb.run(&["status"], &[("FAKE_UNAUTH", "1")]);
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("colab CLI:   OK"), "{stdout}");
    assert!(stdout.contains("NEEDS LOGIN"), "{stdout}");
    assert!(
        stdout.contains("bazel run //tools/colab -- setup-ssh"),
        "{stdout}"
    );
}

#[test]
fn setup_ssh_creates_ed25519_key_and_status_becomes_ready() {
    let sb = ScratchSandbox::new("setup-ssh-ready");
    sb.write_exec(&sb.bin_dir.join("colab"), FAKE_COLAB);
    sb.write_exec(&sb.bin_dir.join("ssh-keygen"), FAKE_SSH_KEYGEN);

    let dry = sb.run(&["setup-ssh", "--dry-run"], &[]);
    assert_eq!(dry.status.code(), Some(0));
    assert!(!sb.home.join(".ssh/id_ed25519.pub").exists());

    let gen = sb.run(&["setup-ssh"], &[]);
    assert_eq!(
        gen.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&gen.stderr)
    );
    assert!(sb.home.join(".ssh/id_ed25519.pub").is_file());

    let status = sb.run(&["status"], &[]);
    assert_eq!(status.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&status.stdout);
    assert!(stdout.contains("colab auth:  OK"), "{stdout}");
    assert!(stdout.contains("ssh key:     OK"), "{stdout}");
}

#[test]
fn verify_offline_and_live_smoke_against_fake_tools() {
    let sb = ScratchSandbox::new("verify-both");
    sb.write_exec(&sb.bin_dir.join("colab"), FAKE_COLAB);
    sb.write_exec(&sb.bin_dir.join("ssh-keygen"), FAKE_SSH_KEYGEN);
    sb.write_exec(
        &sb.tools_dir.join("dev.vitruvian.scribe/bin/tool"),
        FAKE_SCRIBE,
    );
    sb.write_exec(
        &sb.tools_dir.join("dev.vitruvian.speaker/bin/tool"),
        FAKE_SPEAKER,
    );

    assert_eq!(sb.run(&["setup-ssh"], &[]).status.code(), Some(0));

    let offline = sb.run(&["verify"], &[]);
    assert_eq!(
        offline.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&offline.stderr)
    );

    let sample_wav = sb.root.join("sample.wav");
    std::fs::write(&sample_wav, b"RIFF").unwrap();
    let sample_str = sample_wav.to_str().unwrap().to_string();

    let live = sb.run(
        &["verify", "--live", "--gpu", "T4", "--audio", &sample_str],
        &[("FAKE_TTS_ACTIVE", "1")],
    );
    assert_eq!(
        live.status.code(),
        Some(0),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&live.stdout),
        String::from_utf8_lossy(&live.stderr)
    );
    let log = std::fs::read_to_string(&sb.log_file).unwrap();
    assert!(log.contains("speaker --colab-tts start --gpu T4"), "{log}");
    assert!(log.contains("speaker --colab-tts stop"), "{log}");
    assert!(log.contains("colab sessions"), "{log}");
}
