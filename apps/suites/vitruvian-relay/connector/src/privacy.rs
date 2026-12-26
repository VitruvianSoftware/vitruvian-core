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

//! The macOS permissions vrelay reports: the seven things a remote call is
//! most likely to run into (the three folders, Full Disk Access, AppleScript,
//! Accessibility and Screen Recording), what each is called, where it is in
//! System Settings, and how `vrelay status` prints them.
//!
//! The macOS calls themselves are in the shared `macos_permissions` crate
//! (packages/macos-permissions/rust). `vrelay run` reads them on a blocking
//! thread at start, on every `SIGHUP` and once a minute, and writes the
//! [`Report`] into `status.json` as `"permissions"`. Reading never opens a
//! dialog, and never happens in the agent's own process: each read runs a
//! short-lived child ([`ChildProbe`]).

pub use macos_permissions::State;

/// A state as the setup window's wire format spells it.
pub trait StateWire {
    /// `granted`, `denied`, `not_determined` or `unknown`.
    fn wire(self) -> &'static str;
}

impl StateWire for State {
    fn wire(self) -> &'static str {
        match self {
            State::Allowed => "granted",
            State::NotAllowed => "denied",
            State::NotAsked => "not_determined",
            State::Unknown => "unknown",
        }
    }
}
pub use macos_permissions::{
    state_from_ae_code as state_from_ae, state_from_preflight_code as state_from_preflight,
};

/// What Automation is checked against: System Events, which every Mac has
/// and which AppleScript that drives other apps goes through.
pub const APPLESCRIPT_TARGET: &str = "com.apple.systemevents";

const SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.security?";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Service {
    FullDiskAccess,
    Desktop,
    Documents,
    Downloads,
    AppleScript,
    Accessibility,
    ScreenRecording,
}

/// Every service, in the order they are printed.
pub const ALL: [Service; 7] = [
    Service::FullDiskAccess,
    Service::Desktop,
    Service::Documents,
    Service::Downloads,
    Service::AppleScript,
    Service::Accessibility,
    Service::ScreenRecording,
];

impl Service {
    /// The name in `status.json` and in a permission request.
    pub fn key(self) -> &'static str {
        match self {
            Service::FullDiskAccess => "full_disk_access",
            Service::Desktop => "desktop",
            Service::Documents => "documents",
            Service::Downloads => "downloads",
            Service::AppleScript => "applescript",
            Service::Accessibility => "accessibility",
            Service::ScreenRecording => "screen_recording",
        }
    }

    pub fn from_key(key: &str) -> Option<Service> {
        ALL.into_iter().find(|s| s.key() == key)
    }

    /// The name the setup window (its `MacPermission`) knows it by: the
    /// folders, and AppleScript as `automation`; the rest as in [`Service::key`].
    pub fn mac_permission_key(self) -> &'static str {
        match self {
            Service::Desktop => "desktop_folder",
            Service::Documents => "documents_folder",
            Service::Downloads => "downloads_folder",
            Service::AppleScript => "automation",
            Service::FullDiskAccess | Service::Accessibility | Service::ScreenRecording => {
                self.key()
            }
        }
    }

    /// The reverse of [`Service::mac_permission_key`]: `None` for a name
    /// that is not one of the seven.
    pub fn from_mac_permission_key(key: &str) -> Option<Service> {
        ALL.into_iter().find(|s| s.mac_permission_key() == key)
    }

    /// What a person reads.
    pub fn label(self) -> &'static str {
        match self {
            Service::FullDiskAccess => "Full Disk Access",
            Service::Desktop => "Desktop folder",
            Service::Documents => "Documents folder",
            Service::Downloads => "Downloads folder",
            Service::AppleScript => "Control other apps (AppleScript)",
            Service::Accessibility => "Accessibility (keys and clicks)",
            Service::ScreenRecording => "Screen Recording",
        }
    }

    /// TCC's name for it. AppleScript has none: it is Automation, read with
    /// an Apple Event check against System Events instead.
    pub fn tcc_service(self) -> Option<&'static str> {
        use macos_permissions::Service as Tcc;
        match self {
            Service::FullDiskAccess => Some(Tcc::FullDiskAccess.tcc_name()),
            Service::Desktop => Some(Tcc::DesktopFolder.tcc_name()),
            Service::Documents => Some(Tcc::DocumentsFolder.tcc_name()),
            Service::Downloads => Some(Tcc::DownloadsFolder.tcc_name()),
            Service::AppleScript => None,
            Service::Accessibility => Some(Tcc::Accessibility.tcc_name()),
            Service::ScreenRecording => Some(Tcc::ScreenCapture.tcc_name()),
        }
    }

    /// Its pane in System Settings → Privacy & Security.
    pub fn settings_url(self) -> String {
        let pane = match self {
            Service::FullDiskAccess => "Privacy_AllFiles",
            Service::Desktop | Service::Documents | Service::Downloads => "Privacy_FilesAndFolders",
            Service::AppleScript => "Privacy_Automation",
            Service::Accessibility => "Privacy_Accessibility",
            Service::ScreenRecording => "Privacy_ScreenCapture",
        };
        format!("{SETTINGS}{pane}")
    }

    fn is_folder(self) -> bool {
        matches!(
            self,
            Service::Desktop | Service::Documents | Service::Downloads
        )
    }
}

