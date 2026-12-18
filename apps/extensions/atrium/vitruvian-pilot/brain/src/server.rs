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

//! The brain's WebSocket endpoint: `ws://127.0.0.1:<port>/v1/session`, one
//! session per connection, loopback only (the protocol's rule: the brain
//! listens on loopback unless the user opts into a remote brain).

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;

use crate::app_notes::AppNotes;
use crate::planner::Planner;
use crate::point::dexter::DexterPointer;
use crate::session::Session;

/// Binds the brain on loopback. Port 0 picks a free port.
pub async fn bind(port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).await
}

/// Serves sessions until the listener fails, with Freefall's fake decider.
pub async fn serve(listener: TcpListener, planner: Arc<dyn Planner>) -> std::io::Result<()> {
    serve_with(
        listener,
        planner,
        Arc::new(crate::decide::Fake::default()),
        "fake",
    )
    .await
}

/// Serves sessions until the listener fails; each session's safety gate
/// scores risk with `decider` (made from `spec`). No per-app notes are sent.
pub async fn serve_with(
    listener: TcpListener,
    planner: Arc<dyn Planner>,
    decider: Arc<dyn crate::decide::Decider>,
    spec: &str,
) -> std::io::Result<()> {
    serve_with_notes(listener, planner, decider, spec, None).await
}

/// `serve_with`, sending the user's per-app notes from `notes` (None: none).
pub async fn serve_with_notes(
    listener: TcpListener,
    planner: Arc<dyn Planner>,
    decider: Arc<dyn crate::decide::Decider>,
    spec: &str,
    notes: Option<AppNotes>,
) -> std::io::Result<()> {
    serve_with_options(listener, planner, decider, spec, notes, None).await
}

/// `serve_with_notes`, sending `point` lines to `pointer` (None: off).
pub async fn serve_with_options(
    listener: TcpListener,
    planner: Arc<dyn Planner>,
    decider: Arc<dyn crate::decide::Decider>,
    spec: &str,
    notes: Option<AppNotes>,
    pointer: Option<DexterPointer>,
) -> std::io::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        let planner = Arc::clone(&planner);
        let decider = Arc::clone(&decider);
        let spec = spec.to_string();
        let notes = notes.clone();
        let pointer = pointer.clone();
        tokio::spawn(async move {
            if let Err(e) = connection(stream, planner, decider, &spec, notes, pointer).await {
                eprintln!("pilot-brain: session ended: {e}");
            }
        });
    }
}

async fn connection(
    stream: TcpStream,
    planner: Arc<dyn Planner>,
    decider: Arc<dyn crate::decide::Decider>,
    spec: &str,
    notes: Option<AppNotes>,
    pointer: Option<DexterPointer>,
) -> Result<(), String> {
    let only_session_path = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        if req.uri().path() == freefall_protocol::SESSION_PATH {
            Ok(resp)
        } else {
            let mut refused =
                ErrorResponse::new(Some(format!("use {}", freefall_protocol::SESSION_PATH)));
            *refused.status_mut() = StatusCode::NOT_FOUND;
            Err(refused)
        }
    };
    let ws = tokio_tungstenite::accept_hdr_async(stream, only_session_path)
        .await
        .map_err(|e| e.to_string())?;
    let (mut sink, mut source) = ws.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let session = Session::with_decider(planner, decider, spec, tx);
    session.set_app_notes(notes);
    session.set_pointer(pointer);
    // Sends what the session says, in order. When the session is gone (every
    // sender dropped), what it said last (a refusal) is still sent, then a close.
    let writer = tokio::spawn(async move {
        while let Some(text) = rx.recv().await {
            if sink.send(Message::Text(text)).await.is_err() {
                return;
            }
        }
        let _ = sink.send(Message::Close(None)).await;
        let _ = sink.close().await;
    });
    let result = loop {
        let Some(msg) = source.next().await else {
            break Ok(());
        };
        let handled = match msg.map_err(|e| e.to_string())? {
            Message::Text(text) => session.receive_text(&text),
            Message::Binary(bytes) => session.receive_binary(&bytes),
            Message::Close(_) => break Ok(()),
            _ => Ok(()),
        };
        match handled {
            Err(e) if e.ends_session => break Err(e.why),
            Err(e) => eprintln!("pilot-brain: {e}"),
            Ok(()) => {}
        }
    };
    session.close();
    drop(session);
    // A client that stopped reading cannot hold the connection open.
    if tokio::time::timeout(std::time::Duration::from_secs(5), writer)
        .await
        .is_err()
    {
        eprintln!("pilot-brain: the client did not take the last events");
    }
    result
}
