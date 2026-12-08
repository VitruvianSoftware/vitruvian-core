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

//! Slice 4 Opt-in KDE Connect v7/v8 LAN Interop (`//packages/kdeconnect-protocol:kdeconnect_protocol`).
//!
//! Disabled by default; enabled only via `VITRUVIAN_REMOTE_KDECONNECT_LAN=1` or `--kdeconnect-lan`.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, OpenOptions};
use std::io::{BufReader, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kdeconnect_protocol::identity::{
    generate_device_id, validate_device_id, DeviceIdentity, DeviceType, DiscoverySocket,
    DEFAULT_DISCOVERY_PORT, PROTOCOL_VERSION_8, TCP_PORT_RANGE,
};
use kdeconnect_protocol::packet::{
    read_packet_line, write_packet_line, LockBody, NetworkPacket, PairBody, RunCommandBody,
    RunCommandEntry, TypedPacket, TYPE_BATTERY, TYPE_CLIPBOARD, TYPE_CLIPBOARD_CONNECT,
    TYPE_CONNECTIVITY_REPORT, TYPE_FINDMYPHONE_REQUEST, TYPE_LOCK, TYPE_LOCK_REQUEST,
    TYPE_MOUSEPAD_REQUEST, TYPE_MPRIS, TYPE_MPRIS_REQUEST, TYPE_NOTIFICATION,
    TYPE_NOTIFICATION_ACTION, TYPE_NOTIFICATION_REPLY, TYPE_NOTIFICATION_REQUEST, TYPE_PING,
    TYPE_PRESENTER, TYPE_RUNCOMMAND, TYPE_RUNCOMMAND_REQUEST, TYPE_SHARE_REQUEST, TYPE_TELEPHONY,
};
use kdeconnect_protocol::pair::{PairingOutcome, PairingSession, PairingState};
use kdeconnect_protocol::tls::{
    build_client_config, build_server_config, parse_cert_info, placeholder_server_name,
    verification_key_8_chunks, DeviceCertificate, PeerTrustPolicy, TrustedPeerStore,
};
use kdeconnect_protocol::transfer::{receive_payload_to_dir_tls, DEFAULT_TRANSFER_TIMEOUT};
use rustls::{ClientConnection, ServerConnection, StreamOwned};
use vitruvian_remote_macagent_metrics::json::{JsonObject, JsonValue};

use crate::comms::CommsState;
use crate::continuity::{resolve_downloads_dir, validate_share_url, ContinuityState};
use crate::exec::pbcopy;
use crate::http_util::{log_act, log_line, CancelToken, HttpRequest, HttpResponse};
use crate::input_commands::{map_named_key, InputAndCommandsState, PointerAction, PointerButton};
use crate::media::MediaAndAudioState;
use crate::notify::Notification;
use crate::presenter::PresenterAndInhibitState;

pub const ENV_KDECONNECT_LAN: &str = "VITRUVIAN_REMOTE_KDECONNECT_LAN";
pub const DISABLED_REASON: &str = "opt-in with VITRUVIAN_REMOTE_KDECONNECT_LAN=1";
const MAX_PEERS: usize = 64;
const DISCOVERY_INTERVAL: Duration = Duration::from_secs(15);
const IO_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct KdeLanBridgeDeps {
    pub continuity: Arc<ContinuityState>,
    pub comms: Arc<CommsState>,
    pub media_audio: Arc<MediaAndAudioState>,
    pub presenter: Arc<PresenterAndInhibitState>,
    pub input_commands: Arc<InputAndCommandsState>,
    pub downloads_dir: Option<PathBuf>,
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_epoch_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn advertised_capabilities() -> Vec<String> {
    vec![
        TYPE_PING,
        TYPE_BATTERY,
        TYPE_CONNECTIVITY_REPORT,
        TYPE_CLIPBOARD,
        TYPE_CLIPBOARD_CONNECT,
        TYPE_SHARE_REQUEST,
        TYPE_NOTIFICATION,
        TYPE_NOTIFICATION_REQUEST,
        TYPE_NOTIFICATION_ACTION,
        TYPE_NOTIFICATION_REPLY,
        TYPE_FINDMYPHONE_REQUEST,
        TYPE_TELEPHONY,
        TYPE_MPRIS,
        TYPE_MPRIS_REQUEST,
        TYPE_MOUSEPAD_REQUEST,
        TYPE_PRESENTER,
        TYPE_RUNCOMMAND,
        TYPE_RUNCOMMAND_REQUEST,
        TYPE_LOCK,
        TYPE_LOCK_REQUEST,
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

fn default_device_name() -> String {
    std::env::var("HOSTNAME")
        .ok()
        .or_else(|| {
            std::process::Command::new("/bin/hostname")
                .arg("-s")
                .output()
                .ok()
                .and_then(|o| String::from_utf8(o.stdout).ok())
        })
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Vitruvian Mac".to_string())
}

fn write_secret_0600(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let tmp = path.with_file_name(format!(
        ".{}.tmp",
        path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("kdeconnect")
    ));
    let mut f = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| format!("open {}: {e}", tmp.display()))?;
    f.write_all(bytes)
        .map_err(|e| format!("write {}: {e}", tmp.display()))?;
    f.flush()
        .map_err(|e| format!("flush {}: {e}", tmp.display()))?;
    let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))?;
    Ok(())
}

fn load_or_create_device_id(config_dir: &Path) -> Result<String, String> {
    let path = config_dir.join("kdeconnect_device_id");
    if let Ok(raw) = fs::read_to_string(&path) {
        let trimmed = raw.trim().to_string();
        if validate_device_id(&trimmed).is_ok() {
            return Ok(trimmed);
        }
    }
    let id = generate_device_id().map_err(|e| e.to_string())?;
    write_secret_0600(&path, format!("{id}\n").as_bytes())?;
    Ok(id)
}

fn load_or_create_cert(config_dir: &Path, device_id: &str) -> Result<DeviceCertificate, String> {
    let path = config_dir.join("kdeconnect_key.pkcs8");
    let now = now_epoch_secs();
    if let Ok(pkcs8) = fs::read(&path) {
        if let Ok(cert) = DeviceCertificate::from_pkcs8_at(device_id, pkcs8, now) {
            return Ok(cert);
        }
    }
    let cert = DeviceCertificate::generate_at(device_id, now).map_err(|e| e.to_string())?;
    write_secret_0600(&path, &cert.pkcs8_der)?;
    Ok(cert)
}

fn device_type_str(dt: DeviceType) -> &'static str {
    match dt {
        DeviceType::Desktop => "desktop",
        DeviceType::Laptop => "laptop",
        DeviceType::Phone => "phone",
        DeviceType::Tablet => "tablet",
        DeviceType::Tv => "tv",
    }
}

