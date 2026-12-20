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
use serde_json::Value;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use crate::app_notes::AppNotes;
use crate::owner::{self, Owner};
use crate::planner::Planner;
use crate::point::dexter::DexterPointer;
use crate::session::Session;

/// How long a client has to send session.create (`Hub.websocket`).
const FIRST_EVENT: std::time::Duration = std::time::Duration::from_secs(10);
/// The close reason for a first event that is not a session.create.
pub const INVALID_CREATE: &str = "invalid session.create or missing consent";

/// What every session of this brain shares besides its planner and decider.
#[derive(Clone)]
pub struct Options {
    /// The user's per-app notes (None: none are sent).
    pub notes: Option<AppNotes>,
    /// Where `point` lines go (None: no pointer lane).
    pub pointer: Option<DexterPointer>,
    /// The owner token of the app that started the brain: then the brain
    /// serves that app only. None: a brain started by hand, any local
    /// client, none of which may loosen the brain's settings.
    pub owner: Option<Arc<Owner>>,
    /// The brain's own `confirmations` setting (`FREEFALL_CONFIRMATIONS`).
    pub confirmations: bool,
    /// Drive for a client other than the app that started the brain, when
    /// it asks (`FREEFALL_DRIVE_ALLOWED`). Off unless set.
    pub drive_allowed: bool,
    /// The speech-to-text spec sessions report (`--stt`, "none" by default).
    pub stt: String,
    /// Ask before every acting line (`FREEFALL_ASK_EVERY_ACTION=1`, Pilot's
    /// own, from OpenSky): off unless set.
    pub ask_every_action: bool,
    /// "show numbers" / "click 2" (`FREEFALL_NUMBERS=1`, Pilot's own, from
    /// OpenSky): off unless set.
    pub numbers: bool,
    /// OpenSky's instant commands in 67 languages
    /// (`FREEFALL_INSTANT_LANGUAGES=1`, Pilot's own): off unless set.
    pub instant_languages: bool,
    /// The language the person speaks (`FREEFALL_STT_LANGUAGE`, Freefall's
    /// `--stt-language`): the model is told so. None: not said.
    pub language: Option<String>,
    /// Where the owner-only control channel (`control`) finds the sessions
    /// MCP clients reach. None: no control channel.
    pub hub: Option<Arc<crate::control::Hub>>,
    /// Live mode: the brain's own provider (off unless set), its grounder
    /// and where keys come from.
    pub live: crate::live::LiveSettings,
    /// Gated fast-lane (headless web research, allow-listed Shortcuts, MCP tools).
    pub fastlane: crate::fastlane::FastLaneConfig,
    /// Parameterized multi-app workflows (`FREEFALL_PILOT_WORKFLOWS`).
    pub workflows: crate::workflows::WorkflowCatalog,
    /// Local metrics.jsonl + optional OTLP telemetry sink.
    pub telemetry: crate::telemetry::TelemetryConfig,
}

/// The brain's `drive_allowed` setting from `FREEFALL_DRIVE_ALLOWED`, read
/// as Freefall reads its boolean settings (`_coerce`): off when unset, else
/// on only for 1, true, yes or on.
pub fn drive_allowed_from(raw: Option<&std::ffi::OsStr>) -> bool {
    raw.is_some_and(|v| crate::point::env_true(&v.to_string_lossy()))
}

/// The brain's `confirmations` setting from `FREEFALL_CONFIRMATIONS`, read
/// as Freefall reads its boolean settings (`_coerce`): on when unset, else
/// on only for 1, true, yes or on.
pub fn confirmations_from(raw: Option<&std::ffi::OsStr>) -> bool {
    raw.is_none_or(|v| crate::point::env_true(&v.to_string_lossy()))
}

impl Default for Options {
    fn default() -> Options {
        Options {
            notes: None,
            pointer: None,
            owner: None,
            confirmations: true,
            drive_allowed: false,
            stt: "none".into(),
            ask_every_action: false,
            numbers: false,
            instant_languages: false,
            language: None,
            hub: None,
            live: crate::live::LiveSettings::default(),
            fastlane: crate::fastlane::FastLaneConfig::default(),
            workflows: crate::workflows::WorkflowCatalog::default(),
            telemetry: crate::telemetry::TelemetryConfig::default(),
        }
    }
}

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
    let options = Options {
        notes,
        pointer,
        ..Options::default()
    };
    serve_configured(listener, planner, decider, spec, options).await
}

/// Serves sessions until the listener fails, every one with `options`.
pub async fn serve_configured(
    listener: TcpListener,
    planner: Arc<dyn Planner>,
    decider: Arc<dyn crate::decide::Decider>,
    spec: &str,
    options: Options,
) -> std::io::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        let planner = Arc::clone(&planner);
        let decider = Arc::clone(&decider);
        let spec = spec.to_string();
        let options = options.clone();
        tokio::spawn(async move {
            if let Err(e) = connection(stream, planner, decider, &spec, options).await {
                eprintln!("pilot-brain: session ended: {e}");
            }
        });
    }
}

