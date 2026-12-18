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

//! HTTP server routing, authentication middleware, and core endpoints for Mac Agent.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use vitruvian_remote_macagent_metrics::json::{JsonObject, JsonValue};
use vitruvian_remote_macagent_metrics::Timestamp;

use crate::antigravity::{
    default_agy_summaries, handle_agy_resume_sse, handle_agy_sessions, real_agy_stream, AgyStreamFn,
};
use crate::comms::CommsState;
use crate::continuity::ContinuityState;
use crate::exec::{
    is_valid_power_action, pbcopy, pbpaste, power_action, run_act, run_argv, ExecRequest,
    CLAUDE_RESUME_TIMEOUT_SEC, MAX_OUTPUT,
};
use crate::hook::{default_claude_settings, hook_command_line_for_dir};
use crate::http_util::{
    http_request, is_lan_or_external_addr, is_loopback_addr, log_act, log_line, parse_bearer,
    url_encode, HttpHandler, HttpRequest, HttpResponse,
};
use crate::hub::{
    extract_cookie, is_hub_proxy_path, HubProxy, HUB_COOKIE_NAME, HUB_SESSION_QUERY_KEY,
};
use crate::hubpair::{handle_pair_ask, handle_pair_cancel, handle_pair_status, PairRegistry};
use crate::input_commands::{handle_phone_keyboard, handle_phone_pointer, InputAndCommandsState};
use crate::kdeconnect_lan::{KdeConnectLanService, KdeLanBridgeDeps};
use crate::mcp::{handle_mcp_phone, is_loopback_host};
use crate::media::MediaAndAudioState;
use crate::notify::{Notification, ERR_NOTIFY_DISABLED, ERR_NOTIFY_NOT_CONFIGURED};
use crate::pair::Store;
use crate::pairpage::handle_pair_page;
use crate::permission::{
    get_permission_wait, handle_permission_ask, handle_permission_decide,
    handle_permission_enabled, handle_permission_list, PermissionBroker,
};
use crate::permissions::handle_permissions;
use crate::phone::{first_text_content, PhoneBridge, PHONE_TOOL_TIMEOUT};
use crate::phone_files::{
    handle_phone_commands_get, handle_phone_commands_run, handle_phone_files_delete,
    handle_phone_files_download, handle_phone_files_list, handle_phone_files_roots,
    handle_phone_files_upload,
};
use crate::presenter::PresenterAndInhibitState;
use crate::questions::{
    get_form_wait, handle_question_ag_ui_stream, handle_question_answer, handle_question_ask,
    handle_question_busy, handle_question_list, handle_question_settled, AskDeps, QuestionBroker,
    A2UI_CAPABILITY,
};
use crate::rules_alerts::{AppRulesState, BatteryAlertState};
use crate::sampler::{
    argo_sync_argv, parse_screen_region, pr_action_argv, resume_argv, run_tool_within,
    screenshot_jpeg, Sampler, ScreenRegion, DEFAULT_SCREEN_WIDTH, ERR_SCREEN_RECORDING_DENIED,
    MAX_SCREEN_WIDTH, MIN_SCREEN_WIDTH, NOT_CONFIGURED_KUBE, SCREEN_DENIED_REASON,
};
use crate::speaker::VitruvianSpeaker;
use crate::stream::handle_exec_stream;
use crate::tv::{handle_tv_get, handle_tv_post, TVController};

pub const VERSION: &str = "0.1.91"; // x-release-please-version
pub const DEFAULT_PORT: &str = "7411";

/// Where the agent listens unless `--listen` says otherwise. The permission
/// hook posts here, so the two must never drift apart.
pub fn default_listen() -> String {
    format!("127.0.0.1:{DEFAULT_PORT}")
}
pub const SCREEN_CACHE_TTL: Duration = Duration::from_secs(2);

pub type ScreenCaptureFn = Arc<dyn Fn(i32, ScreenRegion) -> Result<Vec<u8>, String> + Send + Sync>;

struct ScreenCache {
    at: Option<Instant>,
    px: i32,
    region: ScreenRegion,
    jpeg: Option<Vec<u8>>,
}

impl Default for ScreenCache {
    fn default() -> Self {
        Self {
            at: None,
            px: 0,
            region: ScreenRegion::default(),
            jpeg: None,
        }
    }
}

pub struct Server {
    pub sampler: Arc<Sampler>,
    pub store: Arc<Store>,
    pub prom_url: String,
    pub prom_token: String,
    pub capture: ScreenCaptureFn,
    pub speaker: Arc<VitruvianSpeaker>,
    pub tv: Arc<TVController>,
    pub phone: Arc<PhoneBridge>,
    pub continuity: Arc<ContinuityState>,
    pub comms: Arc<CommsState>,
    pub media_audio: Arc<MediaAndAudioState>,
    pub presenter: Arc<PresenterAndInhibitState>,
    pub input_commands: Arc<InputAndCommandsState>,
    pub kdeconnect_lan: Arc<KdeConnectLanService>,
    pub battery_alerts: Arc<BatteryAlertState>,
    pub app_rules: Arc<AppRulesState>,
    pub perms: Arc<PermissionBroker>,
    pub questions: Arc<QuestionBroker>,
    /// Vitruvian Hub's screen pairing requests (v1.20, `hubpair`).
    pub hub_pairs: Arc<PairRegistry>,
    pub permission_wait: Duration,
    pub claude_settings: PathBuf,
    pub hook_command: String,
    pub agy_summaries: PathBuf,
    pub agy_stream: Arc<AgyStreamFn>,
    pub lan_enabled: bool,
    pub hub: Arc<HubProxy>,
    screen_cache: Mutex<ScreenCache>,
}

pub fn new_mux(
    sampler: Arc<Sampler>,
    store: Store,
    prom_url: impl Into<String>,
    prom_token: impl Into<String>,
) -> Arc<Server> {
    Server::new(sampler, Arc::new(store), prom_url, prom_token)
}

impl HttpHandler for Server {
    fn handle(&self, req: &HttpRequest) -> HttpResponse {
        Server::handle(self, req)
    }
}

impl HttpHandler for Arc<Server> {
    fn handle(&self, req: &HttpRequest) -> HttpResponse {
        Server::handle(self, req)
    }
}

impl Server {
    pub fn new(
        sampler: Arc<Sampler>,
        store: Arc<Store>,
        prom_url: impl Into<String>,
        prom_token: impl Into<String>,
    ) -> Arc<Self> {
        let prom_url = prom_url.into().trim_end_matches('/').to_string();
        let prom_token = prom_token.into();
        let hook_command =
            hook_command_line_for_dir(&store.dir().to_string_lossy()).unwrap_or_default();
        let continuity = Arc::new(ContinuityState::new(Some(Arc::clone(sampler.notifier()))));
        let input_commands = Arc::new(InputAndCommandsState::new(store.dir()));
        let kdeconnect_lan = Arc::new(KdeConnectLanService::new(store.dir(), false));
        let battery_alerts = Arc::new(BatteryAlertState::new(store.dir()));
        let app_rules = Arc::new(AppRulesState::new(store.dir()));
        Arc::new(Self {
            sampler,
            store,
            prom_url,
            prom_token,
            capture: Arc::new(|width, region| screenshot_jpeg(width, region)),
            speaker: Arc::new(VitruvianSpeaker::new()),
            tv: Arc::new(TVController::default_controller()),
            phone: Arc::new(PhoneBridge::new()),
            continuity,
            comms: Arc::new(CommsState::new()),
            media_audio: Arc::new(MediaAndAudioState::new()),
            presenter: Arc::new(PresenterAndInhibitState::new()),
            input_commands,
            kdeconnect_lan,
            battery_alerts,
            app_rules,
            perms: Arc::new(PermissionBroker::new()),
            questions: Arc::new(QuestionBroker::new()),
            hub_pairs: Arc::new(PairRegistry::new()),
            permission_wait: get_permission_wait(),
            claude_settings: default_claude_settings(),
            hook_command,
            agy_summaries: default_agy_summaries(),
            agy_stream: Arc::new(real_agy_stream),
            lan_enabled: false,
            hub: Arc::new(HubProxy::new()),
            screen_cache: Mutex::new(ScreenCache::default()),
        })
    }

    pub fn with_capture(mut self: Arc<Self>, capture: ScreenCaptureFn) -> Arc<Self> {
        if let Some(s) = Arc::get_mut(&mut self) {
            s.capture = capture;
        }
        self
    }

    pub fn with_continuity(mut self: Arc<Self>, continuity: Arc<ContinuityState>) -> Arc<Self> {
        if let Some(s) = Arc::get_mut(&mut self) {
            s.continuity = continuity;
        }
        self
    }

    pub fn with_comms(mut self: Arc<Self>, comms: Arc<CommsState>) -> Arc<Self> {
        if let Some(s) = Arc::get_mut(&mut self) {
            s.comms = comms;
        }
        self
    }

    pub fn with_media_and_audio(
        mut self: Arc<Self>,
        media_audio: Arc<MediaAndAudioState>,
    ) -> Arc<Self> {
        if let Some(s) = Arc::get_mut(&mut self) {
            s.media_audio = media_audio;
        }
        self
    }

    pub fn with_presenter(
        mut self: Arc<Self>,
        presenter: Arc<PresenterAndInhibitState>,
    ) -> Arc<Self> {
        if let Some(s) = Arc::get_mut(&mut self) {
            s.presenter = presenter;
        }
        self
    }

    pub fn with_lan(mut self: Arc<Self>, enabled: bool) -> Arc<Self> {
        if let Some(s) = Arc::get_mut(&mut self) {
            s.lan_enabled = enabled;
        }
        self
    }

    pub fn with_kdeconnect_lan(mut self: Arc<Self>, enabled: bool) -> Arc<Self> {
        if let Some(s) = Arc::get_mut(&mut self) {
            s.kdeconnect_lan = Arc::new(KdeConnectLanService::new(s.store.dir(), enabled));
        }
        self
    }

    pub fn with_battery_alerts(
        mut self: Arc<Self>,
        battery_alerts: Arc<BatteryAlertState>,
    ) -> Arc<Self> {
        if let Some(s) = Arc::get_mut(&mut self) {
            s.battery_alerts = battery_alerts;
        }
        self
    }

    pub fn with_app_rules(mut self: Arc<Self>, app_rules: Arc<AppRulesState>) -> Arc<Self> {
        if let Some(s) = Arc::get_mut(&mut self) {
            s.app_rules = app_rules;
        }
        self
    }

    pub fn kde_lan_deps(&self) -> KdeLanBridgeDeps {
        KdeLanBridgeDeps {
            phone: Arc::clone(&self.phone),
            continuity: Arc::clone(&self.continuity),
            comms: Arc::clone(&self.comms),
            media_audio: Arc::clone(&self.media_audio),
            presenter: Arc::clone(&self.presenter),
            input_commands: Arc::clone(&self.input_commands),
            downloads_dir: None,
        }
    }

    pub fn with_hub(mut self: Arc<Self>, hub: Arc<HubProxy>) -> Arc<Self> {
        if let Some(s) = Arc::get_mut(&mut self) {
            s.hub = hub;
        }
        self
    }

