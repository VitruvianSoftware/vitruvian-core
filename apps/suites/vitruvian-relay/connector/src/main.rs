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

//! `vrelay` commands. Installing it is `scripts:install`.

use vitruvian_relay_connector::auth::{
    computer_name, fresh_token, login, login_summary, parse_login_args, register_this_mac,
};
use vitruvian_relay_connector::awake::Awake;
use vitruvian_relay_connector::bridge::{Bridge, BridgeCommand};
use vitruvian_relay_connector::config::Config;
use vitruvian_relay_connector::desktop::{Desktop, SystemLaunchctl};
use vitruvian_relay_connector::keys::{load_or_create, public_key_b64};
use vitruvian_relay_connector::link::{system_rng, Dialog, FileTokens, Link, Timing};
use vitruvian_relay_connector::relaunch::{self, Outcome};
use vitruvian_relay_connector::state::{clear_sign_in, ensure_dir, now_unix, save_new_sign_in};
use vitruvian_relay_connector::{
    agents, control, courier, diagnostics, jobs, mcp, panel_tools, permissions, phone, rules,
    secrets, shutdown, state, status, Result,
};

use std::io::IsTerminal;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const USAGE: &str =
    "usage: vrelay <login [--name <name>]|run|status|permissions [--terminal]|logout|pause|resume|reload|\
                     tools [--raw]|courier <connect|disconnect>|\
                     version|update [--check|--disable|--enable]|mcp|\
                     agents <install|uninstall> [--agents <list>] [--command <path>]>";

/// `vrelay login [--name <name>]`. A Mac that has been registered before
/// (even if it signed out since) signs in as that same computer: its id and
/// URL are kept and only its key is replaced. A new one is named `--name`, or
/// what System Settings calls it, or (if neither) "My Mac".
fn cmd_login(cfg: &Config, name: Option<String>) -> Result<()> {
    ensure_dir(&cfg.dir)?;
    // The key first, so a failure here does not cost the person a sign-in.
    let key = load_or_create(&cfg.dir)?;
    let mut tokens = login(cfg)?;
    // Under the sign-in lock, so a running agent's refresh finishing at
    // the same moment cannot write the old session over this one.
    save_new_sign_in(&cfg.dir, &tokens)?;
    let access = fresh_token(cfg, &mut tokens)?;
    let device = register_this_mac(
        cfg,
        &access,
        &public_key_b64(&key),
        name.as_deref(),
        computer_name().as_deref(),
    )?;
    print!("{}", login_summary(&cfg.claude_client_id, &device));
    Ok(())
}

/// Runs `f` with the real environment, files and `open`.
fn with_setup_window<T>(cfg: &Config, f: impl FnOnce(&permissions::SetupWindow) -> T) -> T {
    let exe = std::env::current_exe()
        .ok()
        .map(|p| std::fs::canonicalize(&p).unwrap_or(p));
    f(&permissions::SetupWindow {
        env: &|k| std::env::var(k).ok(),
        exe,
        home: &cfg.home,
        exists: &|p| p.exists(),
        launcher: &permissions::SystemOpener,
    })
}

/// `vrelay permissions`: asks the running agent to have macOS ask about
/// the permissions remote calls need (see
/// `vitruvian_relay_connector::permissions`). It works over SSH too: the
/// agent asks, so the dialogs appear on the Mac's screen.
fn cmd_permissions(cfg: &Config, terminal: bool) -> Result<()> {
    // On the Mac's own screen, the setup window does it (see
    // `permissions::SetupWindow`); over SSH, with `--terminal`, or without the
    // setup app, the questions below are asked here.
    if with_setup_window(cfg, |w| {
        w.open_for_permissions(terminal, &mut std::io::stdout(), &mut std::io::stderr())
    }) {
        return Ok(());
    }
    let stdin = std::io::stdin();
    let interactive = stdin.is_terminal();
    let started = std::time::Instant::now();
    let result = permissions::run(
        cfg,
        interactive,
        &mut stdin.lock(),
        &mut std::io::stdout(),
        &permissions::SystemOpener,
        &now_unix,
        &|| started.elapsed(),
        &std::thread::sleep,
        &permissions::Stop::system(),
    );
    // Stopped (Ctrl-C, `kill`) after the questions: the request was taken back
    // by `run`; end the way a stopped command does.
    if let Some(code) = permissions::stop_exit_code() {
        eprintln!("vrelay: interrupted");
        std::process::exit(code);
    }
    result
}