fn pairing_state_str(state: PairingState) -> &'static str {
    match state {
        PairingState::Unpaired => "unpaired",
        PairingState::RequestedByUs => "requested_by_us",
        PairingState::RequestedByPeer => "requested_by_peer",
        PairingState::Paired => "paired",
    }
}

#[derive(Debug, Clone)]
pub struct LanPeerRecord {
    pub device_id: String,
    pub name: String,
    pub device_type: DeviceType,
    pub address: IpAddr,
    pub tcp_port: u16,
    pub protocol_version: u32,
    pub session: PairingSession,
    pub verification_key: String,
    pub pending_peer_cert_der: Option<Vec<u8>>,
    pub battery_percent: Option<i32>,
    pub battery_charging: Option<bool>,
    pub last_seen_epoch_secs: u64,
}

impl LanPeerRecord {
    pub fn to_json_value(&self) -> JsonValue {
        let trusted = self.session.state() == PairingState::Paired;
        let mut m = JsonObject::new();
        m.push("device_id", JsonValue::Str(self.device_id.clone()));
        m.push("name", JsonValue::Str(self.name.clone()));
        m.push(
            "type",
            JsonValue::Str(device_type_str(self.device_type).to_string()),
        );
        m.push("address", JsonValue::Str(self.address.to_string()));
        m.push("tcp_port", JsonValue::Int(self.tcp_port as i64));
        m.push(
            "state",
            JsonValue::Str(pairing_state_str(self.session.state()).to_string()),
        );
        m.push(
            "verification_key",
            JsonValue::Str(self.verification_key.clone()),
        );
        m.push("trusted", JsonValue::Bool(trusted));
        if let Some(pct) = self.battery_percent {
            m.push("battery_percent", JsonValue::Int(pct as i64));
        }
        if let Some(chg) = self.battery_charging {
            m.push("battery_charging", JsonValue::Bool(chg));
        }
        m.push(
            "last_seen_epoch_secs",
            JsonValue::Int(self.last_seen_epoch_secs as i64),
        );
        m.into_value()
    }
}

struct LanRuntime {
    local_identity: DeviceIdentity,
    local_cert: DeviceCertificate,
    trust_store_path: PathBuf,
    store: Arc<RwLock<TrustedPeerStore>>,
    peers: Mutex<HashMap<String, LanPeerRecord>>,
    discovery_addr: Mutex<Option<SocketAddr>>,
    tcp_port: Mutex<u16>,
}

impl LanRuntime {
    fn new(config_dir: &Path, device_name: String) -> Result<Self, String> {
        let device_id = load_or_create_device_id(config_dir)?;
        let local_cert = load_or_create_cert(config_dir, &device_id)?;
        let trust_store_path = config_dir.join("kdeconnect_trusted_peers.json");
        let loaded_store =
            TrustedPeerStore::load_from_path(&trust_store_path).map_err(|e| e.to_string())?;
        let caps = advertised_capabilities();
        let local_identity = DeviceIdentity::new(
            device_id,
            device_name,
            DeviceType::Laptop,
            PROTOCOL_VERSION_8,
            DEFAULT_DISCOVERY_PORT,
        )
        .map_err(|e| e.to_string())?
        .with_capabilities(caps.clone(), caps);
        let store = Arc::new(RwLock::new(loaded_store));
        Ok(Self {
            local_identity,
            local_cert,
            trust_store_path,
            store,
            peers: Mutex::new(HashMap::new()),
            discovery_addr: Mutex::new(None),
            tcp_port: Mutex::new(DEFAULT_DISCOVERY_PORT),
        })
    }

    fn save_trust_store(&self) -> Result<(), String> {
        let guard = self.store.read().unwrap();
        guard
            .save_to_path(&self.trust_store_path)
            .map_err(|e| e.to_string())
    }

    fn verification_key_for_cert(&self, cert_der: &[u8]) -> Option<String> {
        let info = parse_cert_info(cert_der).ok()?;
        Some(verification_key_8_chunks(
            &self.local_cert.spki_der,
            &info.spki_der,
        ))
    }

    fn record_discovered_identity(&self, identity: DeviceIdentity, addr: SocketAddr) {
        if identity.device_id == self.local_identity.device_id {
            return;
        }
        let now = now_epoch_secs();
        let store_guard = self.store.read().unwrap();
        let mut peers = self.peers.lock().unwrap();
        if let Some(existing) = peers.get_mut(&identity.device_id) {
            existing.name = identity.device_name;
            existing.device_type = identity.device_type;
            existing.address = addr.ip();
            existing.tcp_port = identity.tcp_port;
            existing.protocol_version = identity.protocol_version;
            existing.last_seen_epoch_secs = now;
            if existing.verification_key.is_empty() {
                if let Some(pinned) = store_guard.get(&identity.device_id) {
                    if let Ok(der) = pinned.cert_der() {
                        existing.verification_key =
                            self.verification_key_for_cert(&der).unwrap_or_default();
                    }
                }
            }
            return;
        }
        if peers.len() >= MAX_PEERS {
            if let Some(oldest_id) = peers
                .iter()
                .filter(|(_, p)| p.session.state() != PairingState::Paired)
                .min_by_key(|(_, p)| p.last_seen_epoch_secs)
                .map(|(id, _)| id.clone())
            {
                peers.remove(&oldest_id);
            } else {
                return;
            }
        }
        let Ok(session) = PairingSession::new(&identity.device_id, &self.local_cert, &store_guard)
        else {
            return;
        };
        let vkey = store_guard
            .get(&identity.device_id)
            .and_then(|p| p.cert_der().ok())
            .and_then(|der| self.verification_key_for_cert(&der))
            .unwrap_or_default();
        peers.insert(
            identity.device_id.clone(),
            LanPeerRecord {
                device_id: identity.device_id,
                name: identity.device_name,
                device_type: identity.device_type,
                address: addr.ip(),
                tcp_port: identity.tcp_port,
                protocol_version: identity.protocol_version,
                session,
                verification_key: vkey,
                pending_peer_cert_der: None,
                battery_percent: None,
                battery_charging: None,
                last_seen_epoch_secs: now,
            },
        );
    }

    fn connect_peer_tls(
        &self,
        device_id: &str,
        target: SocketAddr,
        tofu: bool,
    ) -> Result<(StreamOwned<ClientConnection, TcpStream>, Vec<u8>), String> {
        let policy = if tofu {
            PeerTrustPolicy::TofuOrPinned {
                expected_device_id: device_id.to_string(),
                store: Arc::clone(&self.store),
            }
        } else {
            PeerTrustPolicy::PinnedOnly {
                expected_device_id: device_id.to_string(),
                store: Arc::clone(&self.store),
            }
        };
        let cfg = build_client_config(&self.local_cert, policy).map_err(|e| e.to_string())?;
        let mut sock = TcpStream::connect_timeout(&target, IO_TIMEOUT)
            .map_err(|e| format!("connect {target}: {e}"))?;
        let _ = sock.set_read_timeout(Some(IO_TIMEOUT));
        let _ = sock.set_write_timeout(Some(IO_TIMEOUT));
        let mut conn =
            ClientConnection::new(cfg, placeholder_server_name()).map_err(|e| e.to_string())?;
        conn.complete_io(&mut sock)
            .map_err(|e| format!("TLS handshake with {device_id}: {e}"))?;
        let peer_der = conn
            .peer_certificates()
            .and_then(|certs| certs.first())
            .map(|c| c.as_ref().to_vec())
            .ok_or_else(|| "peer presented no TLS certificate".to_string())?;
        Ok((StreamOwned::new(conn, sock), peer_der))
    }