/// What the report says about AppleScript.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppleScriptAnswer {
    pub state: State,
    /// Not read just now: System Events was not running, so this is the last
    /// definite answer seen ([`AppleScriptMemory`]), which may be out of date.
    pub remembered: bool,
}

/// Where the answers come from: macOS ([`SystemProbe`]) or a test's fake.
pub trait Probe {
    /// `TCCAccessPreflight`'s code for this TCC service, or `None` if there
    /// is no answer.
    fn preflight(&self, tcc_service: &str) -> Option<i32>;
    /// Whether vrelay may drive System Events (Automation).
    fn applescript(&self) -> State;
    /// The raw code behind [`Probe::applescript`], when the call gave one:
    /// [`macos_permissions::AE_TARGET_NOT_RUNNING`] means System Events was
    /// not running, so there was no answer. `None` for a probe that has no
    /// codes.
    fn applescript_code(&self) -> Option<i32> {
        None
    }
    /// The state and its raw code from one call, so they always agree (a
    /// probe whose answer can change between two calls overrides this).
    fn applescript_reading(&self) -> (State, Option<i32>) {
        (self.applescript(), self.applescript_code())
    }
    /// What the report shows for AppleScript: the state, and whether it is a
    /// remembered one ([`RememberingProbe`]) and not a reading.
    fn applescript_answer(&self) -> AppleScriptAnswer {
        AppleScriptAnswer {
            state: self.applescript(),
            remembered: false,
        }
    }
    /// The path of the program macOS decides these for.
    fn responsible(&self) -> Option<String>;
}

/// macOS itself, through the `macos_permissions` crate. Read-only: none of
/// these open a dialog.
#[cfg(target_os = "macos")]
pub struct SystemProbe;

#[cfg(target_os = "macos")]
impl Probe for SystemProbe {
    /// With the crate's stand-ins for Accessibility and Screen Recording
    /// when TCC gives no answer (a yes counts, a no stays unknown).
    fn preflight(&self, tcc_service: &str) -> Option<i32> {
        macos_permissions::preflight_code(tcc_service)
    }
    fn applescript(&self) -> State {
        self.applescript_reading().0
    }
    fn applescript_code(&self) -> Option<i32> {
        self.applescript_reading().1
    }
    /// One Apple Event check, so the state is the code's.
    fn applescript_reading(&self) -> (State, Option<i32>) {
        let code = macos_permissions::automation_code(APPLESCRIPT_TARGET);
        (
            code.map_or(State::Unknown, macos_permissions::state_from_ae_code),
            code,
        )
    }
    fn responsible(&self) -> Option<String> {
        macos_permissions::responsible_path().map(|p| p.to_string_lossy().into_owned())
    }
}

/// One reading of every answer a [`Probe`] gives, as a short-lived
/// `vrelay permissions --probe` prints it (one line of JSON) and the agent
/// reads it back. The mapping to states stays in [`report`]: this holds raw
/// answers only.
///
/// The running agent never reads macOS itself: inside one long-running
/// process the answers stop changing after the first read (confirmed on a
/// Mac, 2026-12-11: the agent kept saying `not_asked` for folders the person
/// had allowed), while a fresh child process gets the current ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeReading {
    /// `TCCAccessPreflight`'s code for each TCC service name; `None` when the
    /// call gave none.
    pub preflight: std::collections::BTreeMap<String, Option<i32>>,
    pub applescript: State,
    /// The raw code behind `applescript` ([`Probe::applescript_code`]).
    pub applescript_code: Option<i32>,
    pub responsible: Option<String>,
}