/// The first event, a session.create, with the owner fields taken out of
/// its data, and the brain's half of the owner proof when it proved the
/// token (`Hub.websocket`, `Hub.owner_proof`). Err: the close reason.
fn first_event(
    text: &str,
    owner: Option<&Owner>,
) -> Result<(String, Option<String>), &'static str> {
    let mut env: Value = serde_json::from_str(text).map_err(|_| INVALID_CREATE)?;
    if env.get("type").and_then(Value::as_str) != Some("session.create") {
        return Err(INVALID_CREATE);
    }
    let Some(Value::Object(data)) = env.get_mut("data") else {
        return Err(INVALID_CREATE);
    };
    // The owner fields go before anything else sees the data.
    let proof = match owner {
        Some(owner) => owner.answer(data),
        None => {
            owner::strip(data);
            None
        }
    };
    if proof.is_none() && owner.is_some() {
        // The app's brain: another local process or user gets no session,
        // so no planning on the user's keys and no notes.
        return Err(owner::STRANGER);
    }
    Ok((env.to_string(), proof))
}

async fn connection(
    stream: TcpStream,
    planner: Arc<dyn Planner>,
    decider: Arc<dyn crate::decide::Decider>,
    spec: &str,
    options: Options,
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
    let first = match tokio::time::timeout(FIRST_EVENT, source.next()).await {
        Ok(None | Some(Err(_)) | Some(Ok(Message::Close(_)))) => return Ok(()),
        Ok(Some(Ok(Message::Text(text)))) => first_event(&text, options.owner.as_deref()),
        Ok(Some(Ok(_))) | Err(_) => Err(INVALID_CREATE),
    };
    let (first, proof) = match first {
        Ok(first) => first,
        Err(reason) => {
            let close = CloseFrame {
                code: CloseCode::Policy,
                reason: reason.into(),
            };
            let _ = sink.send(Message::Close(Some(close))).await;
            let _ = sink.close().await;
            return Err(reason.into());
        }
    };
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    // Binary media to the client: the live agent's voice.
    let (media_tx, mut media_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let session = Session::with_decider(planner, decider, spec, tx);
    session.set_media_out(Some(media_tx));
    session.set_live(options.live.clone());
    session.set_fastlane(options.fastlane.clone());
    session.set_workflows(options.workflows.clone());
    session.set_telemetry(options.telemetry.clone());
    session.set_app_notes(options.notes);
    session.set_pointer(options.pointer);
    session.set_confirmations(options.confirmations);
    session.set_ask_every_action(options.ask_every_action);
    session.set_numbers(options.numbers);
    session.set_languages(options.instant_languages, options.language.clone());
    session.set_owner(proof);
    session.set_drive_allowed(options.drive_allowed);
    session.set_stt(&options.stt);
    // MCP control reaches it once its session.create is taken, until the
    // connection ends.
    let _registered = options.hub.as_ref().map(|hub| hub.register(&session));
    // Sends what the session says, in order. When the session is gone (every
    // sender dropped), what it said last (a refusal) is still sent, then a
    // close: with a policy reason when the session could not be taken.
    let close_reason: Arc<std::sync::Mutex<Option<&'static str>>> = Arc::default();
    let reason = close_reason.clone();
    let writer = tokio::spawn(async move {
        let mut media_open = true;
        loop {
            tokio::select! {
                biased;
                text = rx.recv() => match text {
                    Some(text) => {
                        if sink.send(Message::Text(text)).await.is_err() {
                            return;
                        }
                    }
                    None => break,
                },
                media = media_rx.recv(), if media_open => match media {
                    Some(bytes) => {
                        if sink.send(Message::Binary(bytes)).await.is_err() {
                            return;
                        }
                    }
                    None => media_open = false,
                },
            }
        }
        let close = reason.lock().unwrap().take().map(|r| CloseFrame {
            code: CloseCode::Policy,
            reason: r.into(),
        });
        let _ = sink.send(Message::Close(close)).await;
        let _ = sink.close().await;
    });
    let mut first = Some(first);
    let result = loop {
        let msg = match first.take() {
            Some(text) => Ok(Message::Text(text)),
            None => match source.next().await {
                Some(msg) => msg,
                None => break Ok(()),
            },
        };
        let handled = match msg.map_err(|e| e.to_string())? {
            Message::Text(text) => session.receive_text(&text),
            Message::Binary(bytes) => session.receive_binary(&bytes),
            Message::Close(_) => break Ok(()),
            _ => Ok(()),
        };
        match handled {
            Err(e) if e.ends_session => {
                *close_reason.lock().unwrap() = e.close;
                break Err(e.why);
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn confirmations_setting_reads_like_freefalls() {
        assert!(confirmations_from(None));
        for on in ["1", "true", "TRUE", "Yes", "on"] {
            assert!(confirmations_from(Some(OsStr::new(on))), "{on}");
        }
        for off in ["", "0", "false", "off", "no", " true"] {
            assert!(!confirmations_from(Some(OsStr::new(off))), "{off:?}");
        }
    }

    #[test]
    fn first_event_takes_the_owner_fields_out() {
        let owner = Owner::new("t".repeat(40));
        let nonce = "n".repeat(40);
        let text = serde_json::json!({"type": "session.create", "id": "evt_c0", "data": {
            "modes": ["dry-run"], "mode": "dry-run", "owner_nonce": nonce,
            "owner_proof": owner::proof(&"t".repeat(40), owner::APP_ROLE, &nonce)}})
        .to_string();
        let (first, proof) = first_event(&text, Some(&owner)).unwrap();
        assert_eq!(
            proof,
            Some(owner::proof(&"t".repeat(40), owner::BRAIN_ROLE, &nonce))
        );
        assert!(!first.contains("owner"), "{first}");
        let (first, proof) = first_event(&text, None).unwrap();
        assert_eq!(proof, None);
        assert!(!first.contains("owner"), "{first}");
    }
}
