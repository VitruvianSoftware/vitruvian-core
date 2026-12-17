// Copyright (c) 2026 VitruvianSoftware
// SPDX-License-Identifier: MIT

//! Invariants of the CI collector that must never silently regress.
//!
//! Spec: `docs/superpowers/specs/2026-09-28-cicd-telemetry-design.md`

pub use gitops_values_yaml as yaml;

use serde_json::Value;

pub const PKG_DIR: &str = "gitops/argocd/platform/cicd-telemetry";

/// Real Dependabot run names (GitHub 'dynamic' runs, 2026-09-29): one per run.
pub const DEPENDABOT_RUN_NAMES: &[&str] = &[
    "Configured Graph Update: go_modules in /apps/cli/vitruvian-devx #1587192811",
    "Configured Graph Update: go_modules in /apps/suites/vitruvian-tabs/infra/app, /apps/suites/vitruvian-tabs/infra/build, /apps/suites/vitruvian-tabs/infra/data, /apps/suites/vitruvian-tabs/infra/identity, /apps/suites/vitruvian-tabs/infra/web, /apps/web/oauth-user-inspector/infra/app, /apps/web/oauth-user-inspector/infra/identity #1587193184",
    "Configured Graph Update: go_modules in /apps/suites/vitruvian-tabs/infra/data, /apps/suites/vitruvian-tabs/infra/identity #1582857905",
    "github_actions in /., /.github/actions/*, /apps/cli/vitruvian-devx/.github/workflows, /apps/cli/vitruvian-homelab/.github/workflows, /apps/desktop/vitruvian-code/.github/workflows, /apps/mcp/vitruvian-slack-mcp/.github/workflows, /apps/web/gods-eye-view/.github/workflows, /packages/pulumi/examples/go-foundation/.github/workflows, /packages/pulumi/examples/go-foundation/build, /packages/pulumi/examples/ts-foundation/.github/workflows, /packages/pulumi/examples/ts-foundation/build, /packages/pulumi/library/.github/workflows - Update #1587170913",
    "go_modules in /apps/cli/vitruvian-devx - Update #1587170882",
    "go_modules in /apps/cli/vitruvian-homelab - Update #1587170990",
    "go_modules in /apps/suites/vitruvian-tabs/infra/**, /apps/web/oauth-user-inspector/infra/app, /apps/web/oauth-user-inspector/infra/identity, /infrastructure/pulumi/** - Update #1587170918",
    "npm_and_yarn in /. - Update #1587168571",
    "npm_and_yarn in /. for @octokit/plugin-paginate-rest, @octokit/request, @octokit/request-error, @opentelemetry/core, @opentelemetry/propagator-jaeger, adm-zip, adm-zip, body-parser, colord, d3-color, deepmerge-ts, elliptic, extract-zip, extract-zip, file-type, hono, hono, hono, js-yaml, js-yaml, locutus, locutus, locutus, locutus, lodash, lodash, minimatch, minimatch, minimatch, multer, multer, multer, multer, mysql2, mysql2, nanoid, prismjs, react-router, react-router, svgo, svgo, uuid - Update #1582538339",
    "npm_and_yarn in /. for @octokit/plugin-paginate-rest, @octokit/request, @octokit/request-error, @opentelemetry/core, @opentelemetry/propagator-jaeger, adm-zip, adm-zip, body-parser, colord, d3-color, deepmerge-ts, elliptic, extract-zip, extract-zip, file-type, hono, hono, hono, js-yaml, js-yaml, locutus, locutus, locutus, locutus, lodash, lodash, minimatch, minimatch, minimatch, multer, multer, multer, multer, mysql2, mysql2, nanoid, prismjs, react-router, react-router, svgo, svgo, uuid - Update #1582561233Graph Update: go_modules in /infrastructure/pulumi/accounts/personal #1582863532",
];

/// Every workflow name in `.github/workflows` at the time: must NOT be rewritten.
pub const WORKFLOW_NAMES: &[&str] = &[
    "Auto-merge release PRs",
    "Backstage image update PR",
    "Buzz image update PR",
    "CI",
    "Changelog Summary Test",
    "Conformance Check",
    "Copybara Config Smoke Test",
    "Copybara Export (devx)",
    "Copybara Export (homelab)",
    "Copybara Export (mcp-slack)",
    // legacy name: matches .github/workflows/copybara-export-nexus-agent.yaml workflow name
    "Copybara Export (nexus-agent)",
    "Copybara Export (oauth-user-inspector)",
    "Copybara Export (pulumi-library)",
    "Copybara Export (pulumi_go-example-foundation)",
    "Copybara Export (pulumi_ts-example-foundation)",
    "Copybara Export (reusable)",
    "Copybara Import PR",
    "Copybara Import PR auto-close mirror",
    "Dependabot Bazel reconcile",
    "Dependabot Lock Rebase Test",
    "Dependabot auto-merge",
    "Dependabot lock rebase",
    "Deploy Affected Test",
    "Foundation App Digest Guard Test",
    "Foundation App-Infra Deploy",
    "Foundation Environment Deploy",
    "Foundation Network Deploy",
    "Foundation Preview",
    "Foundation Projects Deploy",
    "Foundation Pulumi Summary Test",
    "Foundation Release & Deploy",
    "GCP Secret Or Fail Test",
    "Go Test With Retry Test",
    "LLVM Cache Key Test",
    "Notify CI Issues Test",
    "Periodic Full Sweep",
    "Presubmit",
    "Pulumi Preview",
    "Release Hold Test",
    "Relevant Paths Test",
    "Repo Config Apply",
    "Repo Config Preview",
    "Require Dev Soak Test",
    "Resolve Deploy Base Test",
    "Secret Scan Test",
    "Site Verification Test",
    "Supply Chain",
    "Vitruvian Tabs Deploy Preflight Test",
    "Tidy Check",
    "_deploy-cloud-run",
    "_oauth-identity-apply",
    "_vitruvian-tabs-identity-apply",
    "_zitadel-apps-apply",
    "actionlint",
    "apps-release",
    "backstage-image",
    "chart-render",
    "culprit-finder",
    "delivery",
    "delivery-drift",
    "gitops-validate",
    "gods-eye-view-image",
    "vitruvian-speaker-release",
    "iot-vitruvian-deck",
    "iot-vitruvian-deck-release",
    "vitruvian-slack-mcp image update PR",
    "vitruvian-slack-mcp-image",
    "migration-safety",
    "notify-ci-issues",
    "preview-teardown",
    "prune-pr-caches",
    "pulumi-library-release",
    "pulumi-stack-reset",
    "release-hold",
    "renovate",
    "storybook-image",
    "vitruvian-tabs Data Stack Deploy",
    "vitruvian-tabs-e2e",
    "vitruvian-tabs-release",
    "zitadel-apps-mcp-slack-apply",
    "zitadel-apps-relay-apply",
    "zitadel-mcp-viewer-apply",
];