    fn require_lan_auth(&self, req: &HttpRequest, path: &str) -> Option<HttpResponse> {
        if let Some(presented) = parse_bearer(req) {
            if self.store.authorized(&presented) {
                return None;
            }
            return Some(HttpResponse::error(403, "token not recognised; pair again"));
        }
        if is_hub_proxy_path(path) {
            if let Some(cookie_tok) = extract_cookie(req, HUB_COOKIE_NAME) {
                if self.hub.validate_session(&cookie_tok, &self.store) {
                    return None;
                }
                return Some(HttpResponse::error(403, "invalid or expired hub session"));
            }
            if (path == "/hub" || path == "/hub/") && (req.method == "GET" || req.method == "HEAD")
            {
                if let Some(sess_tok) = req.query_param(HUB_SESSION_QUERY_KEY) {
                    if self.hub.validate_session(&sess_tok, &self.store) {
                        return None;
                    }
                    return Some(HttpResponse::error(403, "invalid or expired hub session"));
                }
            }
        }
        Some(
            HttpResponse::error(401, "pairing required on LAN").with_header(
                "WWW-Authenticate",
                r#"Bearer realm="vitruvian-remote-agent""#,
            ),
        )
    }
    pub fn handle(&self, req: &HttpRequest) -> HttpResponse {
        let path = req.path.as_str();
        // /v1/permissions refuses every caller that isn't this Mac, token or
        // not, so it skips the LAN pairing check to answer them 403 itself.
        if !matches!(path, "/healthz" | "/pair" | "/v1/pair" | "/v1/permissions")
            && is_lan_or_external_addr(&req.remote_addr)
        {
            if let Some(resp) = self.require_lan_auth(req, path) {
                return resp;
            }
        }
        if path.starts_with("/v1/") && !matches!(path, "/v1/pair" | "/v1/permissions") {
            self.sampler.note_client_activity();
        }
        match path {
            // --- read ---
            // This Mac only: the agent's own macOS permissions, for the menu app.
            "/v1/permissions" => handle_permissions(req),
            "/v1/metrics" => self.get_only(req, |_| {
                HttpResponse::json(200, &self.sampler.snapshot().to_json())
            }),
            "/v1/host" => self.get_only(req, |_| {
                // API.md promises agent_version here; the phone's Settings line
                // read "agent v" with nothing after it while only /healthz had it.
                let mut host = self.sampler.host().to_json();
                if let JsonValue::Object(map) = &mut host {
                    map.insert("agent_version", JsonValue::Str(VERSION.to_string()));
                }
                HttpResponse::json(200, &host)
            }),
            "/v1/processes" => self.get_only(req, |_| {
                HttpResponse::json(200, &self.sampler.processes().to_json())
            }),
            "/v1/tools" => self.get_only(req, |_| {
                let mut tools = self.sampler.tools();
                // The sampler only sees /Applications/Vitruvian Speaker.app; Vitruvian Speaker also knows
                // the Vitruvian extension door.
                tools
                    .tools
                    .insert("speaker".to_string(), self.speaker.tool());
                HttpResponse::json(200, &tools.to_json())
            }),
            "/v1/antigravity" => self.get_only(req, |_| {
                HttpResponse::json(200, &self.sampler.antigravity().to_json())
            }),
            "/v1/ollama" => self.get_only(req, |_| {
                HttpResponse::json(200, &self.sampler.ollama().to_json())
            }),
            "/v1/omlx" => self.get_only(req, |_| {
                HttpResponse::json(200, &self.sampler.omlx().to_json())
            }),
            "/v1/vms" => self.get_only(req, |_| {
                HttpResponse::json(200, &self.sampler.vms().to_json())
            }),
            "/v1/containers" => self.get_only(req, |_| {
                HttpResponse::json(200, &self.sampler.containers().to_json())
            }),
            "/v1/k8s" => self.get_only(req, |_| {
                HttpResponse::json(200, &self.sampler.k8s().to_json())
            }),
            "/v1/sessions" => self.get_only(req, |_| {
                HttpResponse::json(200, &self.sampler.sessions().to_json())
            }),
            "/v1/promql" => self.get_only(req, |r| self.promql(r)),
            "/healthz" => self.get_only(req, |r| self.healthz(r)),

            // --- v1.2 read ---
            "/v1/claude/sessions" => self.get_only(req, |_| {
                HttpResponse::json(200, &self.sampler.claude_sessions().to_json())
            }),
            "/v1/prs" => self.get_only(req, |_| {
                HttpResponse::json(200, &self.sampler.prs().to_json())
            }),
            "/v1/argocd" => self.get_only(req, |_| {
                HttpResponse::json(200, &self.sampler.argocd().to_json())
            }),

            // --- pairing ---
            "/v1/pair" => self.post_only(req, |r| self.pair(r)),
            "/pair" => self.get_only(req, |r| handle_pair_page(r)),

            // --- read + act on the same path ---
            "/v1/audio" => match req.method.as_str() {
                "GET" | "HEAD" => self.media_audio.handle_audio_get(&self.sampler),
                "POST" => self.act(req, |r| {
                    self.media_audio.handle_audio_post(&self.sampler, r)
                }),
                _ => HttpResponse::method_not_allowed("GET, HEAD, POST"),
            },
            "/v1/audio/device" => self.post_only(req, |r| {
                self.act(r, |r2| {
                    self.media_audio.handle_audio_device_post(&self.sampler, r2)
                })
            }),
            "/v1/media" => self.get_only(req, |_| self.media_audio.handle_media_get()),
            "/v1/media/control" => self.post_only(req, |r| {
                self.act(r, |r2| self.media_audio.handle_media_control(r2))
            }),
            "/v1/clipboard" => match req.method.as_str() {
                "GET" => self.act(req, |r| self.get_clipboard(r)),
                "POST" => self.act(req, |r| self.set_clipboard(r)),
                _ => HttpResponse::method_not_allowed("GET, POST"),
            },

            // --- act ---
            "/v1/exec" => self.post_only(req, |r| self.act(r, |r2| self.exec(r2))),
            "/v1/power" => self.post_only(req, |r| self.act(r, |r2| self.power(r2))),

            // --- v1.2 act ---
            "/v1/exec/stream" => self.post_only(req, |r| self.act(r, |r2| handle_exec_stream(r2))),
            "/v1/claude/resume" => {
                self.post_only(req, |r| self.act(r, |r2| self.claude_resume(r2)))
            }
            "/v1/prs/action" => self.post_only(req, |r| self.act(r, |r2| self.pr_action(r2))),
            "/v1/argocd/sync" => self.post_only(req, |r| self.act(r, |r2| self.argo_sync(r2))),
            "/v1/notify/test" => self.post_only(req, |r| self.act(r, |r2| self.notify_test(r2))),
            "/v1/notify/settings" => {
                self.post_only(req, |r| self.act(r, |r2| self.notify_settings(r2)))
            }
            "/v1/screen" => self.get_only(req, |r| self.act(r, |r2| self.screen(r2))),

            // --- v1.3: the phone bridge ---
            "/v1/phone/link" => {
                self.post_only(req, |r| self.act(r, |r2| self.phone.handle_link(r2)))
            }
            "/v1/phone/result" => {
                self.post_only(req, |r| self.act(r, |r2| self.phone.handle_result(r2)))
            }
            "/v1/phone" => self.get_only(req, |_| self.phone.handle_status()),
            "/v1/phone/primary" => {
                self.post_only(req, |r| self.act(r, |r2| self.phone.handle_set_primary(r2)))
            }
            "/v1/phone/cast" => self.post_only(req, |r| self.act(r, |r2| self.phone_cast(r2))),

            // --- Vitruvian Hub (DashHub) ---
            "/v1/hub/status" => self.get_only(req, |r| self.hub.handle_status(r)),
            "/v1/hub/session" => self.post_only(req, |r| {
                self.act(r, |r2| self.hub.handle_session(r2, &self.store))
            }),

            // --- v1.4: Vitruvian Speaker ---
            "/v1/speaker" => match req.method.as_str() {
                "GET" | "HEAD" => self.speaker.handle_get(&self.phone),
                "POST" => self.act(req, |r| self.speaker.handle_set(r, &self.phone)),
                _ => HttpResponse::method_not_allowed("GET, HEAD, POST"),
            },
            "/v1/speaker/say" => {
                self.post_only(req, |r| self.act(r, |r2| self.speaker.handle_say(r2)))
            }
            "/v1/speaker/phone-say" => self.post_only(req, |r| {
                self.act_or_loopback(r, |r2| self.speaker.handle_phone_say(r2, &self.phone))
            }),
            "/v1/speaker/volume" => match req.method.as_str() {
                "GET" | "HEAD" => self.speaker.handle_get_volume(),
                "POST" => self.act(req, |r| self.speaker.handle_set_volume(r)),
                _ => HttpResponse::method_not_allowed("GET, HEAD, POST"),
            },

            // --- MCP phone server ---
            "/mcp/phone" => handle_mcp_phone(&self.store, &self.phone, req),

            // --- v1.6: Claude Code permission prompts ---
            "/v1/claude/permission/ask" => handle_permission_ask(
                req,
                &self.store,
                &self.perms,
                self.permission_wait,
                Some(self.sampler.notifier()),
            ),
            "/v1/claude/permissions" => self.get_only(req, |r| {
                self.act(r, |r2| {
                    handle_permission_list(
                        r2,
                        &self.perms,
                        self.permission_wait,
                        &self.claude_settings,
                        &self.hook_command,
                    )
                })
            }),
            // API.md and the phone use the plural paths (as the Go agent did);
            // the Rust port answered only the singular ones, so the phone got
            // 404. Both are served.
            "/v1/claude/permissions/decide" | "/v1/claude/permission/decide" => self
                .post_only(req, |r| {
                    self.act(r, |r2| handle_permission_decide(r2, &self.perms))
                }),
            "/v1/claude/permissions/enabled" | "/v1/claude/permission/enabled" => {
                self.post_only(req, |r| {
                    self.act(r, |r2| {
                        handle_permission_enabled(r2, &self.claude_settings, &self.hook_command)
                    })
                })
            }

            // --- v1.13: every Claude question, as A2UI screens (docs/agent-questions.md) ---
            "/v1/claude/questions/ask" => {
                let phone = Arc::clone(&self.phone);
                let gate = move || phone.supports(A2UI_CAPABILITY);
                handle_question_ask(
                    req,
                    &AskDeps {
                        store: &self.store,
                        perms: &self.perms,
                        questions: &self.questions,
                        wait: self.permission_wait,
                        form_wait: get_form_wait(),
                        notifier: Some(self.sampler.notifier()),
                        a2ui_phone: &gate,
                    },
                )
            }
            // v1.14: a tool call finished, so its parked question was answered elsewhere.
            "/v1/claude/questions/settled" => {
                handle_question_settled(req, &self.store, &self.perms, &self.questions)
            }
            "/v1/claude/questions" => self.get_only(req, |r| {
                self.act(r, |r2| {
                    // Only a phone that draws A2UI asks for this list.
                    self.phone.note_capability(A2UI_CAPABILITY);
                    handle_question_list(
                        r2,
                        &self.perms,
                        &self.questions,
                        self.permission_wait,
                        &self.claude_settings,
                        &self.hook_command,
                    )
                })
            }),
            "/v1/claude/ag-ui/stream" => self.get_only(req, |r| {
                self.act(r, |r2| {
                    self.phone.note_capability(A2UI_CAPABILITY);
                    handle_question_ag_ui_stream(
                        r2,
                        &self.perms,
                        &self.questions,
                        self.permission_wait,
                        &self.claude_settings,
                        &self.hook_command,
                    )
                })
            }),
            "/v1/claude/questions/answer" => self.post_only(req, |r| {
                self.act(r, |r2| {
                    handle_question_answer(r2, &self.perms, &self.questions)
                })
            }),
            // v1.19: someone is still answering on a screen; hold the Mac off.
            "/v1/claude/questions/busy" => self.post_only(req, |r| {
                self.act(r, |r2| {
                    handle_question_busy(r2, &self.perms, &self.questions, get_form_wait())
                })
            }),

            // --- v1.20: Vitruvian Hub asks the phone to let a screen answer ---
            "/v1/hub/pair" => self.act(req, |r| match r.method.as_str() {
                "POST" => handle_pair_ask(
                    r,
                    &self.questions,
                    &self.hub_pairs,
                    self.permission_wait,
                    Some(self.sampler.notifier()),
                ),
                "GET" => handle_pair_status(r, &self.questions, &self.hub_pairs),
                _ => HttpResponse::method_not_allowed("GET, POST"),
            }),
            "/v1/hub/pair/cancel" => self.post_only(req, |r| {
                self.act(r, |r2| {
                    handle_pair_cancel(r2, &self.questions, &self.hub_pairs)
                })
            }),

            // --- v1.7: Antigravity sessions and resume ---
            "/v1/antigravity/sessions" => {
                self.get_only(req, |r| handle_agy_sessions(r, &self.agy_summaries))
            }
            "/v1/antigravity/resume" => self.post_only(req, |r| {
                self.act(r, |r2| {
                    handle_agy_resume_sse(
                        r2,
                        &self.agy_summaries,
                        &self.agy_stream,
                        Some(Arc::clone(self.sampler.notifier())),
                    )
                })
            }),

            // --- Sony Google TV over wireless ADB ---
            "/v1/tv" => self.get_only(req, |_| handle_tv_get(&self.tv)),
            "/v1/tv/act" => self.post_only(req, |r| self.act(r, |r2| handle_tv_post(r2, &self.tv))),

            // --- KDE Connect Slice 1: Core Daily Continuity ---
            "/v1/share/file" => self.post_only(req, |r| {
                self.act(r, |r2| self.continuity.handle_share_file(r2))
            }),
            "/v1/share/url" => self.post_only(req, |r| {
                self.act(r, |r2| self.continuity.handle_share_url(r2))
            }),
            p if p.starts_with("/v1/share/staged/") || p.starts_with("/v1/share/pending/") => self
                .get_only(req, |r| {
                    self.act(r, |r2| self.continuity.handle_share_staged(r2))
                }),
            "/v1/phone/share" => self.post_only(req, |r| {
                self.act(r, |r2| self.continuity.handle_phone_share(&self.phone, r2))
            }),
            "/v1/ping" => {
                self.post_only(req, |r| self.act(r, |r2| self.continuity.handle_ping(r2)))
            }
            "/v1/phone/ping" => self.post_only(req, |r| {
                self.act(r, |r2| self.continuity.handle_phone_ping(&self.phone, r2))
            }),
            "/v1/find" | "/v1/find-mac" => match req.method.as_str() {
                "GET" | "HEAD" => self.continuity.handle_find_get(),
                "POST" => self.act(req, |r| self.continuity.handle_find_post(r)),
                _ => HttpResponse::method_not_allowed("GET, HEAD, POST"),
            },
            "/v1/phone/ring" => self.post_only(req, |r| {
                self.act(r, |r2| self.continuity.handle_phone_ring(&self.phone, r2))
            }),
            "/v1/clipboard/sync" => match req.method.as_str() {
                "GET" | "HEAD" => self.continuity.handle_clipboard_sync_get(),
                "POST" => self.act(req, |r| self.continuity.handle_clipboard_sync_post(r)),
                _ => HttpResponse::method_not_allowed("GET, HEAD, POST"),
            },
            "/v1/clipboard/image" => match req.method.as_str() {
                "GET" => self.act(req, |_| self.continuity.handle_clipboard_image_get()),
                "POST" => self.act(req, |r| self.continuity.handle_clipboard_image_post(r)),
                _ => HttpResponse::method_not_allowed("GET, POST"),
            },
            "/v1/phone/clipboard" => self.post_only(req, |r| {
                self.act(r, |r2| {
                    let resp = self.continuity.handle_phone_clipboard(&self.phone, r2);
                    if self.kdeconnect_lan.is_enabled() {
                        if let Ok(val) = r2.json() {
                            let text = val.get_str("text");
                            if !text.is_empty()
                                && resp.json_value().is_ok_and(|v| !v.get_bool("suppressed"))
                            {
                                self.kdeconnect_lan
                                    .broadcast_clipboard_to_paired_peers(text);
                            }
                        }
                    }
                    resp
                })
            }),
            "/v1/phone/clipboard/image" => self.post_only(req, |r| {
                self.act(r, |r2| {
                    self.continuity
                        .handle_phone_clipboard_image(&self.phone, r2)
                })
            }),
            "/v1/phone/telemetry" => self.post_only(req, |r| {
                self.act(r, |r2| {
                    self.phone.handle_telemetry_with_alerts(
                        r2,
                        Some(&self.battery_alerts),
                        Some(&self.continuity),
                    )
                })
            }),
            "/v1/phone/events" => self.post_only(req, |r| {
                self.act(r, |r2| {
                    self.continuity.handle_phone_events_full(
                        &self.phone,
                        Some(&self.comms),
                        Some(&self.battery_alerts),
                        Some(&self.app_rules),
                        r2,
                    )
                })
            }),
            "/v1/events" => self.get_only(req, |r| {
                self.act(r, |r2| self.continuity.handle_events_sse(r2))
            }),
            "/v1/events/mac" => self.get_only(req, |r| {
                self.act_or_loopback(r, |r2| self.continuity.handle_mac_events_sse(r2))
            }),

            // --- KDE Connect Slice 2: Comms & PauseMusic ---
            "/v1/phone/notifications" => self.get_only(req, |r| {
                self.act(r, |r2| {
                    self.comms.handle_notifications_list(&self.phone, r2)
                })
            }),
            "/v1/phone/notifications/action" => self.post_only(req, |r| {
                self.act(r, |r2| {
                    self.comms
                        .handle_notifications_action(&self.phone, &self.continuity, r2)
                })
            }),
            "/v1/phone/call-action" => self.post_only(req, |r| {
                self.act(r, |r2| {
                    let resp = self
                        .comms
                        .handle_call_action(&self.phone, &self.continuity, r2);
                    if resp.status == 200
                        && r2.json().ok().is_some_and(|v| {
                            v.get_str("action").trim().eq_ignore_ascii_case("dismiss")
                        })
                    {
                        self.app_rules.on_call_state("idle");
                    }
                    resp
                })
            }),
            "/v1/phone/sms/threads" => self.get_only(req, |r| {
                self.act(r, |r2| self.comms.handle_sms_threads(&self.phone, r2))
            }),
            "/v1/phone/sms/messages" => self.get_only(req, |r| {
                self.act(r, |r2| self.comms.handle_sms_messages(&self.phone, r2))
            }),
            "/v1/phone/sms/attachment" => self.get_only(req, |r| {
                self.act(r, |r2| self.comms.handle_sms_attachment(&self.phone, r2))
            }),
            "/v1/phone/sms/send" => self.post_only(req, |r| {
                self.act(r, |r2| self.comms.handle_sms_send(&self.phone, r2))
            }),
            "/v1/phone/contacts" => self.get_only(req, |r| {
                self.act(r, |r2| self.comms.handle_contacts(&self.phone, r2))
            }),
            "/v1/phone/contacts/vcard" => self.get_only(req, |r| {
                self.act(r, |r2| self.comms.handle_contacts_vcard(&self.phone, r2))
            }),
            "/v1/pausemusic" => match req.method.as_str() {
                "GET" | "HEAD" => self.comms.handle_pausemusic_get(),
                "POST" => self.act(req, |r| self.comms.handle_pausemusic_post(r)),
                _ => HttpResponse::method_not_allowed("GET, HEAD, POST"),
            },

            // --- KDE Connect Slice 3: Media, Presenter, Keep Awake, Lock ---
            "/v1/phone/media" => match req.method.as_str() {
                "GET" | "HEAD" => self.act(req, |r| {
                    self.media_audio.handle_phone_media_get(&self.phone, r)
                }),
                "POST" => self.act(req, |r| {
                    self.media_audio.handle_phone_media_post(&self.phone, r)
                }),
                _ => HttpResponse::method_not_allowed("GET, HEAD, POST"),
            },
            "/v1/phone/volume" => match req.method.as_str() {
                "GET" | "HEAD" => self.act(req, |r| {
                    self.media_audio.handle_phone_volume_get(&self.phone, r)
                }),
                "POST" => self.act(req, |r| {
                    self.media_audio.handle_phone_volume_post(&self.phone, r)
                }),
                _ => HttpResponse::method_not_allowed("GET, HEAD, POST"),
            },
            "/v1/presenter" => self.post_only(req, |r| {
                self.act(r, |r2| {
                    self.presenter.handle_presenter_post(&self.continuity, r2)
                })
            }),
            "/v1/inhibit" => match req.method.as_str() {
                "GET" | "HEAD" => self.presenter.handle_inhibit_get(),
                "POST" => self.act(req, |r| {
                    self.presenter.handle_inhibit_post(&self.continuity, r)
                }),
                _ => HttpResponse::method_not_allowed("GET, HEAD, POST"),
            },
            "/v1/phone/lock" => self.post_only(req, |r| {
                self.act(r, |r2| self.presenter.handle_phone_lock(&self.phone, r2))
            }),

            // --- KDE Connect Slice 4: Input Fallback, Commands, SAF Files, KDE Connect LAN ---
            "/v1/input/pointer" => self.post_only(req, |r| {
                self.act(r, |r2| self.input_commands.handle_input_pointer(r2))
            }),
            "/v1/input/text" => self.post_only(req, |r| {
                self.act(r, |r2| self.input_commands.handle_input_text(r2))
            }),
            "/v1/input/key" => self.post_only(req, |r| {
                self.act(r, |r2| self.input_commands.handle_input_key(r2))
            }),
            "/v1/commands" => self.get_only(req, |_| self.input_commands.handle_commands_get()),
            "/v1/commands/run" => self.post_only(req, |r| {
                self.act(r, |r2| self.input_commands.handle_commands_run(r2))
            }),
            "/v1/phone/keyboard" => self.post_only(req, |r| {
                self.act(r, |r2| handle_phone_keyboard(&self.phone, r2))
            }),
            "/v1/phone/pointer" => self.post_only(req, |r| {
                self.act(r, |r2| handle_phone_pointer(&self.phone, r2))
            }),
            "/v1/phone/commands" => self.get_only(req, |r| {
                self.act(r, |r2| handle_phone_commands_get(&self.phone, r2))
            }),
            "/v1/phone/commands/run" => self.post_only(req, |r| {
                self.act(r, |r2| handle_phone_commands_run(&self.phone, r2))
            }),
            "/v1/phone/files/roots" => self.get_only(req, |r| {
                self.act(r, |r2| handle_phone_files_roots(&self.phone, r2))
            }),
            "/v1/phone/files/list" => self.get_only(req, |r| {
                self.act(r, |r2| handle_phone_files_list(&self.phone, r2))
            }),
            "/v1/phone/files/download" => self.get_only(req, |r| {
                self.act(r, |r2| handle_phone_files_download(&self.phone, r2))
            }),
            "/v1/phone/files/upload" => self.post_only(req, |r| {
                self.act(r, |r2| handle_phone_files_upload(&self.phone, r2))
            }),
            "/v1/phone/files" => match req.method.as_str() {
                "DELETE" => self.act(req, |r| handle_phone_files_delete(&self.phone, r)),
                _ => HttpResponse::method_not_allowed("DELETE"),
            },
            "/v1/kdeconnect/peers" => self.get_only(req, |r| {
                self.act(r, |_| self.kdeconnect_lan.handle_peers_get())
            }),
            "/v1/kdeconnect/pair" => self.post_only(req, |r| {
                self.act(r, |r2| self.kdeconnect_lan.handle_pair_post(r2))
            }),
            "/v1/kdeconnect/share" => self.post_only(req, |r| {
                self.act(r, |r2| self.kdeconnect_lan.handle_share_post(r2))
            }),
            "/v1/kdeconnect/action" => self.post_only(req, |r| {
                self.act(r, |r2| self.kdeconnect_lan.handle_action_post(r2))
            }),

            // --- Wave 1: Low-Phone-Battery Alerts & Per-App Auto-Rules ---
            "/v1/alerts/battery" => match req.method.as_str() {
                "GET" | "HEAD" => self.battery_alerts.handle_get(),
                "POST" => self.act(req, |r| self.battery_alerts.handle_post(r)),
                _ => HttpResponse::method_not_allowed("GET, HEAD, POST"),
            },
            "/v1/rules" => match req.method.as_str() {
                "GET" | "HEAD" => self.app_rules.handle_get(),
                "POST" => self.act(req, |r| self.app_rules.handle_post(r)),
                _ => HttpResponse::method_not_allowed("GET, HEAD, POST"),
            },

            _ if is_hub_proxy_path(path) => self.hub.handle_proxy(req, &self.store),

            _ => HttpResponse::error(404, "not found"),
        }
    }

