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

//! `pilot-brain [--port N] [--provider VENDOR:MODEL] [--coordinates SPACE]`: the Rust brain on
//! ws://127.0.0.1:N/v1/session (default 8765, Freefall's port), in dry-run
//! only. It plans with the model `--provider` names (`openai:...`,
//! `anthropic:...`, `gemini:...`, `openrouter:...`, `ollama:...` ...: see
//! `providers`), its key read from the vendor's usual variable, or with
//! Freefall's scripted demo model when none is named. `--coordinates pixels`
//! or `norm1000` says how the model writes X Y when its id does not
//! (Freefall's `coordinate_space` setting; default auto).

use std::sync::Arc;

use pilot_brain::planner::{Planner, Scripted};
use pilot_brain::providers::{Env, Model};

const USAGE: &str =
    "usage: pilot-brain [--port N] [--provider VENDOR:MODEL] [--coordinates auto|pixels|norm1000]";

/// The value after `flag`, if the flag is given; exits when it has none.
fn value_of(args: &[String], flag: &str) -> Option<String> {
    let i = args.iter().position(|a| a == flag)?;
    match args.get(i + 1) {
        Some(v) if !v.starts_with("--") => Some(v.clone()),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    }
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return;
    }
    let port = match value_of(&args, "--port").map(|p| p.parse::<u16>()) {
        None => 8765,
        Some(Ok(p)) => p,
        Some(Err(_)) => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    let planner: Arc<dyn Planner> = match value_of(&args, "--provider") {
        None => Arc::new(Scripted::demo()),
        Some(spec) => match Model::from_spec(&spec, &Env::from_process()).and_then(|m| {
            m.with_coordinates(&value_of(&args, "--coordinates").unwrap_or("auto".into()))
        }) {
            Ok(model) => Arc::new(model),
            Err(e) => {
                eprintln!("pilot-brain: {e}");
                std::process::exit(2);
            }
        },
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
        "pilot-brain: listening on ws://{addr}{} (dry-run, {})",
        freefall_protocol::SESSION_PATH,
        planner.provider()
    );
    if let Err(e) = pilot_brain::server::serve(listener, planner).await {
        eprintln!("pilot-brain: {e}");
        std::process::exit(1);
    }
}