impl ProbeReading {
    /// No answer to anything: every item reads as unknown.
    pub fn none() -> ProbeReading {
        ProbeReading {
            preflight: std::collections::BTreeMap::new(),
            applescript: State::Unknown,
            applescript_code: None,
            responsible: None,
        }
    }

    /// Asks `probe` once about every TCC service [`report`] needs.
    pub fn read(probe: &dyn Probe) -> ProbeReading {
        let (applescript, applescript_code) = probe.applescript_reading();
        ProbeReading {
            preflight: ALL
                .into_iter()
                .filter_map(Service::tcc_service)
                .map(|t| (t.to_string(), probe.preflight(t)))
                .collect(),
            applescript,
            applescript_code,
            responsible: probe.responsible(),
        }
    }

    /// The one line `vrelay permissions --probe` prints:
    /// `{"preflight": {"kTCCService…": 0, "…": null}, "applescript": "allowed",
    /// "responsible": "/path" | null}`.
    pub fn to_line(&self) -> String {
        serde_json::json!({
            "preflight": self.preflight,
            "applescript": self.applescript.key(),
            "applescript_code": self.applescript_code,
            "responsible": self.responsible,
        })
        .to_string()
    }

    /// The reverse of [`ProbeReading::to_line`]. `None` for anything that is
    /// not exactly that shape.
    pub fn parse(text: &str) -> Option<ProbeReading> {
        let v: serde_json::Value = serde_json::from_str(text.trim()).ok()?;
        let mut preflight = std::collections::BTreeMap::new();
        for (k, c) in v.get("preflight")?.as_object()? {
            let code = match c {
                serde_json::Value::Null => None,
                c => Some(i32::try_from(c.as_i64()?).ok()?),
            };
            preflight.insert(k.clone(), code);
        }
        let applescript = State::parse(v.get("applescript")?.as_str()?);
        // Absent (a reading from an older vrelay), null, or not a number: no
        // code. It only matters for -600, so a bad one costs nothing else.
        let applescript_code = v
            .get("applescript_code")
            .and_then(serde_json::Value::as_i64)
            .and_then(|c| i32::try_from(c).ok());
        let responsible = match v.get("responsible")? {
            serde_json::Value::Null => None,
            r => Some(r.as_str()?.to_string()),
        };
        Some(ProbeReading {
            preflight,
            applescript,
            applescript_code,
            responsible,
        })
    }
}

impl Probe for ProbeReading {
    fn preflight(&self, tcc_service: &str) -> Option<i32> {
        self.preflight.get(tcc_service).copied().flatten()
    }
    fn applescript(&self) -> State {
        self.applescript
    }
    fn applescript_code(&self) -> Option<i32> {
        self.applescript_code
    }
    fn responsible(&self) -> Option<String> {
        self.responsible.clone()
    }
}

/// How long the child of [`ChildProbe`] has to answer.
pub const PROBE_TIMEOUT_SECS: u64 = 30;

/// Runs the child that reads macOS once and returns what it printed, or why
/// it could not: [`SystemProbeChild`], or a test's fake.
pub trait ProbeChild: Send + Sync {
    fn run(&self) -> std::result::Result<String, String>;
}

/// `vrelay permissions --probe`, run as a child of this process (so macOS
/// still decides for this app), with [`PROBE_TIMEOUT_SECS`] to answer.
pub struct SystemProbeChild;

impl ProbeChild for SystemProbeChild {
    fn run(&self) -> std::result::Result<String, String> {
        let exe = std::env::current_exe().map_err(|e| format!("no path to itself: {e}"))?;
        let mut cmd = std::process::Command::new(exe);
        cmd.args(["permissions", "--probe"]);
        run_probe_command(&mut cmd, std::time::Duration::from_secs(PROBE_TIMEOUT_SECS))
    }
}

/// Runs `cmd` and returns what it printed, or why it could not: it did not
/// start, did not exit within `timeout` (it and its group are killed), exited
/// non-zero, or printed text that is not UTF-8.
pub fn run_probe_command(
    cmd: &mut std::process::Command,
    timeout: std::time::Duration,
) -> std::result::Result<String, String> {
    let out = crate::proc::output_within(cmd, timeout, 64 * 1024)
        .map_err(|e| format!("could not start: {e}"))?
        .ok_or_else(|| format!("no answer in {timeout:?}"))?;
    if !out.status.success() {
        return Err(format!("exited with {}", out.status));
    }
    String::from_utf8(out.stdout).map_err(|_| "printed text that is not UTF-8".to_string())
}