    pub fn get_only<F>(&self, req: &HttpRequest, f: F) -> HttpResponse
    where
        F: FnOnce(&HttpRequest) -> HttpResponse,
    {
        if req.method != "GET" && req.method != "HEAD" {
            return HttpResponse::method_not_allowed("GET, HEAD");
        }
        f(req)
    }

    pub fn post_only<F>(&self, req: &HttpRequest, f: F) -> HttpResponse
    where
        F: FnOnce(&HttpRequest) -> HttpResponse,
    {
        if req.method != "POST" {
            return HttpResponse::method_not_allowed("POST");
        }
        f(req)
    }

    pub fn act<F>(&self, req: &HttpRequest, f: F) -> HttpResponse
    where
        F: FnOnce(&HttpRequest) -> HttpResponse,
    {
        let Some(presented) = parse_bearer(req) else {
            return HttpResponse::error(401, "act endpoints need a bearer token; pair first")
                .with_header(
                    "WWW-Authenticate",
                    r#"Bearer realm="vitruvian-remote-agent""#,
                );
        };
        if !self.store.authorized(&presented) {
            return HttpResponse::error(403, "token not recognised; pair again");
        }
        f(req)
    }

    pub fn act_or_loopback<F>(&self, req: &HttpRequest, f: F) -> HttpResponse
    where
        F: FnOnce(&HttpRequest) -> HttpResponse,
    {
        if is_loopback_addr(&req.remote_addr) && req.header("Authorization").is_empty() {
            let host = req.header("Host");
            if !is_loopback_host(host) {
                return HttpResponse::error(
                    403,
                    "loopback requests without a bearer token require a loopback Host header",
                );
            }
            let ct = req.header("Content-Type").trim().to_ascii_lowercase();
            if !ct.starts_with("application/json") {
                return HttpResponse::error(
                    415,
                    "loopback requests without a bearer token require Content-Type: application/json",
                );
            }
            return f(req);
        }
        self.act(req, f)
    }

    pub fn healthz(&self, _req: &HttpRequest) -> HttpResponse {
        let snap = self.sampler.snapshot();
        let now = Timestamp::now();
        let (age_ms, is_stale) = if snap.sampled_at.is_zero() {
            (-1i64, true)
        } else {
            let age = now.duration_since(snap.sampled_at);
            (age.as_millis() as i64, age > Duration::from_secs(30))
        };
        let status = if is_stale { 503 } else { 200 };
        let n = self.sampler.notifier();
        let mut notify_obj = JsonObject::new();
        notify_obj.push("configured", JsonValue::Bool(n.configured()));
        notify_obj.push("enabled", JsonValue::Bool(n.enabled()));
        notify_obj.push("topic", JsonValue::Str(n.topic().to_string()));
        notify_obj.push("kinds", notify_kinds_json(n));

        let mut obj = JsonObject::new();
        obj.push("ok", JsonValue::Bool(status == 200));
        obj.push("sample_age_ms", JsonValue::Int(age_ms));
        obj.push("agent_version", JsonValue::Str(VERSION.to_string()));
        obj.push("read_only", JsonValue::Bool(false));
        obj.push("paired", JsonValue::Bool(self.store.paired()));
        obj.push("lan_enabled", JsonValue::Bool(self.lan_enabled));
        obj.push("sampled_at", JsonValue::Str(snap.sampled_at.to_rfc3339()));
        obj.push("notify", notify_obj.into_value());
        HttpResponse::json(status, &obj.into_value())
    }