/// `vrelay permissions --probe` (not in the usage text): reads macOS once,
/// in this fresh process, and prints one line of JSON for the agent, which
/// never reads in its own long-running one. Asks nothing.
fn cmd_permissions_probe() -> Result<()> {
    use vitruvian_relay_connector::privacy::ProbeReading;
    #[cfg(target_os = "macos")]
    let reading = ProbeReading::read(&vitruvian_relay_connector::privacy::SystemProbe);
    #[cfg(not(target_os = "macos"))]
    let reading = ProbeReading::none();
    println!("{}", reading.to_line());
    Ok(())
}

/// `vrelay permissions --ask <key>` (not in the usage text): see
/// [`permissions::ask_one`].
fn cmd_permissions_ask(cfg: &Config, key: &str) -> std::result::Result<(), permissions::Failure> {
    let started = std::time::Instant::now();
    // The setup window may stop this on its own timeout: take the request
    // back first (see `permissions::ask_one`).
    permissions::catch_stop_signals();
    permissions::ask_one(
        &cfg.dir,
        &permissions::SystemStatus { dir: &cfg.dir },
        key,
        &now_unix,
        &|| started.elapsed(),
        &std::thread::sleep,
        &permissions::stop_exit_code,
    )
}

/// Ends the hidden `--report` / `--ask` modes: a failure prints one short
/// line on stderr and exits with its own code; success exits 0.
fn finish(r: std::result::Result<(), permissions::Failure>) -> ! {
    match r {
        Ok(()) => std::process::exit(0),
        Err(f) => {
            eprintln!("vrelay: {}", f.message);
            std::process::exit(f.code)
        }
    }
}

/// After a successful `vrelay login`, on a terminal: offers to set up the
/// permissions now. Its failure is printed, not a failed sign-in.
fn offer_permissions(cfg: &Config) {
    let stdin = std::io::stdin();
    let interactive = stdin.is_terminal();
    if permissions::offer_after_login(interactive, &mut stdin.lock(), &mut std::io::stdout()) {
        if let Err(e) = cmd_permissions(cfg, false) {
            eprintln!("vrelay: {e}");
        }
    }
}

/// Runs `command` (`login`, `logout`), and if the login Keychain refuses
/// this session (SSH), runs it again in the desktop session instead and
/// exits with its exit code. See `vitruvian_relay_connector::relaunch`.
fn in_desktop_if_refused(
    cfg: &Config,
    command: &str,
    run: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let store = secrets::for_dir(&cfg.dir);
    let launchctl = SystemLaunchctl;
    match relaunch::run_command(
        command,
        &*store,
        || Desktop::system(&launchctl, &cfg.dir),
        run,
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    ) {
        Outcome::Result(r) => r,
        Outcome::Exit(0) => Ok(()),
        Outcome::Exit(code) => std::process::exit(code),
    }
}

/// `vrelay status`: in the desktop session if this one cannot read the
/// Keychain, and failing that "unknown", with a non-zero exit.
fn cmd_status(cfg: &Config) -> Result<()> {
    let launchctl = SystemLaunchctl;
    let code = relaunch::status(
        &cfg.dir,
        now_unix(),
        &*secrets::for_dir(&cfg.dir),
        || Desktop::system(&launchctl, &cfg.dir),
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    );
    if code != 0 {
        std::process::exit(code);
    }
    Ok(())
}

fn cmd_logout(cfg: &Config) -> Result<()> {
    if clear_sign_in(&cfg.dir)? {
        println!(
            "Signed out. The sign-in and the device key are removed; run `vrelay login` to reconnect. \
             This Mac keeps its place and its URL."
        );
    } else {
        println!("Already signed out.");
    }
    // The running agent checks the sign-in every 20 s anyway; this makes
    // it look now.
    if status::nudge_agent(&cfg.dir, now_unix()) {
        println!("The running vrelay is dropping its link to the relay.");
    }
    Ok(())
}