/// Whether the last permission check worked, kept across reads (each read
/// makes a new [`ChildProbe`]) so a check that fails every minute logs once,
/// not every minute: when it starts failing, when its reason changes, and
/// once when it works again.
#[derive(Default)]
pub struct ProbeHealth {
    failing: std::sync::Mutex<Option<String>>,
}

impl ProbeHealth {
    fn failed(&self, why: &str, log: &crate::bridge::Log) {
        let mut last = self.failing.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_deref() != Some(why) {
            log(&format!("permission check failed: {why}"));
            *last = Some(why.to_string());
        }
    }

    fn worked(&self, log: &crate::bridge::Log) {
        let mut last = self.failing.lock().unwrap_or_else(|e| e.into_inner());
        if last.take().is_some() {
            log("permission check works again");
        }
    }
}

/// A [`Probe`] for the running agent: one child process per read, never its
/// own process. Make one for each read; it runs the child at the first
/// question and answers all of them from that one run. If the child cannot
/// be run or what it prints does not parse, every answer is "no answer"
/// (reads as unknown, never an older reading) and `health` has `log` say why,
/// once for as long as the reason stays the same.
pub struct ChildProbe {
    child: std::sync::Arc<dyn ProbeChild>,
    log: crate::bridge::Log,
    health: std::sync::Arc<ProbeHealth>,
    reading: std::sync::OnceLock<ProbeReading>,
}

impl ChildProbe {
    pub fn new(
        child: std::sync::Arc<dyn ProbeChild>,
        log: crate::bridge::Log,
        health: std::sync::Arc<ProbeHealth>,
    ) -> ChildProbe {
        ChildProbe {
            child,
            log,
            health,
            reading: std::sync::OnceLock::new(),
        }
    }

    fn reading(&self) -> &ProbeReading {
        self.reading.get_or_init(|| {
            let failure = match self.child.run() {
                Ok(text) => match ProbeReading::parse(&text) {
                    Some(r) => {
                        self.health.worked(&self.log);
                        return r;
                    }
                    None => "the check printed something unreadable".to_string(),
                },
                Err(why) => why,
            };
            self.health.failed(&failure, &self.log);
            ProbeReading::none()
        })
    }
}

impl Probe for ChildProbe {
    fn preflight(&self, tcc_service: &str) -> Option<i32> {
        self.reading().preflight(tcc_service)
    }
    fn applescript(&self) -> State {
        self.reading().applescript()
    }
    fn applescript_code(&self) -> Option<i32> {
        self.reading().applescript_code()
    }
    fn responsible(&self) -> Option<String> {
        self.reading().responsible()
    }
}

/// The last definite AppleScript answer the agent saw, kept in the agent's
/// memory (not on disk: a restart forgets it, and the row reads "unknown"
/// again until System Events runs).
///
/// macOS cannot say whether vrelay may drive System Events while System
/// Events is not running (`AEDeterminePermissionToAutomateTarget` answers
/// -600), so a permission that was granted would read "unknown" most of the
/// time. This holds the last answer seen while it was running, for the
/// program macOS holds responsible, and gives it back, marked as remembered,
/// when (and only when) the probe says System Events was not running. It can
/// be out of date: a switch changed in System Settings meanwhile shows once
/// System Events runs again.
///
/// Every answer from a running System Events is definite and replaces what
/// is held: `allowed` and `not_allowed` are kept, `not_asked` (nothing
/// granted, as after `tccutil reset`) clears it. Any other failure says
/// nothing and changes nothing. A different responsible program forgets it.
#[derive(Default)]
pub struct AppleScriptMemory {
    last: std::sync::Mutex<Option<(String, State)>>,
}

impl AppleScriptMemory {
    /// What AppleScript reads as, given what the probe said: `state` and its
    /// raw `code`, for the program at `identity`.
    ///
    /// (Reads are serial: one blocking thread, nudges coalesced, so two
    /// answers never reach this out of order.)
    pub fn resolve(
        &self,
        identity: Option<&str>,
        state: State,
        code: Option<i32>,
    ) -> AppleScriptAnswer {
        let read = AppleScriptAnswer {
            state,
            remembered: false,
        };
        // No identity (the read failed): nothing to compare with, so the
        // memory is neither used, nor changed.
        let Some(identity) = identity else {
            return read;
        };
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref().is_some_and(|(who, _)| who != identity) {
            *last = None;
        }
        match state {
            State::Allowed | State::NotAllowed => {
                *last = Some((identity.to_string(), state));
                read
            }
            State::NotAsked => {
                *last = None;
                read
            }
            State::Unknown if code == Some(macos_permissions::AE_TARGET_NOT_RUNNING) => {
                match last.as_ref() {
                    Some((_, s)) => AppleScriptAnswer {
                        state: *s,
                        remembered: true,
                    },
                    None => read,
                }
            }
            State::Unknown => read,
        }
    }
}