/// Load the `OpenTelemetryCollector` document from `collector.yaml`.
pub fn load_collector() -> Value {
    let path = yaml::resolve_data_path(PKG_DIR, "collector.yaml");
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    let docs = yaml::parse_all(&raw).expect("failed to parse collector.yaml");
    let cols: Vec<&Value> = docs
        .iter()
        .filter(|d| d.get("kind").and_then(Value::as_str) == Some("OpenTelemetryCollector"))
        .collect();
    assert_eq!(cols.len(), 1, "expected 1 OpenTelemetryCollector document");
    cols[0].clone()
}

/// Extract all `trace_statements` strings from `processors["transform/ci-labels"]`.
pub fn trace_statements(cfg: &Value) -> Vec<String> {
    cfg.pointer("/processors/transform~1ci-labels/trace_statements")
        .and_then(Value::as_array)
        .map(|groups| {
            groups
                .iter()
                .filter_map(|g| g.get("statements").and_then(Value::as_array))
                .flatten()
                .filter_map(Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Parse an OTTL `replace_pattern(resource.attributes["cicd.pipeline.name"], "<pat>", "<repl>")` statement.
pub fn parse_replace_pattern_statement(st: &str) -> Option<(String, String)> {
    let prefix = r#"replace_pattern(resource.attributes["cicd.pipeline.name"], ""#;
    let rest = st.strip_prefix(prefix)?;
    let rest = rest.strip_suffix(r#"")"#)?;
    let (pat, repl) = rest.split_once(r#"", ""#)?;
    Some((pat.replace(r"\\", r"\"), repl.to_string()))
}

/// Apply the resource-context `replace_pattern` statements the way OTTL would.
pub fn collapse_pipeline_name(statements: &[String], name: &str) -> String {
    let mut current = name.to_string();
    for st in statements {
        if let Some((pat, repl)) = parse_replace_pattern_statement(st) {
            current = regex_replace_anchored(&pat, &repl, &current);
        }
    }
    current
}

/// Check if `st` contains any unprefixed OTTL path (`(?<![\w.])(attributes|name|kind)(?=[\[ ,)])`).
pub fn find_bare_ottl_paths(st: &str) -> Vec<&'static str> {
    let mut found = Vec::new();
    let bytes = st.as_bytes();
    for &kw in &["attributes", "name", "kind"] {
        let kw_bytes = kw.as_bytes();
        let mut start = 0;
        while let Some(rel) = st[start..].find(kw) {
            let idx = start + rel;
            let end = idx + kw_bytes.len();
            let prev_ok = if idx == 0 {
                true
            } else {
                let pb = bytes[idx - 1];
                !(pb.is_ascii_alphanumeric() || pb == b'_' || pb == b'.')
            };
            let next_ok = end < bytes.len() && matches!(bytes[end], b'[' | b' ' | b',' | b')');
            if prev_ok && next_ok {
                found.push(kw);
            }
            start = idx + 1;
        }
    }
    found
}

/// `runs-on` label sets: every one in `.github/workflows` on 2026-12-17 (the
/// first four), then the shapes `pool()` in `//tools/merge-queue-stats` tells
/// apart. The receiver lower-cases labels, so these are lower case.
pub const RUNS_ON: &[&[&str]] = &[
    &["ubuntu-26.04"],
    &["vitruvian-queue"],
    &["xcode-27"],
    &["macos-15"],
    &["self-hosted", "linux", "x64"],
    &["self-hosted", "macos", "arm64"],
    &["self-hosted", "ubuntu-26.04"],
    &["windows-2025"],
    &["self-hosted", "windows", "x64"],
    &["vitruvian-mac"],
    // A hosted image's name inside a label, but not at its start.
    &["homelab-ubuntu-arm"],
    // "self-hosted" inside a label that is not the label "self-hosted".
    &["not-self-hosted", "ubuntu-26.04"],
];

/// The OTTL path of a job's `runs-on` labels, and of the runner that took it.
const LABELS: &str = r#"resource.attributes["cicd.pipeline.worker.labels"]"#;
const RUNNER_NAME: &str = r#"resource.attributes["cicd.pipeline.worker.name"]"#;
const OS: &str = r#"span.cache["os"]"#;
const WHOSE: &str = r#"span.cache["whose"]"#;
const CI_RUNNER: &str = r#"span.attributes["ci.runner"]"#;

/// The literal strings a pattern of the `ci.runner` statements matches: it is
/// made of plain text, `|`, and at most one `(a|b)` group per branch, which is
/// all those statements use. Anything else is an error, not a guess.
pub fn pattern_alternatives(pattern: &str) -> Result<Vec<String>, String> {
    // An OTTL string literal: \" is a quote, \\ a backslash.
    let pattern = pattern.replace("\\\"", "\"").replace("\\\\", "\\");
    if let Some(c) = pattern.chars().find(|c| ".*+?[]{}^$\\".contains(*c)) {
        return Err(format!(
            "pattern {pattern:?} uses {c:?}, which this test does not read"
        ));
    }
    let mut branches = vec![String::new()];
    let mut depth = 0;
    for c in pattern.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if c == '|' && depth == 0 {
            branches.push(String::new());
        } else {
            branches.last_mut().expect("never empty").push(c);
        }
    }
    let mut out = Vec::new();
    for branch in branches {
        match (branch.find('('), branch.rfind(')')) {
            (None, None) => out.push(branch),
            (Some(open), Some(close)) if open < close && branch.matches('(').count() == 1 => {
                let (pre, post) = (&branch[..open], &branch[close + 1..]);
                for alt in branch[open + 1..close].split('|') {
                    out.push(format!("{pre}{alt}{post}"));
                }
            }
            _ => {
                return Err(format!(
                    "pattern {pattern:?}: more than one group in a branch"
                ))
            }
        }
    }
    Ok(out)
}

/// One condition of a `where` clause, for a job with these labels and runner.
fn condition_holds(
    cond: &str,
    labels_json: &str,
    runner_name: &str,
    os: Option<&str>,
) -> Result<bool, String> {
    let cond = cond.trim();
    let (negated, cond) = match cond.strip_prefix("not ") {
        Some(rest) => (true, rest),
        None => (false, cond),
    };
    let holds = if cond == format!("{LABELS} != nil") {
        // The receiver sets the attribute only for a non-empty label list.
        !labels_json.is_empty()
    } else if cond == format!("{OS} != nil") {
        os.is_some()
    } else if cond == format!("{RUNNER_NAME} == \"\"") {
        runner_name.is_empty()
    } else if let Some(pattern) = cond
        .strip_prefix(&format!("IsMatch({LABELS}, \""))
        .and_then(|rest| rest.strip_suffix("\")"))
    {
        // IsMatch reads a list as its JSON text, and is false for a missing one.
        !labels_json.is_empty()
            && pattern_alternatives(pattern)?
                .iter()
                .any(|alt| labels_json.contains(alt.as_str()))
    } else {
        return Err(format!("condition not read by this test: {cond}"));
    };
    Ok(holds != negated)
}

/// The `ci.runner` value the collector's statements give a span of a job with
/// these `runs-on` labels, taken by the runner `runner_name` ("" when no runner
/// took it). `None` when they set none, as for a run, which has no labels.
///
/// It reads the statements that set `span.cache["os"]`, `span.cache["whose"]`
/// and `span.attributes["ci.runner"]` as OTTL would, in order, for the shapes
/// they use today. A statement on one of those three in any other shape is an
/// error, so a rewrite cannot pass unread.
pub fn runner_type(
    statements: &[String],
    labels: &[&str],
    runner_name: &str,
) -> Result<Option<String>, String> {
    let labels_json = if labels.is_empty() {
        String::new()
    } else {
        serde_json::to_string(labels).map_err(|e| e.to_string())?
    };
    let (mut os, mut whose, mut ci_runner): (Option<String>, Option<String>, Option<String>) =
        (None, None, None);
    for st in statements {
        let Some(body) = st.strip_prefix("set(") else {
            continue;
        };
        let Some(target) = [OS, WHOSE, CI_RUNNER]
            .into_iter()
            .find(|t| body.starts_with(&format!("{t}, ")))
        else {
            continue;
        };
        let rest = &body[target.len() + 2..];
        let concat = format!("Concat([{OS}, {WHOSE}], \"_\")");
        let (value, after) = if let Some(after) = rest.strip_prefix(&concat) {
            match (&os, &whose) {
                (Some(os), Some(whose)) => (Some(format!("{os}_{whose}")), after),
                _ => (None, after),
            }
        } else if let Some(quoted) = rest.strip_prefix('"') {
            let end = quoted
                .find('"')
                .ok_or_else(|| format!("unterminated string in: {st}"))?;
            (Some(quoted[..end].to_string()), &quoted[end + 1..])
        } else {
            return Err(format!("value not read by this test: {st}"));
        };
        let conditions = match after.strip_prefix(")") {
            Some("") => "",
            Some(tail) => tail
                .strip_prefix(" where ")
                .ok_or_else(|| format!("statement not read by this test: {st}"))?,
            None => return Err(format!("statement not read by this test: {st}")),
        };
        let mut holds = true;
        if !conditions.is_empty() {
            for cond in conditions.split(" and ") {
                holds &= condition_holds(cond, &labels_json, runner_name, os.as_deref())?;
            }
        }
        if !holds {
            continue;
        }
        let Some(value) = value else {
            return Err(format!("Concat of an unset value in: {st}"));
        };
        match target {
            OS => os = Some(value),
            WHOSE => whose = Some(value),
            _ => ci_runner = Some(value),
        }
    }
    Ok(ci_runner)
}

// ---------------------------------------------------------------------------
// Minimal anchored regex matcher & replacer supporting `(?:...)`, `(...)`,
// `[a-z_]`, `\d`, `.`, `?`, `*`, `+`, and `$$1` / `$1` capture replacement.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Atom {
    Literal(char),
    Any,
    Digit,
    CharClass(Vec<(char, char)>),
    Group {
        capture_idx: Option<usize>,
        seq: Vec<Piece>,
    },
}

#[derive(Clone, Debug)]
struct Piece {
    atom: Atom,
    min: usize,
    max: Option<usize>,
}

fn compile_regex(pat: &str) -> Vec<Piece> {
    let pat = pat.strip_prefix('^').unwrap_or(pat);
    let pat = pat.strip_suffix('$').unwrap_or(pat);
    let chars: Vec<char> = pat.chars().collect();
    let mut pos = 0;
    let mut next_cap = 1;
    parse_seq(&chars, &mut pos, &mut next_cap, false)
}

fn parse_seq(
    chars: &[char],
    pos: &mut usize,
    next_cap: &mut usize,
    stop_on_paren: bool,
) -> Vec<Piece> {
    let mut seq = Vec::new();
    while *pos < chars.len() {
        let c = chars[*pos];
        if stop_on_paren && c == ')' {
            *pos += 1;
            break;
        }
        let atom = match c {
            '(' => {
                *pos += 1;
                let capture_idx =
                    if *pos + 1 < chars.len() && chars[*pos] == '?' && chars[*pos + 1] == ':' {
                        *pos += 2;
                        None
                    } else {
                        let idx = *next_cap;
                        *next_cap += 1;
                        Some(idx)
                    };
                let inner = parse_seq(chars, pos, next_cap, true);
                Atom::Group {
                    capture_idx,
                    seq: inner,
                }
            }
            '[' => {
                *pos += 1;
                let mut ranges = Vec::new();
                while *pos < chars.len() && chars[*pos] != ']' {
                    let start = chars[*pos];
                    if *pos + 2 < chars.len() && chars[*pos + 1] == '-' && chars[*pos + 2] != ']' {
                        let end = chars[*pos + 2];
                        ranges.push((start, end));
                        *pos += 3;
                    } else {
                        ranges.push((start, start));
                        *pos += 1;
                    }
                }
                if *pos < chars.len() && chars[*pos] == ']' {
                    *pos += 1;
                }
                Atom::CharClass(ranges)
            }
            '\\' => {
                *pos += 1;
                let esc = chars.get(*pos).copied().unwrap_or('\\');
                *pos += 1;
                if esc == 'd' {
                    Atom::Digit
                } else {
                    Atom::Literal(esc)
                }
            }
            '.' => {
                *pos += 1;
                Atom::Any
            }
            ch => {
                *pos += 1;
                Atom::Literal(ch)
            }
        };

        let (min, max) = match chars.get(*pos).copied() {
            Some('?') => {
                *pos += 1;
                (0, Some(1))
            }
            Some('*') => {
                *pos += 1;
                (0, None)
            }
            Some('+') => {
                *pos += 1;
                (1, None)
            }
            _ => (1, Some(1)),
        };
        seq.push(Piece { atom, min, max });
    }
    seq
}

type Captures = [Option<(usize, usize)>; 10];

fn match_seq(
    seq: &[Piece],
    t: &[char],
    ti: usize,
    caps: Captures,
    require_end: bool,
) -> Option<(usize, Captures)> {
    if seq.is_empty() {
        if !require_end || ti == t.len() {
            return Some((ti, caps));
        }
        return None;
    }
    let piece = &seq[0];
    let rest = &seq[1..];

    let mut states: Vec<(usize, Captures)> = Vec::new();
    if piece.min == 0 {
        states.push((ti, caps));
    }
    let mut cur_pos = ti;
    let mut cur_caps = caps;
    let mut count = 0usize;
    loop {
        if let Some(m) = piece.max {
            if count >= m {
                break;
            }
        }
        let Some((next_pos, next_caps)) = match_atom(&piece.atom, t, cur_pos, cur_caps) else {
            break;
        };
        if next_pos == cur_pos && piece.max.is_none() {
            break;
        }
        count += 1;
        cur_pos = next_pos;
        cur_caps = next_caps;
        if count >= piece.min {
            states.push((cur_pos, cur_caps));
        }
    }

    for &(pos, st_caps) in states.iter().rev() {
        if let Some(res) = match_seq(rest, t, pos, st_caps, require_end) {
            return Some(res);
        }
    }
    None
}

fn match_atom(atom: &Atom, t: &[char], ti: usize, mut caps: Captures) -> Option<(usize, Captures)> {
    match atom {
        Atom::Literal(c) => (ti < t.len() && t[ti] == *c).then_some((ti + 1, caps)),
        Atom::Any => (ti < t.len()).then_some((ti + 1, caps)),
        Atom::Digit => (ti < t.len() && t[ti].is_ascii_digit()).then_some((ti + 1, caps)),
        Atom::CharClass(ranges) => {
            if ti >= t.len() {
                return None;
            }
            let ch = t[ti];
            let ok = ranges.iter().any(|&(lo, hi)| (lo..=hi).contains(&ch));
            ok.then_some((ti + 1, caps))
        }
        Atom::Group { capture_idx, seq } => {
            let (end_pos, mut next_caps) = match_seq(seq, t, ti, caps, false)?;
            if let Some(idx) = *capture_idx {
                if idx < next_caps.len() {
                    next_caps[idx] = Some((ti, end_pos));
                }
            }
            caps = next_caps;
            Some((end_pos, caps))
        }
    }
}

pub fn regex_captures(pat: &str, text: &str) -> Option<Vec<String>> {
    let seq = compile_regex(pat);
    let chars: Vec<char> = text.chars().collect();
    let (_, caps) = match_seq(&seq, &chars, 0, [None; 10], true)?;
    let mut out = vec![text.to_string()];
    for cap in caps.iter().skip(1) {
        if let Some((s, e)) = *cap {
            out.push(chars[s..e].iter().collect());
        } else {
            out.push(String::new());
        }
    }
    Some(out)
}

pub fn regex_is_match(pat: &str, text: &str) -> bool {
    regex_captures(pat, text).is_some()
}

pub fn regex_replace_anchored(pat: &str, repl: &str, text: &str) -> String {
    let Some(caps) = regex_captures(pat, text) else {
        return text.to_string();
    };
    // OTTL uses `$$1` for capture group 1
    let mut out = repl.replace("$$1", &caps[1]);
    out = out.replace("$1", &caps[1]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashSet;

    #[test]
    fn test_webhook_secret_comes_from_the_required_secret() {
        let col = load_collector();
        assert_eq!(
            col.pointer("/spec/config/receivers/github/webhook/secret")
                .and_then(Value::as_str),
            Some("${env:GITHUB_WEBHOOK_SECRET}")
        );
        let envs: Vec<&Value> = col
            .pointer("/spec/env")
            .and_then(Value::as_array)
            .expect("missing spec.env")
            .iter()
            .filter(|e| e.get("name").and_then(Value::as_str) == Some("GITHUB_WEBHOOK_SECRET"))
            .collect();
        assert_eq!(envs.len(), 1);
        let secret_ref = envs[0]
            .pointer("/valueFrom/secretKeyRef")
            .expect("missing valueFrom.secretKeyRef");
        assert_eq!(
            (
                secret_ref.get("name").and_then(Value::as_str),
                secret_ref.get("key").and_then(Value::as_str)
            ),
            (Some("github-otel-webhook"), Some("GITHUB_WEBHOOK_SECRET"))
        );
        assert_eq!(
            secret_ref.get("optional").and_then(Value::as_bool),
            Some(false)
        );
    }

    #[test]
    fn test_raw_event_bodies_not_attached() {
        let col = load_collector();
        assert_eq!(
            col.pointer("/spec/config/receivers/github/webhook/include_span_events")
                .and_then(Value::as_bool),
            Some(false)
        );
    }

    #[test]
    fn test_webhook_address() {
        let col = load_collector();
        let wh = col
            .pointer("/spec/config/receivers/github/webhook")
            .expect("missing github.webhook");
        assert_eq!(
            (
                wh.get("endpoint").and_then(Value::as_str),
                wh.get("path").and_then(Value::as_str)
            ),
            (Some("0.0.0.0:19418"), Some("/events"))
        );
    }

    #[test]
    fn test_committer_identity_deleted() {
        let col = load_collector();
        let cfg = col.pointer("/spec/config").expect("missing spec.config");
        let acts = cfg
            .pointer("/processors/resource~1drop-identity/attributes")
            .and_then(Value::as_array)
            .expect("missing resource/drop-identity attributes");
        let deleted: HashSet<&str> = acts
            .iter()
            .filter(|a| a.get("action").and_then(Value::as_str) == Some("delete"))
            .filter_map(|a| a.get("key").and_then(Value::as_str))
            .collect();
        let expected: HashSet<&str> = [
            "vcs.ref.head.revision.author.name",
            "vcs.ref.head.revision.author.email",
        ]
        .into_iter()
        .collect();
        assert_eq!(deleted, expected);

        let trace_procs = cfg
            .pointer("/service/pipelines/traces/processors")
            .and_then(Value::as_array)
            .expect("missing traces processors");
        assert!(trace_procs
            .iter()
            .any(|p| p.as_str() == Some("resource/drop-identity")));
    }

    #[test]
    fn test_metric_labels_are_exactly_the_approved_four() {
        let col = load_collector();
        let dims: Vec<&str> = col
            .pointer("/spec/config/connectors/span_metrics/dimensions")
            .and_then(Value::as_array)
            .expect("missing span_metrics dimensions")
            .iter()
            .filter_map(|d| d.get("name").and_then(Value::as_str))
            .collect();
        assert_eq!(
            dims,
            vec![
                "cicd.pipeline.name",
                "ci.span.type",
                "ci.trigger",
                "ci.retry"
            ]
        );
    }

    /// The compact metric set the dashboard's "Queue targets" row reads. It
    /// drops the per-job name, the label with by far the most values, so a
    /// week of it is cheap to query; in return it may carry the runner type.
    #[test]
    fn test_pool_metrics_are_the_compact_set() {
        let col = load_collector();
        let pools = col
            .pointer("/spec/config/connectors/span_metrics~1pools")
            .expect("missing the span_metrics/pools connector");
        assert_eq!(pools.get("namespace"), Some(&json!("cicd_pool")));
        let dims: Vec<&str> = pools
            .get("dimensions")
            .and_then(Value::as_array)
            .expect("missing span_metrics/pools dimensions")
            .iter()
            .filter_map(|d| d.get("name").and_then(Value::as_str))
            .collect();
        assert_eq!(
            dims,
            vec![
                "ci.span.type",
                "ci.trigger",
                "ci.retry",
                "ci.runner",
                "ci.workflow"
            ]
        );
        // Without these three the job's name comes back as span.name.
        assert_eq!(
            pools.get("exclude_dimensions"),
            Some(&json!(["span.name", "span.kind", "status.code"]))
        );
        // Same reasons as the main connector: series add up across runs, old
        // ones expire, and a quantile reads the same buckets in both.
        assert_eq!(
            pools.get("resource_metrics_key_attributes"),
            Some(&json!(["service.name"]))
        );
        let exp = pools
            .get("metrics_expiration")
            .and_then(Value::as_str)
            .expect("span_metrics/pools keeps every series forever");
        let hours: i64 = regex_captures(r"^(\d+)h$", exp)
            .unwrap_or_else(|| panic!("metrics_expiration {exp:?}: write it in hours"))[1]
            .parse()
            .expect("invalid hours");
        assert!(hours >= 168);
        assert_eq!(
            pools.pointer("/histogram/explicit/buckets"),
            col.pointer("/spec/config/connectors/span_metrics/histogram/explicit/buckets"),
        );
        assert_eq!(pools.pointer("/histogram/unit"), Some(&json!("s")));
    }

    #[test]
    fn test_both_metric_sets_are_fed_and_exported() {
        let col = load_collector();
        let names = |pointer: &str| -> Vec<String> {
            col.pointer(pointer)
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("missing {pointer}"))
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        };
        let exporters = names("/spec/config/service/pipelines/traces/exporters");
        let receivers = names("/spec/config/service/pipelines/metrics/receivers");
        for connector in ["span_metrics", "span_metrics/pools"] {
            assert!(
                exporters.iter().any(|e| e == connector),
                "{connector} gets no spans"
            );
            assert!(
                receivers.iter().any(|r| r == connector),
                "{connector}'s metrics go nowhere"
            );
        }
    }

    /// `ci.workflow` is the label the dashboard counts runs by. On a job event
    /// `cicd.pipeline.name` is the job's name, so it is set on run spans only.
    #[test]
    fn test_workflow_label_is_on_run_spans_only() {
        let col = load_collector();
        let cfg = col.pointer("/spec/config").expect("missing spec.config");
        let stmts = trace_statements(cfg);
        let setters: Vec<&String> = stmts
            .iter()
            .filter(|s| s.contains(r#"span.attributes["ci.workflow"]"#))
            .collect();
        let expected = r#"set(span.attributes["ci.workflow"], resource.attributes["cicd.pipeline.name"]) where span.kind == SPAN_KIND_SERVER"#;
        assert_eq!(setters, vec![expected]);
        // After the names are collapsed, or every Dependabot run is its own.
        let collapse = stmts
            .iter()
            .rposition(|s| parse_replace_pattern_statement(s).is_some())
            .expect("no statement collapses workflow names");
        let set = stmts.iter().position(|s| s == expected).expect("checked");
        assert!(collapse < set, "ci.workflow is set before names collapse");
    }

    fn pool_label(labels: &[&str]) -> String {
        use merge_queue_stats::runners::{pool, Os};
        let owned: Vec<String> = labels.iter().map(|l| l.to_string()).collect();
        let p = pool(&owned);
        let os = match p.os {
            Os::Linux => "linux",
            Os::Mac => "mac",
            Os::Windows => "windows",
        };
        format!("{os}_{}", if p.hosted { "hosted" } else { "self_hosted" })
    }

    /// The dashboard and `merge-queue-stats --runners` must sort a job into
    /// the same pool, or the two disagree about the same target.
    #[test]
    fn test_runner_type_is_the_reports_pool() {
        let col = load_collector();
        let cfg = col.pointer("/spec/config").expect("missing spec.config");
        let stmts = trace_statements(cfg);
        for labels in RUNS_ON {
            assert_eq!(
                runner_type(&stmts, labels, "runner-1").expect("statements read"),
                Some(pool_label(labels)),
                "labels {labels:?}"
            );
        }
        // Every pool the report knows is in the table, so none goes unchecked.
        let seen: HashSet<String> = RUNS_ON.iter().map(|l| pool_label(l)).collect();
        assert_eq!(seen.len(), 6, "pools covered: {seen:?}");
    }

    /// A job no runner took (skipped, or cancelled while it waited) has no
    /// wait and no run time to report. It gets its own value, so a panel can
    /// leave it out instead of counting a zero.
    #[test]
    fn test_job_no_runner_took_is_its_own_runner_type() {
        let col = load_collector();
        let cfg = col.pointer("/spec/config").expect("missing spec.config");
        let stmts = trace_statements(cfg);
        for labels in RUNS_ON {
            assert_eq!(
                runner_type(&stmts, labels, "").expect("statements read"),
                Some("none".to_string()),
                "labels {labels:?}"
            );
        }
    }

    /// A run has no `runs-on` labels, so it gets no runner type at all.
    #[test]
    fn test_run_spans_get_no_runner_type() {
        let col = load_collector();
        let cfg = col.pointer("/spec/config").expect("missing spec.config");
        let stmts = trace_statements(cfg);
        for runner in ["", "runner-1"] {
            assert_eq!(
                runner_type(&stmts, &[], runner).expect("statements read"),
                None
            );
        }
    }

    #[test]
    fn test_runner_type_reader_refuses_what_it_cannot_read() {
        // A pattern with regex syntax the reader does not model.
        assert!(pattern_alternatives("mac.*").is_err());
        assert!(pattern_alternatives("(a|b)(c|d)").is_err());
        assert_eq!(
            pattern_alternatives(r#"\"(ubuntu|macos)"#).expect("read"),
            vec!["\"ubuntu".to_string(), "\"macos".to_string()]
        );
        assert_eq!(
            pattern_alternatives("mac|xcode").expect("read"),
            vec!["mac".to_string(), "xcode".to_string()]
        );
        // A statement on ci.runner in a shape the reader does not model.
        let odd =
            vec![r#"set(span.attributes["ci.runner"], resource.attributes["x"])"#.to_string()];
        assert!(runner_type(&odd, &["ubuntu-26.04"], "r").is_err());
        let odd = vec![r#"set(span.cache["os"], "linux") where span.name == "x""#.to_string()];
        assert!(runner_type(&odd, &["ubuntu-26.04"], "r").is_err());
    }

    /// The reader follows OTTL: statements run in order, and a later one wins.
    #[test]
    fn test_runner_type_reader_follows_statement_order() {
        let labels = r#"resource.attributes["cicd.pipeline.worker.labels"]"#;
        let stmts = vec![
            format!(r#"set(span.cache["os"], "linux") where {labels} != nil"#),
            format!(r#"set(span.cache["os"], "mac") where IsMatch({labels}, "mac|xcode")"#),
            format!(r#"set(span.cache["whose"], "self_hosted") where {labels} != nil"#),
            format!(
                r#"set(span.cache["whose"], "hosted") where IsMatch({labels}, "\"(ubuntu|macos)") and not IsMatch({labels}, "\"self-hosted\"")"#
            ),
            r#"set(span.attributes["ci.runner"], Concat([span.cache["os"], span.cache["whose"]], "_")) where span.cache["os"] != nil"#.to_string(),
        ];
        let got = |l: &[&str]| runner_type(&stmts, l, "r").expect("read");
        assert_eq!(got(&["macos-15"]), Some("mac_hosted".to_string()));
        assert_eq!(got(&["ubuntu-26.04"]), Some("linux_hosted".to_string()));
        // "x-ubuntu" has ubuntu in it, but not at the start of the label.
        assert_eq!(got(&["x-ubuntu"]), Some("linux_self_hosted".to_string()));
        assert_eq!(
            got(&["self-hosted", "macos-15"]),
            Some("mac_self_hosted".to_string())
        );
        // "not-self-hosted" is not the label "self-hosted".
        assert_eq!(
            got(&["not-self-hosted", "ubuntu-26.04"]),
            Some("linux_hosted".to_string())
        );
        assert_eq!(got(&[]), None);
    }

    #[test]
    fn test_duration_buckets_fine_enough_for_ci() {
        let col = load_collector();
        let raw_buckets = col
            .pointer("/spec/config/connectors/span_metrics/histogram/explicit/buckets")
            .and_then(Value::as_array)
            .expect("missing explicit histogram buckets");
        let mut inside: Vec<f64> = Vec::new();
        for b in raw_buckets {
            let s = b.as_str().expect("bucket must be string");
            let (num_str, unit) = s.split_at(s.len() - 1);
            let mult = match unit {
                "s" => 1.0,
                "m" => 60.0,
                other => panic!("unexpected bucket unit {other}"),
            };
            let secs = num_str.parse::<f64>().expect("invalid bucket number") * mult;
            if (60.0..=3600.0).contains(&secs) {
                inside.push(secs);
            }
        }
        for pair in inside.windows(2) {
            let (lo, hi) = (pair[0], pair[1]);
            assert!(hi / lo <= 1.5, "bucket gap {lo}s -> {hi}s too wide");
        }
    }

    #[test]
    fn test_every_real_dependabot_run_name_collapses() {
        let col = load_collector();
        let cfg = col.pointer("/spec/config").expect("missing spec.config");
        let stmts = trace_statements(cfg);
        let mut collapsed_set: HashSet<String> = HashSet::new();
        for &name in DEPENDABOT_RUN_NAMES {
            let got = collapse_pipeline_name(&stmts, name);
            assert!(
                regex_is_match(r"^dependabot (graph )?[a-z_]+$", &got),
                "unexpected collapsed name {got:?} for {name:?}"
            );
            collapsed_set.insert(got);
        }
        let mut sorted: Vec<String> = collapsed_set.into_iter().collect();
        sorted.sort();
        assert_eq!(
            sorted,
            vec![
                "dependabot github_actions",
                "dependabot go_modules",
                "dependabot graph go_modules",
                "dependabot npm_and_yarn",
            ]
        );
    }

    #[test]
    fn test_real_workflow_names_are_untouched() {
        let col = load_collector();
        let cfg = col.pointer("/spec/config").expect("missing spec.config");
        let stmts = trace_statements(cfg);
        for &name in WORKFLOW_NAMES {
            assert_eq!(collapse_pipeline_name(&stmts, name), name);
        }
    }

    #[test]
    fn test_run_span_name_follows_the_collapsed_name() {
        let col = load_collector();
        let cfg = col.pointer("/spec/config").expect("missing spec.config");
        let stmts = trace_statements(cfg);
        let expected = r#"set(span.name, resource.attributes["cicd.pipeline.name"]) where span.kind == SPAN_KIND_SERVER"#;
        assert!(stmts.iter().any(|s| s == expected));
    }

    #[test]
    fn test_metrics_add_up_across_runs() {
        let col = load_collector();
        let cfg = col.pointer("/spec/config").expect("missing spec.config");
        assert_eq!(
            cfg.pointer("/connectors/span_metrics/resource_metrics_key_attributes"),
            Some(&json!(["service.name"]))
        );
        let mp_procs = cfg
            .pointer("/service/pipelines/metrics/processors")
            .and_then(Value::as_array)
            .expect("missing metrics pipeline processors");
        assert!(mp_procs
            .iter()
            .any(|p| p.as_str() == Some("transform/metrics-resource")));
        let metric_stmts: Vec<&str> = cfg
            .pointer("/processors/transform~1metrics-resource/metric_statements")
            .and_then(Value::as_array)
            .expect("missing metric_statements")
            .iter()
            .filter_map(|g| g.get("statements").and_then(Value::as_array))
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        assert!(metric_stmts.contains(&r#"keep_keys(resource.attributes, ["service.name"])"#));
    }

    #[test]
    fn test_timeouts_and_startup_failures_count_as_failures() {
        let col = load_collector();
        let cfg = col.pointer("/spec/config").expect("missing spec.config");
        let stmts = trace_statements(cfg);
        let expected = r#"set(span.status.code, STATUS_CODE_ERROR) where span.status.message == "timed_out" or span.status.message == "startup_failure""#;
        assert!(stmts.iter().any(|s| s == expected));
    }

    #[test]
    fn test_prometheus_can_scrape_the_collector() {
        let path = yaml::resolve_data_path(PKG_DIR, "network-policy.yaml");
        let raw = std::fs::read_to_string(&path).expect("failed to read network-policy.yaml");
        let pol = yaml::parse_doc(&raw).expect("failed to parse network-policy.yaml");
        let ingress = pol
            .pointer("/spec/ingress")
            .and_then(Value::as_array)
            .expect("missing spec.ingress");
        let mut ok = false;
        for rule in ingress {
            let from_prom = rule
                .get("fromEndpoints")
                .and_then(Value::as_array)
                .is_some_and(|eps| {
                    eps.iter().any(|e| {
                        let ml = e.get("matchLabels");
                        ml.and_then(|m| m.get("io.kubernetes.pod.namespace"))
                            .and_then(Value::as_str)
                            == Some("monitoring")
                            && ml
                                .and_then(|m| m.get("app.kubernetes.io/name"))
                                .and_then(Value::as_str)
                                == Some("prometheus")
                    })
                });
            let has_8888 = rule
                .get("toPorts")
                .and_then(Value::as_array)
                .is_some_and(|tps| {
                    tps.iter().any(|tp| {
                        tp.get("ports")
                            .and_then(Value::as_array)
                            .is_some_and(|ports| {
                                ports.iter().any(|p| {
                                    p.get("port").and_then(Value::as_str) == Some("8888")
                                        || p.get("port").and_then(Value::as_i64) == Some(8888)
                                })
                            })
                    })
                });
            if from_prom && has_8888 {
                ok = true;
            }
        }
        assert!(ok, "no ingress rule lets monitoring/prometheus reach :8888");
    }

    #[test]
    fn test_ottl_paths_carry_their_context() {
        let col = load_collector();
        let cfg = col.pointer("/spec/config").expect("missing spec.config");
        for st in trace_statements(cfg) {
            let bare = find_bare_ottl_paths(&st);
            assert!(bare.is_empty(), "unprefixed path {bare:?} in: {st}");
        }
    }

    #[test]
    fn test_github_receiver_only_in_traces_pipeline() {
        let col = load_collector();
        let pipes = col
            .pointer("/spec/config/service/pipelines")
            .and_then(Value::as_object)
            .expect("missing service.pipelines");
        let users: Vec<&str> = pipes
            .iter()
            .filter(|(_, p)| {
                p.get("receivers")
                    .and_then(Value::as_array)
                    .is_some_and(|r| r.iter().any(|x| x.as_str() == Some("github")))
            })
            .map(|(k, _)| k.as_str())
            .collect();
        assert_eq!(users, vec!["traces"]);
    }

    #[test]
    fn test_memory_limit_backs_memory_limiter() {
        let col = load_collector();
        assert!(col
            .pointer("/spec/config/processors/memory_limiter")
            .is_some());
        assert!(
            col.pointer("/spec/resources/limits/memory")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty()),
            "no memory limit"
        );
        assert!(
            col.pointer("/spec/resources/requests/memory")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty()),
            "no memory request"
        );
        assert!(
            col.pointer("/spec/resources/limits/cpu").is_none(),
            "a CPU limit only throttles"
        );
    }

    #[test]
    fn test_span_metrics_series_expire() {
        let col = load_collector();
        let exp = col
            .pointer("/spec/config/connectors/span_metrics/metrics_expiration")
            .and_then(Value::as_str)
            .expect("span_metrics keeps every series forever");
        let caps = regex_captures(r"^(\d+)h$", exp)
            .unwrap_or_else(|| panic!("metrics_expiration {exp:?}: write it in hours"));
        let hours: i64 = caps[1].parse().expect("invalid hours");
        assert!(hours >= 168);
    }

    #[test]
    fn test_survives_one_node_down() {
        let col = load_collector();
        assert_eq!(
            col.pointer("/spec/replicas").and_then(Value::as_i64),
            Some(2)
        );
        assert_eq!(
            col.pointer("/spec/podDisruptionBudget/minAvailable")
                .and_then(Value::as_i64),
            Some(1)
        );
        assert!(col
            .pointer(
                "/spec/affinity/podAntiAffinity/requiredDuringSchedulingIgnoredDuringExecution"
            )
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty()));
    }

    #[test]
    fn test_no_deprecated_component_names() {
        let col = load_collector();
        let cfg = col.pointer("/spec/config").expect("missing spec.config");
        let mut names = Vec::new();
        for sec in ["connectors", "exporters", "receivers"] {
            if let Some(obj) = cfg.get(sec).and_then(Value::as_object) {
                names.extend(obj.keys().map(String::as_str));
            }
        }
        for old in ["spanmetrics", "prometheusremotewrite", "otlp"] {
            let bad: Vec<&str> = names
                .iter()
                .copied()
                .filter(|n| n.split('/').next() == Some(old))
                .collect();
            assert!(bad.is_empty(), "deprecated component name {old:?} in use");
        }
    }

    #[test]
    fn test_argocd_sees_real_config_changes() {
        let app_path = yaml::resolve_data_path("gitops/argocd/applications", "cicd-telemetry.yaml");
        let raw = std::fs::read_to_string(&app_path).expect("failed to read cicd-telemetry.yaml");
        let app = yaml::parse_doc(&raw).expect("failed to parse cicd-telemetry.yaml");
        let compare_opts = app
            .pointer("/metadata/annotations/argocd.argoproj.io~1compare-options")
            .and_then(Value::as_str)
            .unwrap_or("");
        assert!(!compare_opts.contains("ServerSideDiff=true"));
    }

    #[test]
    fn test_ports_declare_the_webhook_default() {
        let col = load_collector();
        let ports = col
            .pointer("/spec/ports")
            .and_then(Value::as_array)
            .expect("missing spec.ports");
        for port in ports {
            let name = port.get("name").and_then(Value::as_str).unwrap_or("?");
            assert!(
                port.get("targetPort").is_some(),
                "port {name} lacks targetPort"
            );
        }
    }

    #[test]
    fn test_operator_does_not_write_its_own_network_policy() {
        let col = load_collector();
        assert_eq!(
            col.pointer("/spec/networkPolicy/enabled")
                .and_then(Value::as_bool),
            Some(false)
        );
    }

    #[test]
    fn test_detects_bare_ottl_paths_in_invalid_statement() {
        assert_eq!(
            find_bare_ottl_paths(r#"set(attributes["ci.span.type"], "job")"#),
            vec!["attributes"]
        );
        assert!(find_bare_ottl_paths(r#"set(span.attributes["ci.span.type"], "job")"#).is_empty());
    }
}