    fn send_packet_to_peer(
        &self,
        device_id: &str,
        packet: &NetworkPacket,
        tofu: bool,
    ) -> Result<Vec<u8>, String> {
        let target = {
            let peers = self.peers.lock().unwrap();
            let peer = peers
                .get(device_id)
                .ok_or_else(|| format!("unknown KDE Connect peer {device_id:?}"))?;
            SocketAddr::new(peer.address, peer.tcp_port)
        };
        let (mut tls, peer_der) = self.connect_peer_tls(device_id, target, tofu)?;
        write_packet_line(&mut tls, packet).map_err(|e| e.to_string())?;
        tls.conn.send_close_notify();
        let _ = tls.flush();
        Ok(peer_der)
    }

    fn pair_action(&self, device_id: &str, action: &str) -> Result<LanPeerRecord, (u16, String)> {
        if let Err(e) = validate_device_id(device_id) {
            return Err((400, e.to_string()));
        }
        let now = now_epoch_secs();
        match action {
            "request" => {
                let target = {
                    let peers = self.peers.lock().unwrap();
                    let Some(peer) = peers.get(device_id) else {
                        return Err((404, format!("unknown KDE Connect peer {device_id:?}")));
                    };
                    SocketAddr::new(peer.address, peer.tcp_port)
                };
                let (mut tls, peer_der) = self
                    .connect_peer_tls(device_id, target, true)
                    .map_err(|e| (502, e))?;
                let vkey = self
                    .verification_key_for_cert(&peer_der)
                    .unwrap_or_default();
                let req_pkt = {
                    let mut peers = self.peers.lock().unwrap();
                    let Some(peer) = peers.get_mut(device_id) else {
                        return Err((404, format!("unknown KDE Connect peer {device_id:?}")));
                    };
                    let pkt = peer
                        .session
                        .request_pair(&peer_der, now)
                        .map_err(|e| (409, e.to_string()))?;
                    peer.verification_key = vkey;
                    peer.pending_peer_cert_der = Some(peer_der.to_vec());
                    pkt
                };
                write_packet_line(&mut tls, &req_pkt).map_err(|e| (502, e.to_string()))?;
                tls.conn.send_close_notify();
                let _ = tls.flush();
                let peers = self.peers.lock().unwrap();
                Ok(peers.get(device_id).unwrap().clone())
            }
            "accept" => {
                let accept_pkt = {
                    let mut peers = self.peers.lock().unwrap();
                    let Some(peer) = peers.get_mut(device_id) else {
                        return Err((404, format!("unknown KDE Connect peer {device_id:?}")));
                    };
                    let mut store_guard = self.store.write().unwrap();
                    let pkt = peer
                        .session
                        .accept_pair(&mut store_guard, now)
                        .map_err(|e| (409, e.to_string()))?;
                    peer.pending_peer_cert_der = None;
                    pkt
                };
                if let Err(e) = self.save_trust_store() {
                    return Err((500, e));
                }
                // Best-effort notify peer over TLS (peer cert is now pinned in store).
                let _ = self.send_packet_to_peer(device_id, &accept_pkt, false);
                let peers = self.peers.lock().unwrap();
                Ok(peers.get(device_id).unwrap().clone())
            }
            "reject" | "unpair" => {
                let unpair_pkt = {
                    let mut peers = self.peers.lock().unwrap();
                    let Some(peer) = peers.get_mut(device_id) else {
                        return Err((404, format!("unknown KDE Connect peer {device_id:?}")));
                    };
                    let mut store_guard = self.store.write().unwrap();
                    let pkt = peer
                        .session
                        .reject_or_unpair(&mut store_guard)
                        .map_err(|e| (500, e.to_string()))?;
                    peer.pending_peer_cert_der = None;
                    peer.verification_key.clear();
                    pkt
                };
                if let Err(e) = self.save_trust_store() {
                    return Err((500, e));
                }
                let _ = self.send_packet_to_peer(device_id, &unpair_pkt, true);
                let peers = self.peers.lock().unwrap();
                Ok(peers.get(device_id).unwrap().clone())
            }
            other => Err((
                400,
                format!("invalid pair action {other:?} (want request, accept, reject, or unpair)"),
            )),
        }
    }

    fn process_incoming_pair_packet(
        &self,
        device_id: &str,
        body: &PairBody,
        peer_cert_der: &[u8],
    ) -> Result<PairingOutcome, String> {
        let now = now_epoch_secs();
        let outcome = {
            let mut peers = self.peers.lock().unwrap();
            let peer = peers
                .get_mut(device_id)
                .ok_or_else(|| format!("unannounced KDE Connect peer {device_id:?}"))?;
            let mut store_guard = self.store.write().unwrap();
            let outcome = peer
                .session
                .on_peer_pair_packet(body, peer_cert_der, &mut store_guard, now)
                .map_err(|e| e.to_string())?;
            match &outcome {
                PairingOutcome::AwaitingLocalConfirmation {
                    verification_key_chunks,
                    ..
                } => {
                    peer.verification_key = verification_key_chunks.clone();
                    peer.pending_peer_cert_der = Some(peer_cert_der.to_vec());
                }
                PairingOutcome::Paired => {
                    peer.verification_key = self
                        .verification_key_for_cert(peer_cert_der)
                        .unwrap_or_default();
                    peer.pending_peer_cert_der = None;
                }
                PairingOutcome::Unpaired => {
                    peer.verification_key.clear();
                    peer.pending_peer_cert_der = None;
                }
            }
            outcome
        };
        if matches!(outcome, PairingOutcome::Paired | PairingOutcome::Unpaired) {
            self.save_trust_store()?;
        }
        Ok(outcome)
    }