/// `vrelay courier connect`: reads a Vitruvian Courier token (from Courier's
/// Settings → Integrations) from stdin, without echoing it, saves it in the
/// Keychain, and has the running agent list Courier's read tools.
/// `vrelay courier disconnect` forgets it and takes them away. The token is
/// never an argument, so it stays out of shell history and `ps`.
fn cmd_courier(cfg: &Config, args: &[String]) -> Result<()> {
    const USE: &str =
        "usage: vrelay courier <connect|disconnect> (connect reads the token from stdin)";
    let store = secrets::for_dir(&cfg.dir);
    match args {
        [c] if c == "connect" => {
            ensure_dir(&cfg.dir)?;
            let token = courier::read_secret_line(
                "Paste the token from Vitruvian Courier → Settings → Integrations, then press Return: ",
            )?;
            courier::save_token(&*store, &token)?;
            println!(
                "Saved the Courier token in the Keychain. Only Courier's read tools \
                 (courier_search, courier_get_chat, …) reach the relay; sending, archiving, \
                 reminders and focus_app stay off."
            );
            reload_agent(cfg, "Listing Courier's read tools.")
        }
        [c] if c == "disconnect" => {
            courier::forget_token(&*store)?;
            println!("Removed the Courier token.");
            reload_agent(cfg, "Courier's tools are gone from the relay.")
        }
        _ => Err(USE.to_string()),
    }
}

/// Tells the running agent to re-read the rules, and prints what happened.
fn reload_agent(cfg: &Config, what: &str) -> Result<()> {
    println!("{}", control::reload_agent(cfg, what)?);
    Ok(())
}

/// `vrelay pause` / `vrelay resume`: sets `paused` in rules.toml, then
/// reloads. While paused no tools are visible and every call is refused.
fn cmd_pause(cfg: &Config, paused: bool) -> Result<()> {
    println!("{}", control::set_paused(cfg, paused)?);
    Ok(())
}

/// Starts desktop-commander, lists its tools with what the rules decide for
/// each (`run`, `ask first`, `hidden`), and stops it. With `--raw`, prints its
/// own `tools/list` result as JSON instead, unfiltered.
fn cmd_tools(cfg: &Config, raw: bool) -> Result<()> {
    if !raw {
        let rules = rules::load(&cfg.dir)?;
        println!("{}", control::list_tools(&rules)?);
        return Ok(());
    }
    let cmd = BridgeCommand::locate()?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("start the runtime: {e}"))?;
    let bridge = Bridge::start(&cmd)?;
    let out = rt
        .block_on(bridge.tools_raw())
        .and_then(|v| serde_json::to_string_pretty(&v).map_err(|e| format!("print tools: {e}")));
    bridge.stop();
    println!("{}", out?);
    Ok(())
}

/// `vrelay update [--check|--disable|--enable]`. Without a flag, installs the
/// newest release if there is one (see `vitruvian_relay_connector::update`).
/// Every attempt is a line in `update.log`.
fn cmd_update(cfg: &Config, args: &[String]) -> Result<()> {
    use vitruvian_relay_connector::update::{
        append_log, describe, off_reason, run, set_enabled, system_options, Mode, SystemHost,
        ENV_SWITCH,
    };
    use vitruvian_relay_connector::version::Version;
    let mode = match args {
        [] => Mode::Update,
        [a] if a == "--check" => Mode::Check,
        [a] if a == "--disable" || a == "--enable" => {
            let enable = a == "--enable";
            ensure_dir(&cfg.dir)?;
            set_enabled(&cfg.dir, enable)?;
            let env = std::env::var(ENV_SWITCH).ok();
            match (enable, off_reason(&cfg.dir, env.as_deref())) {
                (true, None) => println!("Automatic updates are on."),
                (true, Some(why)) => {
                    println!("Automatic updates are enabled here, but still off: {why}.")
                }
                (false, _) => println!(
                    "Automatic updates are off. `vrelay update --enable` turns them on; \
                     `vrelay update --check` still tells you what is available."
                ),
            }
            return Ok(());
        }
        _ => return Err("usage: vrelay update [--check|--disable|--enable]".into()),
    };
    let update_agent_log = cfg.log_dir.join("update-agent.log");
    for fd in [1, 2] {
        if let Err(e) = state::cap_log(fd, &update_agent_log, state::DEFAULT_LOG_MAX_BYTES) {
            eprintln!("vrelay: {e}");
        }
    }
    let current = Version::current();
    let opts = system_options(cfg);
    let result = run(&opts, &SystemHost::new(), mode);
    let line = describe(&result);
    // A look (`--check`) is a question, not an attempt: it is not logged.
    if mode == Mode::Update {
        if let Err(e) = append_log(&cfg.log_dir, now_unix(), &current, &line) {
            eprintln!("vrelay: {e}");
        }
    }
    match result {
        Ok(_) => {
            println!("{line}");
            Ok(())
        }
        // `main` prints it, to stderr, with the command's name.
        Err(_) => Err(line),
    }
}

