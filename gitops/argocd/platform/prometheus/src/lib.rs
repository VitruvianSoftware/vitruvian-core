// Copyright (c) 2026 VitruvianSoftware
// SPDX-License-Identifier: MIT

//! Prometheus Thanos sidecar must have sufficient memory headroom to avoid OOM kills,
//! and alerting/recording/scrape rules must preserve cluster invariants.

pub use gitops_values_yaml as yaml;

use serde_json::Value;

pub const PKG_DIR: &str = "gitops/argocd/platform/prometheus";

/// 12,000,000 is the Querier's `--store.limits.request-samples`, set in
/// `../thanos/applicationset.yaml` and pinned as `QUERY_SAMPLES_CAP` in
/// `../thanos/thanos_values_test`. Change all three together.
pub const QUERIER_SAMPLES_CAP: i64 = 12_000_000;

/// Load the parsed Helm values from `applicationset.yaml` (stripping Go raw string template delimiters).
pub fn load_values() -> Value {
    let path = yaml::resolve_data_path(PKG_DIR, "applicationset.yaml");
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    load_values_from_str(&raw).expect("failed to parse Prometheus ApplicationSet Helm values")
}

/// Parse `ApplicationSet` and its `spec.template.spec.source.helm.values`.
pub fn load_values_from_str(appset_yaml: &str) -> Result<Value, String> {
    let docs = yaml::parse_all(appset_yaml)?;
    let appsets: Vec<&Value> = docs
        .iter()
        .filter(|d| d.get("kind").and_then(Value::as_str) == Some("ApplicationSet"))
        .collect();
    if appsets.len() != 1 {
        return Err(format!(
            "expected exactly 1 ApplicationSet document, found {}",
            appsets.len()
        ));
    }
    let raw_values = appsets[0]
        .pointer("/spec/template/spec/source/helm/values")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing spec.template.spec.source.helm.values string".to_string())?;
    let cleaned = raw_values.replace("{{`", "").replace("`}}", "");
    yaml::parse_doc(&cleaned)
}

pub fn resource_job(v: &Value) -> Value {
    let raw = v
        .get("extraScrapeConfigs")
        .and_then(Value::as_str)
        .expect("missing extraScrapeConfigs string");
    let jobs = yaml::parse_doc(raw).expect("failed to parse extraScrapeConfigs YAML");
    let arr = jobs
        .as_array()
        .expect("expected extraScrapeConfigs to be a YAML list");
    let matches: Vec<&Value> = arr
        .iter()
        .filter(|j| j.get("job_name").and_then(Value::as_str) == Some("kubernetes-nodes-resource"))
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "expected exactly 1 kubernetes-nodes-resource job"
    );
    matches[0].clone()
}

/// The `extraScrapeConfigs` job named `name`.
pub fn scrape_job(v: &Value, name: &str) -> Value {
    let raw = v
        .get("extraScrapeConfigs")
        .and_then(Value::as_str)
        .expect("missing extraScrapeConfigs string");
    let jobs = yaml::parse_doc(raw).expect("failed to parse extraScrapeConfigs YAML");
    let matches: Vec<&Value> = jobs
        .as_array()
        .expect("expected extraScrapeConfigs to be a YAML list")
        .iter()
        .filter(|j| j.get("job_name").and_then(Value::as_str) == Some(name))
        .collect();
    assert_eq!(matches.len(), 1, "expected exactly 1 {name} job");
    matches[0].clone()
}

/// Every `static_configs` target of a scrape job, with that group's labels.
pub fn static_targets(job: &Value) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for sc in job
        .get("static_configs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let labels = sc.get("labels").cloned().unwrap_or(Value::Null);
        for t in sc
            .get("targets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            out.push((t.to_string(), labels.clone()));
        }
    }
    out
}

/// The host of a probe URL: `https://k8s-api.lab.ipv1337.dev:6443/livez`
/// gives `k8s-api.lab.ipv1337.dev`.
pub fn url_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    authority.split(':').next().unwrap_or(authority)
}

