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
//! (Freefall's `coordinate_space` setting; default auto). `--decider SPEC`
//! scores each line's risk for the safety gate (`local`, `openai`,
//! `structured:<provider>`, `fake`; see `decide`): by default Freefall's
//! own, OpenAI's Decisions API, with a real model (with no OpenAI key every
//! call falls back to the offline check), and the fake one with the demo.
//!
//! The model also gets the user's per-app notes for the app in front, kept
//! in Freefall's own file (`~/.freefall/app-notes.json`, or under
//! `FREEFALL_DATA_DIR`), unless `FREEFALL_APP_NOTES` turns them off.
//! `pilot-brain notes [--json] [list | add APP TEXT | remove APP | clear]`
//! lists and changes them, as `freefall notes` does.

use std::sync::Arc;

use pilot_brain::app_notes::{self, AppNotes};
use pilot_brain::planner::{Planner, Scripted};
use pilot_brain::providers::{Env, Model};

const USAGE: &str = "usage: pilot-brain [--port N] [--provider VENDOR:MODEL] [--coordinates auto|pixels|norm1000] [--decider SPEC]\n       pilot-brain notes [--json] [list | add APP TEXT | remove APP | clear]";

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
    let data_dir = match app_notes::data_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("pilot-brain: {e}");
            std::process::exit(2);
        }
    };
    if args.get(1).map(String::as_str) == Some("notes") {
        let out = app_notes::notes_command(
            &args[2..],
            &AppNotes::in_data_dir(&data_dir),
            app_notes::enabled(),
            app_notes::running_apps,
        );
        print!("{}", out.stdout);
        eprint!("{}", out.stderr);
        std::process::exit(out.code);
    }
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
    let default_decider = if value_of(&args, "--provider").is_some() {
        "openai:gpt-6-luna"
    } else {
        "fake"
    };
    let decider_spec = value_of(&args, "--decider").unwrap_or(default_decider.into());
    let decider: Arc<dyn pilot_brain::decide::Decider> =
        match pilot_brain::decide::from_spec(&decider_spec, &Env::from_process()) {
            Ok(d) => Arc::from(d),
            Err(e) => {
                eprintln!("pilot-brain: {e}");
                std::process::exit(2);
            }
        };
    let pointer = match pilot_brain::point::from_env(|k| std::env::var(k).ok()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("pilot-brain: {}", e.0);
            std::process::exit(2);
        }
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
        "pilot-brain: listening on ws://{addr}{} (dry-run, {}, decider {decider_spec}{})",
        freefall_protocol::SESSION_PATH,
        planner.provider(),
        if pointer.is_some() {
            ", pointer dexter"
        } else {
            ""
        }
    );
    let notes = app_notes::enabled().then(|| AppNotes::in_data_dir(&data_dir));
    if let Err(e) = pilot_brain::server::serve_with_options(
        listener,
        planner,
        decider,
        &decider_spec,
        notes,
        pointer,
    )
    .await
    {
        eprintln!("pilot-brain: {e}");
        std::process::exit(1);
    }
}
