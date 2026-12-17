// Copyright (c) 2026 VitruvianSoftware
// SPDX-License-Identifier: MIT

//! HeadscalePinnedNodeOffline watches the control planes by tailnet IP. Those
//! IPs must be the ones the tailnet policy pins for fedora, nuc9i5 and nuc9i9,
//! or a renumbered node silently stops being watched (and its old IP pages
//! forever as absent). Reads the policy from the real source tree; see the
//! BUILD for why.

use prometheus_values::{
    alert_rule, load_values, pinned_node_alert_ips, policy_hosts, source_root,
};
use serde_json::Value;

const POLICY: &str = "gitops/argocd/platform/headscale/policy.hujson";

#[test]
fn pinned_node_alert_ips_match_the_policy_hosts() {
    let root = source_root().expect(
        "cannot find the source tree from this package's applicationset.yaml \
         (is it a copy, under remote execution?); this test must run locally",
    );
    let path = root.join(POLICY);
    let policy = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    let hosts = policy_hosts(&policy);

    let mut want: Vec<String> = ["fedora", "nuc9i5", "nuc9i9"]
        .iter()
        .map(|n| {
            hosts
                .get(*n)
                .unwrap_or_else(|| panic!("{POLICY} has no \"hosts\" entry for {n}: {hosts:?}"))
                .clone()
        })
        .collect();
    want.sort();

    let rule = alert_rule(&load_values(), "HeadscalePinnedNodeOffline")
        .expect("missing HeadscalePinnedNodeOffline rule");
    let expr = rule.get("expr").and_then(Value::as_str).unwrap_or("");
    let (regex_ips, absent_ips) = pinned_node_alert_ips(expr);
    assert_eq!(
        regex_ips, want,
        "HeadscalePinnedNodeOffline's ip=~ list in \
         gitops/argocd/platform/prometheus/applicationset.yaml must match the \
         fedora/nuc9i5/nuc9i9 hosts in {POLICY}"
    );
    assert_eq!(
        absent_ips, want,
        "HeadscalePinnedNodeOffline's absent(ip=...) checks must cover the \
         same fedora/nuc9i5/nuc9i9 hosts in {POLICY}"
    );
}