/// `inner`, with AppleScript answered through `memory`.
pub struct RememberingProbe<'a> {
    pub inner: &'a dyn Probe,
    pub memory: &'a AppleScriptMemory,
}

impl Probe for RememberingProbe<'_> {
    fn preflight(&self, tcc_service: &str) -> Option<i32> {
        self.inner.preflight(tcc_service)
    }
    fn applescript(&self) -> State {
        self.applescript_answer().state
    }
    fn applescript_code(&self) -> Option<i32> {
        self.inner.applescript_code()
    }
    fn applescript_answer(&self) -> AppleScriptAnswer {
        let (state, code) = self.inner.applescript_reading();
        self.memory
            .resolve(self.inner.responsible().as_deref(), state, code)
    }
    fn responsible(&self) -> Option<String> {
        self.inner.responsible()
    }
}

/// What the agent is asking macOS about right now, for a request from
/// `vrelay permissions`, and since when (seconds since the epoch).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskingNow {
    /// The request's id. None from an older agent, which doesn't write it.
    pub id: Option<String>,
    pub items: Vec<Service>,
    pub since: u64,
}

/// One reading of every service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Seconds since the epoch.
    pub checked_at: u64,
    /// When the read began, on [`crate::state::uptime`]: just before the agent
    /// looked at what it is asking about, so this report knows of everything
    /// it took by then. None from an older agent, which doesn't write it.
    pub began: Option<std::time::Duration>,
    pub responsible: Option<String>,
    /// In [`ALL`]'s order.
    pub items: Vec<(Service, State)>,
    /// A request still being asked about (a dialog may be waiting), as the
    /// read began.
    pub asking: Option<AskingNow>,
    /// The id of the last request the agent finished asking about before
    /// this read began, so the read has its answers.
    pub handled: Option<String>,
    /// The ids of the last [`HANDLED_KEPT`] requests it finished (oldest
    /// first, the last one is `handled`), so a waiter whose request was
    /// finished between two of its reads still finds it. Empty from an older
    /// agent, which writes only `handled`.
    pub handled_recent: Vec<String>,
    /// AppleScript's state is the last one seen while System Events was
    /// running, not a reading (System Events is not running now), so it may
    /// be out of date.
    pub applescript_remembered: bool,
}

/// How many finished requests the agent remembers.
pub const HANDLED_KEPT: usize = 8;

impl Report {
    /// Whether the agent has finished asking about request `id`, by
    /// `handled_recent` or (an older agent) `handled`.
    pub fn was_handled(&self, id: &str) -> bool {
        self.handled.as_deref() == Some(id) || self.handled_recent.iter().any(|h| h == id)
    }

    /// `{"checked_at": N, "responsible": "…" | null, "items": {"desktop": "allowed", …}}`,
    /// the shared crate's report format, plus `"began_ns": N` (see
    /// [`Report::began`]), `"asking": {"id": "<id>",
    /// "items": ["applescript", …], "since": N}` while a request is being asked about, `"handled": "<id>"`
    /// once one has been, and `"applescript_remembered": true` while the
    /// AppleScript state is a remembered one (the key is absent otherwise).
    pub fn to_json(&self) -> serde_json::Value {
        let mut v = macos_permissions::Report {
            checked_at: self.checked_at,
            responsible: self.responsible.clone(),
            items: self
                .items
                .iter()
                .map(|(s, st)| (s.key().to_string(), *st))
                .collect(),
        }
        .to_json();
        if let Some(o) = v.as_object_mut() {
            if let Some(at) = self.began {
                o.insert("began_ns".into(), serde_json::json!(at.as_nanos() as u64));
            }
            if let Some(a) = &self.asking {
                let keys: Vec<&str> = a.items.iter().map(|s| s.key()).collect();
                let mut asking = serde_json::json!({"items": keys, "since": a.since});
                if let Some(id) = &a.id {
                    asking["id"] = serde_json::json!(id);
                }
                o.insert("asking".into(), asking);
            }
            if let Some(id) = &self.handled {
                o.insert("handled".into(), serde_json::json!(id));
            }
            if !self.handled_recent.is_empty() {
                o.insert(
                    "handled_recent".into(),
                    serde_json::json!(self.handled_recent),
                );
            }
            if self.applescript_remembered {
                o.insert("applescript_remembered".into(), serde_json::json!(true));
            }
        }
        v
    }