/// True if this YAML text defines an HTTPRoute, directly (`kind: HTTPRoute`)
/// or through a chart's values (`httpRoute:` / `httproute:`), not merely
/// mentions one in a comment.
pub fn defines_http_route(text: &str) -> bool {
    text.lines().any(|l| {
        let t = l.trim_start();
        !t.starts_with('#')
            && (t.trim_end() == "kind: HTTPRoute"
                || t.starts_with("httpRoute:")
                || t.starts_with("httproute:"))
    })
}

/// Every hostname in every `hostnames:` list in this YAML text, at any depth
/// (so a route inside a Helm values string counts too). A Go-template
/// hostname (`{{ ... }}`) is skipped: it is not a name anyone can probe.
pub fn route_hostnames(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_start();
        i += 1;
        if t.starts_with('#') || t.trim_end() != "hostnames:" {
            continue;
        }
        let key_indent = line.len() - t.len();
        while i < lines.len() {
            let l = lines[i];
            let lt = l.trim_start();
            if lt.is_empty() || lt.starts_with('#') {
                i += 1;
                continue;
            }
            let indent = l.len() - lt.len();
            let Some(item) = lt.strip_prefix("- ") else {
                break;
            };
            if indent < key_indent {
                break;
            }
            let host = item
                .split(" #")
                .next()
                .unwrap_or(item)
                .trim()
                .trim_matches(|c| c == '"' || c == '\'');
            if !host.contains("{{") && !host.is_empty() {
                out.push(host.to_string());
            }
            i += 1;
        }
    }
    out
}

/// The hosts a probe job's targets point at.
pub fn probed_hosts(v: &Value, job: &str) -> std::collections::HashSet<String> {
    static_targets(&scrape_job(v, job))
        .into_iter()
        .map(|(t, _)| url_host(&t).to_string())
        .collect()
}

/// (host, file) for every hostname of every HTTPRoute-defining YAML file
/// under `dir`. Parked components (`*.disabled`) are not deployed, so they
/// are not read.
pub fn route_hosts_under(dir: &std::path::Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for f in files_under(dir) {
        let is_yaml = f
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e == "yaml" || e == "yml");
        if !is_yaml {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        if !defines_http_route(&text) {
            continue;
        }
        for h in route_hostnames(&text) {
            out.push((h, f.display().to_string()));
        }
    }
    out
}

/// Route hostnames no probe job covers, as "host (file): why" lines. A
/// *.lab.ipv1337.dev name is tailnet-only, so it must be a blackbox-tailnet
/// target; any other name must be a blackbox-http target.
pub fn uncovered(
    routes: &[(String, String)],
    public: &std::collections::HashSet<String>,
    tailnet: &std::collections::HashSet<String>,
) -> Vec<String> {
    routes
        .iter()
        .filter_map(|(h, f)| {
            if h.ends_with(".lab.ipv1337.dev") {
                (!tailnet.contains(h)).then(|| format!("{h} ({f}): not a blackbox-tailnet target"))
            } else {
                (!public.contains(h)).then(|| format!("{h} ({f}): not a blackbox-http target"))
            }
        })
        .collect()
}

/// The source tree's root, found through this package's applicationset.yaml:
/// under Bazel that is a runfiles symlink to the real file. None when the
/// file is a copy (remote execution), so there is no tree to walk.
pub fn source_root() -> Option<std::path::PathBuf> {
    let p = yaml::resolve_data_path(PKG_DIR, "applicationset.yaml");
    let real = std::fs::canonicalize(p).ok()?;
    let pkg = real.parent()?;
    pkg.ends_with(PKG_DIR)
        .then(|| pkg.ancestors().nth(PKG_DIR.split('/').count()))
        .flatten()
        .map(std::path::Path::to_path_buf)
}

