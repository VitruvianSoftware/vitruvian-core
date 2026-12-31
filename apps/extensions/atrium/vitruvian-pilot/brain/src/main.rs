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
//!
//! The app that starts the brain may hand it a fresh token in
//! `FREEFALL_OWNER_TOKEN` (see `owner`): the brain then serves that app only,
//! and only that app may turn confirmations off for its session.
//! `FREEFALL_CONFIRMATIONS=false` turns them off for every session.
//!
//! Live mode (one always-on realtime session, voice and screen, whose
//! function calls run as command lines through the same safety gate) is
//! off unless a provider is set: `--live SPEC` or `FREEFALL_LIVE`
//! (`gemini-live:gemini-live-1`, `openai-realtime:gpt-realtime-2.1`,
//! `qwen:...`, `fake:fixture`), its key read from `GEMINI_API_KEY`,
//! `OPENAI_API_KEY` or `DASHSCOPE_API_KEY`. The app that started the brain
//! may name the user's own choice in `live.start`. `--grounder SPEC` (or
//! `FREEFALL_GROUNDER`) finds what the accessibility table does not name;
//! `FREEFALL_LIVE_SILENCE_MS` is the end-of-speech silence (300 ms).
//!
//! The brain also opens Freefall's owner-only control channel
//! (`~/.freefall/control-<port>.sock`, see `control`), which
//! `pilot-brain mcp` (an MCP server on stdio, see `mcp`) reaches so other
//! agents can watch the screen and start tasks in the app's session.

use std::sync::Arc;

use pilot_brain::app_notes::{self, AppNotes};
use pilot_brain::planner::{Planner, Scripted};
use pilot_brain::providers::{Env, Model};

const USAGE: &str = "usage: pilot-brain [--port N] [--provider VENDOR:MODEL] [--coordinates auto|pixels|norm1000] [--decider SPEC] [--live SPEC] [--grounder SPEC]\n       pilot-brain notes [--json] [list | add APP TEXT | remove APP | clear]\n       pilot-brain image models --provider <gemini|ollama|omlx|openrouter|openai|custom> [--base-url <url>]\n       pilot-brain image generate --provider <gemini|openai|openrouter|ollama|omlx|custom> [--model <id>] [--base-url <url>] --prompt <text> --out <path>\n       pilot-brain mcp";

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

/// `exit_with_app`: the app that started the brain keeps its stdin open;
/// when the app goes away (even a crash or a force quit) stdin closes and the
/// brain exits with it, so a brain with stale keys never outlives the app.
fn exit_with_app() {
    std::thread::Builder::new()
        .name("exit-with-app".into())
        .spawn(|| {
            use std::io::Read;
            let mut buf = [0u8; 4096];
            let mut stdin = std::io::stdin();
            while matches!(stdin.read(&mut buf), Ok(n) if n > 0) {}
            std::process::exit(0);
        })
        .expect("a thread to watch the app");
}

fn main() {
    // Taken out of the environment before any other thread starts, so
    // nothing the brain starts inherits it; never logged.
    let owner = pilot_brain::owner::take_token(|k| {
        let token = std::env::var(k).ok();
        // SAFETY: the first thing main does, while this is the only thread.
        unsafe { std::env::remove_var(k) };
        token
    });
    // `pilot-brain mcp`: the MCP server on stdio, a client of the running
    // brain's control channel. It plans nothing and holds no token.
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        if std::env::args().nth(2).is_some() {
            eprintln!("usage: pilot-brain mcp");
            std::process::exit(2);
        }
        let bridge = Arc::new(pilot_brain::mcp::SocketBridge::from_env());
        if let Err(e) = pilot_brain::mcp::serve_stdio(bridge) {
            eprintln!(
                "{}",
                pilot_brain::typed_text::scrub(&format!("pilot-brain mcp: {e}"))
            );
            std::process::exit(1);
        }
        return;
    }
    // `pilot-brain image models|generate`: companion image discovery and generation.
    if std::env::args().nth(1).as_deref() == Some("image") {
        let args: Vec<String> = std::env::args().skip(2).collect();
        let out = pilot_brain::image_gen::run_cli(&args, &Env::from_process());
        print!("{}", out.stdout);
        eprint!("{}", pilot_brain::typed_text::scrub(&out.stderr));
        std::process::exit(out.code);
    }
    // Started by an app (`FREEFALL_EXIT_WITH_APP=1`): exit when it goes away.
    if std::env::var("FREEFALL_EXIT_WITH_APP").as_deref() == Ok("1") {
        exit_with_app();
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a Tokio runtime");
    runtime.block_on(run(owner));
}

