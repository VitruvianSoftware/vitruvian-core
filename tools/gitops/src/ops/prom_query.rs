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

//! prom-query: one PromQL instant query against the homelab Prometheus,
//! printed one series per line.
//!
//!   bazel run //tools/gitops:prom-query -- 'count by (__name__)({__name__=~"cicd_pool.*"})'
//!   bazel run //tools/gitops:prom-query -- --json 'up'
//!
//! Read only. The request goes through the Kubernetes API server's service
//! proxy with `kubectl get --raw`, the read verb //tools/gitops:get uses, so
//! it needs no port-forward, no exec into the pod and no Prometheus
//! credentials. It asks the `prometheus-server` Service, so it sees what
//! Prometheus holds locally (its retention), not the older blocks the Thanos
//! store keeps.
//!
//! Exit status: 0 when Prometheus answered, an empty result included (the
//! series count goes to stderr, so stdout stays the result alone); 1 when it
//! refused the query; 2 for a usage error; kubectl's own status when the
//! request never reached Prometheus.

use std::process::{Command, Stdio};

use serde_json::{Map, Value};
use shell_compat as sc;

use super::common::*;

/// Prometheus' instant-query endpoint, through the API server's service proxy.
pub const QUERY_API: &str =
    "/api/v1/namespaces/monitoring/services/prometheus-server:80/proxy/api/v1/query";

const USAGE: &str = "usage: bazel run //tools/gitops:prom-query -- [--json] [--] '<promql>'
  One instant query against the homelab Prometheus, read only.
  --json   print Prometheus' answer as it came, not one series per line
  --       end of options (for a query that starts with '-')
  Quote the query: it is one argument.";

/// What the command line asks for.
#[derive(Debug, PartialEq)]
pub enum Opts {
    Help,
    Query { json: bool, promql: String },
}

/// `[--json] [--] '<promql>'`, or `-h`/`--help`. The message of an `Err` is
/// printed above the usage.
pub fn parse_args(args: &[Vec<u8>]) -> Result<Opts, String> {
    let mut json = false;
    let mut rest: Vec<&Vec<u8>> = Vec::new();
    let mut options = true;
    for a in args {
        if options {
            match a.as_slice() {
                b"-h" | b"--help" => return Ok(Opts::Help),
                b"--json" => {
                    json = true;
                    continue;
                }
                b"--" => {
                    options = false;
                    continue;
                }
                s if s.len() > 1 && s.starts_with(b"-") => {
                    return Err(format!(
                        "unknown option '{}' (a query that starts with '-' goes after '--')",
                        String::from_utf8_lossy(s)
                    ))
                }
                _ => {}
            }
        }
        rest.push(a);
    }
    match rest.as_slice() {
        [] => Err("no query given".to_string()),
        [q] if q.iter().all(|c| c.is_ascii_whitespace()) => Err("the query is empty".to_string()),
        [q] => match String::from_utf8((*q).clone()) {
            Ok(promql) => Ok(Opts::Query { json, promql }),
            Err(_) => Err("the query is not valid UTF-8".to_string()),
        },
        many => Err(format!(
            "{} arguments where one query was expected: quote the whole query",
            many.len()
        )),
    }
}

/// The path `kubectl get --raw` asks for: the endpoint and the query,
/// percent-encoded so every character reaches Prometheus as written.
pub fn query_path(promql: &str) -> String {
    format!(
        "{}?query={}",
        QUERY_API,
        vitruvian_jq::uri_encode(promql.as_bytes())
    )
}

/// What Prometheus' answer prints as.
#[derive(Debug, PartialEq)]
pub struct Rendered {
    /// One line per series (a range result: the series, then a line per sample).
    pub lines: Vec<String>,
    /// How many series (1 for a scalar or string result).
    pub series: usize,
    /// Prometheus' warnings, if it gave any.
    pub warnings: Vec<String>,
}

/// `name{label="value", ...}`, labels sorted, values escaped as PromQL
/// writes them; `{}` for a series with no name and no labels.
pub fn series_name(metric: &Map<String, Value>) -> String {
    let name = metric.get("__name__").and_then(Value::as_str).unwrap_or("");
    // serde_json's Map iterates in key order: the @crates hub leaves out
    // its preserve_order feature (see tools/crates/hub/Cargo.toml), and
    // a_vector_prints_one_line_per_series fails if that ever changes.
    let labels: Vec<(&String, &Value)> = metric
        .iter()
        .filter(|(k, _)| k.as_str() != "__name__")
        .collect();
    if labels.is_empty() {
        return if name.is_empty() {
            "{}".to_string()
        } else {
            name.to_string()
        };
    }
    let inner: Vec<String> = labels
        .iter()
        .map(|(k, v)| format!("{}=\"{}\"", k, escape(v.as_str().unwrap_or(""))))
        .collect();
    format!("{}{{{}}}", name, inner.join(", "))
}