    /// The reverse of [`Report::to_json`]. Keys this version does not know
    /// are skipped.
    pub fn from_json(v: &serde_json::Value) -> Option<Report> {
        let r = macos_permissions::Report::from_json(v)?;
        let asking = v.get("asking").and_then(|a| {
            let keys: Vec<&str> = a
                .get("items")?
                .as_array()?
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect();
            Some(AskingNow {
                id: a
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string),
                items: ALL
                    .into_iter()
                    .filter(|s| keys.contains(&s.key()))
                    .collect(),
                since: a.get("since")?.as_u64()?,
            })
        });
        Some(Report {
            checked_at: r.checked_at,
            began: v
                .get("began_ns")
                .and_then(serde_json::Value::as_u64)
                .map(std::time::Duration::from_nanos),
            responsible: r.responsible,
            items: ALL
                .into_iter()
                .filter_map(|s| r.items.get(s.key()).map(|st| (s, *st)))
                .collect(),
            asking,
            handled: v
                .get("handled")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string),
            handled_recent: v
                .get("handled_recent")
                .and_then(serde_json::Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(str::to_string)
                        .rev()
                        .take(HANDLED_KEPT)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect()
                })
                .unwrap_or_default(),
            applescript_remembered: v
                .get("applescript_remembered")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        })
    }
}

/// Reads every service from `probe`. No answer is [`State::Unknown`], never
/// a guess.
pub fn report(probe: &dyn Probe, now: u64) -> Report {
    let mut remembered = false;
    let items = ALL
        .into_iter()
        .map(|s| {
            let state = match s.tcc_service() {
                Some(t) => state_from_preflight(probe.preflight(t)),
                None => {
                    let a = probe.applescript_answer();
                    remembered = a.remembered;
                    a.state
                }
            };
            (s, state)
        })
        .collect();
    Report {
        checked_at: now,
        began: None,
        responsible: probe.responsible(),
        items,
        asking: None,
        handled: None,
        handled_recent: Vec::new(),
        applescript_remembered: remembered,
    }
}

/// How a state reads in `vrelay status`.
fn describe(state: State) -> &'static str {
    match state {
        State::Allowed => "allowed",
        State::NotAllowed => "not allowed",
        State::NotAsked => "not asked yet",
        State::Unknown => "unknown",
    }
}

/// The name to show for the responsible program: the app's name for a
/// program inside an app (`…/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay` is
/// "Vitruvian Desktop Relay"), else the file's name.
fn app_name(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    if let Some(app) = parts.iter().find_map(|p| p.strip_suffix(".app")) {
        return app.to_string();
    }
    parts
        .last()
        .map_or_else(|| "unknown".into(), |p| p.to_string())
}

/// What `vrelay status` prints:
///
/// ```text
/// Permissions (checked as Vitruvian Desktop Relay):
///   Desktop folder: allowed
///   …
/// ```
///
/// While the agent is asking about a request, a line says what still waits
/// for an answer on the Mac. Otherwise, with every folder not asked yet, a
/// last line says how to set them up.
pub fn render(r: &Report) -> String {
    let who = r
        .responsible
        .as_deref()
        .map_or_else(|| "unknown".into(), app_name);
    let mut out = format!("Permissions (checked as {who}):\n");
    for (s, st) in &r.items {
        let note = if *s == Service::AppleScript && r.applescript_remembered {
            " (last checked while System Events was running)"
        } else {
            ""
        };
        out.push_str(&format!("  {}: {}{note}\n", s.label(), describe(*st)));
    }
    if let Some(a) = r.asking.as_ref().filter(|a| !a.items.is_empty()) {
        let labels: Vec<&str> = a.items.iter().map(|s| s.label()).collect();
        out.push_str(&format!(
            "  Waiting for an answer on the Mac: {}\n",
            labels.join(", ")
        ));
        return out;
    }
    let mut folders = r.items.iter().filter(|(s, _)| s.is_folder()).peekable();
    if folders.peek().is_some() && folders.all(|(_, st)| *st == State::NotAsked) {
        out.push_str(
            "  Not set up yet: run ~/.local/share/vrelay/vrelay permissions on this Mac.\n",
        );
    }
    out
}

