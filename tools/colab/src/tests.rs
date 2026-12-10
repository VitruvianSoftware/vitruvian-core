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

use super::*;

#[test]
fn parse_basic_commands() {
    assert_eq!(parse_args(&[]), Ok(Cmd::Help));
    assert_eq!(parse_args(&["--help".into()]), Ok(Cmd::Help));
    assert_eq!(parse_args(&["status".into()]), Ok(Cmd::Status));
    assert_eq!(
        parse_args(&["login".into()]),
        Ok(Cmd::Login {
            auth: AuthMode::OAuth2
        })
    );
    assert_eq!(
        parse_args(&["login".into(), "--auth".into(), "adc".into()]),
        Ok(Cmd::Login {
            auth: AuthMode::Adc
        })
    );
    assert_eq!(
        parse_args(&["usage".into(), "--auth=adc".into()]),
        Ok(Cmd::Usage {
            auth: AuthMode::Adc
        })
    );
    assert_eq!(parse_args(&["logout".into()]), Ok(Cmd::Logout));
    assert_eq!(parse_args(&["sessions".into()]), Ok(Cmd::Sessions));
}

#[test]
fn parse_stop_requires_explicit_target() {
    assert!(parse_args(&["stop".into()]).is_err());
    assert!(parse_args(&["stop".into(), "--bogus".into()]).is_err());
    assert_eq!(
        parse_args(&["stop".into(), "--all".into()]),
        Ok(Cmd::Stop(StopTarget::All))
    );
    assert_eq!(
        parse_args(&["stop".into(), "speaker-123".into()]),
        Ok(Cmd::Stop(StopTarget::Session("speaker-123".into())))
    );
}

#[test]
fn parse_setup_ssh_and_verify_flags() {
    assert_eq!(
        parse_args(&["setup-ssh".into(), "--force".into(), "--dry-run".into()]),
        Ok(Cmd::SetupSsh {
            force: true,
            dry_run: true
        })
    );
    assert_eq!(
        parse_args(&[
            "verify".into(),
            "--live".into(),
            "--gpu".into(),
            "a100".into(),
            "--audio=/tmp/test.wav".into()
        ]),
        Ok(Cmd::Verify {
            live: true,
            gpu: "A100".into(),
            audio: Some(PathBuf::from("/tmp/test.wav")),
        })
    );
    assert!(parse_args(&["verify".into(), "--gpu".into(), "V100".into()]).is_err());
}

#[test]
fn parse_usage_detects_auth_state() {
    let (ok, summary) = parse_usage_output(
        true,
        "Current balance: 199.5 compute units\nUsage rate: 1.96/hr\nActive assignments: 0\n",
    );
    assert!(ok);
    assert!(summary.contains("199.5 compute units"));

    let (ok, msg) = parse_usage_output(
        false,
        "To authorize colab-cli, visit this URL:\nEnter the authorization code: EOF",
    );
    assert!(!ok);
    assert!(msg.contains("bazel run //tools/colab -- login"));
}
