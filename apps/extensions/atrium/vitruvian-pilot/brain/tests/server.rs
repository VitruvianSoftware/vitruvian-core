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

//! The brain over a real WebSocket on loopback: the path, the handshake,
//! and a refused mode ending the connection.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use pilot_brain::planner::Scripted;
use serde_json::{Value, json};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

async fn brain() -> String {
    let listener = pilot_brain::server::bind(0).await.unwrap();
    let addr = listener.local_addr().unwrap();
    assert!(
        addr.ip().is_loopback(),
        "the brain listens on loopback only"
    );
    tokio::spawn(pilot_brain::server::serve(
        listener,
        Arc::new(Scripted::demo()),
    ));
    format!("ws://{addr}")
}

fn create(mode: &str) -> String {
    json!({
        "type": "session.create",
        "id": "evt_c0",
        "ts": 0.1,
        "data": {"client": "test", "displays": [{"id": 1, "width_pt": 100, "height_pt": 100, "scale": 1, "origin": [0, 0]}],
                 "modes": [mode], "mode": mode},
    })
    .to_string()
}

async fn next_text<S>(ws: &mut S) -> Option<Value>
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        match tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("the brain went quiet")?
        {
            Ok(Message::Text(t)) => return Some(serde_json::from_str(&t).unwrap()),
            Ok(Message::Close(_)) | Err(_) => return None,
            Ok(_) => {}
        }
    }
}

#[tokio::test]
async fn a_client_on_the_session_path_gets_a_session() {
    let url = brain().await;
    let (mut ws, _) = connect_async(format!("{url}{}", freefall_protocol::SESSION_PATH))
        .await
        .unwrap();
    ws.send(Message::Text(create("dry-run"))).await.unwrap();
    let created = next_text(&mut ws).await.unwrap();
    assert_eq!(created["type"], "session.created");
    assert!(
        created["data"]["session"]
            .as_str()
            .unwrap()
            .starts_with("s_")
    );
    let label = next_text(&mut ws).await.unwrap();
    assert_eq!(label["data"]["label"], "Listening");
}

#[tokio::test]
async fn any_other_path_is_refused() {
    let url = brain().await;
    assert!(connect_async(format!("{url}/v2/session")).await.is_err());
}

#[tokio::test]
async fn a_drive_session_is_refused_and_closed() {
    let url = brain().await;
    let (mut ws, _) = connect_async(format!("{url}{}", freefall_protocol::SESSION_PATH))
        .await
        .unwrap();
    ws.send(Message::Text(create("drive"))).await.unwrap();
    let error = next_text(&mut ws).await.unwrap();
    assert_eq!(error["data"]["code"], "dry_run_only");
    assert!(
        next_text(&mut ws).await.is_none(),
        "the connection ends after the refusal"
    );
}