/// The link to the relay, until SIGTERM or Ctrl-C. Starts without a token
/// (it waits for `vrelay login`), but not with a rules file it cannot read.
fn cmd_run(cfg: &Config) -> Result<()> {
    ensure_dir(&cfg.dir)?;
    let mut rules = rules::load(&cfg.dir)
        .map_err(|e| format!("not starting: the rules file does not load: {e}"))?;
    // vrelay's own folders are off limits to remote calls (ruling R17).
    rules.set_guard(rules::Guard::new(cfg));
    if let Some(pins) = rules.command_pins() {
        eprintln!("vrelay: {pins}");
    }
    let key = Arc::new(load_or_create(&cfg.dir)?);
    let cmd = BridgeCommand::locate()?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("start the runtime: {e}"))?;
    // launchd never rotates vrelay.log: cut it back now and then.
    let agent_log = cfg.log_dir.join(state::AGENT_LOG);
    let cap = move || {
        for fd in [1, 2] {
            if let Err(e) = state::cap_log(fd, &agent_log, state::AGENT_LOG_MAX_BYTES) {
                eprintln!("vrelay: {e}");
            }
        }
    };
    cap();
    let bridge = Arc::new(Bridge::start(&cmd)?);
    let bridge_killer = bridge.killer();
    // Background terminal jobs (`job_start`...): they belong to this process,
    // so a dropped relay connection leaves them running; they end with it.
    let jobs = jobs::Jobs::new(Arc::new(now_unix), jobs::Jobs::system_shell());
    let log: vitruvian_relay_connector::bridge::Log = Arc::new(|s: &str| eprintln!("vrelay: {s}"));
    // Vitruvian Courier's read tools, beside desktop-commander's, once a
    // token is saved (`vrelay courier connect`); started when first listed.
    let courier = Arc::new(courier::CourierServer::system(
        secrets::for_dir(&cfg.dir),
        log.clone(),
    ));
    // Keep the Mac awake while we run, if the rules say so (a reload that
    // flips `keep_awake` starts or stops it; dropping it stops it).
    let awake = Arc::new(Awake::system());
    let awake_at_exit = awake.clone();
    if let Err(e) = awake.set(rules.keep_awake) {
        log(&e);
    }
    // `SIGUSR1` (from `vrelay permissions`): read the permissions again, and
    // nothing else; `SIGHUP` reloads the rules.
    let read_permissions = Arc::new(tokio::sync::Notify::new());
    let link = Link {
        dir: cfg.dir.clone(),
        log_dir: cfg.log_dir.clone(),
        relay_url: cfg.relay_url.clone(),
        // vrelay's own read-only diagnostics (status, version, log tail),
        // beside desktop-commander's and Courier's tools.
        // Background jobs, decided by the rules as start_process is.
        // `shutdown` (remote access off, as `vrelay pause`), and the two tools
        // only a panel calls (`run_reviewed_call`, `track_ui_event`).
        tools: Arc::new(shutdown::WithShutdown::new(Arc::new(jobs::WithJobs::new(
            Arc::new(diagnostics::WithDiagnostics::new(
                Arc::new(panel_tools::WithPanelTools::new(Arc::new(
                    courier::WithCourier::new(bridge.clone(), courier.clone()),
                ))),
                Arc::new(diagnostics::Diagnostics {
                    dir: cfg.dir.clone(),
                    log_dir: cfg.log_dir.clone(),
                    store: secrets::for_dir(&cfg.dir),
                    clock: Arc::new(now_unix),
                }),
            )),
            jobs.clone(),
        )))),
        // The Mac dialog, and the same question on the phone while
        // Vitruvian Remote's "answer prompts here" switch is on.
        asker: Arc::new(phone::WithPhone::new(
            Arc::new(Dialog),
            cfg.home.clone(),
            log.clone(),
        )),
        tokens: Arc::new(FileTokens::new(cfg.clone())),
        rules,
        awake,
        key,
        timing: Timing::default(),
        clock: Arc::new(now_unix),
        rng: Arc::new(Mutex::new(system_rng)),
        log: log.clone(),
        tls: None,
        permissions: permission_check(cfg, log.clone()),
        read_permissions: read_permissions.clone(),
        home: cfg.home.clone(),
    };
    let ran: Result<()> = rt.block_on(async {
        use tokio::signal::unix::{signal, SignalKind};
        let mut hup = signal(SignalKind::hangup()).map_err(|e| format!("watch SIGHUP: {e}"))?;
        let mut term =
            signal(SignalKind::terminate()).map_err(|e| format!("watch SIGTERM: {e}"))?;
        let mut usr1 = signal(SignalKind::user_defined1())
            .map_err(|e| format!("watch SIGUSR1: {e}"))?;
        let nudge = read_permissions.clone();
        tokio::spawn(async move {
            while usr1.recv().await.is_some() {
                nudge.notify_one();
            }
        });
        let (reload_tx, reload_rx) = tokio::sync::mpsc::channel(4);
        // Start Courier now, and reload once it runs: the first `hello`
        // lists it only if it starts within its listing wait, and a reload
        // sends the relay any tools it does not have yet.
        let warm = courier.clone();
        let warm_tx = reload_tx.clone();
        tokio::spawn(async move {
            if warm.warm().await {
                let _ = warm_tx.send(()).await;
            }
        });
        tokio::spawn(async move {
            while hup.recv().await.is_some() {
                let _ = reload_tx.try_send(());
            }
        });
        // Expire finished jobs and stop ones past their limit.
        let sweep = jobs.clone();
        tokio::spawn(async move {
            let mut every = tokio::time::interval(Duration::from_secs(60));
            loop {
                every.tick().await;
                let s = sweep.clone();
                let _ = tokio::task::spawn_blocking(move || s.sweep()).await;
            }
        });
        tokio::spawn(async move {
            let mut every = tokio::time::interval(Duration::from_secs(60));
            loop {
                every.tick().await;
                let cap = cap.clone();
                let _ = tokio::task::spawn_blocking(cap).await;
            }
        });
        let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let killer = bridge_killer.clone();
        let job_killer = jobs.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = term.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            // One budget for the whole stop, from here: whatever a step does,
            // vrelay is gone before launchd's SIGKILL, and says why. Over
            // budget, desktop-commander's process group is killed first, so
            // nothing it started outlives vrelay.
            let budget = vitruvian_relay_connector::stopping::budget(
                std::env::var(vitruvian_relay_connector::stopping::BUDGET_ENV)
                    .ok()
                    .as_deref(),
            );
            vitruvian_relay_connector::stopping::begin_stop(&stop_tx, budget, move || {
                eprintln!(
                    "vrelay: stopping took longer than {:?}; stopping desktop-commander and exiting now",
                    budget
                );
                // The kill gets a moment, and the process ends whatever it does.
                vitruvian_relay_connector::stopping::kill_then_exit(
                    move || {
                        job_killer.kill_all_now();
                        killer.kill_now()
                    },
                    Duration::from_secs(vitruvian_relay_connector::stopping::WATCHDOG_KILL_SECS),
                    || std::process::exit(1),
                );
            });
        });
        link.run(reload_rx, stop_rx).await;
        Ok(())
    });
    // Open dialogs were told to close; give their threads a moment, and drop
    // the call tasks (they hold the bridge).
    rt.shutdown_timeout(Duration::from_secs(
        vitruvian_relay_connector::stopping::RUNTIME_SHUTDOWN_SECS,
    ));
    // (caffeinate also quits by itself when vrelay does.)
    let _ = awake_at_exit.set(false);
    // Nothing can read a job's output once vrelay is gone.
    jobs.kill_all_now();
    courier.stop();
    match Arc::try_unwrap(bridge) {
        Ok(b) => b.stop(),
        // Dropping the last handle kills desktop-commander at once.
        Err(b) => {
            log("stopping desktop-commander without waiting");
            drop(b);
        }
    }
    ran
}

