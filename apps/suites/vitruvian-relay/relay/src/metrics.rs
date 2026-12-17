// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! How each device's link to the relay ended, counted for Prometheus.
//!
//! A link that keeps ending with `replaced` (the connector came back while
//! the relay still held its old socket) or a read error is a flapping path
//! between the computer and the relay: on 2026-11-23 Cloudflare reset one
//! device's socket every 1–4 minutes for an evening and nothing noticed. The
//! `RelayConnectorLinkFlapping` alert reads these counts.
//!
//! They are served on their own port ([`serve_metrics`]), never through the
//! public route, because each series names a device id.
//!
//! The same page counts help-centre cases by how they ended
//! (`relay_support_outcomes_total`); that series has no device or person in it.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use http::{header, HeaderValue, Method, Request, Response, StatusCode};
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::TcpListener;

use crate::{log_event, LogSink};

/// The most devices given series of their own. Past it, new devices count
/// under `device_id="other"`, so a stream of throwaway device ids cannot grow
/// the page (and Prometheus) without end.
pub const MAX_DEVICES: usize = 500;

/// What a link-end reason (as the `disconnect` log line has it) is counted
/// as: a short, fixed set, so the label never carries free text.
pub fn reason_class(reason: &str) -> &'static str {
    match reason {
        "replaced" => "replaced",
        "connector went away" => "went_away",
        "connector closed" => "connector_closed",
        "send stalled" => "send_error",
        "closed: a cancel could not be queued" => "cancel_unqueued",
        r if r.starts_with("read error") => "read_error",
        r if r.starts_with("send failed") => "send_error",
        r if r.ends_with("pings unanswered") => "pings_unanswered",
        r if r.starts_with("token expired") => "token_expired",
        r if r.starts_with("connection lifetime cap") => "lifetime_cap",
        _ => "other",
    }
}

/// How a help-centre case ended, as the `report_remote_support_outcome` tool
/// takes it. A fixed set, so the metric label never carries free text.
pub const SUPPORT_OUTCOMES: [&str; 4] = [
    "resolved",
    "still_blocked",
    "article_not_relevant",
    "gave_up",
];

/// Link ends by device and [`reason_class`], and help-centre cases by
/// outcome; the counts live as long as the process (Prometheus' `increase`
/// handles the reset on a restart).
#[derive(Default)]
pub struct LinkEnds {
    counts: Mutex<BTreeMap<(String, &'static str), u64>>,
    /// One count per [`SUPPORT_OUTCOMES`] entry, in that order.
    support: [AtomicU64; 4],
}

impl LinkEnds {
    /// Counts one link of `device_id` ending for `reason`.
    pub fn record(&self, device_id: &str, reason: &str) {
        let class = reason_class(reason);
        let mut counts = self.counts.lock().unwrap();
        let known = counts.keys().any(|(d, _)| d == device_id);
        let device = if known || device_count(&counts) < MAX_DEVICES {
            device_id
        } else {
            "other"
        };
        *counts.entry((device.to_string(), class)).or_insert(0) += 1;
    }

    /// Counts one help-centre case reported with `outcome` (one of
    /// [`SUPPORT_OUTCOMES`]; anything else is ignored).
    pub fn record_support_outcome(&self, outcome: &str) {
        if let Some(i) = SUPPORT_OUTCOMES.iter().position(|o| *o == outcome) {
            self.support[i].fetch_add(1, Ordering::Relaxed);
        }
    }

    /// The count of cases reported with `outcome` (0 if none).
    pub fn support_outcome(&self, outcome: &str) -> u64 {
        SUPPORT_OUTCOMES
            .iter()
            .position(|o| *o == outcome)
            .map_or(0, |i| self.support[i].load(Ordering::Relaxed))
    }

    /// The count for one device and reason class (0 if none).
    pub fn get(&self, device_id: &str, class: &str) -> u64 {
        self.counts
            .lock()
            .unwrap()
            .iter()
            .find(|((d, c), _)| d == device_id && *c == class)
            .map(|(_, n)| *n)
            .unwrap_or(0)
    }

