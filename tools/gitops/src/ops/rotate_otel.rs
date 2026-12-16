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

//! The webhook-secret rotations: one fresh secret, sealed for the service
//! that checks GitHub's signatures and stored in GitHub's Actions and
//! Dependabot stores; never printed, never on a command line. Sealed to a temp
//! file first and moved into git only once GitHub has it.
//!
//! Two of them, one per webhook:
//! - rotate-github-otel-webhook-secret: CI run/job events to the CI collector.
//! - rotate-relay-github-webhook-secret: finished CI runs and releases to the
//!   relay, which tells signed-in agents (status pushes).

use std::process::Stdio;

use shell_compat as sc;

use super::common::*;

/// One webhook's secret: where it is sealed, and the name GitHub keeps it under
/// (repo-config reads that name when it declares the webhook).
pub struct Rotation {
    /// Namespace of the Kubernetes Secret the sealed file makes.
    pub ns: &'static str,
    /// Name of that Secret, and of the sealed file.
    pub secret: &'static str,
    /// Key inside the Secret.
    pub key: &'static str,
    /// Repository secret name, in both the Actions and Dependabot stores.
    pub gh_secret: &'static str,
    /// What to do after the tool, in order; `{out}` is the sealed file.
    pub next: &'static [&'static str],
}

/// The CI telemetry webhook (repo-config internal/cicd_webhook).
pub const OTEL: Rotation = Rotation {
    ns: "cicd-telemetry",
    secret: "github-otel-webhook",
    key: "GITHUB_WEBHOOK_SECRET",
    gh_secret: "OTEL_GITHUB_WEBHOOK_SECRET",
    next: &[
        "merge {out} in a PR and wait for Argo CD to sync it",
        "kubectl -n cicd-telemetry rollout restart deploy/github-actions-collector",
        "run the Repo Config Apply workflow (updates the GitHub webhook)",
        "redeliver any failed deliveries from the webhook's delivery log",
    ],
};

/// The relay's status-push webhook (repo-config internal/relay_status_webhook;
/// relay chart values statusHooks.secretName / statusHooks.secretKey).
pub const RELAY: Rotation = Rotation {
    ns: "relay",
    secret: "relay-github-webhook",
    key: "webhook-secret",
    gh_secret: "RELAY_GITHUB_WEBHOOK_SECRET",
    next: &[
        "merge {out} in a PR and wait for Argo CD to sync it",
        "first time: set statusHooks.enabled to true in gitops/argocd/platform/relay/values.yaml; on a rotation: kubectl -n relay rollout restart deploy/vitruvian-relay (it reads the secret at start)",
        "first time: set relayStatusWebhook to \"true\" in repo-config's Pulumi.dev.yaml; on a rotation: run the Repo Config Apply workflow (updates the GitHub webhook)",
        "redeliver any failed deliveries from the webhook's delivery log",
    ],
};

/// Length of the hex secret `openssl rand -hex 32` gives.
pub const SECRET_HEX_LEN: usize = 64;

// The relay refuses a webhook secret shorter than 32 characters (relay
// config.rs MIN_WEBHOOK_SECRET_LEN); fail the build, not a rotation.
const _: () = assert!(SECRET_HEX_LEN >= 32);

pub fn main(args: &[Vec<u8>]) -> i32 {
    rotate_main(&OTEL, args)
}

pub fn relay_main(args: &[Vec<u8>]) -> i32 {
    rotate_main(&RELAY, args)
}

fn rotate_main(r: &Rotation, args: &[Vec<u8>]) -> i32 {
    let _ = args;
    let mut tmp: Option<Vec<u8>> = None;
    let res = run_rotate(r, &mut tmp);
    // trap 'rm -f "$TMP"' EXIT (cleared once the file is moved into place)
    if let Some(t) = tmp {
        let _ = std::fs::remove_file(sc::path(&t));
    }
    match res {
        Ok(c) | Err(c) => c,
    }
}

/// The sealed file's path, relative to the workspace.
pub fn sealed_path(r: &Rotation) -> String {
    format!("{}/{}.sealedsecret.yaml", SEALED_DIR, r.secret)
}

/// The numbered steps printed after a rotation.
pub fn next_steps(r: &Rotation) -> Vec<String> {
    let out = sealed_path(r);
    r.next
        .iter()
        .enumerate()
        .map(|(i, s)| format!("  {}. {}", i + 1, s.replace("{out}", &out)))
        .collect()
}