    pub fn claude_resume(&self, req: &HttpRequest) -> HttpResponse {
        let val = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::error(400, &e),
        };
        let session_id = val.get_str("session_id").trim().to_string();
        let prompt = val.get_str("prompt").trim().to_string();
        if session_id.is_empty() || prompt.is_empty() {
            return HttpResponse::error(400, "session_id and prompt are required");
        }
        log_act("claude-resume", &format!("{}: {}", session_id, prompt));
        let argv = resume_argv(&session_id, &prompt);
        let res = run_argv(
            &argv,
            Duration::from_secs(CLAUDE_RESUME_TIMEOUT_SEC),
            &req.cancel,
        );
        HttpResponse::json(200, &res.to_json())
    }

    pub fn pr_action(&self, req: &HttpRequest) -> HttpResponse {
        let val = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::error(400, &e),
        };
        let repo = val.get_str("repo").trim().to_string();
        let number = val.get_i64("number") as i32;
        let action = val.get_str("action").to_string();
        if repo.is_empty() || number <= 0 {
            return HttpResponse::error(400, "repo and a positive number are required");
        }
        let args = match pr_action_argv(&action, &repo, number) {
            Ok(a) => a,
            Err(e) => return HttpResponse::error(400, &e),
        };
        log_act("pr", &format!("{} {}#{}", action, repo, number));
        let (stdout, stderr, err) = run_tool_within(Duration::from_secs(60), "gh", &args, None);
        let out = format!("{}\n{}", stdout.trim(), stderr.trim())
            .trim()
            .to_string();
        let mut obj = JsonObject::new();
        if let Some(e) = err {
            let full = format!("{}\n{}", out, e).trim().to_string();
            obj.push("ok", JsonValue::Bool(false));
            obj.push("output", JsonValue::Str(full));
        } else {
            obj.push("ok", JsonValue::Bool(true));
            obj.push("output", JsonValue::Str(out));
        }
        HttpResponse::json(200, &obj.into_value())
    }

    pub fn argo_sync(&self, req: &HttpRequest) -> HttpResponse {
        let val = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::error(400, &e),
        };
        let name = val.get_str("name").trim().to_string();
        let namespace = val.get_str("namespace").trim().to_string();
        if name.is_empty() || namespace.is_empty() {
            return HttpResponse::error(400, "name and namespace are required");
        }
        if self.sampler.kube_context().is_empty() {
            return HttpResponse::error(400, NOT_CONFIGURED_KUBE);
        }
        log_act("argocd", &format!("sync {}/{}", namespace, name));
        let args = argo_sync_argv(
            self.sampler.kubeconfig(),
            self.sampler.kube_context(),
            &namespace,
            &name,
        );
        let (stdout, stderr, err) =
            run_tool_within(Duration::from_secs(30), "kubectl", &args, None);
        let out = format!("{}\n{}", stdout.trim(), stderr.trim())
            .trim()
            .to_string();
        let mut obj = JsonObject::new();
        if let Some(e) = err {
            let full = format!("{}\n{}", out, e).trim().to_string();
            obj.push("ok", JsonValue::Bool(false));
            obj.push("output", JsonValue::Str(full));
        } else {
            obj.push("ok", JsonValue::Bool(true));
            obj.push("output", JsonValue::Str(out));
        }
        HttpResponse::json(200, &obj.into_value())
    }

    pub fn notify_settings(&self, req: &HttpRequest) -> HttpResponse {
        let val = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::error(400, &e),
        };
        let enabled = match val.get("enabled") {
            None | Some(JsonValue::Null) => None,
            Some(v) => match v.as_bool() {
                Some(b) => Some(b),
                None => return HttpResponse::error(400, r#""enabled" must be true or false"#),
            },
        };
        let kinds = match parse_notify_kinds(val.get("kinds")) {
            Ok(k) => k,
            Err(e) => return HttpResponse::error(400, &e),
        };
        if enabled.is_none() && kinds.is_empty() {
            return HttpResponse::error(
                400,
                r#"send "enabled" (true or false), "kinds" (an object of kind to true or false), or both"#,
            );
        }
        let n = self.sampler.notifier();
        if !kinds.is_empty() {
            let mut all: HashMap<String, bool> = n.kinds().into_iter().collect();
            all.extend(kinds.clone());
            if let Err(e) = self.store.set_notify_kinds(&all) {
                return HttpResponse::error(500, &e);
            }
            n.set_kinds(&kinds);
            let mut changed: Vec<String> = kinds
                .iter()
                .map(|(k, on)| format!("{k} {}", if *on { "on" } else { "off" }))
                .collect();
            changed.sort();
            log_act("notify", &format!("kinds: {}", changed.join(", ")));
        }
        if let Some(enabled) = enabled {
            if let Err(e) = self.store.set_notify_enabled(enabled) {
                return HttpResponse::error(500, &e);
            }
            n.set_enabled(enabled);
            let state = if enabled { "on" } else { "off" };
            log_act("notify", &format!("switched {}", state));
        }
        let mut obj = JsonObject::new();
        obj.push("ok", JsonValue::Bool(true));
        obj.push("enabled", JsonValue::Bool(n.enabled()));
        obj.push("configured", JsonValue::Bool(n.configured()));
        obj.push("topic", JsonValue::Str(n.topic().to_string()));
        obj.push("kinds", notify_kinds_json(n));
        HttpResponse::json(200, &obj.into_value())
    }

    pub fn notify_test(&self, _req: &HttpRequest) -> HttpResponse {
        let n = self.sampler.notifier();
        if !n.configured() {
            return HttpResponse::error(400, ERR_NOTIFY_NOT_CONFIGURED);
        }
        if !n.enabled() {
            return HttpResponse::error(400, ERR_NOTIFY_DISABLED);
        }
        log_act("notify", "test");
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let key = format!("notify:test:{}", nanos);
        if let Err(e) = n.send(&Notification {
            kind: String::new(), // the test push is never switched off
            key,
            title: "Test from Vitruvian Remote".to_string(),
            body: "If this arrived, notifications work.".to_string(),
            priority: "default".to_string(),
            tags: "bell".to_string(),
            click: "vitruvian-remote://mac".to_string(),
        }) {
            return HttpResponse::error(502, &e);
        }
        let mut obj = JsonObject::new();
        obj.push("ok", JsonValue::Bool(true));
        obj.push("topic", JsonValue::Str(n.topic().to_string()));
        HttpResponse::json(200, &obj.into_value())
    }

    pub fn screen(&self, req: &HttpRequest) -> HttpResponse {
        let mut width = DEFAULT_SCREEN_WIDTH;
        if let Some(q) = req.query_param("width") {
            if !q.is_empty() {
                match q.parse::<i32>() {
                    Ok(n) => width = n,
                    Err(_) => {
                        return HttpResponse::error(
                            400,
                            "width must be a number between 200 and 1600",
                        );
                    }
                }
            }
        }
        width = width.clamp(MIN_SCREEN_WIDTH, MAX_SCREEN_WIDTH);

        let mut qmap = HashMap::new();
        for k in ["x", "y", "w", "h"] {
            if let Some(v) = req.query_param(k) {
                qmap.insert(k.to_string(), v);
            }
        }
        let region = match parse_screen_region(&qmap) {
            Ok(r) => r,
            Err(e) => return HttpResponse::error(400, &e),
        };
        if region.full() {
            log_act("screen", &format!("capture width {}", width));
        } else {
            log_act(
                "screen",
                &format!(
                    "capture width {} of {:.3},{:.3} {:.3}x{:.3}",
                    width, region.x, region.y, region.w, region.h
                ),
            );
        }

        let mut cache = self.screen_cache.lock().unwrap();
        if let (Some(ref jpeg), Some(at)) = (&cache.jpeg, cache.at) {
            if cache.px == width && cache.region == region && at.elapsed() < SCREEN_CACHE_TTL {
                return write_jpeg(jpeg.clone());
            }
        }
        match (self.capture)(width, region) {
            Ok(img) => {
                cache.jpeg = Some(img.clone());
                cache.px = width;
                cache.region = region;
                cache.at = Some(Instant::now());
                write_jpeg(img)
            }
            Err(e) => {
                if e == ERR_SCREEN_RECORDING_DENIED {
                    let mut obj = JsonObject::new();
                    obj.push("available", JsonValue::Bool(false));
                    obj.push("reason", JsonValue::Str(SCREEN_DENIED_REASON.to_string()));
                    HttpResponse::json(503, &obj.into_value())
                } else {
                    HttpResponse::error(500, &e)
                }
            }
        }
    }

    pub fn pair(&self, req: &HttpRequest) -> HttpResponse {
        let val = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::error(400, &e),
        };
        let code = val.get_str("code").to_string();
        match self.store.claim_pairing(&code) {
            Ok(tok) => {
                log_line("pair: a client paired successfully");
                let mut obj = JsonObject::new();
                obj.push("token", JsonValue::Str(tok));
                HttpResponse::json(200, &obj.into_value())
            }
            Err(e) => {
                log_line(&format!("pair: refused ({})", e));
                HttpResponse::error(403, "pairing refused")
            }
        }
    }

    pub fn exec(&self, req: &HttpRequest) -> HttpResponse {
        let val = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::error(400, &e),
        };
        let exec_req = match ExecRequest::from_json(&val) {
            Ok(r) => r,
            Err(e) => return HttpResponse::error(400, &e),
        };
        if exec_req.command.trim().is_empty() {
            return HttpResponse::error(400, "command is required");
        }
        if let Err(e) = self
            .input_commands
            .check_exec_allowed(&exec_req.kind, &exec_req.command)
        {
            return HttpResponse::error(403, &e);
        }
        log_act(&exec_req.kind, &exec_req.command);
        match run_act(&exec_req, &req.cancel) {
            Ok(res) => HttpResponse::json(200, &res.to_json()),
            Err(e) => HttpResponse::error(400, &e),
        }
    }

    pub fn get_clipboard(&self, req: &HttpRequest) -> HttpResponse {
        log_act("clipboard", "read");
        match pbpaste(&req.cancel) {
            Ok(text) => {
                let mut obj = JsonObject::new();
                obj.push("text", JsonValue::Str(text));
                HttpResponse::json(200, &obj.into_value())
            }
            Err(e) => HttpResponse::error(500, &format!("pbpaste: {}", e)),
        }
    }

    pub fn set_clipboard(&self, req: &HttpRequest) -> HttpResponse {
        let val = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::error(400, &e),
        };
        let text = val.get_str("text").to_string();
        log_act("clipboard", &format!("write {}", text));
        self.continuity.record_phone_clipboard(&text);
        match pbcopy(&text, &req.cancel) {
            Ok(()) => {
                let mut obj = JsonObject::new();
                obj.push("ok", JsonValue::Bool(true));
                HttpResponse::json(200, &obj.into_value())
            }
            Err(e) => HttpResponse::error(500, &format!("pbcopy: {}", e)),
        }
    }

    pub fn power(&self, req: &HttpRequest) -> HttpResponse {
        let val = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::error(400, &e),
        };
        let action = val.get_str("action").to_string();
        if !is_valid_power_action(&action) {
            return HttpResponse::error(
                400,
                &format!(
                    "unknown action {} (want sleep, display_sleep, lock, or restart)",
                    action
                ),
            );
        }
        log_act("power", &action);
        let cancel = req.cancel.clone();
        let action_clone = action.clone();
        std::thread::spawn(move || {
            if let Err(e) = power_action(&action_clone, &cancel) {
                log_line(&format!("power {}: {}", action_clone, e));
            }
        });
        let mut obj = JsonObject::new();
        obj.push("ok", JsonValue::Bool(true));
        HttpResponse::json(200, &obj.into_value())
    }

    pub fn phone_cast(&self, req: &HttpRequest) -> HttpResponse {
        let val = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::error(400, &e),
        };
        let device_id = val.get_str("device_id").trim().to_string();
        if device_id.is_empty() {
            return HttpResponse::error(400, "device_id is required");
        }
        let action = val.get_str("action").trim().to_string();
        if action != "open" && action != "close" {
            return HttpResponse::error(400, "action must be open or close");
        }
        let mut args = JsonObject::new();
        let tool = if action == "open" {
            if let Some(show) = val
                .get_opt_str("show")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            {
                args.push("show", JsonValue::Str(show));
            }
            if let Some(title) = val
                .get_opt_str("title")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            {
                args.push("title", JsonValue::Str(title));
            }
            "hub.open"
        } else {
            "hub.close"
        };
        log_act("phone-cast", &format!("{} {}", action, device_id));
        match self.phone.call_device(
            &device_id,
            tool,
            JsonValue::Object(args),
            PHONE_TOOL_TIMEOUT,
        ) {
            Ok(res) => {
                if res.is_error {
                    let msg = first_text_content(&res);
                    return HttpResponse::error(
                        502,
                        if msg.is_empty() {
                            "phone cast failed"
                        } else {
                            &msg
                        },
                    );
                }
                self.phone.set_hub_active(&device_id, action == "open");
                let text = first_text_content(&res);
                let result_val = if text.is_empty() {
                    JsonValue::empty_object()
                } else {
                    JsonValue::parse(&text).unwrap_or(JsonValue::Str(text))
                };
                let mut out = JsonObject::new();
                out.push("ok", JsonValue::Bool(true));
                out.push("device_id", JsonValue::Str(device_id));
                out.push("result", result_val);
                HttpResponse::json(200, &out.into_value())
            }
            Err(e) => {
                if e == "phone not connected" {
                    HttpResponse::error(404, &e)
                } else {
                    HttpResponse::error(502, &e)
                }
            }
        }
    }

    pub fn promql(&self, req: &HttpRequest) -> HttpResponse {
        if self.prom_url.is_empty() {
            let mut obj = JsonObject::new();
            obj.push("available", JsonValue::Bool(false));
            obj.push(
                "reason",
                JsonValue::Str("not configured (--prometheus-url)".to_string()),
            );
            return HttpResponse::json(200, &obj.into_value());
        }
        let q = req.query_param("q").unwrap_or_default();
        if q.trim().is_empty() {
            return HttpResponse::error(400, "q is required");
        }
        let upstream = format!("{}/api/v1/query?query={}", self.prom_url, url_encode(&q));
        let mut headers = Vec::new();
        let auth_hdr;
        if !self.prom_token.is_empty() {
            auth_hdr = format!("Bearer {}", self.prom_token);
            headers.push(("Authorization", auth_hdr.as_str()));
        }
        match http_request("GET", &upstream, &headers, None, Duration::from_secs(10)) {
            Ok((status, _, body)) => {
                if body.len() > MAX_OUTPUT {
                    let mut obj = JsonObject::new();
                    obj.push("available", JsonValue::Bool(false));
                    obj.push(
                        "reason",
                        JsonValue::Str(format!(
                            "result larger than {} KiB; narrow the query (fewer series, or a label filter)",
                            MAX_OUTPUT / 1024
                        )),
                    );
                    return HttpResponse::json(200, &obj.into_value());
                }
                HttpResponse::new(status, body)
                    .with_header("Content-Type", "application/json")
                    .with_header("Cache-Control", "no-store")
            }
            Err(e) => HttpResponse::error(502, &format!("prometheus: {}", e)),
        }
    }
}

fn write_jpeg(b: Vec<u8>) -> HttpResponse {
    let len = b.len().to_string();
    HttpResponse::new(200, b)
        .with_header("Content-Type", "image/jpeg")
        .with_header("Cache-Control", "no-store")
        .with_header("Content-Length", &len)
}

/// The switch for each kind of push, as an object in settings order (API v1.27).
fn notify_kinds_json(n: &crate::notify::Notifier) -> JsonValue {
    let mut kinds = JsonObject::new();
    for (k, on) in n.kinds() {
        kinds.push(k, JsonValue::Bool(on));
    }
    kinds.into_value()
}