    /// The Prometheus text exposition of every count.
    pub fn render(&self) -> String {
        let mut out = String::from(
            "# HELP relay_link_ends_total Connector links that ended, by device and reason.\n\
             # TYPE relay_link_ends_total counter\n",
        );
        for ((device, class), n) in self.counts.lock().unwrap().iter() {
            out.push_str(&format!(
                "relay_link_ends_total{{device_id=\"{}\",reason=\"{class}\"}} {n}\n",
                escape_label(device)
            ));
        }
        out.push_str(
            "# HELP relay_support_outcomes_total Help-centre cases reported, by how they ended.\n\
             # TYPE relay_support_outcomes_total counter\n",
        );
        for outcome in SUPPORT_OUTCOMES {
            out.push_str(&format!(
                "relay_support_outcomes_total{{outcome=\"{outcome}\"}} {}\n",
                self.support_outcome(outcome)
            ));
        }
        out
    }
}

fn device_count(counts: &BTreeMap<(String, &'static str), u64>) -> usize {
    let mut n = 0;
    let mut last: Option<&str> = None;
    // Keys are sorted by device first, so each device's entries sit together.
    for (d, _) in counts.keys() {
        if last != Some(d.as_str()) {
            n += 1;
            last = Some(d.as_str());
        }
    }
    n
}

/// A label value as the text format needs it: `\`, `"` and newlines escaped.
fn escape_label(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for c in v.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out
}

fn respond(ends: &LinkEnds, req: &Request<Incoming>) -> Response<Full<Bytes>> {
    let (status, body, kind) = match (req.method(), req.uri().path()) {
        (&Method::GET, "/metrics") => (
            StatusCode::OK,
            ends.render(),
            "text/plain; version=0.0.4; charset=utf-8",
        ),
        _ => (StatusCode::NOT_FOUND, "not found\n".into(), "text/plain"),
    };
    let mut res = Response::new(Full::new(Bytes::from(body)));
    *res.status_mut() = status;
    res.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    res
}

/// Serves `GET /metrics` from `ends` on `listener` until the task ends.
pub async fn serve_metrics(listener: TcpListener, ends: Arc<LinkEnds>) {
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            continue;
        };
        let ends = ends.clone();
        tokio::spawn(async move {
            let svc = service_fn(move |req: Request<Incoming>| {
                let ends = ends.clone();
                async move { Ok::<_, Infallible>(respond(&ends, &req)) }
            });
            let _ = http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(std::time::Duration::from_secs(10))
                .serve_connection(TokioIo::new(stream), svc)
                .await;
        });
    }
}