fn run_rotate(r: &Rotation, tmp_slot: &mut Option<Vec<u8>>) -> Res<i32> {
    default_kubeconfig(42)?;
    let k = kctx();
    let repo = sc::env_or("GH_REPO", b"VitruvianSoftware/vitruvian-core");
    let (ns, secret, key, gh_secret) = (r.ns, r.secret, r.key, r.gh_secret);
    let out = sealed_path(r).into_bytes();

    need_tools(&["kubectl", "kubeseal", "gh", "openssl"], false)?;
    if run_quiet(56, cmd("gh", &[b"auth", b"status"])) != 0 {
        return die(1, b"ERROR: gh is not signed in -- run 'gh auth login'.");
    }
    cd_workspace(58)?;

    let (st, value) = capture(60, cmd("openssl", &[b"rand", b"-hex", b"32"]));
    if st != 0 {
        return Err(st);
    }
    if sc::char_len(&value) != SECRET_HEX_LEN {
        return die(1, b"ERROR: could not generate a secret.");
    }

    let tmp = match sc::mktemp_file(&sc::cat(&[
        &sc::tmpdir(),
        format!("/{}.XXXXXX", secret).as_bytes(),
    ])) {
        Ok(t) => t,
        Err(e) => {
            sc::err(format!("mktemp: {}\n", sc::strerror(&e)).as_bytes());
            return Err(1);
        }
    };
    *tmp_slot = Some(tmp.clone());
    write_new(67, &tmp, LICENSE_HEADER.as_bytes())?;
    if seal_value(87, &k, ns, secret, key, &value, &tmp) != 0 {
        return die(1, b"ERROR: sealing failed -- nothing was changed.");
    }
    say(format!("\u{2713} sealed (Secret {}/{}, key {})", ns, secret, key).as_bytes());

    for store in ["actions", "dependabot"] {
        let mut set = cmd(
            "gh",
            &[b"secret", b"set", gh_secret.as_bytes(), b"--repo", &repo],
        );
        if store == "dependabot" {
            set.arg("--app").arg("dependabot");
        }
        if feed(97, set, &value, Some(Stdio::null())) != 0 {
            if store == "dependabot" {
                warn(format!("ERROR: could not store {} (dependabot). The Actions store already has the NEW secret, so the two GitHub stores now differ -- no sealed file written; re-run this tool to bring everything back in line.", gh_secret).as_bytes());
            } else {
                warn(
                    format!(
                        "ERROR: could not store {} (actions) -- nothing changed; re-run.",
                        gh_secret
                    )
                    .as_bytes(),
                );
            }
            return Err(1);
        }
        say(format!("\u{2713} stored {} ({} secrets)", gh_secret, store).as_bytes());
    }
    drop(value);

    mv(110, &tmp, &out)?;
    *tmp_slot = None;
    say(&sc::cat(&["\u{2713} wrote ".as_bytes(), &out]));
    say(b"next (in order, or GitHub and the service disagree and deliveries are lost):");
    for line in next_steps(r) {
        say(line.as_bytes());
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The relay's names must match what its chart reads (values.yaml
    // statusHooks.secretName / secretKey) and what repo-config passes to Pulumi
    // (RELAY_GITHUB_WEBHOOK_SECRET); a mismatch leaves the hook unsigned.
    #[test]
    fn relay_names_match_the_chart_and_repo_config() {
        assert_eq!(RELAY.ns, "relay");
        assert_eq!(RELAY.secret, "relay-github-webhook");
        assert_eq!(RELAY.key, "webhook-secret");
        assert_eq!(RELAY.gh_secret, "RELAY_GITHUB_WEBHOOK_SECRET");
        assert_eq!(
            sealed_path(&RELAY),
            "gitops/argocd/platform/sealed-secrets-manifests/relay-github-webhook.sealedsecret.yaml"
        );
    }

    // The OTEL rotation must keep its existing names: the collector, the
    // sealed file in git and the GitHub secret already use them.
    #[test]
    fn otel_names_are_unchanged() {
        assert_eq!(OTEL.ns, "cicd-telemetry");
        assert_eq!(OTEL.secret, "github-otel-webhook");
        assert_eq!(OTEL.key, "GITHUB_WEBHOOK_SECRET");
        assert_eq!(OTEL.gh_secret, "OTEL_GITHUB_WEBHOOK_SECRET");
    }

    // GitHub refuses secret names starting with GITHUB_, and the two webhooks
    // must never share a secret.
    #[test]
    fn github_secret_names_are_allowed_and_distinct() {
        for r in [&OTEL, &RELAY] {
            assert!(!r.gh_secret.starts_with("GITHUB_"), "{}", r.gh_secret);
        }
        assert_ne!(OTEL.gh_secret, RELAY.gh_secret);
        assert_ne!(sealed_path(&OTEL), sealed_path(&RELAY));
    }

    #[test]
    fn next_steps_are_numbered_and_name_the_sealed_file() {
        let steps = next_steps(&RELAY);
        assert_eq!(steps.len(), RELAY.next.len());
        assert!(steps[0].starts_with("  1. merge "));
        assert!(steps[0].contains(&sealed_path(&RELAY)));
        assert!(steps.iter().all(|s| !s.contains("{out}")));
        let otel = next_steps(&OTEL);
        assert!(otel[1].contains("rollout restart deploy/github-actions-collector"));
    }
}