    fn bridge_paired_packet(
        &self,
        device_id: &str,
        packet: &NetworkPacket,
        peer_addr: SocketAddr,
        deps: &KdeLanBridgeDeps,
    ) -> Option<NetworkPacket> {
        let is_paired = {
            let store = self.store.read().unwrap();
            store.get(device_id).is_some()
        };
        if !is_paired {
            return None;
        }
        let Ok(typed) = TypedPacket::from_packet(packet) else {
            return None;
        };
        match typed {
            TypedPacket::Ping(body) => {
                let msg = body
                    .message
                    .unwrap_or_else(|| "Ping from KDE Connect peer".to_string());
                if let Some(notifier) = deps.continuity.notifier() {
                    let n = Notification {
                        key: format!("kdeconnect-ping:{device_id}"),
                        title: format!("KDE Connect ping ({device_id})"),
                        body: msg.clone(),
                        priority: "default".to_string(),
                        ..Default::default()
                    };
                    let _ = notifier.send(&n);
                }
                let mut m = JsonObject::new();
                m.push("message", JsonValue::Str(msg));
                m.push("source", JsonValue::Str(format!("kdeconnect:{device_id}")));
                deps.continuity
                    .emit_mac_event("ping", &m.into_value().to_json_string());
                None
            }
            TypedPacket::Battery(body) => {
                let mut peers = self.peers.lock().unwrap();
                if let Some(peer) = peers.get_mut(device_id) {
                    peer.battery_percent = Some(body.current_charge);
                    peer.battery_charging = Some(body.is_charging);
                }
                None
            }
            TypedPacket::Clipboard(body) => {
                let _ = pbcopy(&body.content, &CancelToken::new());
                let hash = deps.continuity.record_mac_clipboard(&body.content);
                let mut m = JsonObject::new();
                m.push("text", JsonValue::Str(body.content));
                m.push("hash", JsonValue::Str(hash));
                m.push("source", JsonValue::Str(format!("kdeconnect:{device_id}")));
                deps.continuity
                    .emit_mac_event("clipboard", &m.into_value().to_json_string());
                None
            }
            TypedPacket::ClipboardConnect(body) => {
                let _ = pbcopy(&body.content, &CancelToken::new());
                let hash = deps.continuity.record_mac_clipboard(&body.content);
                let mut m = JsonObject::new();
                m.push("text", JsonValue::Str(body.content));
                m.push("hash", JsonValue::Str(hash));
                deps.continuity
                    .emit_mac_event("clipboard", &m.into_value().to_json_string());
                None
            }
            TypedPacket::Notification(body) => {
                if body.is_cancel.unwrap_or(false) {
                    let mut payload = JsonObject::new();
                    payload.push("key", JsonValue::Str(body.id.clone()));
                    payload.push("device_id", JsonValue::Str(device_id.to_string()));
                    let val = payload.into_value();
                    if let Some(removed_key) =
                        deps.comms.ingest_notification_removed(device_id, &val)
                    {
                        let mut evt = JsonObject::new();
                        evt.push("key", JsonValue::Str(removed_key));
                        evt.push("device_id", JsonValue::Str(device_id.to_string()));
                        deps.continuity.emit_mac_event(
                            "notification.removed",
                            &evt.into_value().to_json_string(),
                        );
                    }
                } else {
                    let mut payload = JsonObject::new();
                    payload.push("key", JsonValue::Str(body.id));
                    payload.push("app", JsonValue::Str(body.app_name.unwrap_or_default()));
                    payload.push("package", JsonValue::Str(format!("kdeconnect.{device_id}")));
                    payload.push("title", JsonValue::Str(body.title.unwrap_or_default()));
                    payload.push(
                        "text",
                        JsonValue::Str(body.text.or(body.ticker).unwrap_or_default()),
                    );
                    payload.push("when", JsonValue::Str(body.time.unwrap_or_default()));
                    payload.push(
                        "can_reply",
                        JsonValue::Bool(body.request_reply_id.is_some()),
                    );
                    payload.push("ongoing", JsonValue::Bool(false));
                    payload.push("device_id", JsonValue::Str(device_id.to_string()));
                    let val = payload.into_value();
                    if let Some(notif) = deps.comms.ingest_notification_posted(device_id, &val) {
                        deps.continuity.emit_mac_event(
                            "notification.posted",
                            &notif.to_json_value().to_json_string(),
                        );
                    }
                }
                None
            }
            TypedPacket::ShareRequest(body) => {
                if let Some(url) = body.url.as_deref() {
                    if let Ok(clean) = validate_share_url(url) {
                        let mut m = JsonObject::new();
                        m.push("kind", JsonValue::Str("url".to_string()));
                        m.push("url", JsonValue::Str(clean));
                        m.push("source", JsonValue::Str(format!("kdeconnect:{device_id}")));
                        deps.continuity
                            .emit_mac_event("share", &m.into_value().to_json_string());
                    }
                } else if let (Some(filename), Some(info)) = (
                    body.filename.as_deref(),
                    packet.payload_transfer_info.as_ref(),
                ) {
                    if let Ok(dir) = resolve_downloads_dir(deps.downloads_dir.as_deref()) {
                        let expected = body
                            .total_payload_size
                            .or_else(|| packet.payload_size.and_then(|s| u64::try_from(s).ok()));
                        if let Ok(cfg) = build_client_config(
                            &self.local_cert,
                            PeerTrustPolicy::PinnedOnly {
                                expected_device_id: device_id.to_string(),
                                store: Arc::clone(&self.store),
                            },
                        ) {
                            let _ = receive_payload_to_dir_tls(
                                peer_addr,
                                info,
                                cfg,
                                &dir,
                                filename,
                                expected,
                                DEFAULT_TRANSFER_TIMEOUT,
                            );
                        }
                    }
                }
                None
            }
            TypedPacket::MprisRequest(body) => {
                if let Some(action) = body.action.as_deref() {
                    let mapped = match action {
                        "Play" => Some("play"),
                        "Pause" => Some("pause"),
                        "PlayPause" => Some("play_pause"),
                        "Next" => Some("next"),
                        "Previous" => Some("prev"),
                        "Stop" => Some("stop"),
                        _ => None,
                    };
                    if let Some(act_name) = mapped {
                        let mut obj = JsonObject::new();
                        obj.push("action", JsonValue::Str(act_name.to_string()));
                        if let Some(player) = body.player {
                            obj.push("player", JsonValue::Str(player));
                        }
                        let req = HttpRequest::new_test(
                            "POST",
                            "/v1/media/control",
                            obj.into_value().to_json_string(),
                        );
                        let _ = deps.media_audio.handle_media_control(&req);
                    }
                }
                None
            }
            TypedPacket::Presenter(body) => {
                let mut obj = JsonObject::new();
                if body.stop.unwrap_or(false) {
                    obj.push("action", JsonValue::Str("pointer_hide".to_string()));
                } else {
                    obj.push("action", JsonValue::Str("pointer_move".to_string()));
                    obj.push("dx", JsonValue::Float(body.dx.unwrap_or(0.0)));
                    obj.push("dy", JsonValue::Float(body.dy.unwrap_or(0.0)));
                }
                let req = HttpRequest::new_test(
                    "POST",
                    "/v1/presenter",
                    obj.into_value().to_json_string(),
                );
                let _ = deps.presenter.handle_presenter_post(&deps.continuity, &req);
                None
            }
            TypedPacket::MousepadRequest(body) => {
                if let Some(key) = body.key.as_deref() {
                    if map_named_key(key).is_some() {
                        let mut mods: Vec<&'static str> = Vec::new();
                        if body.super_key.unwrap_or(false) {
                            mods.push("cmd");
                        }
                        if body.ctrl.unwrap_or(false) {
                            mods.push("ctrl");
                        }
                        if body.alt.unwrap_or(false) {
                            mods.push("alt");
                        }
                        if body.shift.unwrap_or(false) {
                            mods.push("shift");
                        }
                        let mut req_obj = JsonObject::new();
                        req_obj.push("key", JsonValue::Str(key.to_string()));
                        if !mods.is_empty() {
                            req_obj.push(
                                "modifiers",
                                JsonValue::Array(
                                    mods.into_iter()
                                        .map(|m| JsonValue::Str(m.to_string()))
                                        .collect(),
                                ),
                            );
                        }
                        let _ = deps.input_commands.handle_input_key(&HttpRequest::new_test(
                            "POST",
                            "/v1/input/key",
                            req_obj.into_value().to_json_string(),
                        ));
                    } else if !key.is_empty() {
                        let mut req_obj = JsonObject::new();
                        req_obj.push("text", JsonValue::Str(key.to_string()));
                        let _ = deps
                            .input_commands
                            .handle_input_text(&HttpRequest::new_test(
                                "POST",
                                "/v1/input/text",
                                req_obj.into_value().to_json_string(),
                            ));
                    }
                } else {
                    let (button, action) = if body.doubleclick.unwrap_or(false) {
                        (Some(PointerButton::Left), Some(PointerAction::DoubleClick))
                    } else if body.rightclick.unwrap_or(false) {
                        (Some(PointerButton::Right), Some(PointerAction::Click))
                    } else if body.middleclick.unwrap_or(false) {
                        (Some(PointerButton::Middle), Some(PointerAction::Click))
                    } else if body.singleclick.unwrap_or(false) {
                        (Some(PointerButton::Left), Some(PointerAction::Click))
                    } else if body.singlehold.unwrap_or(false) {
                        (Some(PointerButton::Left), Some(PointerAction::Down))
                    } else if body.singlerelease.unwrap_or(false) {
                        (Some(PointerButton::Left), Some(PointerAction::Up))
                    } else {
                        (None, None)
                    };
                    let mut req_obj = JsonObject::new();
                    if body.scroll.unwrap_or(false) {
                        req_obj.push("scroll_dx", JsonValue::Float(body.dx.unwrap_or(0.0)));
                        req_obj.push("scroll_dy", JsonValue::Float(body.dy.unwrap_or(0.0)));
                    } else {
                        req_obj.push("dx", JsonValue::Float(body.dx.unwrap_or(0.0)));
                        req_obj.push("dy", JsonValue::Float(body.dy.unwrap_or(0.0)));
                    }
                    if let Some(btn) = button {
                        req_obj.push("button", JsonValue::Str(btn.as_str().to_string()));
                    }
                    if let Some(act) = action {
                        let act_str = match act {
                            PointerAction::Down => "down",
                            PointerAction::Up => "up",
                            PointerAction::Click => "click",
                            PointerAction::DoubleClick => "double_click",
                        };
                        req_obj.push("action", JsonValue::Str(act_str.to_string()));
                    }
                    let _ = deps
                        .input_commands
                        .handle_input_pointer(&HttpRequest::new_test(
                            "POST",
                            "/v1/input/pointer",
                            req_obj.into_value().to_json_string(),
                        ));
                }
                None
            }
            TypedPacket::RunCommandRequest(body) => {
                if body.request_command_list.unwrap_or(false) {
                    if let Ok(cfg) = deps.input_commands.load_commands() {
                        let mut map = BTreeMap::new();
                        for c in cfg.commands {
                            map.insert(
                                c.id,
                                RunCommandEntry {
                                    name: c.name,
                                    command: c.description,
                                },
                            );
                        }
                        if let Ok(rc_body) = RunCommandBody::from_commands(&map, Some(false)) {
                            return TypedPacket::RunCommand(rc_body)
                                .into_packet(now_epoch_millis())
                                .ok();
                        }
                    }
                } else if let Some(key) = body.key.as_deref() {
                    let _ = deps
                        .input_commands
                        .run_command_by_id(key, &CancelToken::new());
                }
                None
            }
            TypedPacket::LockRequest(body) => {
                if body.set_locked == Some(true) {
                    let _ = crate::exec::power_action("lock", &CancelToken::new());
                }
                if body.request_locked == Some(true) {
                    return TypedPacket::Lock(LockBody { is_locked: false })
                        .into_packet(now_epoch_millis())
                        .ok();
                }
                None
            }
            _ => None,
        }
    }
}