/// What asks macOS on vrelay's behalf: [`SystemAsker`], or a test's fake.
/// Each call may show one of macOS's own dialogs, so only the running
/// agent (`vrelay run`) uses it, and only for a request the person made at
/// this Mac's terminal (`vrelay permissions`): macOS then asks for
/// Vitruvian Desktop Relay, not for the terminal.
pub trait Asker {
    /// Opens a protected folder, which makes macOS ask about it once.
    fn list_folder(&self, path: &std::path::Path);
    /// Asks to control System Events (Automation). Blocks until answered.
    fn ask_applescript(&self);
    /// Shows macOS's prompt that points at Accessibility in System Settings.
    fn ask_accessibility(&self);
    /// Shows macOS's prompt for Screen Recording.
    fn ask_screen_recording(&self);
}

/// macOS itself, through the `macos_permissions` crate. Off a Mac those
/// calls do nothing, and listing a folder never asks anything.
pub struct SystemAsker;

impl Asker for SystemAsker {
    fn list_folder(&self, path: &std::path::Path) {
        // Opening it is what asks; what is in it does not matter.
        let _ = std::fs::read_dir(path);
    }
    fn ask_applescript(&self) {
        let _ = ask_applescript_with(&SystemEventsApp);
    }
    fn ask_accessibility(&self) {
        let _ = macos_permissions::request_accessibility();
    }
    fn ask_screen_recording(&self) {
        let _ = macos_permissions::request_screen_capture();
    }
}

/// System Events, as asking about AppleScript needs it: macOS can only ask
/// while it is running (otherwise the check answers -600, unknown, and no
/// dialog appears). [`SystemEventsApp`], or a test's fake.
pub trait SystemEvents {
    /// Whether vrelay may drive it, with no dialog.
    fn state(&self) -> State;
    /// Starts it in the background, without bringing it forward.
    fn launch(&self);
    /// Asks, showing macOS's dialog if it never has. Blocks until answered.
    fn ask(&self) -> State;
    fn sleep(&self, d: std::time::Duration);
}

/// How long [`ask_applescript_with`] waits for System Events to start.
pub const SYSTEM_EVENTS_START_SECS: u64 = 5;

/// Asks about AppleScript. When the check cannot answer (System Events is
/// not running), launches it first and waits up to
/// [`SYSTEM_EVENTS_START_SECS`] for an answer, then asks. Returns what the
/// ask said: still unknown if System Events never started.
pub fn ask_applescript_with(se: &dyn SystemEvents) -> State {
    if se.state() == State::Unknown {
        se.launch();
        let step = std::time::Duration::from_millis(250);
        for _ in 0..(SYSTEM_EVENTS_START_SECS * 4) {
            se.sleep(step);
            if se.state() != State::Unknown {
                break;
            }
        }
    }
    se.ask()
}

/// The real System Events, through `/usr/bin/open` and the shared crate.
pub struct SystemEventsApp;

