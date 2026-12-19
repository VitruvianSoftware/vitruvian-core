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

//! A WebSocket to a live provider: TLS with the public web's roots (as
//! Python's default context), the key in a header, never in the URL or in
//! an error. Not ported: Freefall's system SOCKS proxy for these sockets.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::{SplitSink, SplitStream};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderName, HeaderValue};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

pub(crate) type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
pub(crate) type Sink = SplitSink<Socket, Message>;
pub(crate) type Stream = SplitStream<Socket>;

/// The largest message a provider may send (`max_size=16 << 20`).
const MAX_MESSAGE: usize = 16 << 20;
/// `open_timeout`: websockets' default.
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);

/// TLS for `wss://`: the public web's roots.
fn tls_config() -> rustls::ClientConfig {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("ring supports the default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth()
}

/// `https://x/y` -> `wss://x/y`, `http://` -> `ws://`.
pub(crate) fn ws_scheme(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        url.to_string()
    }
}

/// What went wrong, in words that never hold the key (it is only ever in a
/// header, which no error repeats).
fn failure(host: &str, e: tungstenite::Error) -> String {
    match e {
        tungstenite::Error::Http(resp) => format!("HTTP {} from {host}", resp.status().as_u16()),
        tungstenite::Error::Io(io) => format!("could not reach {host}: {}", io.kind()),
        tungstenite::Error::Tls(t) => format!("TLS with {host} failed: {t}"),
        tungstenite::Error::Url(u) => format!("bad WebSocket URL for {host}: {u}"),
        other => format!("WebSocket to {host} failed: {other}"),
    }
}

/// Opens `url` (ws:// or wss://) with `headers`.
pub(crate) async fn open(url: &str, headers: &[(&str, &str)]) -> Result<(Sink, Stream), String> {
    let parts = crate::point::urlsplit(url).map_err(|_| "not a valid WebSocket URL".to_string())?;
    let host = parts.hostname().ok_or("a WebSocket URL without a host")?;
    let tls = match parts.scheme.as_str() {
        "wss" => true,
        "ws" => false,
        _ => return Err("a live provider needs an http(s) or ws(s) base URL".into()),
    };
    let port = parts
        .netloc
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok())
        .filter(|_| !parts.netloc.ends_with(']'))
        .unwrap_or(if tls { 443 } else { 80 });
    let mut req = url.into_client_request().map_err(|e| failure(&host, e))?;
    for (k, v) in headers {
        let name = HeaderName::from_bytes(k.as_bytes()).map_err(|_| "a bad header name")?;
        let value =
            HeaderValue::from_str(v).map_err(|_| format!("the {k} header is not a valid value"))?;
        req.headers_mut().insert(name, value);
    }
    let config = WebSocketConfig {
        max_message_size: Some(MAX_MESSAGE),
        max_frame_size: Some(MAX_MESSAGE),
        ..Default::default()
    };
    let connector = if tls {
        Connector::Rustls(Arc::new(tls_config()))
    } else {
        Connector::Plain
    };
    let dial_host = host.split('%').next().unwrap_or(&host).to_string();
    let connect = async {
        let tcp = TcpStream::connect((dial_host.as_str(), port))
            .await
            .map_err(|e| format!("could not reach {host}: {}", e.kind()))?;
        let _ = tcp.set_nodelay(true);
        let (ws, _) = tokio_tungstenite::client_async_tls_with_config(
            req,
            tcp,
            Some(config),
            Some(connector),
        )
        .await
        .map_err(|e| failure(&host, e))?;
        Ok::<_, String>(ws)
    };
    let ws = tokio::time::timeout(OPEN_TIMEOUT, connect)
        .await
        .map_err(|_| format!("could not reach {host}: timed out"))??;
    Ok(ws.split())
}
