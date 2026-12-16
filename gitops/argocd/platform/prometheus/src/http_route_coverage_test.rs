// Copyright (c) 2026 VitruvianSoftware
// SPDX-License-Identifier: MIT

//! Every hostname of every HTTPRoute under gitops/ is probed: *.lab names by
//! the blackbox-tailnet job, the rest by blackbox-http. A route nobody probes
//! can go down without paging anyone. Walks the real source tree; see the
//! BUILD for why.

use prometheus_values::{load_values, probed_hosts, route_hosts_under, source_root, uncovered};
use std::collections::HashSet;

#[test]
fn every_http_route_hostname_is_probed() {
    let root = source_root().expect(
        "cannot find the source tree from this package's applicationset.yaml \
         (is it a copy, under remote execution?); this test must run locally",
    );
    let routes = route_hosts_under(&root.join("gitops"));

    // A walk that found nothing would pass vacuously.
    let hosts: HashSet<&str> = routes.iter().map(|(h, _)| h.as_str()).collect();
    for expected in [
        "grafana.lab.ipv1337.dev",
        "sentry-ingest.ipv1337.dev",
        "backstage.vitruviansoftware.dev",
        "auth.ipv1337.dev",
        "headscale.ipv1337.dev",
    ] {
        assert!(
            hosts.contains(expected),
            "route scan under {} did not find {expected}; found {hosts:?}",
            root.display()
        );
    }

    let v = load_values();
    let missing = uncovered(
        &routes,
        &probed_hosts(&v, "blackbox-http"),
        &probed_hosts(&v, "blackbox-tailnet"),
    );
    assert!(
        missing.is_empty(),
        "HTTPRoute hostnames nobody probes; add each to the blackbox-http \
         (public) or blackbox-tailnet (*.lab) job in \
         gitops/argocd/platform/prometheus/applicationset.yaml:\n{}",
        missing.join("\n")
    );
}