impl SystemEvents for SystemEventsApp {
    fn state(&self) -> State {
        macos_permissions::automation(APPLESCRIPT_TARGET)
    }
    fn launch(&self) {
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("/usr/bin/open")
                .args(["-g", "-j", "-b", APPLESCRIPT_TARGET])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
    fn ask(&self) -> State {
        macos_permissions::request_automation(APPLESCRIPT_TARGET)
    }
    fn sleep(&self, d: std::time::Duration) {
        std::thread::sleep(d);
    }
}

/// Asks about each of `items` once, folders first, in [`ALL`]'s order. A
/// folder is always `home/Desktop`, `home/Documents` or `home/Downloads`:
/// a request names services, never paths. Full Disk Access has no dialog
/// (it is switched on by hand in System Settings), so it is skipped.
pub fn act_on_request(items: &[Service], home: &std::path::Path, asker: &dyn Asker) {
    for s in ALL.into_iter().filter(|s| items.contains(s)) {
        match s {
            Service::Desktop => asker.list_folder(&home.join("Desktop")),
            Service::Documents => asker.list_folder(&home.join("Documents")),
            Service::Downloads => asker.list_folder(&home.join("Downloads")),
            Service::AppleScript => asker.ask_applescript(),
            Service::Accessibility => asker.ask_accessibility(),
            Service::ScreenRecording => asker.ask_screen_recording(),
            Service::FullDiskAccess => {}
        }
    }
}

/// How much of the start of a tool's text is looked at for a refusal.
/// desktop-commander's is `Error: EPERM: operation not permitted, open '…'`
/// and a shell's leads with it, so a refusal is near the start; the same
/// words deeper in (a source file, a long listing) are not one.
pub const BLOCKED_LOOK_BYTES: usize = 512;

/// Whether `head` says macOS refused the call: `operation not permitted`
/// in any case, or `EPERM` as a word of its own (not `XEPERM`, `EPERMX`).
fn says_blocked(head: &str) -> bool {
    if head
        .to_ascii_lowercase()
        .contains("operation not permitted")
    {
        return true;
    }
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    head.match_indices("EPERM").any(|(i, m)| {
        !head[..i].chars().next_back().is_some_and(word)
            && !head[i + m.len()..].chars().next().is_some_and(word)
    })
}

/// Whether `head` holds osascript's refusal (error -1743, "Not authorized
/// to send Apple events to …"), in any case. It never says EPERM, and it
/// is always AppleScript's switch (Automation), whatever the call was given.
fn says_apple_events_refused(head: &str) -> bool {
    head.to_ascii_lowercase()
        .contains("not authorized to send apple events")
}

/// The arguments that name a path, in the order they are looked at.
const PATH_ARGS: [&str; 4] = ["path", "source", "destination", "directory"];

/// `path` with `~` as `home`, and `.` and `..` worked out as words (nothing
/// on disk is read, so a link can not change the answer).
fn lexical(path: &str, home: &std::path::Path) -> std::path::PathBuf {
    use std::path::{Component, PathBuf};
    let full = match path.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if path == "~" => home.to_path_buf(),
        None => PathBuf::from(path),
    };
    let mut out = PathBuf::new();
    for c in full.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// Which service a blocked call most likely ran into, from what it was
/// given: a path in one of the three folders, else `osascript`, else
/// `screencapture`, else Full Disk Access.
fn blamed(args: &serde_json::Value, home: &std::path::Path) -> Service {
    for name in PATH_ARGS {
        let Some(p) = args.get(name).and_then(serde_json::Value::as_str) else {
            continue;
        };
        let p = lexical(p, home);
        for (dir, s) in [
            ("Desktop", Service::Desktop),
            ("Documents", Service::Documents),
            ("Downloads", Service::Downloads),
        ] {
            if p.starts_with(home.join(dir)) {
                return s;
            }
        }
    }
    let command = args
        .get("command")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    if command.contains("osascript") {
        Service::AppleScript
    } else if command.contains("screencapture") {
        Service::ScreenRecording
    } else {
        Service::FullDiskAccess
    }
}

/// What to add to a tool's text when macOS refused it (`Operation not
/// permitted`, `EPERM`, or osascript's "Not authorized to send Apple
/// events") and the switch it needs is not on (or there is no
/// report to say): where in System Settings to turn it on. `None` for any
/// other text (only the first [`BLOCKED_LOOK_BYTES`] bytes are read), for a
/// switch that is on, and for text that already says it.
/// The caller appends it to the text only, never changing `is_error`.
pub fn blocked_hint(
    _tool: &str,
    args: &serde_json::Value,
    text: &str,
    report: Option<&Report>,
    home: &std::path::Path,
) -> Option<String> {
    let mut end = text.len().min(BLOCKED_LOOK_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let head = &text[..end];
    let service = if says_apple_events_refused(head) {
        Service::AppleScript
    } else if says_blocked(head) {
        blamed(args, home)
    } else {
        return None;
    };
    let allowed = report
        .and_then(|r| r.items.iter().find(|(s, _)| *s == service))
        .is_some_and(|(_, st)| *st == State::Allowed);
    if allowed {
        return None;
    }
    let pane = match service {
        Service::Desktop | Service::Documents | Service::Downloads => "Files & Folders",
        Service::AppleScript => "Automation",
        Service::ScreenRecording => "Screen & System Audio Recording",
        // `Accessibility` cannot come out of `blamed` (nothing a call is given
        // points at it); it shares the last pane only to keep the match whole.
        Service::FullDiskAccess | Service::Accessibility => "Full Disk Access",
    };
    let hint = format!(
        "\n\nmacOS blocked this on the Mac. To allow it: System Settings → Privacy & Security → {pane} → Vitruvian Desktop Relay, or run vrelay permissions on the Mac."
    );
    (!text.contains(hint.trim_start())).then_some(hint)
}