pub struct KdeConnectLanService {
    enabled: bool,
    runtime: Option<Arc<LanRuntime>>,
}

impl KdeConnectLanService {
    pub fn new(config_dir: &Path, enabled: bool) -> Self {
        Self::with_device_name(config_dir, enabled, default_device_name())
    }

    pub fn with_device_name(config_dir: &Path, enabled: bool, device_name: String) -> Self {
        if !enabled {
            return Self {
                enabled: false,
                runtime: None,
            };
        }
        match LanRuntime::new(config_dir, device_name) {
            Ok(rt) => Self {
                enabled: true,
                runtime: Some(Arc::new(rt)),
            },
            Err(e) => {
                log_line(&format!("kdeconnect-lan init error: {e}"));
                Self {
                    enabled: false,
                    runtime: None,
                }
            }
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled && self.runtime.is_some()
    }

    pub fn start(&self, cancel: CancelToken, deps: KdeLanBridgeDeps) {
        let Some(rt) = &self.runtime else {
            return;
        };
        let udp_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), DEFAULT_DISCOVERY_PORT);
        let _ = self.start_with_addrs(
            udp_addr,
            IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            None,
            cancel,
            deps,
        );
        let _ = rt;
    }

    pub fn start_with_addrs(
        &self,
        udp_bind: SocketAddr,
        tcp_bind_ip: IpAddr,
        tcp_port_override: Option<u16>,
        cancel: CancelToken,
        deps: KdeLanBridgeDeps,
    ) -> Result<(SocketAddr, u16), String> {
        let Some(rt) = &self.runtime else {
            return Err(DISABLED_REASON.to_string());
        };

        let tcp_listener = if let Some(p) = tcp_port_override {
            TcpListener::bind(SocketAddr::new(tcp_bind_ip, p)).map_err(|e| e.to_string())?
        } else {
            let mut bound = None;
            for p in TCP_PORT_RANGE {
                if let Ok(l) = TcpListener::bind(SocketAddr::new(tcp_bind_ip, p)) {
                    bound = Some(l);
                    break;
                }
            }
            bound.ok_or_else(|| "no free KDE Connect TCP port in 1716..=1764".to_string())?
        };
        let tcp_port = tcp_listener.local_addr().map_err(|e| e.to_string())?.port();
        *rt.tcp_port.lock().unwrap() = tcp_port;

        let udp = DiscoverySocket::bind(udp_bind).map_err(|e| e.to_string())?;
        udp.set_read_timeout(Some(Duration::from_millis(500)))
            .map_err(|e| e.to_string())?;
        let udp_local = udp.local_addr().map_err(|e| e.to_string())?;
        *rt.discovery_addr.lock().unwrap() = Some(udp_local);

        let rt_udp = Arc::clone(rt);
        let cancel_udp = cancel.clone();
        thread::spawn(move || {
            let mut ann_identity = rt_udp.local_identity.clone();
            ann_identity.tcp_port = tcp_port;
            let broadcast_target =
                SocketAddr::new(IpAddr::V4(Ipv4Addr::BROADCAST), DEFAULT_DISCOVERY_PORT);
            let mut last_broadcast = Instant::now() - DISCOVERY_INTERVAL;
            while !cancel_udp.is_cancelled() {
                if udp_bind.port() == DEFAULT_DISCOVERY_PORT
                    && last_broadcast.elapsed() >= DISCOVERY_INTERVAL
                {
                    let _ = udp.send_identity(&ann_identity, broadcast_target);
                    last_broadcast = Instant::now();
                }
                if let Ok((ident, addr)) = udp.recv_identity() {
                    rt_udp.record_discovered_identity(ident, addr);
                }
            }
        });

        let rt_tcp = Arc::clone(rt);
        let cancel_tcp = cancel;
        thread::spawn(move || {
            let _ = tcp_listener.set_nonblocking(true);
            while !cancel_tcp.is_cancelled() {
                match tcp_listener.accept() {
                    Ok((sock, peer_addr)) => {
                        let _ = sock.set_nonblocking(false);
                        let rt_conn = Arc::clone(&rt_tcp);
                        let deps_conn = deps.clone();
                        thread::spawn(move || {
                            handle_incoming_tcp_connection(rt_conn, sock, peer_addr, deps_conn);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(50));
                    }
                    Err(_) => break,
                }
            }
        });

        Ok((udp_local, tcp_port))
    }

    pub fn discover_peer_at(&self, target: SocketAddr) -> Result<(), String> {
        let Some(rt) = &self.runtime else {
            return Err(DISABLED_REASON.to_string());
        };
        let mut ident = rt.local_identity.clone();
        ident.tcp_port = *rt.tcp_port.lock().unwrap();
        let sock = DiscoverySocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
            .map_err(|e| e.to_string())?;
        sock.send_identity(&ident, target)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn register_peer_for_test(&self, identity: DeviceIdentity, addr: SocketAddr) {
        if let Some(rt) = &self.runtime {
            rt.record_discovered_identity(identity, addr);
        }
    }

    pub fn handle_incoming_packet_for_test(
        &self,
        device_id: &str,
        packet: &NetworkPacket,
        peer_addr: SocketAddr,
        deps: &KdeLanBridgeDeps,
    ) -> Option<NetworkPacket> {
        let rt = self.runtime.as_ref()?;
        rt.bridge_paired_packet(device_id, packet, peer_addr, deps)
    }

    pub fn handle_peers_get(&self) -> HttpResponse {
        let Some(rt) = &self.runtime else {
            let mut m = JsonObject::new();
            m.push("enabled", JsonValue::Bool(false));
            m.push("reason", JsonValue::Str(DISABLED_REASON.to_string()));
            m.push("peers", JsonValue::Array(Vec::new()));
            return HttpResponse::json(200, &m.into_value());
        };
        let peers_guard = rt.peers.lock().unwrap();
        let mut list: Vec<&LanPeerRecord> = peers_guard.values().collect();
        list.sort_by(|a, b| a.device_id.cmp(&b.device_id));
        let mut m = JsonObject::new();
        m.push("enabled", JsonValue::Bool(true));
        m.push("reason", JsonValue::Str(String::new()));
        m.push(
            "local_device_id",
            JsonValue::Str(rt.local_identity.device_id.clone()),
        );
        m.push(
            "local_device_name",
            JsonValue::Str(rt.local_identity.device_name.clone()),
        );
        m.push(
            "tcp_port",
            JsonValue::Int(*rt.tcp_port.lock().unwrap() as i64),
        );
        m.push(
            "peers",
            JsonValue::Array(list.into_iter().map(LanPeerRecord::to_json_value).collect()),
        );
        HttpResponse::json(200, &m.into_value())
    }

    pub fn handle_pair_post(&self, req: &HttpRequest) -> HttpResponse {
        let Some(rt) = &self.runtime else {
            let mut m = JsonObject::new();
            m.push("enabled", JsonValue::Bool(false));
            m.push("reason", JsonValue::Str(DISABLED_REASON.to_string()));
            m.push("error", JsonValue::Str(DISABLED_REASON.to_string()));
            return HttpResponse::json(503, &m.into_value());
        };
        let v = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::json_error(400, &e),
        };
        let device_id = v.get_str("device_id").trim().to_string();
        let action = v.get_str("action").trim().to_ascii_lowercase();
        if device_id.is_empty() || action.is_empty() {
            return HttpResponse::json_error(400, "device_id and action are required");
        }
        match rt.pair_action(&device_id, &action) {
            Ok(peer) => {
                log_act("kdeconnect-pair", &format!("{action} {device_id}"));
                let mut m = JsonObject::new();
                m.push("ok", JsonValue::Bool(true));
                m.push("peer", peer.to_json_value());
                HttpResponse::json(200, &m.into_value())
            }
            Err((status, msg)) => HttpResponse::json_error(status, &msg),
        }
    }
}