/// Reads `kinds` from a settings body: an object of known kind to true or false. Absent is empty.
fn parse_notify_kinds(val: Option<&JsonValue>) -> Result<HashMap<String, bool>, String> {
    let mut out = HashMap::new();
    let Some(val) = val else {
        return Ok(out);
    };
    if val.is_null() {
        return Ok(out);
    }
    let Some(map) = val.as_object() else {
        return Err(r#""kinds" must be an object of kind to true or false"#.to_string());
    };
    for (k, v) in map.iter() {
        if !crate::notify::is_kind(k) {
            let known: Vec<&str> = crate::notify::KINDS.iter().map(|(k, _)| *k).collect();
            return Err(format!("unknown kind {k:?} (known: {})", known.join(", ")));
        }
        let Some(on) = v.as_bool() else {
            return Err(format!("kind {k:?} must be true or false"));
        };
        out.insert(k.clone(), on);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http_util::TestServer;
    use crate::notify::Notifier;
    use crate::sampler::{
        crop_box, gh_search_argv, gh_search_repo_argv, gh_view_argv, is_screen_denied,
        parse_sips_pixels, read_tail, split_repos, TRANSCRIPT_TAIL,
    };
    use crate::tailnet::tailscale_ipv4;
    use std::fs;
    use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
    use vitruvian_remote_macagent_metrics::{
        ArgoApp, ArgoApps, Checks, ClaudeSession, ClaudeSessions, Host, PRs, Snapshot, CPU, PR,
        STATE_IDLE, STATE_WAITING_FOR_PERMISSION, STATE_WORKING,
    };

    static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(prefix: &str) -> PathBuf {
        let id = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "macagent-srv-{}-{}-{}-{}",
            prefix,
            std::process::id(),
            nanos,
            id
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn new_test_agent(prefix: &str) -> (Arc<Sampler>, Arc<Store>, Arc<Server>, PathBuf) {
        let dir = temp_dir(prefix);
        let sampler = Sampler::new(Duration::from_secs(1), "", "", Vec::new(), None);
        let store = Arc::new(Store::new(dir.clone()));
        store.ensure_token().unwrap();
        let srv = Server::new(Arc::clone(&sampler), Arc::clone(&store), "", "");
        (sampler, store, srv, dir)
    }

    fn paired_token(store: &Store) -> String {
        store.ensure_token().unwrap();
        store.write_pairing("123456").unwrap();
        store.claim_pairing("123456").unwrap()
    }

    #[test]
    fn test_permissions_answers_this_mac_with_the_five_services() {
        // The test binary exits non-zero as the probe child, so every status
        // here is "unknown": this covers the route and the shape, and the
        // unknown path only. `macagent_probe_test` covers the real read.
        let (_, _, srv, dir) = new_test_agent("permissions-loopback");
        let resp = srv.handle(
            &HttpRequest::new_test("GET", "/v1/permissions", "")
                .with_header("Host", "127.0.0.1:7411"),
        );
        assert_eq!(resp.status, 200, "{}", resp.body_string());
        assert_eq!(resp.header("Cache-Control"), Some("no-store"));
        let v = resp.json_value().unwrap();
        let services = v.get_array("services").expect("services array");
        let names: Vec<&str> = services.iter().map(|e| e.get_str("service")).collect();
        assert_eq!(
            names,
            [
                "full_disk_access",
                "screen_recording",
                "accessibility",
                "automation",
                "local_network"
            ]
        );
        for entry in services {
            assert!(
                matches!(
                    entry.get_str("status"),
                    "granted" | "denied" | "not_determined" | "unknown"
                ),
                "{}",
                entry.to_json_string()
            );
        }
        // No API reads Local Network without risking a prompt.
        assert_eq!(services[4].get_str("status"), "unknown");
        if cfg!(target_os = "macos") {
            assert!(v.get_str("responsible_path").starts_with('/'));
        }

        // A request without a Host header (curl over HTTP/1.0, say) is fine.
        let no_host = srv.handle(&HttpRequest::new_test("GET", "/v1/permissions", ""));
        assert_eq!(no_host.status, 200);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_permissions_refuses_everyone_but_this_mac() {
        let (sampler, store, _, dir) = new_test_agent("permissions-refuse");
        let srv = Server::new(sampler, Arc::clone(&store), "", "").with_lan(true);
        let tok = paired_token(&store);
        for (addr, auth) in [
            ("192.168.1.50:4444", None),
            ("192.168.1.50:4444", Some(format!("Bearer {tok}"))),
            ("100.64.0.9:4444", None),
            ("100.64.0.9:4444", Some(format!("Bearer {tok}"))),
        ] {
            let mut req = HttpRequest::new_test("GET", "/v1/permissions", "")
                .with_remote_addr(addr)
                .with_header("Host", "mac.local:7411");
            if let Some(auth) = &auth {
                req = req.with_header("Authorization", auth);
            }
            let resp = srv.handle(&req);
            assert_eq!(resp.status, 403, "{addr} with auth {auth:?}");
        }
        // A web page that rebinds a name to 127.0.0.1 still sends its own Host.
        let rebound = srv.handle(
            &HttpRequest::new_test("GET", "/v1/permissions", "")
                .with_header("Host", "evil.example:7411"),
        );
        assert_eq!(rebound.status, 403);
        // Read-only: nothing to post.
        let post = srv.handle(
            &HttpRequest::new_test("POST", "/v1/permissions", "{}")
                .with_header("Host", "127.0.0.1:7411"),
        );
        assert_eq!(post.status, 405);
        assert_eq!(post.header("Allow"), Some("GET, HEAD"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_read_endpoints_are_get_only() {
        let (_, _, srv, dir) = new_test_agent("read-get-only");
        for path in [
            "/v1/metrics",
            "/v1/host",
            "/v1/processes",
            "/v1/vms",
            "/v1/containers",
            "/v1/k8s",
            "/v1/sessions",
            "/v1/tv",
            "/healthz",
        ] {
            for method in ["POST", "PUT", "DELETE", "PATCH"] {
                let req = HttpRequest::new_test(method, path, "");
                let resp = srv.handle(&req);
                assert_eq!(resp.status, 405, "{} {}", method, path);
                assert_eq!(
                    resp.header("Allow"),
                    Some("GET, HEAD"),
                    "{} {}",
                    method,
                    path
                );
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_tv_get_only_and_act_route() {
        let (_, store, srv, dir) = new_test_agent("tv-act-route");
        let post_tv = HttpRequest::new_test("POST", "/v1/tv", r#"{"action":"toggle_power"}"#);
        let resp_tv = srv.handle(&post_tv);
        assert_eq!(resp_tv.status, 405);
        assert_eq!(resp_tv.header("Allow"), Some("GET, HEAD"));

        let post_act_unpaired =
            HttpRequest::new_test("POST", "/v1/tv/act", r#"{"action":"toggle_power"}"#);
        assert_eq!(srv.handle(&post_act_unpaired).status, 401);

        let tok = paired_token(&store);
        let post_act_paired = HttpRequest::new_test("POST", "/v1/tv/act", r#"{"action":""}"#)
            .with_header("Authorization", &format!("Bearer {tok}"));
        // The route exists and accepts a paired caller. What it answers next
        // depends on the host: 400 for the empty action where adb is installed,
        // 503 on a CI runner with no adb. Either proves the act route is wired.
        let status = srv.handle(&post_act_paired).status;
        assert!(
            ![401, 404, 405].contains(&status),
            "POST /v1/tv/act with a token should reach the TV handler, got {status}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_act_endpoints_refuse_an_unpaired_caller() {
        let (_, store, srv, dir) = new_test_agent("act-unpaired");
        for (method, path) in [
            ("POST", "/v1/exec"),
            ("GET", "/v1/clipboard"),
            ("POST", "/v1/clipboard"),
            ("POST", "/v1/audio"),
            ("POST", "/v1/power"),
        ] {
            let req = HttpRequest::new_test(method, path, "{}");
            let resp = srv.handle(&req);
            assert_eq!(resp.status, 401, "{} {}", method, path);
            assert!(
                resp.header("WWW-Authenticate").is_some(),
                "{} {}",
                method,
                path
            );
        }

        let req = HttpRequest::new_test(
            "POST",
            "/v1/exec",
            r#"{"kind":"shell","command":"echo hi"}"#,
        )
        .with_header("Authorization", &format!("Bearer {}", "a".repeat(64)));
        let resp = srv.handle(&req);
        assert_eq!(resp.status, 403);

        assert!(!store.authorized(""));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_healthz_before_and_after_the_first_sample() {
        let (sampler, store, srv, dir) = new_test_agent("healthz");
        let get = || -> (u16, JsonValue) {
            let req = HttpRequest::new_test("GET", "/healthz", "");
            let resp = srv.handle(&req);
            let body = JsonValue::parse(&resp.body_string()).unwrap();
            (resp.status, body)
        };

        let (code, body) = get();
        assert_eq!(code, 503);
        assert_eq!(body.get_i64("sample_age_ms"), -1);
        assert_eq!(body.get_bool("read_only"), false);
        assert_eq!(body.get_bool("paired"), false);

        store.write_pairing("482917").unwrap();
        store.claim_pairing("482917").unwrap();
        let (_, body) = get();
        assert_eq!(body.get_bool("paired"), true);

        sampler.set_snapshot(Snapshot {
            sampled_at: Timestamp::now(),
            ..Default::default()
        });
        let (code, _) = get();
        assert_eq!(code, 200);

        sampler.set_snapshot(Snapshot {
            sampled_at: Timestamp::now().sub(Duration::from_secs(45)),
            ..Default::default()
        });
        let (code, _) = get();
        assert_eq!(code, 503);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_metrics_and_host_are_served_as_json_with_no_store() {
        let (sampler, _, srv, dir) = new_test_agent("metrics-host");
        sampler.set_snapshot(Snapshot {
            sampled_at: Timestamp::now(),
            cpu: CPU {
                ready: true,
                busy_percent: 12.5,
                ..Default::default()
            },
            ..Default::default()
        });
        sampler.set_host(Host {
            hostname: "atlas".to_string(),
            cores: 16,
            mac_address: "a2:26:7e:45:c1:2d".to_string(),
            wake_on_lan: true,
            ..Default::default()
        });

        for (path, want) in [
            ("/v1/metrics", r#""busy_percent":12.5"#),
            ("/v1/host", r#""mac_address":"a2:26:7e:45:c1:2d""#),
            ("/v1/host", r#""agent_version":""#),
        ] {
            let req = HttpRequest::new_test("GET", path, "");
            let resp = srv.handle(&req);
            assert_eq!(resp.header("Content-Type"), Some("application/json"));
            assert_eq!(resp.header("Cache-Control"), Some("no-store"));
            let body = resp.body_string();
            assert!(
                body.contains(want),
                "{}: {} does not contain {}",
                path,
                body,
                want
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_tailscale_ipv4_only_matches_cgnat() {
        if let Some(ip) = tailscale_ipv4() {
            assert!(ip.starts_with("100."), "returned {}", ip);
        }
    }

    #[test]
    fn test_promql_overflow_is_a_reason_not_a_cut() {
        let dir = temp_dir("promql-overflow");
        let big = TestServer::start(|_req: &HttpRequest| {
            let mut body = Vec::from(&b"{\"status\":\"success\",\"data\":{\"result\":[\""[..]);
            body.extend(std::iter::repeat(b'x').take(MAX_OUTPUT + 10));
            body.extend_from_slice(b"\"]}}");
            HttpResponse::new(200, body).with_header("Content-Type", "application/json")
        });
        let sampler = Sampler::new(Duration::from_secs(1), "", "", Vec::new(), None);
        let store = Arc::new(Store::new(dir.clone()));
        let srv = Server::new(sampler, store, big.url(), "");

        let req = HttpRequest::new_test("GET", "/v1/promql?q=up", "");
        let resp = srv.handle(&req);
        let got = JsonValue::parse(&resp.body_string()).unwrap();
        assert_eq!(got.get_bool("available"), false);
        assert!(got.get_str("reason").contains("narrow the query"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_pr_action_argv_is_fixed() {
        for (action, want) in [
            (
                "approve",
                vec![
                    "pr",
                    "review",
                    "2226",
                    "--repo",
                    "VitruvianSoftware/vitruvian-core",
                    "--approve",
                ],
            ),
            (
                "merge",
                vec![
                    "pr",
                    "merge",
                    "2226",
                    "--repo",
                    "VitruvianSoftware/vitruvian-core",
                    "--merge",
                ],
            ),
            (
                "auto_merge",
                vec![
                    "pr",
                    "merge",
                    "2226",
                    "--repo",
                    "VitruvianSoftware/vitruvian-core",
                    "--auto",
                    "--merge",
                ],
            ),
            (
                "ready",
                vec![
                    "pr",
                    "ready",
                    "2226",
                    "--repo",
                    "VitruvianSoftware/vitruvian-core",
                ],
            ),
        ] {
            let got = pr_action_argv(action, "VitruvianSoftware/vitruvian-core", 2226).unwrap();
            assert_eq!(got, want);
        }
        assert!(pr_action_argv("close", "o/r", 1).is_err());
        let got = pr_action_argv("merge", "--admin", 1).unwrap();
        assert_eq!(got[3], "--repo");
        assert_eq!(got[4], "--admin");
    }

    #[test]
    fn test_argo_sync_argv_carries_the_cluster_flags() {
        let got = argo_sync_argv(
            "/Users/alice/.kube/cluster.yaml",
            "default",
            "argocd",
            "cnpg-operator",
        );
        let want = vec![
            "--kubeconfig",
            "/Users/alice/.kube/cluster.yaml",
            "--context",
            "default",
            "-n",
            "argocd",
            "patch",
            "application",
            "cnpg-operator",
            "--type",
            "merge",
            "-p",
            r#"{"operation":{"initiatedBy":{"username":"vitruvian-remote"},"sync":{}}}"#,
        ];
        assert_eq!(got, want);

        let got2 = argo_sync_argv("", "default", "argocd", "x");
        assert_eq!(got2[0], "--context");
    }

    #[test]
    fn test_gh_argv_asks_for_the_fields_the_parser_reads() {
        let view = gh_view_argv("o/r", 12).join(" ");
        for field in [
            "isDraft",
            "headRefName",
            "baseRefName",
            "mergeStateStatus",
            "reviewDecision",
            "statusCheckRollup",
            "autoMergeRequest",
            "author",
        ] {
            assert!(view.contains(field), "missing {}", field);
        }

        let search = gh_search_argv("@me").join(" ");
        for field in ["number", "repository", "title", "url", "updatedAt"] {
            assert!(search.contains(field), "missing {}", field);
        }
        assert!(gh_search_repo_argv("o/r").join(" ").contains("--repo o/r"));
    }

    #[test]
    fn test_resume_argv_passes_the_session_id_as_a_value() {
        let got = resume_argv("b4d0359c-d7e1-4db0-8960-536873764a56", "carry on");
        let want = vec![
            "claude",
            "--resume",
            "b4d0359c-d7e1-4db0-8960-536873764a56",
            "-p",
            "carry on",
            "--output-format",
            "text",
        ];
        assert_eq!(got, want);
    }

    /// Every path the phone's AgentClient.kt calls is routed. The Rust port
    /// once renamed two of them and the phone got 404 for six weeks.
    #[test]
    fn test_every_path_the_phone_calls_is_routed() {
        let client =
            include_str!("../../../src/main/kotlin/dev/vitruvian/remote/state/AgentClient.kt");
        let mut paths: Vec<&str> = client
            .split('"')
            .skip(1)
            .step_by(2)
            .filter(|s| s.starts_with("/v1/"))
            .map(|s| s.split('?').next().unwrap_or(s))
            .collect();
        paths.sort();
        paths.dedup();
        assert!(paths.len() > 20, "found only {paths:?}");
        let (_, _, srv, dir) = new_test_agent("phone-paths");
        // POST without a token never runs a handler with side effects: act
        // paths answer 401, read-only paths 405. Only the router says
        // "not found".
        let mut missing = Vec::new();
        for p in &paths {
            let resp = srv.handle(&HttpRequest::new_test("POST", *p, "{}"));
            if resp.status == 404 && resp.body_string().contains("\"not found\"") {
                missing.push(*p);
            }
        }
        assert!(missing.is_empty(), "the agent does not route {missing:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_question_routes_and_the_a2ui_gate() {
        let (_, store, srv, dir) = new_test_agent("claude-questions");
        let tok = paired_token(&store);
        // The phone-facing endpoints are act tier.
        for (method, path) in [
            ("GET", "/v1/claude/questions"),
            ("GET", "/v1/claude/ag-ui/stream"),
            ("POST", "/v1/claude/questions/answer"),
            ("POST", "/v1/claude/questions/busy"),
        ] {
            let resp = srv.handle(&HttpRequest::new_test(method, path, "{}"));
            assert_eq!(resp.status, 401, "{path}");
        }
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test("POST", "/v1/claude/ag-ui/stream", "{}")
                    .with_header("Authorization", &format!("Bearer {tok}")),
            )
            .status,
            405
        );
        assert!(!srv.phone.supports(A2UI_CAPABILITY));

        // A phone link that says a2ui opens the gate; one that does not shuts it.
        let link = |caps: &str| {
            let body =
                format!(r#"{{"device":{{"model":"Pixel"}},"tools":[],"capabilities":{caps}}}"#);
            let req = HttpRequest::new_test("POST", "/v1/phone/link", body)
                .with_header("Authorization", &format!("Bearer {tok}"));
            let _ = srv.handle(&req);
        };
        link(r#"["a2ui"]"#);
        assert!(srv.phone.supports(A2UI_CAPABILITY));
        link("[]");
        assert!(!srv.phone.supports(A2UI_CAPABILITY));

        // Polling the questions list is itself proof the phone draws A2UI.
        let req = HttpRequest::new_test("GET", "/v1/claude/questions", "")
            .with_header("Authorization", &format!("Bearer {tok}"));
        let resp = srv.handle(&req);
        assert_eq!(resp.status, 200);
        let body = JsonValue::parse(&resp.body_string()).unwrap();
        assert!(body.get("pending").unwrap().as_array().unwrap().is_empty());
        assert!(body.get("forms").is_some());
        assert!(srv.phone.supports(A2UI_CAPABILITY));

        // The hook's "this call finished" report: hook token only.
        let hook_tok = store.ensure_hook_token().unwrap();
        let body = r#"{"hook_event_name":"PostToolUse","session_id":"s-1","tool_name":"Bash","tool_input":{}}"#;
        let resp = srv.handle(&HttpRequest::new_test(
            "POST",
            "/v1/claude/questions/settled",
            body,
        ));
        assert!(resp.status == 401 || resp.status == 403, "{}", resp.status);
        let req = HttpRequest::new_test("POST", "/v1/claude/questions/settled", body)
            .with_header("Authorization", &format!("Bearer {hook_tok}"));
        let resp = srv.handle(&req);
        assert_eq!(resp.status, 200);
        assert_eq!(resp.body_string().trim(), r#"{"dropped":0}"#);
        let _ = fs::remove_dir_all(&dir);
    }

    /// v1.20: Vitruvian Hub asks the phone to let a screen answer Claude; the
    /// phone lists it as a `pair` question, answers it, and Hub reads the decision.
    #[test]
    fn test_hub_screen_pairing_end_to_end() {
        let (_, store, srv, dir) = new_test_agent("hub-pair");
        let tok = paired_token(&store);
        let bearer = format!("Bearer {tok}");
        let call = |method: &str, path: &str, body: &str| {
            let req =
                HttpRequest::new_test(method, path, body).with_header("Authorization", &bearer);
            let resp = srv.handle(&req);
            (
                resp.status,
                JsonValue::parse(&resp.body_string()).unwrap_or(JsonValue::Null),
            )
        };

        // Act tier, and loopback only even with the token.
        for (method, path) in [
            ("POST", "/v1/hub/pair"),
            ("GET", "/v1/hub/pair"),
            ("POST", "/v1/hub/pair/cancel"),
        ] {
            assert_eq!(
                srv.handle(&HttpRequest::new_test(method, path, "{}"))
                    .status,
                401,
                "{path}"
            );
        }
        let far = HttpRequest::new_test(
            "POST",
            "/v1/hub/pair",
            r#"{"screen":"Lake","code":"482917"}"#,
        )
        .with_header("Authorization", &bearer)
        .with_remote_addr("192.168.1.20:5000");
        assert_eq!(srv.handle(&far).status, 403);

        // Bad bodies.
        for body in [
            r#"{"screen":"Lake","code":"48291"}"#,
            r#"{"screen":"Lake","code":"48291x"}"#,
            r#"{"screen":"Lake","code":"4829170"}"#,
            r#"{"screen":"  ","code":"482917"}"#,
            r#"{"code":"482917"}"#,
        ] {
            assert_eq!(call("POST", "/v1/hub/pair", body).0, 400, "{body}");
        }

        // Ask: listed for the phone at once, as kind "pair" with its screen.
        let (status, asked) = call(
            "POST",
            "/v1/hub/pair",
            r#"{"screen":" Lake Office display ","code":"482917"}"#,
        );
        assert_eq!(status, 200);
        let id = asked.get_str("id").to_string();
        assert!(id.starts_with("q-"), "{id}");
        assert!(!asked.get_str("expires_at").is_empty());
        let (_, list) = call("GET", "/v1/claude/questions", "");
        let pending = list.get("pending").unwrap().as_array().unwrap().to_vec();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].get_str("kind"), "pair");
        assert_eq!(
            pending[0].get_str("summary"),
            "Lake Office display wants to answer Claude"
        );
        assert!(pending[0]
            .get("a2ui")
            .unwrap()
            .to_json_string()
            .contains("482 917"));
        assert_eq!(
            call("GET", &format!("/v1/hub/pair?id={id}"), "")
                .1
                .get_str("decision"),
            "pending"
        );

        // Only allow or deny answers it.
        let answer = |name: &str| {
            call(
                "POST",
                "/v1/claude/questions/answer",
                &format!(r#"{{"id":"{id}","action":{{"name":"{name}","context":{{}}}}}}"#),
            )
        };
        assert_eq!(answer("approve").0, 400);
        let (status, body) = answer("allow");
        assert_eq!(status, 200);
        assert_eq!(body.to_json_string(), "{}");
        // Gone from the list; Hub reads the decision, and reads it again.
        let (_, list) = call("GET", "/v1/claude/questions", "");
        assert!(list.get("pending").unwrap().as_array().unwrap().is_empty());
        for _ in 0..2 {
            assert_eq!(
                call("GET", &format!("/v1/hub/pair?id={id}"), "")
                    .1
                    .get_str("decision"),
                "allow"
            );
        }
        assert_eq!(answer("deny").0, 404);

        // Deny, and cancel (the Mac answered first): cancel takes it off the phone.
        let (_, second) = call(
            "POST",
            "/v1/hub/pair",
            r#"{"screen":"Kitchen tablet","code":"000123"}"#,
        );
        let id2 = second.get_str("id").to_string();
        assert_eq!(
            call(
                "POST",
                "/v1/hub/pair/cancel",
                &format!(r#"{{"id":"{id2}"}}"#)
            ),
            (200, JsonValue::parse("{}").unwrap())
        );
        let (_, list) = call("GET", "/v1/claude/questions", "");
        assert!(list.get("pending").unwrap().as_array().unwrap().is_empty());
        assert_eq!(
            call("GET", &format!("/v1/hub/pair?id={id2}"), "")
                .1
                .get_str("decision"),
            "expired"
        );
        assert_eq!(
            call(
                "POST",
                "/v1/hub/pair/cancel",
                &format!(r#"{{"id":"{id2}"}}"#)
            )
            .0,
            200
        );
        assert_eq!(call("POST", "/v1/hub/pair/cancel", "{}").0, 400);
        assert_eq!(
            call("GET", "/v1/hub/pair?id=q-nope", "")
                .1
                .get_str("decision"),
            "expired"
        );

        // A pair question is never settled by a finished tool call.
        let (_, third) = call(
            "POST",
            "/v1/hub/pair",
            r#"{"screen":"Den","code":"111111"}"#,
        );
        assert!(!srv.questions.settle("", "", &JsonValue::Null));
        assert_eq!(srv.questions.len(), 1);
        let id3 = third.get_str("id").to_string();
        let (status, _) = call(
            "POST",
            "/v1/claude/questions/answer",
            &format!(r#"{{"id":"{id3}","action":{{"name":"deny"}}}}"#),
        );
        assert_eq!(status, 200);
        assert_eq!(
            call("GET", &format!("/v1/hub/pair?id={id3}"), "")
                .1
                .get_str("decision"),
            "deny"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_the_phones_permission_paths_are_routed() {
        // The paths AgentClient.kt calls. Unknown ids and empty bodies get
        // 400/404 from the handlers; "not found" from the router would be a
        // 404 too, so the error text tells them apart.
        let (_, store, srv, dir) = new_test_agent("claude-perm-paths");
        let tok = paired_token(&store);
        for path in [
            "/v1/claude/permissions/decide",
            "/v1/claude/permission/decide",
            "/v1/claude/permissions/enabled",
            "/v1/claude/permission/enabled",
        ] {
            let req = HttpRequest::new_test("POST", path, r#"{"id":"p-404","decision":"allow"}"#)
                .with_header("Authorization", &format!("Bearer {tok}"));
            let resp = srv.handle(&req);
            let body = resp.body_string();
            assert!(
                !body.contains("\"not found\""),
                "{path} is not routed: {body}"
            );
            assert_ne!(resp.status, 401, "{path}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_claude_resume_requires_both_fields() {
        let (_, store, srv, dir) = new_test_agent("claude-resume-req");
        let tok = paired_token(&store);
        for body in [r#"{"prompt":"go on"}"#, r#"{"session_id":"abc"}"#, r#"{}"#] {
            let req = HttpRequest::new_test("POST", "/v1/claude/resume", body)
                .with_header("Authorization", &format!("Bearer {}", tok));
            let resp = srv.handle(&req);
            assert_eq!(resp.status, 400, "{}", body);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v12_act_endpoints_refuse_an_unpaired_caller() {
        let (_, _, srv, dir) = new_test_agent("v12-act");
        for (method, path) in [
            ("POST", "/v1/exec/stream"),
            ("POST", "/v1/claude/resume"),
            ("POST", "/v1/prs/action"),
            ("POST", "/v1/argocd/sync"),
            ("POST", "/v1/notify/test"),
            ("GET", "/v1/screen"),
        ] {
            let req = HttpRequest::new_test(method, path, "{}");
            let resp = srv.handle(&req);
            assert_eq!(resp.status, 401, "{} {}", method, path);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v12_read_endpoints_need_no_token() {
        let (sampler, _, srv, dir) = new_test_agent("v12-read");
        sampler.set_claude_sessions(ClaudeSessions {
            running: 0,
            sessions: vec![ClaudeSession {
                session_id: "b4d0359c".to_string(),
                project: "/Users/alice/core".to_string(),
                state: STATE_WAITING_FOR_PERMISSION.to_string(),
                last_tool: "Bash".to_string(),
                ..Default::default()
            }],
        });
        sampler.set_prs(PRs {
            available: true,
            reason: String::new(),
            sampled_at: Timestamp::ZERO,
            prs: vec![PR {
                repo: "o/r".to_string(),
                number: 1,
                checks: Checks {
                    success: 26,
                    skipped: 19,
                    ..Default::default()
                },
                ..Default::default()
            }],
        });
        sampler.set_argocd(ArgoApps {
            available: true,
            reason: String::new(),
            apps: vec![ArgoApp {
                name: "cnpg-operator".to_string(),
                sync: "Synced".to_string(),
                ..Default::default()
            }],
        });

        for (path, want) in [
            ("/v1/claude/sessions", r#""state":"waiting_for_permission""#),
            ("/v1/prs", r#""success":26"#),
            ("/v1/argocd", r#""name":"cnpg-operator""#),
        ] {
            let req = HttpRequest::new_test("GET", path, "");
            let resp = srv.handle(&req);
            assert_eq!(resp.status, 200);
            let body = resp.body_string();
            assert!(body.contains(want), "{}: {} missing {}", path, body, want);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_screen_success_path_with_an_injected_capture() {
        let (sampler, store, _, dir) = new_test_agent("screen-ok");
        let calls = Arc::new(AtomicI32::new(0));
        let last_width = Arc::new(AtomicI32::new(0));
        let last_region = Arc::new(Mutex::new(ScreenRegion::default()));

        let calls_c = Arc::clone(&calls);
        let width_c = Arc::clone(&last_width);
        let region_c = Arc::clone(&last_region);
        let srv = Server::new(sampler, Arc::clone(&store), "", "").with_capture(Arc::new(
            move |width, region| {
                calls_c.fetch_add(1, Ordering::SeqCst);
                width_c.store(width, Ordering::SeqCst);
                *region_c.lock().unwrap() = region;
                Ok(vec![0xFF, 0xD8, 0xFF, 0xE0, b'j', b'p', b'g'])
            },
        ));
        let tok = paired_token(&store);

        let get = |q: &str| -> HttpResponse {
            let req = HttpRequest::new_test("GET", &format!("/v1/screen{}", q), "")
                .with_header("Authorization", &format!("Bearer {}", tok));
            srv.handle(&req)
        };

        let resp = get("?width=1000");
        assert_eq!(resp.status, 200);
        assert_eq!(resp.header("Content-Type"), Some("image/jpeg"));
        assert_eq!(resp.header("Cache-Control"), Some("no-store"));
        assert_eq!(resp.body_bytes().len(), 7);
        assert_eq!(last_width.load(Ordering::SeqCst), 1000);

        let _ = get("?width=1000");
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let _ = get("?width=400");
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        let resp = get("?width=400&x=0.25&y=0.5&w=0.25&h=0.25");
        assert_eq!(resp.status, 200);
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        assert_eq!(
            *last_region.lock().unwrap(),
            ScreenRegion {
                x: 0.25,
                y: 0.5,
                w: 0.25,
                h: 0.25
            }
        );

        let _ = get("?width=400&x=0.25&y=0.5&w=0.25&h=0.25");
        assert_eq!(calls.load(Ordering::SeqCst), 3);

        for q in [
            "?x=0.5",
            "?x=0.9&y=0&w=0.5&h=0.5",
            "?x=0&y=0&w=0.01&h=0.01",
            "?x=a&y=0&w=1&h=1",
        ] {
            let resp = get(&format!("?width=400&{}", &q[1..]));
            assert_eq!(resp.status, 400, "{}", q);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 3);

        let _ = get("?width=99999");
        assert_eq!(last_width.load(Ordering::SeqCst), MAX_SCREEN_WIDTH);

        let _ = get("?width=1");
        assert_eq!(last_width.load(Ordering::SeqCst), MIN_SCREEN_WIDTH);

        let resp = get("?width=wide");
        assert_eq!(resp.status, 400);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_screen_denied_is_a_503_with_the_documented_reason() {
        let (sampler, store, _, dir) = new_test_agent("screen-denied");
        let srv =
            Server::new(sampler, Arc::clone(&store), "", "").with_capture(Arc::new(|_, _| {
                Err(ERR_SCREEN_RECORDING_DENIED.to_string())
            }));
        let tok = paired_token(&store);

        let req = HttpRequest::new_test("GET", "/v1/screen", "")
            .with_header("Authorization", &format!("Bearer {}", tok));
        let resp = srv.handle(&req);
        assert_eq!(resp.status, 503);
        let got = JsonValue::parse(&resp.body_string()).unwrap();
        assert_eq!(got.get_bool("available"), false);
        assert_eq!(got.get_str("reason"), SCREEN_DENIED_REASON);
        assert!(SCREEN_DENIED_REASON.contains("System Settings"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_is_screen_denied_recognises_the_real_refusal() {
        assert!(is_screen_denied("could not create image from display\n"));
        assert!(is_screen_denied(
            "screencapture: not authorized to capture the screen"
        ));
        assert!(!is_screen_denied(
            "screencapture: cannot write file to /tmp: No space left on device"
        ));
        assert!(!is_screen_denied(""));
    }

    #[test]
    fn test_notify_test_says_so_when_unconfigured() {
        let (_, store, srv, dir) = new_test_agent("notify-unconf");
        let tok = paired_token(&store);
        let req = HttpRequest::new_test("POST", "/v1/notify/test", "{}")
            .with_header("Authorization", &format!("Bearer {}", tok));
        let resp = srv.handle(&req);
        assert_eq!(resp.status, 400);
        let got = JsonValue::parse(&resp.body_string()).unwrap();
        assert!(got.get_str("error").contains("--ntfy-url"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_notify_settings_switch_kinds() {
        let notifier = Arc::new(Notifier::new("https://ntfy.example", "t", ""));
        let sampler = Sampler::new(
            Duration::from_secs(1),
            "",
            "",
            Vec::new(),
            Some(Arc::clone(&notifier)),
        );
        let dir =
            std::env::temp_dir().join(format!("macagent-notify-kinds-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = Arc::new(Store::new(dir.clone()));
        store.ensure_token().unwrap();
        let tok = paired_token(&store);
        let srv = Server::new(sampler, Arc::clone(&store), "", "");
        let post = |body: &str| {
            srv.handle(
                &HttpRequest::new_test("POST", "/v1/notify/settings", body)
                    .with_header("Authorization", &format!("Bearer {}", tok)),
            )
        };

        // healthz lists every kind with its default.
        let health = JsonValue::parse(
            &srv.handle(&HttpRequest::new_test("GET", "/healthz", ""))
                .body_string(),
        )
        .unwrap();
        let kinds = health.get("notify").unwrap().get("kinds").unwrap();
        assert_eq!(kinds.get_bool("questions"), true);
        assert_eq!(kinds.get_bool("turns"), false);

        // Kinds alone: the master switch is left as it was, the rest keep theirs, and it is saved.
        let resp = post(r#"{"kinds":{"turns":true}}"#);
        assert_eq!(resp.status, 200, "{}", resp.body_string());
        let got = JsonValue::parse(&resp.body_string()).unwrap();
        assert_eq!(got.get_bool("enabled"), true);
        assert_eq!(got.get("kinds").unwrap().get_bool("turns"), true);
        assert_eq!(got.get("kinds").unwrap().get_bool("questions"), true);
        assert!(notifier.kind_enabled("turns"));
        assert_eq!(store.notify_kinds().get("turns"), Some(&true));
        assert_eq!(store.notify_kinds().get("questions"), Some(&true));

        // The old body still works and leaves the kinds alone.
        let resp = post(r#"{"enabled":false}"#);
        assert_eq!(resp.status, 200);
        assert!(!notifier.enabled());
        assert!(notifier.kind_enabled("turns"));

        // Both at once.
        let resp = post(r#"{"enabled":true,"kinds":{"turns":false,"prs":true}}"#);
        assert_eq!(resp.status, 200);
        assert!(notifier.enabled());
        assert!(!notifier.kind_enabled("turns"));
        assert!(notifier.kind_enabled("prs"));

        // Refused: nothing to change, an unknown kind, a non-boolean, kinds not an object.
        for bad in [
            "{}",
            r#"{"kinds":{}}"#,
            r#"{"kinds":{"bogus":true}}"#,
            r#"{"kinds":{"turns":"yes"}}"#,
            r#"{"kinds":["turns"]}"#,
            r#"{"enabled":"yes"}"#,
        ] {
            assert_eq!(post(bad).status, 400, "{bad}");
        }
        // A refused body changed nothing.
        assert!(notifier.kind_enabled("prs"));
        assert!(!notifier.kind_enabled("turns"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_healthz_reports_notify_configuration() {
        let (_, _, srv, dir) = new_test_agent("healthz-notify");
        let resp = srv.handle(&HttpRequest::new_test("GET", "/healthz", ""));
        let body = JsonValue::parse(&resp.body_string()).unwrap();
        let n = body.get("notify").unwrap();
        assert_eq!(n.get_bool("configured"), false);
        assert_eq!(n.get_str("topic"), "");

        let notifier = Arc::new(Notifier::new(
            "https://ntfy.example",
            "vitruvian-remote",
            "s3cr3t",
        ));
        let sampler2 = Sampler::new(Duration::from_secs(1), "", "", Vec::new(), Some(notifier));
        let store2 = Arc::new(Store::new(dir.clone()));
        store2.ensure_token().unwrap();
        let srv2 = Server::new(sampler2, store2, "", "");
        let resp2 = srv2.handle(&HttpRequest::new_test("GET", "/healthz", ""));
        let text = resp2.body_string();
        assert!(text.contains(r#""configured":true"#));
        assert!(text.contains(r#""topic":"vitruvian-remote""#));
        assert!(!text.contains("s3cr3t"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_split_repos_drops_empties() {
        let got = split_repos(" a/b , , c/d ,");
        assert_eq!(got, vec!["a/b", "c/d"]);
        assert!(split_repos("").is_empty());
    }

    #[test]
    fn test_session_notifications_fire_on_transitions_only() {
        let received: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let rec_clone = Arc::clone(&received);
        let up = TestServer::start(move |req: &HttpRequest| {
            let title = req.header("Title").to_string();
            let body = req.body_string();
            rec_clone.lock().unwrap().push((title, body));
            HttpResponse::new(200, b"ok".to_vec())
        });

        let notifier = Arc::new(Notifier::new(up.url(), "topic", ""));
        // Session pushes are off until someone switches them on (API v1.27).
        let quiet = Sampler::new(
            Duration::from_secs(1),
            "",
            "",
            Vec::new(),
            Some(Arc::new(Notifier::new(up.url(), "topic", ""))),
        );
        quiet.notify_session_transitions(&ClaudeSessions {
            running: 0,
            sessions: vec![ClaudeSession {
                session_id: "quiet".to_string(),
                project: "/Users/alice/core".to_string(),
                state: STATE_WAITING_FOR_PERMISSION.to_string(),
                last_tool: "Bash".to_string(),
                ..Default::default()
            }],
        });
        assert_eq!(
            received.lock().unwrap().len(),
            0,
            "waiting pushes are off by default"
        );
        notifier.set_kinds(&std::collections::HashMap::from([
            (crate::notify::KIND_WAITING.to_string(), true),
            (crate::notify::KIND_TURNS.to_string(), true),
        ]));
        let s = Sampler::new(Duration::from_secs(1), "", "", Vec::new(), Some(notifier));

        let waiting = ClaudeSessions {
            running: 0,
            sessions: vec![ClaudeSession {
                session_id: "abc".to_string(),
                project: "/Users/alice/core".to_string(),
                state: STATE_WAITING_FOR_PERMISSION.to_string(),
                last_tool: "Bash".to_string(),
                ..Default::default()
            }],
        };
        s.notify_session_transitions(&waiting);
        assert_eq!(received.lock().unwrap().len(), 1);
        assert_eq!(received.lock().unwrap()[0].0, "Claude Code may be waiting");
        assert_eq!(
            received.lock().unwrap()[0].1,
            "core · Bash · no result for 90 s"
        );

        s.notify_session_transitions(&waiting);
        assert_eq!(received.lock().unwrap().len(), 1);

        let working = ClaudeSessions {
            running: 0,
            sessions: vec![ClaudeSession {
                session_id: "abc".to_string(),
                project: "/Users/alice/core".to_string(),
                state: STATE_WORKING.to_string(),
                ..Default::default()
            }],
        };
        s.notify_session_transitions(&working);

        let idle = ClaudeSessions {
            running: 0,
            sessions: vec![ClaudeSession {
                session_id: "abc".to_string(),
                project: "/Users/alice/core".to_string(),
                state: STATE_IDLE.to_string(),
                last_text: "All four gates are green.".to_string(),
                ..Default::default()
            }],
        };
        s.notify_session_transitions(&idle);
        assert_eq!(received.lock().unwrap().len(), 2);
        assert_eq!(received.lock().unwrap()[1].0, "Claude Code finished a turn");

        let notifier2 = Arc::new(Notifier::new(up.url(), "topic", ""));
        let s2 = Sampler::new(Duration::from_secs(1), "", "", Vec::new(), Some(notifier2));
        let before = received.lock().unwrap().len();
        s2.notify_session_transitions(&idle);
        assert_eq!(received.lock().unwrap().len(), before);
    }

    #[test]
    fn test_pr_notifications_fire_on_verdict_changes_only() {
        let received: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let rec_clone = Arc::clone(&received);
        let up = TestServer::start(move |req: &HttpRequest| {
            let title = req.header("Title").to_string();
            let prio = req.header("Priority").to_string();
            rec_clone.lock().unwrap().push((title, prio));
            HttpResponse::new(200, b"ok".to_vec())
        });

        let notifier = Arc::new(Notifier::new(up.url(), "topic", ""));
        notifier.set_kinds(&std::collections::HashMap::from([(
            crate::notify::KIND_PRS.to_string(),
            true,
        )]));
        let s = Sampler::new(Duration::from_secs(1), "", "", Vec::new(), Some(notifier));

        let pending = PRs {
            available: true,
            reason: String::new(),
            sampled_at: Timestamp::ZERO,
            prs: vec![PR {
                repo: "o/r".to_string(),
                number: 7,
                title: "a change".to_string(),
                checks: Checks {
                    success: 3,
                    pending: 1,
                    ..Default::default()
                },
                ..Default::default()
            }],
        };
        let green = PRs {
            available: true,
            reason: String::new(),
            sampled_at: Timestamp::ZERO,
            prs: vec![PR {
                repo: "o/r".to_string(),
                number: 7,
                title: "a change".to_string(),
                checks: Checks {
                    success: 4,
                    ..Default::default()
                },
                ..Default::default()
            }],
        };
        let red = PRs {
            available: true,
            reason: String::new(),
            sampled_at: Timestamp::ZERO,
            prs: vec![PR {
                repo: "o/r".to_string(),
                number: 7,
                title: "a change".to_string(),
                checks: Checks {
                    success: 3,
                    failure: 1,
                    ..Default::default()
                },
                ..Default::default()
            }],
        };

        s.notify_pr_transitions(&pending);
        assert_eq!(received.lock().unwrap().len(), 0);

        s.notify_pr_transitions(&green);
        assert_eq!(received.lock().unwrap().len(), 1);
        assert_eq!(received.lock().unwrap()[0].0, "PR #7 checks green");

        s.notify_pr_transitions(&green);
        assert_eq!(received.lock().unwrap().len(), 1);

        s.notify_pr_transitions(&red);
        assert_eq!(received.lock().unwrap().len(), 2);
        assert_eq!(received.lock().unwrap()[1].1, "high");

        let notifier2 = Arc::new(Notifier::new(up.url(), "topic", ""));
        let s2 = Sampler::new(Duration::from_secs(1), "", "", Vec::new(), Some(notifier2));
        let before = received.lock().unwrap().len();
        s2.notify_pr_transitions(&green);
        assert_eq!(received.lock().unwrap().len(), before);
    }

    #[test]
    fn test_read_tail_reads_only_the_end() {
        let dir = temp_dir("read-tail");
        let path = dir.join("t.jsonl");
        let big = format!("{}\nTHE-END\n", "x".repeat(TRANSCRIPT_TAIL));
        fs::write(&path, big.as_bytes()).unwrap();
        let got = read_tail(&path, TRANSCRIPT_TAIL);
        assert!(got.len() <= TRANSCRIPT_TAIL);
        assert!(got.contains("THE-END"));

        let small_path = dir.join("s.jsonl");
        fs::write(&small_path, b"small\n").unwrap();
        assert_eq!(read_tail(&small_path, TRANSCRIPT_TAIL), "small\n");
        assert_eq!(read_tail(&dir.join("nope.jsonl"), TRANSCRIPT_TAIL), "");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_crop_box_stays_inside_the_picture() {
        let (x, y, w, h) = crop_box(
            7680,
            2160,
            ScreenRegion {
                x: 0.5,
                y: 0.5,
                w: 0.5,
                h: 0.5,
            },
        );
        assert_eq!((x, y, w, h), (3840, 1080, 3840, 1080));

        let (x2, _, w2, _) = crop_box(
            1000,
            100,
            ScreenRegion {
                x: 0.6667,
                y: 0.0,
                w: 0.3334,
                h: 1.0,
            },
        );
        assert!(x2 + w2 <= 1000 && w2 == 333);

        let (_, _, w3, h3) = crop_box(
            10,
            10,
            ScreenRegion {
                x: 0.0,
                y: 0.0,
                w: 0.01,
                h: 0.01,
            },
        );
        assert_eq!((w3, h3), (1, 1));
    }

    #[test]
    fn test_parse_sips_pixels() {
        let (w, h) =
            parse_sips_pixels("/tmp/x/screen.jpg\n  pixelWidth: 7680\n  pixelHeight: 2160\n");
        assert_eq!((w, h), (7680, 2160));
        assert_eq!(parse_sips_pixels("garbage"), (0, 0));
    }

    #[test]
    fn test_version_matches_vitruvian_tool_json() {
        let manifest_raw = include_str!("../../../macmenu/atrium-extension/vitruvian-tool.json");
        let parsed = JsonValue::parse(manifest_raw).expect("parse vitruvian-tool.json");
        let tool_version = parsed
            .get("version")
            .and_then(|v| v.as_str())
            .expect("vitruvian-tool.json version field");
        assert_eq!(
            VERSION, tool_version,
            "server::VERSION ({VERSION}) drifted from vitruvian-tool.json ({tool_version})"
        );
    }

    #[test]
    fn test_lan_mode_requires_bearer_or_hub_cookie_except_healthz_and_pair() {
        let (sampler, store, _, dir) = new_test_agent("lan-auth");
        let upstream = TestServer::start(|req: &HttpRequest| {
            let mut m = JsonObject::new();
            m.push("path", JsonValue::Str(req.path.clone()));
            m.push("profiles", JsonValue::empty_array());
            m.push("pages", JsonValue::empty_array());
            HttpResponse::json(200, &m.into_value())
        });
        let port: u16 = upstream.addr.rsplit(':').next().unwrap().parse().unwrap();
        let desc = dir.join("hub-client.json");
        fs::write(
            &desc,
            format!(r#"{{"port":{},"client_token":"tok"}}"#, port),
        )
        .unwrap();
        let hub = Arc::new(HubProxy::with_descriptor_path(desc));
        let srv = Server::new(sampler, Arc::clone(&store), "", "")
            .with_lan(true)
            .with_hub(Arc::clone(&hub));
        let tok = paired_token(&store);

        // /healthz includes lan_enabled and allows unauthenticated LAN callers.
        let hz = srv.handle(
            &HttpRequest::new_test("GET", "/healthz", "").with_remote_addr("192.168.1.50:4444"),
        );
        assert_eq!(hz.status, 503); // no sample yet, not 401
        assert_eq!(hz.json_value().unwrap().get_bool("lan_enabled"), true);

        // /pair and /v1/pair allow unauthenticated LAN callers.
        let pair_page = srv.handle(
            &HttpRequest::new_test("GET", "/pair?code=123456", "")
                .with_remote_addr("192.168.1.50:4444"),
        );
        assert_eq!(pair_page.status, 200);
        let pair_api = srv.handle(
            &HttpRequest::new_test("POST", "/v1/pair", r#"{"code":"000000"}"#)
                .with_remote_addr("192.168.1.50:4444"),
        );
        assert_eq!(pair_api.status, 403); // wrong code, not 401 pairing required

        // Every read/hub endpoint rejects unauthenticated LAN callers with 401 and wrong token with 403.
        for path in [
            "/v1/metrics",
            "/v1/host",
            "/v1/phone",
            "/v1/hub/status",
            "/hub",
            "/assets/index.js",
            "/api/manifest",
        ] {
            let r401 = srv.handle(
                &HttpRequest::new_test("GET", path, "").with_remote_addr("192.168.1.50:4444"),
            );
            assert_eq!(r401.status, 401, "missing auth on LAN for {path}");
            assert_eq!(
                r401.json_value().unwrap().get_str("error"),
                "pairing required on LAN"
            );

            let r403 = srv.handle(
                &HttpRequest::new_test("GET", path, "")
                    .with_remote_addr("192.168.1.50:4444")
                    .with_header("Authorization", "Bearer wrong"),
            );
            assert_eq!(r403.status, 403, "wrong auth on LAN for {path}");
        }

        // Valid bearer token unlocks LAN endpoints; Tailscale still requires no auth for read endpoints.
        let ok_lan = srv.handle(
            &HttpRequest::new_test("GET", "/v1/hub/status", "")
                .with_remote_addr("192.168.1.50:4444")
                .with_header("Authorization", &format!("Bearer {}", tok)),
        );
        assert_eq!(ok_lan.status, 200);
        assert_eq!(ok_lan.json_value().unwrap().get_bool("available"), true);

        let ok_ts = srv.handle(
            &HttpRequest::new_test("GET", "/v1/hub/status", "").with_remote_addr("100.64.0.9:4444"),
        );
        assert_eq!(ok_ts.status, 200);

        // Hub session bootstrap works on LAN via _vhub_session, then cookie works ONLY on Hub proxy routes.
        let sess_resp = srv.handle(
            &HttpRequest::new_test("POST", "/v1/hub/session", "{}")
                .with_remote_addr("192.168.1.50:4444")
                .with_header("Authorization", &format!("Bearer {}", tok)),
        );
        assert_eq!(sess_resp.status, 200);
        let sess_tok = sess_resp
            .json_value()
            .unwrap()
            .get_str("session_token")
            .to_string();

        let boot = srv.handle(
            &HttpRequest::new_test(
                "GET",
                &format!("/hub?_vhub_session={}&show=work", sess_tok),
                "",
            )
            .with_remote_addr("192.168.1.50:4444"),
        );
        assert_eq!(boot.status, 302);
        assert_eq!(boot.header("Location"), Some("/hub?show=work"));

        let cookie_hdr = format!("vremote_hub={}", sess_tok);
        let hub_ok = srv.handle(
            &HttpRequest::new_test("GET", "/hub?show=work", "")
                .with_remote_addr("192.168.1.50:4444")
                .with_header("Cookie", &cookie_hdr),
        );
        assert_eq!(hub_ok.status, 200);

        // Hub cookie must NOT authorize /v1/* endpoints on LAN.
        let v1_with_cookie = srv.handle(
            &HttpRequest::new_test("GET", "/v1/metrics", "")
                .with_remote_addr("192.168.1.50:4444")
                .with_header("Cookie", &cookie_hdr),
        );
        assert_eq!(v1_with_cookie.status, 401);

        // Admin paths on Hub proxy return 403 even with valid auth.
        for admin_path in ["/api/admin/settings", "/edit", "/setup", "/app"] {
            let r = srv.handle(
                &HttpRequest::new_test("GET", admin_path, "")
                    .with_remote_addr("192.168.1.50:4444")
                    .with_header("Cookie", &cookie_hdr),
            );
            assert_eq!(r.status, 403, "admin path {admin_path}");
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_phone_cast_validates_and_dispatches_to_specific_device() {
        let (_, store, srv, dir) = new_test_agent("phone-cast");
        let tok = paired_token(&store);

        // Requires auth
        let unauth = srv.handle(&HttpRequest::new_test(
            "POST",
            "/v1/phone/cast",
            r#"{"device_id":"d1","action":"open"}"#,
        ));
        assert_eq!(unauth.status, 401);

        // Validates body
        for bad in [
            r#"{"action":"open"}"#,
            r#"{"device_id":"d1","action":"destroy"}"#,
        ] {
            let r = srv.handle(
                &HttpRequest::new_test("POST", "/v1/phone/cast", bad)
                    .with_header("Authorization", &format!("Bearer {}", tok)),
            );
            assert_eq!(r.status, 400, "bad body {bad}");
        }

        // Link two phones over real TestServer
        let srv_url = {
            let s = Arc::clone(&srv);
            let ts = TestServer::start(move |req: &HttpRequest| s.handle(req));

            // Use PhoneBridge directly via attach or HTTP? Let's link over HTTP via open stream!
            let (status1, _h1, _r1, _c1) = crate::http_util::http_open_stream(
                "POST",
                &format!("{}/v1/phone/link", ts.url),
                &[("Authorization", &format!("Bearer {}", tok))],
                br#"{"device":{"id":"phone-a","name":"Desk","model":"Pixel 8"},"tools":[{"name":"hub.open","description":"open","tier":"read"}]}"#,
            )
            .unwrap();
            assert_eq!(status1, 200);

            let (status2, _h2, mut r2, _c2) = crate::http_util::http_open_stream(
                "POST",
                &format!("{}/v1/phone/link", ts.url),
                &[("Authorization", &format!("Bearer {}", tok))],
                br#"{"device":{"id":"phone-b","name":"Pocket","model":"Pixel Fold"},"tools":[{"name":"hub.open","description":"open","tier":"read"}]}"#,
            )
            .unwrap();
            assert_eq!(status2, 200);

            // Spawn responder for phone-b
            let ts_url = ts.url.clone();
            let tok_c = tok.clone();
            std::thread::spawn(move || {
                use std::io::BufRead;
                let mut event = String::new();
                loop {
                    let mut line = String::new();
                    if r2.read_line(&mut line).unwrap_or(0) == 0 {
                        break;
                    }
                    let trimmed = line.trim_end_matches(['\r', '\n']);
                    if let Some(ev) = trimmed.strip_prefix("event:") {
                        event = ev.trim().to_string();
                    } else if let Some(data) = trimmed.strip_prefix("data:") {
                        if event == "call" {
                            let v = JsonValue::parse(data.trim()).unwrap();
                            let id = v.get_str("id").to_string();
                            assert_eq!(v.get_str("tool"), "hub.open");
                            assert_eq!(v.get("arguments").unwrap().get_str("show"), "profile:work");
                            assert_eq!(v.get("arguments").unwrap().get_str("title"), "Work Hub");
                            let _ = crate::http_util::http_post_json(
                                &format!("{}/v1/phone/result", ts_url),
                                &tok_c,
                                &format!(
                                    r#"{{"id":"{}","content":[{{"type":"text","text":"{{\"shown\":true}}"}}],"is_error":false}}"#,
                                    id
                                ),
                            );
                            break;
                        }
                    }
                }
            });

            // Wait until both devices are registered
            for _ in 0..50 {
                if srv.phone.status().devices.len() == 2 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }

            let resp = crate::http_util::http_post_json(
                &format!("{}/v1/phone/cast", ts.url),
                &tok,
                r#"{"device_id":"phone-b","action":"open","show":"profile:work","title":"Work Hub"}"#,
            )
            .unwrap();
            assert_eq!(resp.status, 200, "body: {}", resp.body_string());
            let j = resp.json().unwrap();
            assert_eq!(j.get_bool("ok"), true);
            assert_eq!(j.get_str("device_id"), "phone-b");
            assert_eq!(j.get("result").unwrap().get_bool("shown"), true);

            let st = srv.phone.status();
            let pb = st.devices.iter().find(|d| d.id == "phone-b").unwrap();
            let pa = st.devices.iter().find(|d| d.id == "phone-a").unwrap();
            assert!(pb.hub_active);
            assert!(!pa.hub_active);
            ts.url.clone()
        };
        let _ = srv_url;
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v1_omlx_serves_state_and_rejects_post() {
        use vitruvian_remote_macagent_metrics::{Omlx, OmlxModel, OmlxStats};

        let (sampler, _, srv, dir) = new_test_agent("omlx-endpoint");

        let post = srv.handle(&HttpRequest::new_test("POST", "/v1/omlx", "{}"));
        assert_eq!(post.status, 405);

        sampler.set_omlx(Omlx {
            available: true,
            reason: String::new(),
            endpoint: "http://127.0.0.1:8000".to_string(),
            models: vec![OmlxModel {
                id: "mlx-community--Qwen3-TTS-12Hz-1.7B-Base-4bit".to_string(),
                model_type: "audio_tts".to_string(),
                max_model_len: 131072,
            }],
            stats: Some(OmlxStats {
                requests: 7,
                prompt_tokens: 1200,
                completion_tokens: 300,
                cache_hit_rate: 0.5,
            }),
        });

        let get = srv.handle(&HttpRequest::new_test("GET", "/v1/omlx", ""));
        assert_eq!(get.status, 200);
        let j = get.json_value().expect("valid json");
        assert!(j.get_bool("available"));
        assert_eq!(j.get_str("reason"), "");
        assert_eq!(j.get_str("endpoint"), "http://127.0.0.1:8000");
        let models = j.get("models").unwrap().as_array().unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(
            models[0].get_str("id"),
            "mlx-community--Qwen3-TTS-12Hz-1.7B-Base-4bit"
        );
        assert_eq!(models[0].get_str("model_type"), "audio_tts");
        assert_eq!(models[0].get_i64("max_model_len"), 131072);
        let stats = j.get("stats").unwrap().as_object().unwrap();
        assert_eq!(stats.get_i64("requests"), 7);
        assert_eq!(stats.get_i64("prompt_tokens"), 1200);
        assert_eq!(stats.get_i64("completion_tokens"), 300);
        assert!((stats.get_f64("cache_hit_rate") - 0.5).abs() < 1e-9);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_phone_primary_and_keyboard_routes_require_act_auth() {
        let (_, store, srv, dir) = new_test_agent("phone-primary-keyboard");
        let tok = paired_token(&store);

        let get_primary = srv.handle(&HttpRequest::new_test("GET", "/v1/phone/primary", ""));
        assert_eq!(get_primary.status, 405);

        let unauth_primary = srv.handle(&HttpRequest::new_test(
            "POST",
            "/v1/phone/primary",
            r#"{"device_id":"p1"}"#,
        ));
        assert_eq!(unauth_primary.status, 401);

        let auth_primary = srv.handle(
            &HttpRequest::new_test("POST", "/v1/phone/primary", r#"{"device_id":"missing"}"#)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(auth_primary.status, 404);

        let unauth_kbd = srv.handle(&HttpRequest::new_test(
            "POST",
            "/v1/phone/keyboard",
            r#"{"text":"hi"}"#,
        ));
        assert_eq!(unauth_kbd.status, 401);

        let disc_kbd = srv.handle(
            &HttpRequest::new_test("POST", "/v1/phone/keyboard", r#"{"text":"hi"}"#)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(disc_kbd.status, 503);

        let unauth_ptr = srv.handle(&HttpRequest::new_test(
            "POST",
            "/v1/phone/pointer",
            r#"{"key":"back"}"#,
        ));
        assert_eq!(unauth_ptr.status, 401);

        let disc_ptr = srv.handle(
            &HttpRequest::new_test("POST", "/v1/phone/pointer", r#"{"key":"back"}"#)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(disc_ptr.status, 503);

        let post_vcard = srv.handle(&HttpRequest::new_test(
            "POST",
            "/v1/phone/contacts/vcard",
            "",
        ));
        assert_eq!(post_vcard.status, 405);

        let unauth_vcard = srv.handle(&HttpRequest::new_test(
            "GET",
            "/v1/phone/contacts/vcard",
            "",
        ));
        assert_eq!(unauth_vcard.status, 401);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_healthz_does_not_wake_tools_while_data_routes_do() {
        let (_, _, srv, dir) = new_test_agent("client-activity-scope");
        assert!(!srv
            .sampler
            .has_recent_client_activity(Duration::from_secs(60)));

        let hz = srv.handle(&HttpRequest::new_test("GET", "/healthz", ""));
        assert!(hz.status == 200 || hz.status == 503);
        assert!(
            !srv.sampler
                .has_recent_client_activity(Duration::from_secs(60)),
            "/healthz must not mark client activity"
        );

        let metrics = srv.handle(&HttpRequest::new_test("GET", "/v1/metrics", ""));
        assert_eq!(metrics.status, 200);
        assert!(
            srv.sampler
                .has_recent_client_activity(Duration::from_secs(60)),
            "/v1/metrics should mark client activity"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