async fn run(owner: Option<String>) {
    let args: Vec<String> = std::env::args().collect();
    let data_dir = match app_notes::data_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!(
                "{}",
                pilot_brain::typed_text::scrub(&format!("pilot-brain: {e}"))
            );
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
        print!("{}", pilot_brain::typed_text::scrub(&out.stdout));
        eprint!("{}", pilot_brain::typed_text::scrub(&out.stderr));
        std::process::exit(out.code);
    }
    // `pilot-brain chatgpt status|login`: the panel's ChatGPT plan checks.
    // status prints one JSON line; login runs Codex's own sign-in.
    if args.get(1).map(String::as_str) == Some("chatgpt") {
        let env = Env::from_process();
        match args.get(2).map(String::as_str) {
            Some("status") => {
                println!("{}", pilot_brain::providers::harness::chatgpt_status(&env));
                std::process::exit(0);
            }
            Some("login") => match pilot_brain::providers::harness::chatgpt_login(&env) {
                Ok(()) => std::process::exit(0),
                Err(e) => {
                    eprintln!("{}", pilot_brain::typed_text::scrub(&e));
                    std::process::exit(1);
                }
            },
            _ => {
                eprintln!("usage: pilot-brain chatgpt status|login");
                std::process::exit(2);
            }
        }
    }
    // `pilot-brain ask <provider spec> <text>`: one model call, its reply
    // printed. Checks a model or harness by hand (and its sandbox).
    if args.get(1).map(String::as_str) == Some("ask") {
        let (Some(spec), Some(text)) = (args.get(2), args.get(3)) else {
            eprintln!("usage: pilot-brain ask <provider spec> <text>");
            std::process::exit(2);
        };
        let reply = Model::from_spec(spec, &Env::from_process()).and_then(|m| {
            m.plan(&pilot_brain::planner::ModelCall {
                messages: vec![pilot_brain::planner::Message {
                    role: "user",
                    content: text.clone(),
                }],
                images: vec![],
            })
        });
        match reply {
            Ok(r) => println!("{}", pilot_brain::typed_text::scrub(&r)),
            Err(e) => {
                eprintln!("{}", pilot_brain::typed_text::scrub(&e));
                std::process::exit(1);
            }
        }
        std::process::exit(0);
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
                eprintln!(
                    "{}",
                    pilot_brain::typed_text::scrub(&format!("pilot-brain: {e}"))
                );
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
                eprintln!(
                    "{}",
                    pilot_brain::typed_text::scrub(&format!("pilot-brain: {e}"))
                );
                std::process::exit(2);
            }
        };
    let pointer = match pilot_brain::point::from_env(|k| std::env::var(k).ok()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!(
                "{}",
                pilot_brain::typed_text::scrub(&format!("pilot-brain: {}", e.0))
            );
            std::process::exit(2);
        }
    };
    let listener = match pilot_brain::server::bind(port).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!(
                "{}",
                pilot_brain::typed_text::scrub(&format!(
                    "pilot-brain: cannot listen on 127.0.0.1:{port}: {e}"
                ))
            );
            std::process::exit(1);
        }
    };
    let addr = listener.local_addr().expect("a bound address");
    // Python's bool settings from the environment (config.py `_coerce`).
    let confirmations = pilot_brain::server::confirmations_from(
        std::env::var_os("FREEFALL_CONFIRMATIONS").as_deref(),
    );
    let drive_allowed = pilot_brain::server::drive_allowed_from(
        std::env::var_os("FREEFALL_DRIVE_ALLOWED").as_deref(),
    );
    let live = pilot_brain::live::LiveSettings {
        provider: pilot_brain::live::setting(
            value_of(&args, "--live")
                .or_else(|| std::env::var("FREEFALL_LIVE").ok())
                .as_deref(),
        ),
        grounder: pilot_brain::live::setting(
            value_of(&args, "--grounder")
                .or_else(|| std::env::var("FREEFALL_GROUNDER").ok())
                .as_deref(),
        ),
        silence_ms: std::env::var("FREEFALL_LIVE_SILENCE_MS")
            .ok()
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|ms| (1..=10_000).contains(ms))
            .unwrap_or(300),
        env: Env::from_process(),
    };
    println!(
        "pilot-brain: listening on ws://{addr}{} ({}, decider {decider_spec}{}{}{}{})",
        freefall_protocol::SESSION_PATH,
        planner.provider(),
        if pointer.is_some() {
            ", pointer dexter"
        } else {
            ""
        },
        if owner.is_some() {
            ", the app's own"
        } else {
            ""
        },
        if confirmations {
            ""
        } else {
            ", confirmations off"
        },
        live.provider
            .as_deref()
            .map(|p| format!(", live {p}"))
            .unwrap_or_default()
    );
    // The owner-only control channel, named for the port asked for (as
    // Freefall names it): the app starts its brain with --port 0. Without
    // it the brain still serves the app; MCP clients get nothing.
    let hub = pilot_brain::control::Hub::new();
    match pilot_brain::control::default_dir()
        .and_then(|dir| pilot_brain::control::socket_path(&dir, port))
        .and_then(|path| pilot_brain::control::bind(&path).map(|l| (l, path)))
    {
        Ok((control, path)) => {
            println!("pilot-brain: MCP control on {}", path.display());
            tokio::spawn(pilot_brain::control::serve(control, hub.clone()));
        }
        Err(e) => eprintln!(
            "{}",
            pilot_brain::typed_text::scrub(&format!("pilot-brain: no MCP control channel: {e}"))
        ),
    }
    let options = pilot_brain::server::Options {
        notes: app_notes::enabled().then(|| AppNotes::in_data_dir(&data_dir)),
        pointer,
        owner: owner.map(|t| Arc::new(pilot_brain::owner::Owner::new(t))),
        confirmations,
        drive_allowed,
        // What session.created reports as speech-to-text: this brain
        // transcribes nothing (Pilot turns speech into text on the Mac).
        stt: value_of(&args, "--stt").unwrap_or_else(|| "none".into()),
        ask_every_action: std::env::var("FREEFALL_ASK_EVERY_ACTION").as_deref() == Ok("1"),
        numbers: std::env::var("FREEFALL_NUMBERS").as_deref() == Ok("1"),
        instant_languages: std::env::var("FREEFALL_INSTANT_LANGUAGES").as_deref() == Ok("1"),
        language: std::env::var("FREEFALL_STT_LANGUAGE")
            .ok()
            .filter(|l| pilot_brain::prompt::language_name(l).is_some()),
        hub: Some(hub),
        live,
        fastlane: pilot_brain::fastlane::FastLaneConfig::from_env(&Env::from_process()),
        workflows: pilot_brain::workflows::WorkflowCatalog::from_env(&Env::from_process()),
        telemetry: pilot_brain::telemetry::TelemetryConfig::from_env(&Env::from_process()),
    };
    if let Err(e) =
        pilot_brain::server::serve_configured(listener, planner, decider, &decider_spec, options)
            .await
    {
        eprintln!(
            "{}",
            pilot_brain::typed_text::scrub(&format!("pilot-brain: {e}"))
        );
        std::process::exit(1);
    }
}