/// Every file under `dir` (recursively), sorted. Follows symlinks, as Bazel
/// runfiles are symlinks to the source files.
pub fn files_under(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.is_file() {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Evaluate a Prometheus anchored regex (`fullmatch`) supporting `.`, `.*`, `.+`, and literals.
pub fn prometheus_regex_fullmatch(pattern: &str, text: &str) -> bool {
    let p_chars: Vec<char> = pattern
        .strip_prefix('^')
        .unwrap_or(pattern)
        .strip_suffix('$')
        .unwrap_or(pattern)
        .chars()
        .collect();
    let t_chars: Vec<char> = text.chars().collect();
    match_here(&p_chars, 0, &t_chars, 0)
}

fn match_here(p: &[char], pi: usize, t: &[char], ti: usize) -> bool {
    if pi == p.len() {
        return ti == t.len();
    }
    if pi + 1 < p.len() && (p[pi + 1] == '*' || p[pi + 1] == '+') {
        let quant = p[pi + 1];
        let mut cur_t = if quant == '+' {
            if ti < t.len() && char_matches(p[pi], t[ti]) {
                ti + 1
            } else {
                return false;
            }
        } else {
            ti
        };
        let mut positions = vec![cur_t];
        while cur_t < t.len() && char_matches(p[pi], t[cur_t]) {
            cur_t += 1;
            positions.push(cur_t);
        }
        for &pos in positions.iter().rev() {
            if match_here(p, pi + 2, t, pos) {
                return true;
            }
        }
        return false;
    }
    if ti < t.len() && char_matches(p[pi], t[ti]) {
        return match_here(p, pi + 1, t, ti + 1);
    }
    false
}

fn char_matches(pat: char, ch: char) -> bool {
    pat == '.' || pat == ch
}

/// The alerting rule named `alert`, from any group of `alerting_rules.yml`.
pub fn alert_rule(v: &Value, alert: &str) -> Option<Value> {
    v.pointer("/serverFiles/alerting_rules.yml/groups")?
        .as_array()?
        .iter()
        .filter_map(|g| g.get("rules").and_then(Value::as_array))
        .flatten()
        .find(|r| r.get("alert").and_then(Value::as_str) == Some(alert))
        .cloned()
}

/// The `"hosts"` block of a Headscale HuJSON policy, as name → address with
/// any `/32` suffix removed. A line-level read: it takes `"name": "addr"`
/// pairs up to the block's closing brace and ignores `//` comments.
pub fn policy_hosts(hujson: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    let mut lines = hujson
        .lines()
        .skip_while(|l| !l.trim_start().starts_with("\"hosts\""));
    if lines.next().is_none() {
        return out;
    }
    for line in lines {
        let line = line.split("//").next().unwrap_or("").trim();
        if line.starts_with('}') {
            break;
        }
        let quoted: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
        if let [name, addr] = quoted[..] {
            let addr = addr.strip_suffix("/32").unwrap_or(addr);
            out.insert(name.to_string(), addr.to_string());
        }
    }
    out
}

/// The tailnet IPs HeadscalePinnedNodeOffline watches, read two ways from
/// its expr: the `ip=~"a|b|c"` alternatives of the offline check, and the
/// `ip="x"` of each absent() check. Both must name every pinned node.
pub fn pinned_node_alert_ips(expr: &str) -> (Vec<String>, Vec<String>) {
    let mut regex_ips = Vec::new();
    let mut absent_ips = Vec::new();
    for (i, _) in expr.match_indices("ip=~\"") {
        let rest = &expr[i + 5..];
        let end = rest.find('"').unwrap_or(rest.len());
        regex_ips.extend(rest[..end].split('|').map(str::to_string));
    }
    for (i, _) in expr.match_indices("absent(headscale_node_online{ip=\"") {
        let rest = &expr[i + "absent(headscale_node_online{ip=\"".len()..];
        let end = rest.find('"').unwrap_or(rest.len());
        absent_ips.push(rest[..end].to_string());
    }
    regex_ips.sort();
    absent_ips.sort();
    (regex_ips, absent_ips)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn test_thanos_sidecar_memory_limit() {
        let v = load_values();
        let lim = v
            .pointer("/server/sidecarContainers/thanos-sidecar/resources/limits/memory")
            .and_then(Value::as_str);
        assert_eq!(lim, Some("2Gi"));
    }

    #[test]
    fn test_thanos_sidecar_has_series_cap() {
        let v = load_values();
        let args = v
            .pointer("/server/sidecarContainers/thanos-sidecar/args")
            .and_then(Value::as_array)
            .expect("missing sidecar args");
        assert!(args
            .iter()
            .any(|a| a.as_str() == Some("--store.limits.request-series=150000")));
    }

    #[test]
    fn test_thanos_sidecar_samples_cap_is_above_the_querier_cap() {
        let v = load_values();
        let args = v
            .pointer("/server/sidecarContainers/thanos-sidecar/args")
            .and_then(Value::as_array)
            .expect("missing sidecar args");
        let prefix = "--store.limits.request-samples=";
        let values: Vec<&str> = args
            .iter()
            .filter_map(Value::as_str)
            .filter_map(|a| a.strip_prefix(prefix))
            .collect();
        assert_eq!(values.len(), 1, "unexpected values: {values:?}");
        let cap: i64 = values[0].parse().expect("invalid samples cap integer");
        assert!(cap > QUERIER_SAMPLES_CAP);
    }

    #[test]
    fn test_thanos_sidecar_has_memory_guard() {
        let v = load_values();
        let args = v
            .pointer("/server/sidecarContainers/thanos-sidecar/args")
            .and_then(Value::as_array)
            .expect("missing sidecar args");
        assert!(args
            .iter()
            .any(|a| a.as_str() == Some("--enable-auto-gomemlimit")));
    }

    fn oom_alert_rule(v: &Value) -> Value {
        let groups = v
            .pointer("/serverFiles/alerting_rules.yml/groups")
            .and_then(Value::as_array)
            .expect("missing alerting_rules.yml groups");
        let rules: Vec<&Value> = groups
            .iter()
            .filter_map(|g| g.get("rules").and_then(Value::as_array))
            .flatten()
            .filter(|r| {
                r.get("alert").and_then(Value::as_str) == Some("KubeContainerOOMKilledRepeatedly")
            })
            .collect();
        assert_eq!(
            rules.len(),
            1,
            "expected exactly 1 KubeContainerOOMKilledRepeatedly rule"
        );
        rules[0].clone()
    }

    #[test]
    fn test_repeated_oom_kill_alert_exists() {
        let v = load_values();
        let rule = oom_alert_rule(&v);
        let expr = rule.get("expr").and_then(Value::as_str).unwrap_or("");
        assert!(expr.contains(r#"reason="OOMKilled""#));
        assert_eq!(
            rule.pointer("/labels/severity").and_then(Value::as_str),
            Some("warning")
        );
    }

    #[test]
    fn test_repeated_oom_kill_alert_clears_once_container_is_stable() {
        let v = load_values();
        let rule = oom_alert_rule(&v);
        let raw_expr = rule.get("expr").and_then(Value::as_str).unwrap_or("");
        let expr = raw_expr.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(expr.contains("kube_pod_container_state_started"));
        assert!(expr.contains("time() - kube_pod_container_state_started < 30 * 60"));
        assert!(expr.contains("kube_pod_container_status_restarts_total[6h]"));
    }

    #[test]
    fn test_resource_job_scrapes_only_docker_nodes() {
        let v = load_values();
        let job = resource_job(&v);
        assert_eq!(
            job.get("kubernetes_sd_configs"),
            Some(&json!([{"role": "node"}]))
        );
        let first = job
            .pointer("/relabel_configs/0")
            .expect("missing first relabel_config");
        assert_eq!(first.get("action").and_then(Value::as_str), Some("keep"));
        assert_eq!(
            first.get("source_labels"),
            Some(&json!([
                "__meta_kubernetes_node_annotation_k3s_io_node_args"
            ]))
        );
        let regex = first
            .get("regex")
            .and_then(Value::as_str)
            .expect("missing regex");
        let docker = r#"["agent","--node-name","james-mbp","--docker"]"#;
        let containerd = r#"["server","--tls-san","k8s-api.lab.ipv1337.dev"]"#;
        assert!(prometheus_regex_fullmatch(regex, docker));
        assert!(!prometheus_regex_fullmatch(regex, containerd));
        assert!(!prometheus_regex_fullmatch(regex, ""));
    }

    #[test]
    fn test_resource_job_goes_through_the_api_server_proxy() {
        let v = load_values();
        let job = resource_job(&v);
        assert_eq!(job.get("scheme").and_then(Value::as_str), Some("https"));
        let mut by_target: HashMap<&str, &Value> = HashMap::new();
        for r in job
            .get("relabel_configs")
            .and_then(Value::as_array)
            .expect("missing relabel_configs")
        {
            if let Some(tl) = r.get("target_label").and_then(Value::as_str) {
                by_target.insert(tl, r);
            }
        }
        assert_eq!(
            by_target["__address__"]
                .get("replacement")
                .and_then(Value::as_str),
            Some("kubernetes.default.svc:443")
        );
        assert_eq!(
            by_target["__metrics_path__"]
                .get("replacement")
                .and_then(Value::as_str),
            Some("/api/v1/nodes/$1/proxy/metrics/resource")
        );
    }

    #[test]
    fn test_resource_job_keeps_only_container_cpu_and_memory() {
        let v = load_values();
        let job = resource_job(&v);
        let rules = job
            .get("metric_relabel_configs")
            .and_then(Value::as_array)
            .expect("missing metric_relabel_configs");
        assert_eq!(rules.len(), 1);
        let rule = &rules[0];
        assert_eq!(rule.get("action").and_then(Value::as_str), Some("keep"));
        assert_eq!(rule.get("source_labels"), Some(&json!(["__name__"])));
        let actual: HashSet<&str> = rule
            .get("regex")
            .and_then(Value::as_str)
            .expect("missing regex")
            .split('|')
            .collect();
        let expected: HashSet<&str> = [
            "container_cpu_usage_seconds_total",
            "container_memory_working_set_bytes",
        ]
        .into_iter()
        .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn test_extra_scrape_configs_survive_helm_tpl() {
        let v = load_values();
        let raw = v
            .get("extraScrapeConfigs")
            .and_then(Value::as_str)
            .expect("missing extraScrapeConfigs");
        assert!(!raw.contains("{{"));
    }

    #[test]
    fn test_app_cpu_graphs_do_not_filter_on_image() {
        let v = load_values();
        let groups = v
            .pointer("/serverFiles/recording_rules.yml/groups")
            .and_then(Value::as_array)
            .expect("missing recording_rules.yml groups");
        let bg_groups: Vec<&Value> = groups
            .iter()
            .filter(|g| g.get("name").and_then(Value::as_str) == Some("backstage-graphs"))
            .collect();
        assert_eq!(bg_groups.len(), 1);
        let rules: Vec<&Value> = bg_groups[0]
            .get("rules")
            .and_then(Value::as_array)
            .expect("missing rules")
            .iter()
            .filter(|r| {
                r.get("record").and_then(Value::as_str).is_some_and(|rec| {
                    rec.ends_with(":cpu_cores") || rec.ends_with(":memory_bytes")
                })
            })
            .collect();
        let apps: HashSet<&str> = rules
            .iter()
            .filter_map(|r| r.get("record").and_then(Value::as_str))
            .map(|rec| rec.split(':').next().unwrap_or(rec))
            .collect();
        let expected_apps: HashSet<&str> = [
            "backstage",
            "buzz",
            "vitruvian_slack_mcp",
            "storybook",
            "whoami",
        ]
        .into_iter()
        .collect();
        assert_eq!(apps, expected_apps);
        assert_eq!(rules.len(), 10);
        for r in rules {
            let rec = r.get("record").and_then(Value::as_str).unwrap_or("");
            let expr = r.get("expr").and_then(Value::as_str).unwrap_or("");
            assert!(!expr.contains("image"), "rule {rec} filters on image");
            assert!(
                !expr.contains("node_namespace_pod_container"),
                "rule {rec} references node_namespace_pod_container"
            );
        }
    }

    // ── HeadscalePinnedNodeOffline vs the policy's pinned hosts ──
    // (the cross-check against the real policy.hujson is
    // pinned_node_ips_test, which reads the source tree; see the BUILD)

    #[test]
    fn test_policy_hosts_reads_the_hosts_block_only() {
        let policy = r#"{
  "groups": { "group:x": ["a@"] },
  "hosts": {
    // a comment with "quoted": "words"
    "fedora": "100.64.0.7/32",
    "nuc9i5": "100.64.0.129/32" // trailing
  },
  "tagOwners": { "tag:y": ["b@"] }
}"#;
        let hosts = policy_hosts(policy);
        assert_eq!(
            hosts.into_iter().collect::<Vec<_>>(),
            vec![
                ("fedora".to_string(), "100.64.0.7".to_string()),
                ("nuc9i5".to_string(), "100.64.0.129".to_string()),
            ]
        );
        assert!(policy_hosts("{}").is_empty());
    }

    #[test]
    fn test_pinned_node_alert_ips_reads_both_checks() {
        let expr = r#"max by (ip) (headscale_node_online{ip=~"10.0.0.1|10.0.0.2"}) == 0
  or (absent(headscale_node_online{ip="10.0.0.2"}) and on() (max(headscale_key_exporter_up) == 1))
  or (absent(headscale_node_online{ip="10.0.0.1"}) and on() (max(headscale_key_exporter_up) == 1))"#;
        let (regex_ips, absent_ips) = pinned_node_alert_ips(expr);
        assert_eq!(regex_ips, vec!["10.0.0.1", "10.0.0.2"]);
        assert_eq!(absent_ips, vec!["10.0.0.1", "10.0.0.2"]);
    }

    #[test]
    fn test_pinned_node_alert_matches_by_ip_not_name() {
        // A re-registered node comes back under a suffixed name while its
        // stale entry keeps the bare one, so matching by name pages for a
        // healthy node. The tailnet IP is what stays pinned.
        let rule = alert_rule(&load_values(), "HeadscalePinnedNodeOffline")
            .expect("missing HeadscalePinnedNodeOffline rule");
        let expr = rule.get("expr").and_then(Value::as_str).unwrap_or("");
        assert!(
            !expr.contains("name="),
            "expr still matches by name:\n{expr}"
        );
        assert!(
            !expr.contains("by (name)"),
            "expr still groups by name:\n{expr}"
        );
        let (regex_ips, absent_ips) = pinned_node_alert_ips(expr);
        assert_eq!(
            regex_ips.len(),
            3,
            "expected 3 pinned IPs in ip=~: {regex_ips:?}"
        );
        assert_eq!(regex_ips, absent_ips, "offline and absent checks disagree");
        for field in ["summary", "description"] {
            let text = rule
                .pointer(&format!("/annotations/{field}"))
                .and_then(Value::as_str)
                .unwrap_or("");
            assert!(
                text.contains("$labels.ip"),
                "{field} should name $labels.ip"
            );
            assert!(
                !text.contains("$labels.name"),
                "{field} uses $labels.name, which the expr drops"
            );
        }
    }

    // ── Endpoint coverage helpers (the walk is http_route_coverage_test) ──

    #[test]
    fn test_uncovered_reports_a_missing_host_in_the_right_job() {
        let routes = vec![
            ("a.ipv1337.dev".to_string(), "x.yaml".to_string()),
            ("b.lab.ipv1337.dev".to_string(), "y.yaml".to_string()),
            ("c.lab.ipv1337.dev".to_string(), "y.yaml".to_string()),
        ];
        // b is probed, but publicly: a tailnet-only name needs the tailnet job.
        let public: HashSet<String> = ["a.ipv1337.dev", "b.lab.ipv1337.dev"]
            .map(String::from)
            .into();
        let tailnet: HashSet<String> = ["c.lab.ipv1337.dev"].map(String::from).into();
        assert_eq!(
            uncovered(&routes, &public, &tailnet),
            vec!["b.lab.ipv1337.dev (y.yaml): not a blackbox-tailnet target".to_string()]
        );
        assert!(uncovered(&routes, &public, &public.union(&tailnet).cloned().collect()).is_empty());
    }

    #[test]
    fn test_route_hostnames_reads_plain_and_nested_routes() {
        let text = r#"
kind: HTTPRoute
spec:
  # hostnames: commented.example
  hostnames:
    - one.ipv1337.dev
    - "two.ipv1337.dev"  # a comment
  rules: []
---
values: |
  httpRoute:
    hostnames:
    - three.vitruviansoftware.dev
    - '{{ .Values.hostname }}'
    parentRefs: []
"#;
        assert!(defines_http_route(text));
        assert_eq!(
            route_hostnames(text),
            vec![
                "one.ipv1337.dev",
                "two.ipv1337.dev",
                "three.vitruviansoftware.dev"
            ]
        );
        assert!(!defines_http_route("# kind: HTTPRoute\nkind: Service\n"));
    }

    #[test]
    fn test_url_host() {
        assert_eq!(
            url_host("https://k8s-api.lab.ipv1337.dev:6443/livez"),
            "k8s-api.lab.ipv1337.dev"
        );
        assert_eq!(url_host("https://a.example/"), "a.example");
        assert_eq!(url_host("https://a.example"), "a.example");
        assert_eq!(url_host("https://a.example?x=1"), "a.example");
    }

    // ── Probe targets: module, namespace and PagerDuty service ────────────

    fn blackbox_modules(module_yaml: &Value) -> HashMap<String, Value> {
        module_yaml
            .get("modules")
            .and_then(Value::as_object)
            .expect("missing modules")
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    fn public_blackbox_modules() -> HashMap<String, Value> {
        let path = yaml::resolve_data_path(
            "gitops/argocd/platform/blackbox-exporter",
            "applicationset.yaml",
        );
        let docs = yaml::parse_all(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let values = docs[0]
            .pointer("/spec/template/spec/source/helm/values")
            .and_then(Value::as_str)
            .expect("missing blackbox helm values");
        let v = yaml::parse_doc(values).unwrap();
        blackbox_modules(v.get("config").expect("missing config"))
    }

    fn tailnet_blackbox_modules() -> HashMap<String, Value> {
        let path = yaml::resolve_data_path(
            "gitops/argocd/platform/blackbox-exporter/tailnet",
            "configmap.yaml",
        );
        let docs = yaml::parse_all(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let cfg = docs[0]
            .pointer("/data/blackbox.yml")
            .and_then(Value::as_str)
            .expect("missing data.blackbox.yml");
        blackbox_modules(&yaml::parse_doc(cfg).unwrap())
    }

    fn assert_targets_labelled(job: &str, modules: &HashMap<String, Value>) {
        let v = load_values();
        let targets = static_targets(&scrape_job(&v, job));
        assert!(!targets.is_empty(), "{job} has no targets");
        for (t, labels) in targets {
            let module = labels.get("__param_module").and_then(Value::as_str);
            assert!(
                module.is_some_and(|m| modules.contains_key(m)),
                "{job} target {t}: __param_module {module:?} is not a module its exporter defines ({:?})",
                modules.keys().collect::<Vec<_>>()
            );
            for key in ["namespace", "pagerduty_service"] {
                assert!(
                    labels
                        .get(key)
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.is_empty()),
                    "{job} target {t} has no {key} label"
                );
            }
        }
    }

    #[test]
    fn test_public_probe_targets_are_labelled() {
        assert_targets_labelled("blackbox-http", &public_blackbox_modules());
    }

    #[test]
    fn test_tailnet_probe_targets_are_labelled() {
        assert_targets_labelled("blackbox-tailnet", &tailnet_blackbox_modules());
    }

    #[test]
    fn test_tailnet_probes_go_through_the_tailscale_proxy() {
        // A module without the proxy would probe from the cluster network,
        // which is exactly the view the public prober already has.
        for (name, m) in tailnet_blackbox_modules() {
            assert_eq!(
                m.pointer("/http/proxy_url").and_then(Value::as_str),
                Some("http://127.0.0.1:1056"),
                "tailnet module {name} does not use the sidecar's HTTP proxy"
            );
        }
        let v = load_values();
        let job = scrape_job(&v, "blackbox-tailnet");
        let addr = job
            .get("relabel_configs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|r| r.get("target_label").and_then(Value::as_str) == Some("__address__"))
            .and_then(|r| r.get("replacement"))
            .and_then(Value::as_str);
        assert_eq!(
            addr,
            Some("blackbox-exporter-tailnet.headscale.svc.cluster.local:9115")
        );
        assert!(probed_hosts(&v, "blackbox-tailnet").contains("k8s-api.lab.ipv1337.dev"));
    }
}