fn escape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for c in v.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out
}

/// A sample `[time, "value"]` as `(value, time)`.
fn sample(v: &Value) -> Option<(String, f64)> {
    let pair = v.as_array()?;
    let t = pair.first()?.as_f64()?;
    let val = pair.get(1)?.as_str()?.to_string();
    Some((val, t))
}

/// `2026-12-17T09:38:32Z` for a sample time (whole seconds, UTC).
fn when(t: f64) -> String {
    super::cicd_smoke::iso_utc(t.floor() as i64)
}

/// Prometheus' answer, as lines to print. An `Err` is the message for a
/// refused query or an answer that is not Prometheus' JSON.
pub fn render(body: &[u8]) -> Result<Rendered, String> {
    let v: Value = serde_json::from_slice(body).map_err(|e| {
        format!(
            "the answer is not Prometheus' JSON ({e}); it began: {}",
            String::from_utf8_lossy(&body[..body.len().min(200)])
        )
    })?;
    let warnings: Vec<String> = v
        .get("warnings")
        .and_then(Value::as_array)
        .map(|w| {
            w.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if v.get("status").and_then(Value::as_str) != Some("success") {
        let kind = v
            .get("errorType")
            .and_then(Value::as_str)
            .unwrap_or("error");
        let msg = v
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("no message");
        return Err(format!("Prometheus refused the query ({kind}): {msg}"));
    }
    let data = v.get("data").ok_or("the answer has no data")?;
    let kind = data.get("resultType").and_then(Value::as_str).unwrap_or("");
    let result = data.get("result").ok_or("the answer has no result")?;
    let bad = || format!("unexpected {kind} result: {result}");
    let mut lines = Vec::new();
    let series;
    match kind {
        "vector" => {
            let items = result.as_array().ok_or_else(bad)?;
            series = items.len();
            for it in items {
                let metric = it
                    .get("metric")
                    .and_then(Value::as_object)
                    .ok_or_else(bad)?;
                let (val, _) = it.get("value").and_then(sample).ok_or_else(bad)?;
                lines.push(format!("{} {}", series_name(metric), val));
            }
        }
        "matrix" => {
            let items = result.as_array().ok_or_else(bad)?;
            series = items.len();
            for it in items {
                let metric = it
                    .get("metric")
                    .and_then(Value::as_object)
                    .ok_or_else(bad)?;
                lines.push(series_name(metric));
                let values = it.get("values").and_then(Value::as_array).ok_or_else(bad)?;
                for s in values {
                    let (val, t) = sample(s).ok_or_else(bad)?;
                    lines.push(format!("  {} {}", when(t), val));
                }
            }
        }
        "scalar" | "string" => {
            let (val, _) = sample(result).ok_or_else(bad)?;
            series = 1;
            lines.push(val);
        }
        _ => return Err(bad()),
    }
    Ok(Rendered {
        lines,
        series,
        warnings,
    })
}

/// What to say when kubectl did not bring back an answer. kubectl drops
/// Prometheus' own message for a refused query (all it says is "the server
/// rejected our request"), so the common cases get a hint.
pub fn explain_failure(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr).trim().to_string();
    let hint = if text.contains("(BadRequest)")
        || text.contains("(UnprocessableEntity)")
        || text.contains("rejected our request")
    {
        "Prometheus refused the query: a PromQL syntax error, or a query it cannot run. \
         kubectl does not pass Prometheus' message on; try the query in Grafana's Explore \
         view to see it."
    } else if text.contains("(NotFound)") {
        "the API server found no Service monitoring/prometheus-server; check with \
         bazel run //tools/gitops:get -- -n monitoring svc"
    } else if text.contains("(ServiceUnavailable)") {
        "Prometheus did not answer: no ready pod behind Service monitoring/prometheus-server, \
         or the query ran out of time. Check the pods with \
         bazel run //tools/gitops:get -- -n monitoring pods"
    } else {
        return text;
    };
    format!("{text}\nprom-query: {hint}")
}

pub fn main(args: &[Vec<u8>]) -> i32 {
    match run_query(args) {
        Ok(c) | Err(c) => c,
    }
}

fn run_query(args: &[Vec<u8>]) -> Res<i32> {
    let (json, promql) = match parse_args(args) {
        Ok(Opts::Help) => {
            say(USAGE.as_bytes());
            return Ok(0);
        }
        Ok(Opts::Query { json, promql }) => (json, promql),
        Err(msg) => return die(2, format!("prom-query: {msg}\n{USAGE}").as_bytes()),
    };
    default_kubeconfig(1)?;
    if !have("kubectl") {
        return die(1, b"ERROR: kubectl not found on PATH.");
    }
    let k = kctx();
    let path = query_path(&promql);
    let mut c: Command = kubectl(&k, &[b"get", b"--raw", path.as_bytes()]);
    c.stdin(Stdio::null());
    let out = match c.output() {
        Ok(o) => o,
        Err(e) => {
            sc::err(&sc::spawn_diag(0, &c, &e));
            return Err(sc::spawn_failure_status(&e));
        }
    };
    let status = sc::status_code(out.status);
    if status != 0 {
        warn(explain_failure(&out.stderr).as_bytes());
        return Err(status);
    }
    // kubectl's own warnings (a deprecated flag, a context note) still show.
    sc::err(&out.stderr);
    let r = render(&out.stdout);
    if json {
        sc::out(&out.stdout);
        if !out.stdout.ends_with(b"\n") {
            sc::out(b"\n");
        }
        return match r {
            Ok(_) => Ok(0),
            Err(msg) => die(1, format!("prom-query: {msg}").as_bytes()),
        };
    }
    match r {
        Ok(r) => {
            for l in &r.lines {
                say(l.as_bytes());
            }
            for w in &r.warnings {
                warn(format!("prom-query: Prometheus warns: {w}").as_bytes());
            }
            warn(format!("prom-query: {} series", r.series).as_bytes());
            Ok(0)
        }
        Err(msg) => die(1, format!("prom-query: {msg}").as_bytes()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(xs: &[&str]) -> Vec<Vec<u8>> {
        xs.iter().map(|x| x.as_bytes().to_vec()).collect()
    }

    fn q(json: bool, promql: &str) -> Result<Opts, String> {
        Ok(Opts::Query {
            json,
            promql: promql.to_string(),
        })
    }

    #[test]
    fn reads_the_query_and_its_options() {
        assert_eq!(parse_args(&a(&["up"])), q(false, "up"));
        assert_eq!(parse_args(&a(&["--json", "up"])), q(true, "up"));
        assert_eq!(parse_args(&a(&["up", "--json"])), q(true, "up"));
        // A query may start with '-' (unary minus) once options have ended.
        assert_eq!(parse_args(&a(&["--", "-up"])), q(false, "-up"));
        assert_eq!(
            parse_args(&a(&["--json", "--", "--json"])),
            q(true, "--json")
        );
        assert_eq!(parse_args(&a(&["-h"])), Ok(Opts::Help));
        assert_eq!(parse_args(&a(&["--help"])), Ok(Opts::Help));
    }

    #[test]
    fn refuses_what_is_not_one_query() {
        assert!(parse_args(&[]).unwrap_err().contains("no query"));
        assert!(parse_args(&a(&["--json"]))
            .unwrap_err()
            .contains("no query"));
        assert!(parse_args(&a(&["  "])).unwrap_err().contains("empty"));
        // An unquoted query the shell split into words.
        let e = parse_args(&a(&["sum", "by", "(job)", "(up)"])).unwrap_err();
        assert!(e.contains("4 arguments") && e.contains("quote"), "{e}");
        let e = parse_args(&a(&["--jsn", "up"])).unwrap_err();
        assert!(e.contains("unknown option '--jsn'"), "{e}");
        assert!(parse_args(&[vec![0xff]]).unwrap_err().contains("UTF-8"));
    }

    #[test]
    fn the_path_asks_the_prometheus_service_with_the_query_encoded() {
        assert_eq!(
            query_path(r#"sum(rate(x{a="b c"}[5m])) > 0 & 1 + 2"#),
            "/api/v1/namespaces/monitoring/services/prometheus-server:80/proxy/api/v1/query\
             ?query=sum%28rate%28x%7Ba%3D%22b%20c%22%7D%5B5m%5D%29%29%20%3E%200%20%26%201%20%2B%202"
        );
    }

    #[test]
    fn a_vector_prints_one_line_per_series() {
        // The answer the live Prometheus gave on 17 Dec 2026 for
        // count(cicd_pool_calls_total) by (ci_runner), trimmed.
        let body = br#"{"status":"success","data":{"resultType":"vector","result":[
            {"metric":{"ci_runner":"linux_hosted"},"value":[1797544244.323,"18"]},
            {"metric":{},"value":[1797544244.323,"196"]},
            {"metric":{"__name__":"cicd_pool_calls_total","b":"2","a":"x\"y\\z\nw"},"value":[1797544244.323,"NaN"]}
        ]}}"#;
        let r = render(body).unwrap();
        assert_eq!(
            r.lines,
            vec![
                r#"{ci_runner="linux_hosted"} 18"#,
                "{} 196",
                r#"cicd_pool_calls_total{a="x\"y\\z\nw", b="2"} NaN"#,
            ]
        );
        assert_eq!(r.series, 3);
        assert!(r.warnings.is_empty());
    }

    #[test]
    fn an_empty_vector_is_an_answer() {
        let r =
            render(br#"{"status":"success","data":{"resultType":"vector","result":[]}}"#).unwrap();
        assert_eq!(r.series, 0);
        assert!(r.lines.is_empty());
    }

    #[test]
    fn a_range_result_prints_each_sample_under_its_series() {
        let body = br#"{"status":"success","data":{"resultType":"matrix","result":[
            {"metric":{"__name__":"up","job":"p"},"values":[[1700000000,"1"],[1700000015.5,"0"]]}
        ]},"warnings":["results truncated"]}"#;
        let r = render(body).unwrap();
        assert_eq!(
            r.lines,
            vec![
                r#"up{job="p"}"#,
                "  2023-11-14T22:13:20Z 1",
                "  2023-11-14T22:13:35Z 0",
            ]
        );
        assert_eq!(r.series, 1);
        assert_eq!(r.warnings, vec!["results truncated"]);
    }

    #[test]
    fn scalars_and_strings_print_their_value() {
        let s = render(
            br#"{"status":"success","data":{"resultType":"scalar","result":[1700000000,"42"]}}"#,
        )
        .unwrap();
        assert_eq!((s.lines, s.series), (vec!["42".to_string()], 1));
        let t = render(
            br#"{"status":"success","data":{"resultType":"string","result":[1700000000,"hi"]}}"#,
        )
        .unwrap();
        assert_eq!(t.lines, vec!["hi"]);
    }

    #[test]
    fn a_refusal_or_a_stranger_answer_is_an_error() {
        let e = render(br#"{"status":"error","errorType":"bad_data","error":"parse error"}"#)
            .unwrap_err();
        assert_eq!(e, "Prometheus refused the query (bad_data): parse error");
        let e = render(b"<html>502 Bad Gateway</html>").unwrap_err();
        assert!(
            e.contains("not Prometheus' JSON") && e.contains("502"),
            "{e}"
        );
        let e = render(br#"{"status":"success","data":{"resultType":"vector","result":{}}}"#)
            .unwrap_err();
        assert!(e.contains("unexpected vector result"), "{e}");
        let e = render(br#"{"status":"success","data":{"resultType":"exemplars","result":[]}}"#)
            .unwrap_err();
        assert!(e.contains("unexpected exemplars result"), "{e}");
    }

    #[test]
    fn a_refused_query_gets_a_hint_and_other_failures_pass_through() {
        // What kubectl printed on 17 Dec 2026 for the query `sum(`.
        let bad = b"Error from server (BadRequest): the server rejected our request for an unknown reason\n";
        let m = explain_failure(bad);
        assert!(m.starts_with("Error from server (BadRequest)"), "{m}");
        assert!(m.contains("PromQL syntax"), "{m}");
        let m = explain_failure(
            b"Error from server (NotFound): services \"prometheus-server\" not found",
        );
        assert!(
            m.contains("found no Service monitoring/prometheus-server"),
            "{m}"
        );
        let m = explain_failure(
            b"Error from server (ServiceUnavailable): no endpoints available for service \"prometheus-server:80\"",
        );
        assert!(
            m.contains("did not answer") && m.contains("-n monitoring pods"),
            "{m}"
        );
        let other = b"Unable to connect to the server: dial tcp: i/o timeout";
        assert_eq!(explain_failure(other), String::from_utf8_lossy(other));
    }
}
