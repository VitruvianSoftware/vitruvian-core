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

//! `pilot-brain [--port N]`: the Rust brain on ws://127.0.0.1:N/v1/session
//! (default 8765, Freefall's port). Plans with Freefall's scripted demo model,
//! in dry-run only, until the real model adapters are ported.

use std::sync::Arc;

use pilot_brain::planner::Scripted;

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let port = match args.iter().position(|a| a == "--port") {
        Some(i) => match args.get(i + 1).and_then(|p| p.parse::<u16>().ok()) {
            Some(p) => p,
            None => {
                eprintln!("usage: pilot-brain [--port N]");
                std::process::exit(2);
            }
        },
        None => 8765,
    };
    let listener = match pilot_brain::server::bind(port).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("pilot-brain: cannot listen on 127.0.0.1:{port}: {e}");
            std::process::exit(1);
        }
    };
    let addr = listener.local_addr().expect("a bound address");
    println!(
        "pilot-brain: listening on ws://{addr}{} (dry-run, fake:demo)",
        freefall_protocol::SESSION_PATH
    );
    if let Err(e) = pilot_brain::server::serve(listener, Arc::new(Scripted::demo())).await {
        eprintln!("pilot-brain: {e}");
        std::process::exit(1);
    }
}