/// Opens the metrics listener on `port` and serves it in the background,
/// returning where it listens. A port that cannot be opened is logged
/// (`metrics_unavailable`) and the relay carries on without metrics: they
/// are for watching it, and must never take the public service down.
pub async fn start_metrics(
    port: u16,
    ends: Arc<LinkEnds>,
    log: &LogSink,
) -> Option<std::net::SocketAddr> {
    match TcpListener::bind(("0.0.0.0", port)).await {
        Ok(listener) => {
            let addr = listener.local_addr().ok();
            tokio::spawn(serve_metrics(listener, ends));
            addr
        }
        Err(e) => {
            log_event(
                log,
                "metrics_unavailable",
                serde_json::json!({"port": port, "error": e.to_string()}),
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn every_reason_the_link_loop_gives_has_a_class() {
        for (reason, class) in [
            ("replaced", "replaced"),
            (
                "read error: Connection reset without closing handshake",
                "read_error",
            ),
            (
                "read error: IO error: Connection reset by peer (os error 104)",
                "read_error",
            ),
            ("3 pings unanswered", "pings_unanswered"),
            ("connector went away", "went_away"),
            ("connector closed", "connector_closed"),
            (
                "send failed: Trying to work with closed connection",
                "send_error",
            ),
            ("send stalled", "send_error"),
            ("closed: a cancel could not be queued", "cancel_unqueued"),
            (
                "token expired; reconnect with a fresh token",
                "token_expired",
            ),
            ("connection lifetime cap reached; reconnect", "lifetime_cap"),
            ("something new", "other"),
        ] {
            assert_eq!(reason_class(reason), class, "{reason}");
        }
    }

    #[test]
    fn counts_by_device_and_class_and_renders_them() {
        let ends = LinkEnds::default();
        for _ in 0..3 {
            ends.record("dev-a", "replaced");
        }
        ends.record("dev-a", "read error: reset");
        ends.record("dev-b", "connector closed");
        assert_eq!(ends.get("dev-a", "replaced"), 3);
        assert_eq!(ends.get("dev-a", "read_error"), 1);
        assert_eq!(ends.get("dev-b", "connector_closed"), 1);
        assert_eq!(ends.get("dev-b", "replaced"), 0);
        let page = ends.render();
        assert!(
            page.contains("# TYPE relay_link_ends_total counter\n"),
            "{page}"
        );
        assert!(
            page.contains("relay_link_ends_total{device_id=\"dev-a\",reason=\"replaced\"} 3\n"),
            "{page}"
        );
        assert!(
            page.contains("relay_link_ends_total{device_id=\"dev-a\",reason=\"read_error\"} 1\n"),
            "{page}"
        );
        assert!(
            page.contains(
                "relay_link_ends_total{device_id=\"dev-b\",reason=\"connector_closed\"} 1\n"
            ),
            "{page}"
        );
    }

    #[test]
    fn support_outcomes_are_counted_by_a_fixed_label() {
        let ends = LinkEnds::default();
        ends.record_support_outcome("resolved");
        ends.record_support_outcome("resolved");
        ends.record_support_outcome("gave_up");
        // Anything outside the four is not counted, so a label never holds free text.
        ends.record_support_outcome("whatever the caller wrote");
        assert_eq!(ends.support_outcome("resolved"), 2);
        assert_eq!(ends.support_outcome("gave_up"), 1);
        assert_eq!(ends.support_outcome("still_blocked"), 0);
        assert_eq!(ends.support_outcome("whatever the caller wrote"), 0);
        let page = ends.render();
        assert!(
            page.contains("# TYPE relay_support_outcomes_total counter\n"),
            "{page}"
        );
        for line in [
            "relay_support_outcomes_total{outcome=\"resolved\"} 2\n",
            "relay_support_outcomes_total{outcome=\"still_blocked\"} 0\n",
            "relay_support_outcomes_total{outcome=\"article_not_relevant\"} 0\n",
            "relay_support_outcomes_total{outcome=\"gave_up\"} 1\n",
        ] {
            assert!(page.contains(line), "{line}: {page}");
        }
        assert!(!page.contains("whatever"), "{page}");
    }

    #[test]
    fn label_values_are_escaped() {
        let ends = LinkEnds::default();
        ends.record("a\"b\\c\nd", "replaced");
        assert!(
            ends.render().contains("device_id=\"a\\\"b\\\\c\\nd\""),
            "{}",
            ends.render()
        );
    }

    #[test]
    fn devices_past_the_cap_count_as_other() {
        let ends = LinkEnds::default();
        for i in 0..MAX_DEVICES {
            ends.record(&format!("dev-{i:04}"), "replaced");
        }
        ends.record("one-too-many", "replaced");
        ends.record("dev-0000", "read error: x");
        assert_eq!(ends.get("one-too-many", "replaced"), 0);
        assert_eq!(ends.get("other", "replaced"), 1);
        // A device already counted keeps its own series.
        assert_eq!(ends.get("dev-0000", "read_error"), 1);
    }

    #[tokio::test]
    async fn a_metrics_port_that_cannot_open_is_logged_not_fatal() {
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = lines.clone();
        let log: LogSink = Arc::new(move |l| sink.lock().unwrap().push(l.to_string()));
        let ends = Arc::new(LinkEnds::default());
        let first = start_metrics(0, ends.clone(), &log)
            .await
            .expect("a free port opens");
        assert!(lines.lock().unwrap().is_empty());
        // The same port again is taken: logged, and no panic or exit.
        assert_eq!(start_metrics(first.port(), ends, &log).await, None);
        let logged = lines.lock().unwrap().join("\n");
        assert!(
            logged.contains("\"event\":\"metrics_unavailable\""),
            "{logged}"
        );
        assert!(
            logged.contains(&format!("\"port\":{}", first.port())),
            "{logged}"
        );
    }

    #[tokio::test]
    async fn serves_the_counts_on_get_metrics_only() {
        let ends = Arc::new(LinkEnds::default());
        ends.record("dev-a", "replaced");
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(serve_metrics(listener, ends));
        let get = |path: &'static str| async move {
            let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
            s.write_all(
                format!("GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").as_bytes(),
            )
            .await
            .unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).await.unwrap();
            out
        };
        let page = get("/metrics").await;
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        assert!(
            page.contains("relay_link_ends_total{device_id=\"dev-a\",reason=\"replaced\"} 1"),
            "{page}"
        );
        assert!(get("/").await.starts_with("HTTP/1.1 404"));
    }
}