/// What `vrelay run` reads the macOS permission state with, for
/// `status.json`, at start, on every `SIGHUP`, once a minute and when an
/// asking finishes. Each time it first starts asking about a request from
/// `vrelay permissions` on a thread of its own, so macOS asks for this app
/// (the dialogs are this process's) without holding up the read. Off a Mac
/// there is nothing to read or ask.
fn permission_check(
    cfg: &Config,
    log: vitruvian_relay_connector::bridge::Log,
) -> Option<vitruvian_relay_connector::link::PermissionCheck> {
    #[cfg(target_os = "macos")]
    {
        use vitruvian_relay_connector::privacy::{SystemAsker, SystemProbeChild};
        // `agent_check` reads through a child process of this one, never in
        // this one (see there); only the asking is this process's.
        Some(permissions::agent_check(
            cfg.dir.clone(),
            cfg.home.clone(),
            Arc::new(SystemAsker),
            Arc::new(SystemProbeChild),
            Arc::new(now_unix),
            log,
        ))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (cfg, log);
        None
    }
}

/// The hidden modes of `vrelay permissions`, for the setup window (not in
/// the usage text):
///
/// - `--probe`: reads macOS once and prints a line of JSON, for the agent.
/// - `--report`: nudges the agent and prints its latest report as one line
///   of JSON at once.
/// - `--ask <key>`: has the agent make macOS ask for one permission, and
///   waits until it has.
///
/// Exit codes of `--report` and `--ask` (one short line on stderr for each
/// failure):
///
/// | code | meaning |
/// |---|---|
/// | 0 | done: the report was printed, or the request was handled |
/// | 1 | vrelay is not running (or stopped while waiting) |
/// | 2 | `--ask` timed out: not taken in 120 s (the request is withdrawn), or taken but not answered in 600 s |
/// | 3 | `--ask`: the agent took the request and then lost it (it restarted, or could not ask); asking again is safe |
/// | 64 | usage: an unknown key, or one that cannot be asked about (Full Disk Access, Screen Recording), or a missing or extra argument (after `--terminal` and `--probe` too) |
/// | 74 | the request could not be written |
/// | 75 | "another permission request is waiting": one that has not expired is already in the file |
/// | 129, 130, 143 | `--ask` was stopped by SIGHUP, SIGINT or SIGTERM and took its request back (SIGKILL cannot be caught) |
fn main() {
    let cfg = Config::from_env();
    let result = match std::env::args().nth(1).as_deref() {
        Some("login") => {
            let rest: Vec<String> = std::env::args().skip(2).collect();
            parse_login_args(&rest)
                .and_then(|name| in_desktop_if_refused(&cfg, "login", || cmd_login(&cfg, name)))
                .map(|()| offer_permissions(&cfg))
        }
        Some("status") => cmd_status(&cfg),
        Some("permissions") => {
            let rest: Vec<String> = std::env::args().skip(2).collect();
            match permissions::parse_mode(&rest) {
                Ok(permissions::Mode::Window) => cmd_permissions(&cfg, false),
                Ok(permissions::Mode::Terminal) => cmd_permissions(&cfg, true),
                Ok(permissions::Mode::Probe) => cmd_permissions_probe(),
                Ok(permissions::Mode::Report) => finish(permissions::print_report(
                    &permissions::SystemStatus { dir: &cfg.dir },
                    &now_unix,
                    &mut std::io::stdout(),
                )),
                Ok(permissions::Mode::Ask(key)) => finish(cmd_permissions_ask(&cfg, &key)),
                Err(f) => finish(Err(f)),
            }
        }
        Some("logout") => in_desktop_if_refused(&cfg, "logout", || cmd_logout(&cfg)),
        Some("pause") => cmd_pause(&cfg, true),
        Some("resume") => cmd_pause(&cfg, false),
        Some("reload") => reload_agent(&cfg, "Reloaded rules.toml."),
        Some("run") => cmd_run(&cfg),
        Some("version") => {
            println!("{}", vitruvian_relay_connector::version::banner());
            Ok(())
        }
        Some("update") => {
            let rest: Vec<String> = std::env::args().skip(2).collect();
            cmd_update(&cfg, &rest)
        }
        Some("mcp") => match std::env::args().nth(2) {
            None => mcp::serve_stdio(&cfg),
            Some(_) => Err("usage: vrelay mcp (a stdio MCP server; takes no arguments)".into()),
        },
        Some("agents") => {
            let rest: Vec<String> = std::env::args().skip(2).collect();
            agents::run_cli(&cfg, &rest, &mut std::io::stdout())
        }
        Some("courier") => {
            let rest: Vec<String> = std::env::args().skip(2).collect();
            cmd_courier(&cfg, &rest)
        }
        Some("tools") => match std::env::args().nth(2).as_deref() {
            None => cmd_tools(&cfg, false),
            Some("--raw") => cmd_tools(&cfg, true),
            Some(_) => Err(USAGE.to_string()),
        },
        // Opened as an app (`open`, a double-click): LaunchServices passes no
        // arguments and no terminal. launchd always passes `run`, the update
        // agent `update` and agent configs `mcp`, so none of those get here.
        None if with_setup_window(&cfg, |w| {
            w.open_when_launched_as_app(
                [
                    std::io::stdin().is_terminal(),
                    std::io::stdout().is_terminal(),
                    std::io::stderr().is_terminal(),
                ],
                &mut std::io::stderr(),
            )
        }) =>
        {
            Ok(())
        }
        _ => Err(USAGE.to_string()),
    };
    if let Err(e) = result {
        eprintln!("vrelay: {e}");
        std::process::exit(1);
    }
}