fn handle_incoming_tcp_connection(
    rt: Arc<LanRuntime>,
    mut sock: TcpStream,
    peer_addr: SocketAddr,
    deps: KdeLanBridgeDeps,
) {
    let _ = sock.set_read_timeout(Some(IO_TIMEOUT));
    let _ = sock.set_write_timeout(Some(IO_TIMEOUT));

    let mut peek_buf = [0u8; 1];
    let Ok(n) = sock.peek(&mut peek_buf) else {
        return;
    };
    if n == 0 {
        return;
    }

    let mut expected_device_id: Option<String> = None;
    if peek_buf[0] == b'{' {
        let mut reader = BufReader::new(&mut sock);
        if let Ok(Some(pkt)) = read_packet_line(&mut reader) {
            if let Ok(TypedPacket::Identity(body)) = TypedPacket::from_packet(&pkt) {
                if let Ok(ident) = DeviceIdentity::from_body(body) {
                    expected_device_id = Some(ident.device_id.clone());
                    rt.record_discovered_identity(ident, peer_addr);
                }
            }
        }
    }

    let policy = match expected_device_id.clone() {
        Some(id) => PeerTrustPolicy::TofuOrPinned {
            expected_device_id: id,
            store: Arc::clone(&rt.store),
        },
        None => {
            // Find any matching announced peer by IP if TLS came first without plaintext identity.
            let candidate = {
                let peers = rt.peers.lock().unwrap();
                peers
                    .values()
                    .find(|p| p.address == peer_addr.ip())
                    .map(|p| p.device_id.clone())
            };
            let Some(id) = candidate else {
                return;
            };
            expected_device_id = Some(id.clone());
            PeerTrustPolicy::TofuOrPinned {
                expected_device_id: id,
                store: Arc::clone(&rt.store),
            }
        }
    };

    let Ok(srv_cfg) = build_server_config(&rt.local_cert, policy) else {
        return;
    };
    let Ok(mut conn) = ServerConnection::new(srv_cfg) else {
        return;
    };
    if conn.complete_io(&mut sock).is_err() {
        return;
    }
    let Some(peer_der) = conn
        .peer_certificates()
        .and_then(|c| c.first())
        .map(|c| c.as_ref().to_vec())
    else {
        return;
    };
    let Some(peer_device_id) = expected_device_id else {
        return;
    };

    let mut tls = StreamOwned::new(conn, sock);
    let mut reader = BufReader::new(&mut tls);
    while let Ok(Some(pkt)) = read_packet_line(&mut reader) {
        match TypedPacket::from_packet(&pkt) {
            Ok(TypedPacket::Identity(body)) => {
                if let Ok(ident) = DeviceIdentity::from_body(body) {
                    rt.record_discovered_identity(ident, peer_addr);
                }
            }
            Ok(TypedPacket::Pair(body)) => {
                let _ = rt.process_incoming_pair_packet(&peer_device_id, &body, &peer_der);
            }
            _ => {
                if let Some(reply) =
                    rt.bridge_paired_packet(&peer_device_id, &pkt, peer_addr, &deps)
                {
                    let _ = write_packet_line(reader.get_mut(), &reply);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continuity::ContinuityState;
    use crate::input_commands::{
        CommandExecOps, InputError, InputOps, KeyCommand, KeyModifier, PointerCommand,
    };
    use crate::presenter::PresenterAndInhibitState;
    use kdeconnect_protocol::packet::{BatteryBody, ClipboardBody, PingBody};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct NoopInputOps;
    impl InputOps for NoopInputOps {
        fn inject_pointer(&self, _: &PointerCommand) -> Result<(), InputError> {
            Ok(())
        }
        fn inject_text(&self, _: &str) -> Result<(), InputError> {
            Ok(())
        }
        fn inject_key(&self, _: &KeyCommand) -> Result<(), InputError> {
            Ok(())
        }
    }

    struct NoopExecOps;
    impl CommandExecOps for NoopExecOps {
        fn execute(
            &self,
            cmd: &crate::input_commands::ConfiguredCommand,
            _: &CancelToken,
        ) -> Result<crate::exec::ExecResult, String> {
            Ok(crate::exec::ExecResult {
                exit_code: 0,
                stdout: format!("ok {}", cmd.id),
                ..Default::default()
            })
        }
    }

    fn test_deps(dir: &Path) -> KdeLanBridgeDeps {
        let dl_dir = dir.join("downloads");
        fs::create_dir_all(&dl_dir).unwrap();
        KdeLanBridgeDeps {
            continuity: Arc::new(ContinuityState::new(None)),
            comms: Arc::new(CommsState::new()),
            media_audio: Arc::new(MediaAndAudioState::new()),
            presenter: Arc::new(PresenterAndInhibitState::new()),
            input_commands: Arc::new(InputAndCommandsState::with_ops(
                dir.join("commands.json"),
                Arc::new(NoopInputOps),
                Arc::new(NoopExecOps),
            )),
            downloads_dir: Some(dl_dir),
        }
    }

    #[test]
    fn test_kdeconnect_disabled_by_default() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("vr-kde-off-{nanos}"));
        fs::create_dir_all(&dir).unwrap();

        let svc = KdeConnectLanService::new(&dir, false);
        assert!(!svc.is_enabled());

        let peers = svc.handle_peers_get();
        assert_eq!(peers.status, 200);
        let json = peers.json_value().unwrap();
        assert_eq!(json.get_bool("enabled"), false);
        assert_eq!(json.get_str("reason"), DISABLED_REASON);

        let pair = svc.handle_pair_post(&HttpRequest::new_test(
            "POST",
            "/v1/kdeconnect/pair",
            r#"{"device_id":"peer1","action":"request"}"#,
        ));
        assert_eq!(pair.status, 503);
        assert_eq!(
            pair.json_value().unwrap().get_str("reason"),
            DISABLED_REASON
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_kdeconnect_lan_loopback_discovery_pairing_and_bridging() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir_mac = std::env::temp_dir().join(format!("vr-kde-mac-{nanos}"));
        let dir_peer = std::env::temp_dir().join(format!("vr-kde-peer-{nanos}"));
        fs::create_dir_all(&dir_mac).unwrap();
        fs::create_dir_all(&dir_peer).unwrap();

        let cancel = CancelToken::new();
        let deps_mac = test_deps(&dir_mac);
        let deps_peer = test_deps(&dir_peer);

        let mac_svc = KdeConnectLanService::with_device_name(&dir_mac, true, "Mac Test".into());
        let peer_svc = KdeConnectLanService::with_device_name(&dir_peer, true, "Linux Peer".into());

        let (mac_udp, mac_tcp) = mac_svc
            .start_with_addrs(
                SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                Some(0),
                cancel.clone(),
                deps_mac.clone(),
            )
            .unwrap();
        let (peer_udp, _peer_tcp) = peer_svc
            .start_with_addrs(
                SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                Some(0),
                cancel.clone(),
                deps_peer,
            )
            .unwrap();

        // Cross-discover over loopback UDP
        mac_svc.discover_peer_at(peer_udp).unwrap();
        peer_svc.discover_peer_at(mac_udp).unwrap();

        let peer_id = peer_svc
            .runtime
            .as_ref()
            .unwrap()
            .local_identity
            .device_id
            .clone();
        let mac_id = mac_svc
            .runtime
            .as_ref()
            .unwrap()
            .local_identity
            .device_id
            .clone();

        for _ in 0..40 {
            let p1 = mac_svc.handle_peers_get().json_value().unwrap();
            let p2 = peer_svc.handle_peers_get().json_value().unwrap();
            if !p1.get("peers").unwrap().as_array().unwrap().is_empty()
                && !p2.get("peers").unwrap().as_array().unwrap().is_empty()
            {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }

        // Peer initiates pairing request -> Mac enters requested_by_peer with 8-chunk verification key
        let req_resp = peer_svc.handle_pair_post(&HttpRequest::new_test(
            "POST",
            "/v1/kdeconnect/pair",
            format!(r#"{{"device_id":"{mac_id}","action":"request"}}"#),
        ));
        assert_eq!(req_resp.status, 200);
        let peer_vkey = req_resp
            .json_value()
            .unwrap()
            .get("peer")
            .unwrap()
            .get_str("verification_key")
            .to_string();
        assert_eq!(peer_vkey.split(':').count(), 8);

        let mut mac_vkey = String::new();
        for _ in 0..40 {
            let list = mac_svc.handle_peers_get().json_value().unwrap();
            let peers = list.get("peers").unwrap().as_array().unwrap();
            if let Some(p) = peers.iter().find(|x| x.get_str("device_id") == peer_id) {
                if p.get_str("state") == "requested_by_peer" {
                    mac_vkey = p.get_str("verification_key").to_string();
                    break;
                }
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(mac_vkey, peer_vkey);

        // Mac explicitly accepts pairing
        let accept_resp = mac_svc.handle_pair_post(&HttpRequest::new_test(
            "POST",
            "/v1/kdeconnect/pair",
            format!(r#"{{"device_id":"{peer_id}","action":"accept"}}"#),
        ));
        assert_eq!(accept_resp.status, 200);
        assert_eq!(
            accept_resp
                .json_value()
                .unwrap()
                .get("peer")
                .unwrap()
                .get_str("state"),
            "paired"
        );
        assert_eq!(
            accept_resp
                .json_value()
                .unwrap()
                .get("peer")
                .unwrap()
                .get_bool("trusted"),
            true
        );

        for _ in 0..40 {
            let list = peer_svc.handle_peers_get().json_value().unwrap();
            let peers = list.get("peers").unwrap().as_array().unwrap();
            if let Some(p) = peers.iter().find(|x| x.get_str("device_id") == mac_id) {
                if p.get_str("state") == "paired" {
                    break;
                }
            }
            thread::sleep(Duration::from_millis(25));
        }

        // Paired peer sends ping, battery, and clipboard over pinned TLS
        let mac_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), mac_tcp);
        let rt_peer = peer_svc.runtime.as_ref().unwrap();
        let (mut tls, _) = rt_peer.connect_peer_tls(&mac_id, mac_addr, false).unwrap();
        let ping_pkt = TypedPacket::Ping(PingBody {
            message: Some("hi from lan".to_string()),
        })
        .into_packet(1)
        .unwrap();
        let bat_pkt = TypedPacket::Battery(BatteryBody {
            current_charge: 87,
            is_charging: true,
            threshold_event: 0,
        })
        .into_packet(2)
        .unwrap();
        let clip_pkt = TypedPacket::Clipboard(ClipboardBody {
            content: "kde-clip".to_string(),
        })
        .into_packet(3)
        .unwrap();
        write_packet_line(&mut tls, &ping_pkt).unwrap();
        write_packet_line(&mut tls, &bat_pkt).unwrap();
        write_packet_line(&mut tls, &clip_pkt).unwrap();
        tls.conn.send_close_notify();
        let _ = tls.flush();

        let mut got_battery = None;
        for _ in 0..40 {
            let list = mac_svc.handle_peers_get().json_value().unwrap();
            let peers = list.get("peers").unwrap().as_array().unwrap();
            if let Some(p) = peers.iter().find(|x| x.get_str("device_id") == peer_id) {
                if let Some(v) = p.get("battery_percent").and_then(|x| x.as_i64()) {
                    got_battery = Some(v);
                    break;
                }
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(got_battery, Some(87));

        // Unpair removes pin
        let unpair_resp = mac_svc.handle_pair_post(&HttpRequest::new_test(
            "POST",
            "/v1/kdeconnect/pair",
            format!(r#"{{"device_id":"{peer_id}","action":"unpair"}}"#),
        ));
        assert_eq!(unpair_resp.status, 200);
        assert_eq!(
            unpair_resp
                .json_value()
                .unwrap()
                .get("peer")
                .unwrap()
                .get_bool("trusted"),
            false
        );

        cancel.cancel();
        let _ = fs::remove_dir_all(&dir_mac);
        let _ = fs::remove_dir_all(&dir_peer);
    }

    struct RecordingInputOps {
        keys: Mutex<Vec<KeyCommand>>,
    }

    impl InputOps for RecordingInputOps {
        fn inject_pointer(&self, _: &PointerCommand) -> Result<(), InputError> {
            Ok(())
        }

        fn inject_text(&self, _: &str) -> Result<(), InputError> {
            Ok(())
        }

        fn inject_key(&self, cmd: &KeyCommand) -> Result<(), InputError> {
            self.keys.lock().unwrap().push(cmd.clone());
            Ok(())
        }
    }

    #[test]
    fn test_mousepad_request_propagates_modifiers() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("vr-kde-mousepad-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let rec = Arc::new(RecordingInputOps {
            keys: Mutex::new(Vec::new()),
        });
        let mut deps = test_deps(&dir);
        deps.input_commands = Arc::new(InputAndCommandsState::with_ops(
            dir.join("commands.json"),
            rec.clone(),
            Arc::new(NoopExecOps),
        ));

        let svc = KdeConnectLanService::with_device_name(&dir, true, "Mac".to_string());
        let peer_id = "peer_mod_1234567890".to_string();
        let peer_cert = kdeconnect_protocol::tls::DeviceCertificate::generate(&peer_id).unwrap();
        let peer_ident = DeviceIdentity::new(
            peer_id.clone(),
            "Peer".to_string(),
            DeviceType::Phone,
            PROTOCOL_VERSION_8,
            1716,
        )
        .unwrap();
        svc.register_peer_for_test(
            peer_ident,
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 1716),
        );
        {
            let rt = svc.runtime.as_ref().unwrap();
            let _ = rt
                .process_incoming_pair_packet(
                    &peer_id,
                    &PairBody {
                        pair: true,
                        timestamp: Some(1),
                    },
                    &peer_cert.cert_der,
                )
                .unwrap();
        }
        let accept = svc.handle_pair_post(&HttpRequest::new_test(
            "POST",
            "/v1/kdeconnect/pair",
            format!(r#"{{"device_id":"{peer_id}","action":"accept"}}"#),
        ));
        assert_eq!(accept.status, 200);

        let pkt = TypedPacket::MousepadRequest(kdeconnect_protocol::packet::MousepadRequestBody {
            key: Some("space".to_string()),
            super_key: Some(true),
            ctrl: Some(true),
            alt: Some(true),
            shift: Some(true),
            ..Default::default()
        })
        .into_packet(1)
        .unwrap();

        let _ = svc.handle_incoming_packet_for_test(
            &peer_id,
            &pkt,
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 1716),
            &deps,
        );

        let keys = rec.keys.lock().unwrap();
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].key, "space");
        assert_eq!(
            keys[0].modifiers,
            vec![
                KeyModifier::Cmd,
                KeyModifier::Ctrl,
                KeyModifier::Alt,
                KeyModifier::Shift
            ]
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
