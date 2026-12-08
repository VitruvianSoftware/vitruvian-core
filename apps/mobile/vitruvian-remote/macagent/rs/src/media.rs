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

//! Slice 3 Mac Media (`mpriscontrol`), Mac Audio Output Devices (`systemvolume`),
//! and Phone Media/Volume proxy handlers (`mprisremote`, `remotesystemvolume`).

use std::process::Command;
use std::sync::Arc;

use vitruvian_remote_macagent_metrics::json::{JsonObject, JsonValue};
use vitruvian_remote_macagent_metrics::{parse_volume_settings, Audio};

use crate::exec::{audio_apply, AudioRequest};
use crate::http_util::{log_act, HttpRequest, HttpResponse};
use crate::phone::{first_text_content, PhoneBridge, PHONE_TOOL_TIMEOUT};
use crate::sampler::Sampler;

const FIELD_SEP: char = '\x1f';

pub const VALID_MEDIA_ACTIONS: &[&str] = &[
    "play",
    "pause",
    "play_pause",
    "next",
    "prev",
    "stop",
    "seek",
];

pub const VALID_PHONE_VOLUME_STREAMS: &[&str] =
    &["music", "ring", "notification", "alarm", "voice_call"];

// ---------------------------------------------------------------------------
// Mac Media (`mpriscontrol`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct MediaPlayerInfo {
    pub id: String,
    pub name: String,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: i64,
    pub position_ms: i64,
    pub can_seek: bool,
}

impl MediaPlayerInfo {
    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonObject::new();
        m.push("id", JsonValue::Str(self.id.clone()));
        m.push("name", JsonValue::Str(self.name.clone()));
        m.push("playing", JsonValue::Bool(self.playing));
        m.push("title", JsonValue::Str(self.title.clone()));
        m.push("artist", JsonValue::Str(self.artist.clone()));
        m.push("album", JsonValue::Str(self.album.clone()));
        m.push("duration_ms", JsonValue::Int(self.duration_ms));
        m.push("position_ms", JsonValue::Int(self.position_ms));
        m.push("can_seek", JsonValue::Bool(self.can_seek));
        m.into_value()
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MediaState {
    pub available: bool,
    pub reason: String,
    pub active_player: String,
    pub players: Vec<MediaPlayerInfo>,
}

impl MediaState {
    pub fn from_players(players: Vec<MediaPlayerInfo>) -> Self {
        if players.is_empty() {
            return Self {
                available: false,
                reason: "no active media player running".to_string(),
                active_player: String::new(),
                players,
            };
        }
        let active_player = players
            .iter()
            .find(|p| p.playing)
            .or_else(|| players.first())
            .map(|p| p.id.clone())
            .unwrap_or_default();
        Self {
            available: true,
            reason: String::new(),
            active_player,
            players,
        }
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonObject::new();
        m.push("available", JsonValue::Bool(self.available));
        m.push("reason", JsonValue::Str(self.reason.clone()));
        m.push("active_player", JsonValue::Str(self.active_player.clone()));
        m.push(
            "players",
            JsonValue::Array(self.players.iter().map(|p| p.to_json_value()).collect()),
        );
        m.into_value()
    }
}

/// Side-effect adapter for querying and controlling active macOS media players.
pub trait MediaOps: Send + Sync {
    fn list_players(&self) -> Result<Vec<MediaPlayerInfo>, String>;
    fn control(
        &self,
        player_id: &str,
        action: &str,
        position_ms: Option<i64>,
    ) -> Result<(), String>;
}

pub struct RealMediaOps;

impl RealMediaOps {
    fn run_osascript(script: &str) -> Result<String, String> {
        let out = Command::new("/usr/bin/osascript")
            .args(["-e", script])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                "osascript failed".to_string()
            } else {
                err
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    fn running_processes() -> Vec<String> {
        let script = r#"tell application "System Events" to get name of every process"#;
        match Self::run_osascript(script) {
            Ok(out) => out
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    fn query_spotify() -> Option<MediaPlayerInfo> {
        let script = "tell application \"Spotify\"\n\
            set st to (player state as string)\n\
            if st is \"stopped\" then return \"stopped\x1f\x1f\x1f\x1f0\x1f0\"\n\
            set tName to name of current track\n\
            set tArtist to artist of current track\n\
            set tAlbum to album of current track\n\
            set tDur to duration of current track\n\
            set tPos to player position\n\
            return st & (ASCII character 31) & tName & (ASCII character 31) & tArtist & (ASCII character 31) & tAlbum & (ASCII character 31) & (tDur as string) & (ASCII character 31) & (tPos as string)\n\
            end tell";
        let out = Self::run_osascript(script).ok()?;
        parse_applescript_player_line("spotify", "Spotify", &out, true)
    }

    fn query_music() -> Option<MediaPlayerInfo> {
        let script = "tell application \"Music\"\n\
            set st to (player state as string)\n\
            if st is \"stopped\" then return \"stopped\x1f\x1f\x1f\x1f0\x1f0\"\n\
            set tName to name of current track\n\
            set tArtist to artist of current track\n\
            set tAlbum to album of current track\n\
            set tDur to duration of current track\n\
            set tPos to player position\n\
            return st & (ASCII character 31) & tName & (ASCII character 31) & tArtist & (ASCII character 31) & tAlbum & (ASCII character 31) & (tDur as string) & (ASCII character 31) & (tPos as string)\n\
            end tell";
        let out = Self::run_osascript(script).ok()?;
        parse_applescript_player_line("music", "Music", &out, false)
    }

    fn query_quicktime() -> Option<MediaPlayerInfo> {
        let script = "tell application \"QuickTime Player\"\n\
            if (count of documents) is 0 then return \"\"\n\
            set d to document 1\n\
            set st to (playing of d as string)\n\
            set tName to (name of d as string)\n\
            set tDur to (duration of d as string)\n\
            set tPos to (current time of d as string)\n\
            return st & (ASCII character 31) & tName & (ASCII character 31) & \"\" & (ASCII character 31) & \"\" & (ASCII character 31) & tDur & (ASCII character 31) & tPos\n\
            end tell";
        let out = Self::run_osascript(script).ok()?;
        parse_applescript_player_line("quicktime", "QuickTime Player", &out, false)
    }

    fn query_vlc() -> Option<MediaPlayerInfo> {
        let script = "tell application \"VLC\"\n\
            set st to (playing as string)\n\
            set tName to (name of current item as string)\n\
            set tDur to (duration of current item as string)\n\
            set tPos to (current time as string)\n\
            return st & (ASCII character 31) & tName & (ASCII character 31) & \"\" & (ASCII character 31) & \"\" & (ASCII character 31) & tDur & (ASCII character 31) & tPos\n\
            end tell";
        let out = Self::run_osascript(script).ok()?;
        parse_applescript_player_line("vlc", "VLC", &out, false)
    }

    fn query_nowplaying_cli() -> Option<MediaPlayerInfo> {
        let out = Command::new("nowplaying-cli")
            .args([
                "get",
                "playbackRate",
                "title",
                "artist",
                "album",
                "duration",
                "elapsedTime",
                "clientBundleIdentifier",
            ])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        parse_nowplaying_cli_output(&String::from_utf8_lossy(&out.stdout))
    }
}

impl MediaOps for RealMediaOps {
    fn list_players(&self) -> Result<Vec<MediaPlayerInfo>, String> {
        let running = Self::running_processes();
        let mut players = Vec::new();
        if running.iter().any(|p| p == "Spotify") {
            if let Some(info) = Self::query_spotify() {
                players.push(info);
            }
        }
        if running.iter().any(|p| p == "Music") {
            if let Some(info) = Self::query_music() {
                players.push(info);
            }
        }
        if running.iter().any(|p| p == "QuickTime Player") {
            if let Some(info) = Self::query_quicktime() {
                players.push(info);
            }
        }
        if running.iter().any(|p| p == "VLC") {
            if let Some(info) = Self::query_vlc() {
                players.push(info);
            }
        }
        if players.is_empty() {
            if let Some(np) = Self::query_nowplaying_cli() {
                players.push(np);
            }
        }
        Ok(players)
    }

    fn control(
        &self,
        player_id: &str,
        action: &str,
        position_ms: Option<i64>,
    ) -> Result<(), String> {
        if player_id == "nowplaying" {
            let cmd_arg = match action {
                "play" => "play",
                "pause" => "pause",
                "play_pause" => "togglePlayPause",
                "next" => "next",
                "prev" => "previous",
                "stop" => "stop",
                "seek" => {
                    let secs = (position_ms.unwrap_or(0).max(0) as f64) / 1000.0;
                    let out = Command::new("nowplaying-cli")
                        .args(["seek", &format!("{secs:.3}")])
                        .output()
                        .map_err(|e| e.to_string())?;
                    if !out.status.success() {
                        return Err("nowplaying-cli seek failed".to_string());
                    }
                    return Ok(());
                }
                other => return Err(format!("unsupported media action {other:?}")),
            };
            let out = Command::new("nowplaying-cli")
                .arg(cmd_arg)
                .output()
                .map_err(|e| e.to_string())?;
            if !out.status.success() {
                return Err("nowplaying-cli command failed".to_string());
            }
            return Ok(());
        }

        let app_name = match player_id {
            "spotify" => "Spotify",
            "music" => "Music",
            "quicktime" => "QuickTime Player",
            "vlc" => "VLC",
            other => return Err(format!("unknown media player {other:?}")),
        };

        let script = match (player_id, action) {
            ("spotify" | "music", "play") => format!(r#"tell application "{app_name}" to play"#),
            ("spotify" | "music", "pause") => format!(r#"tell application "{app_name}" to pause"#),
            ("spotify" | "music", "play_pause") => {
                format!(r#"tell application "{app_name}" to playpause"#)
            }
            ("spotify" | "music", "next") => {
                format!(r#"tell application "{app_name}" to next track"#)
            }
            ("spotify" | "music", "prev") => {
                format!(r#"tell application "{app_name}" to previous track"#)
            }
            ("spotify" | "music", "stop") => format!(r#"tell application "{app_name}" to stop"#),
            ("spotify" | "music", "seek") => {
                let secs = (position_ms.unwrap_or(0).max(0) as f64) / 1000.0;
                format!(r#"tell application "{app_name}" to set player position to {secs:.3}"#)
            }
            ("quicktime", "play") => {
                r#"tell application "QuickTime Player" to if (count of documents) > 0 then play document 1"#.to_string()
            }
            ("quicktime", "pause" | "stop") => {
                r#"tell application "QuickTime Player" to if (count of documents) > 0 then pause document 1"#.to_string()
            }
            ("quicktime", "play_pause") => {
                "tell application \"QuickTime Player\" to if (count of documents) > 0 then\n\
                 if playing of document 1 then\n\
                 pause document 1\n\
                 else\n\
                 play document 1\n\
                 end if\n\
                 end if"
                    .to_string()
            }
            ("quicktime", "next") => {
                r#"tell application "QuickTime Player" to if (count of documents) > 0 then step forward document 1 by 10"#.to_string()
            }
            ("quicktime", "prev") => {
                r#"tell application "QuickTime Player" to if (count of documents) > 0 then step backward document 1 by 10"#.to_string()
            }
            ("quicktime", "seek") => {
                let secs = (position_ms.unwrap_or(0).max(0) as f64) / 1000.0;
                format!(r#"tell application "QuickTime Player" to if (count of documents) > 0 then set current time of document 1 to {secs:.3}"#)
            }
            ("vlc", "play") => r#"tell application "VLC" to if not playing then play"#.to_string(),
            ("vlc", "pause") => r#"tell application "VLC" to if playing then play"#.to_string(),
            ("vlc", "play_pause") => r#"tell application "VLC" to play"#.to_string(),
            ("vlc", "next") => r#"tell application "VLC" to next"#.to_string(),
            ("vlc", "prev") => r#"tell application "VLC" to previous"#.to_string(),
            ("vlc", "stop") => r#"tell application "VLC" to stop"#.to_string(),
            ("vlc", "seek") => {
                let secs = position_ms.unwrap_or(0).max(0) / 1000;
                format!(r#"tell application "VLC" to set current time to {secs}"#)
            }
            (_, other) => return Err(format!("unsupported media action {other:?}")),
        };
        Self::run_osascript(&script).map(|_| ())
    }
}

/// Parses an ASCII-US (`\x1f`) delimited AppleScript line:
/// `state \x1f title \x1f artist \x1f album \x1f duration \x1f position`.
pub fn parse_applescript_player_line(
    id: &str,
    name: &str,
    raw: &str,
    duration_is_ms: bool,
) -> Option<MediaPlayerInfo> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(FIELD_SEP).collect();
    if parts.len() < 6 {
        return None;
    }
    let state = parts[0].trim().to_ascii_lowercase();
    let playing = state == "playing" || state == "true";
    let title = parts[1].trim().to_string();
    let artist = parts[2].trim().to_string();
    let album = parts[3].trim().to_string();
    let raw_dur = parts[4].trim().parse::<f64>().unwrap_or(0.0).max(0.0);
    let raw_pos = parts[5].trim().parse::<f64>().unwrap_or(0.0).max(0.0);
    let duration_ms = if duration_is_ms {
        raw_dur.round() as i64
    } else {
        (raw_dur * 1000.0).round() as i64
    };
    let position_ms = (raw_pos * 1000.0).round() as i64;
    let clamped_pos = if duration_ms > 0 {
        position_ms.min(duration_ms)
    } else {
        position_ms
    };
    Some(MediaPlayerInfo {
        id: id.to_string(),
        name: name.to_string(),
        playing,
        title,
        artist,
        album,
        duration_ms,
        position_ms: clamped_pos,
        can_seek: true,
    })
}

/// Parses `nowplaying-cli get playbackRate title artist album duration elapsedTime clientBundleIdentifier`.
pub fn parse_nowplaying_cli_output(raw: &str) -> Option<MediaPlayerInfo> {
    let lines: Vec<&str> = raw.lines().collect();
    if lines.len() < 6 {
        return None;
    }
    let clean = |s: &str| -> String {
        let t = s.trim();
        if t.eq_ignore_ascii_case("null") || t == "(null)" {
            String::new()
        } else {
            t.to_string()
        }
    };
    let rate = clean(lines[0]).parse::<f64>().unwrap_or(0.0);
    let title = clean(lines[1]);
    let artist = clean(lines[2]);
    let album = clean(lines[3]);
    let duration_s = clean(lines[4]).parse::<f64>().unwrap_or(0.0).max(0.0);
    let elapsed_s = clean(lines[5]).parse::<f64>().unwrap_or(0.0).max(0.0);
    let bundle = lines.get(6).map(|s| clean(s)).unwrap_or_default();
    if title.is_empty() && artist.is_empty() && rate == 0.0 {
        return None;
    }
    let name = if bundle.is_empty() {
        "Now Playing".to_string()
    } else {
        bundle
            .rsplit('.')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("Now Playing")
            .to_string()
    };
    let duration_ms = (duration_s * 1000.0).round() as i64;
    let position_ms = ((elapsed_s * 1000.0).round() as i64).min(if duration_ms > 0 {
        duration_ms
    } else {
        i64::MAX
    });
    Some(MediaPlayerInfo {
        id: "nowplaying".to_string(),
        name,
        playing: rate > 0.0,
        title,
        artist,
        album,
        duration_ms,
        position_ms,
        can_seek: true,
    })
}

// ---------------------------------------------------------------------------
// Mac Audio & Output Selector (`systemvolume`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub uid: String,
    pub is_default: bool,
    pub volume_percent: Option<i32>,
    pub muted: Option<bool>,
    pub supports_volume: bool,
}

impl AudioDeviceInfo {
    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonObject::new();
        m.push("id", JsonValue::Str(self.id.clone()));
        m.push("name", JsonValue::Str(self.name.clone()));
        m.push("uid", JsonValue::Str(self.uid.clone()));
        m.push("is_default", JsonValue::Bool(self.is_default));
        match self.volume_percent {
            Some(v) => m.push("volume_percent", JsonValue::Int(v as i64)),
            None => m.push("volume_percent", JsonValue::Null),
        }
        match self.muted {
            Some(b) => m.push("muted", JsonValue::Bool(b)),
            None => m.push("muted", JsonValue::Null),
        }
        m.push("supports_volume", JsonValue::Bool(self.supports_volume));
        m.into_value()
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AudioState {
    pub volume_percent: i32,
    pub muted: bool,
    pub devices: Vec<AudioDeviceInfo>,
}

impl AudioState {
    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonObject::new();
        m.push("volume_percent", JsonValue::Int(self.volume_percent as i64));
        m.push("muted", JsonValue::Bool(self.muted));
        m.push(
            "devices",
            JsonValue::Array(self.devices.iter().map(|d| d.to_json_value()).collect()),
        );
        m.into_value()
    }
}

pub trait SystemAudioOps: Send + Sync {
    fn read_audio(&self, fallback: Audio) -> AudioState;
    fn apply_audio(
        &self,
        volume_percent: Option<i32>,
        muted: Option<bool>,
        fallback: Audio,
    ) -> Result<AudioState, String>;
    fn set_default_device(&self, id: &str, fallback: Audio) -> Result<AudioState, String>;
}

pub struct RealSystemAudioOps;

impl RealSystemAudioOps {
    fn read_osascript_audio() -> Option<Audio> {
        let out = Command::new("/usr/bin/osascript")
            .args(["-e", "get volume settings"])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        parse_volume_settings(&String::from_utf8_lossy(&out.stdout)).ok()
    }
}

impl SystemAudioOps for RealSystemAudioOps {
    fn read_audio(&self, fallback: Audio) -> AudioState {
        let base = Self::read_osascript_audio().unwrap_or(fallback);
        #[cfg(target_os = "macos")]
        {
            let devices = coreaudio_macos::list_output_devices(&base);
            if !devices.is_empty() {
                return AudioState {
                    volume_percent: base.volume_percent,
                    muted: base.muted,
                    devices,
                };
            }
        }
        let devices = fallback_system_profiler_devices(&base);
        AudioState {
            volume_percent: base.volume_percent,
            muted: base.muted,
            devices,
        }
    }

    fn apply_audio(
        &self,
        volume_percent: Option<i32>,
        muted: Option<bool>,
        _fallback: Audio,
    ) -> Result<AudioState, String> {
        let applied = audio_apply(&AudioRequest {
            volume_percent,
            muted,
        })?;
        Ok(self.read_audio(applied))
    }

    fn set_default_device(&self, id: &str, fallback: Audio) -> Result<AudioState, String> {
        #[cfg(target_os = "macos")]
        {
            if let Ok(()) = coreaudio_macos::set_default_output_device(id) {
                return Ok(self.read_audio(fallback));
            }
        }
        // Fallback: try SwitchAudioSource if installed on PATH.
        let out = Command::new("SwitchAudioSource")
            .args(["-s", id])
            .output()
            .map_err(|e| format!("could not switch audio device ({e})"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                format!("audio device {id:?} not found or could not be selected")
            } else {
                err
            });
        }
        Ok(self.read_audio(fallback))
    }
}

fn fallback_system_profiler_devices(base: &Audio) -> Vec<AudioDeviceInfo> {
    let Ok(out) = Command::new("/usr/sbin/system_profiler")
        .args(["SPAudioDataType", "-json"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse_system_profiler_audio_json(&String::from_utf8_lossy(&out.stdout), base)
}

/// Deterministic parser for `system_profiler SPAudioDataType -json` fallback output.
pub fn parse_system_profiler_audio_json(raw: &str, base: &Audio) -> Vec<AudioDeviceInfo> {
    let Ok(val) = JsonValue::parse(raw) else {
        return Vec::new();
    };
    let Some(arr) = val.get("SPAudioDataType").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut devices = Vec::new();
    for section in arr {
        let Some(items) = section.get("_items").and_then(|v| v.as_array()) else {
            continue;
        };
        for item in items {
            let has_output = item.get("coreaudio_output_source").is_some()
                || item
                    .get("coreaudio_device_output")
                    .and_then(|v| v.as_i64())
                    .is_some_and(|n| n > 0);
            if !has_output {
                continue;
            }
            let name = item.get_str("_name").trim().to_string();
            if name.is_empty() {
                continue;
            }
            let is_default = item.get_str("coreaudio_default_audio_output_device") == "spaudio_yes";
            let uid = item
                .get_opt_str("coreaudio_device_uid")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| name.clone());
            devices.push(AudioDeviceInfo {
                id: uid.clone(),
                name,
                uid,
                is_default,
                volume_percent: if is_default {
                    Some(base.volume_percent)
                } else {
                    None
                },
                muted: if is_default { Some(base.muted) } else { None },
                supports_volume: is_default,
            });
        }
    }
    devices
}

#[cfg(target_os = "macos")]
mod coreaudio_macos {
    use super::AudioDeviceInfo;
    use std::ffi::{c_char, c_void, CStr};
    use vitruvian_remote_macagent_metrics::Audio;

    type OSStatus = i32;
    type AudioObjectID = u32;
    type AudioObjectPropertySelector = u32;
    type AudioObjectPropertyScope = u32;
    type AudioObjectPropertyElement = u32;
    type CFStringRef = *const c_void;
    type CFIndex = isize;

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct AudioObjectPropertyAddress {
        m_selector: AudioObjectPropertySelector,
        m_scope: AudioObjectPropertyScope,
        m_element: AudioObjectPropertyElement,
    }

    const K_AUDIO_OBJECT_SYSTEM_OBJECT: AudioObjectID = 1;
    const K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL: u32 = u32::from_be_bytes(*b"glob");
    const K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT: u32 = u32::from_be_bytes(*b"outp");
    const K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN: u32 = 0;

    const K_AUDIO_HARDWARE_PROPERTY_DEVICES: u32 = u32::from_be_bytes(*b"dev#");
    const K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE: u32 = u32::from_be_bytes(*b"dOut");
    const K_AUDIO_DEVICE_PROPERTY_STREAMS: u32 = u32::from_be_bytes(*b"stm#");
    const K_AUDIO_DEVICE_PROPERTY_NAME_CFSTRING: u32 = u32::from_be_bytes(*b"lnam");
    const K_AUDIO_DEVICE_PROPERTY_UID: u32 = u32::from_be_bytes(*b"uid ");
    const K_AUDIO_DEVICE_PROPERTY_VOLUME_SCALAR: u32 = u32::from_be_bytes(*b"volm");
    const K_AUDIO_DEVICE_PROPERTY_MUTE: u32 = u32::from_be_bytes(*b"mute");

    const K_CFSTRING_ENCODING_UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreAudio", kind = "framework")]
    extern "C" {
        fn AudioObjectHasProperty(
            in_object_id: AudioObjectID,
            in_address: *const AudioObjectPropertyAddress,
        ) -> u8;
        fn AudioObjectIsPropertySettable(
            in_object_id: AudioObjectID,
            in_address: *const AudioObjectPropertyAddress,
            out_is_settable: *mut u8,
        ) -> OSStatus;
        fn AudioObjectGetPropertyDataSize(
            in_object_id: AudioObjectID,
            in_address: *const AudioObjectPropertyAddress,
            in_qualifier_data_size: u32,
            in_qualifier_data: *const c_void,
            out_data_size: *mut u32,
        ) -> OSStatus;
        fn AudioObjectGetPropertyData(
            in_object_id: AudioObjectID,
            in_address: *const AudioObjectPropertyAddress,
            in_qualifier_data_size: u32,
            in_qualifier_data: *const c_void,
            io_data_size: *mut u32,
            out_data: *mut c_void,
        ) -> OSStatus;
        fn AudioObjectSetPropertyData(
            in_object_id: AudioObjectID,
            in_address: *const AudioObjectPropertyAddress,
            in_qualifier_data_size: u32,
            in_qualifier_data: *const c_void,
            in_data_size: u32,
            in_data: *const c_void,
        ) -> OSStatus;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringGetCString(
            the_string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: CFIndex,
            encoding: u32,
        ) -> u8;
        fn CFRelease(cf: *const c_void);
    }

    fn get_cfstring(obj: AudioObjectID, selector: u32) -> Option<String> {
        let addr = AudioObjectPropertyAddress {
            m_selector: selector,
            m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
        };
        let mut cf_ref: CFStringRef = std::ptr::null();
        let mut size = std::mem::size_of::<CFStringRef>() as u32;
        let status = unsafe {
            AudioObjectGetPropertyData(
                obj,
                &addr,
                0,
                std::ptr::null(),
                &mut size,
                (&mut cf_ref as *mut CFStringRef).cast::<c_void>(),
            )
        };
        if status != 0 || cf_ref.is_null() {
            return None;
        }
        let mut buf = [0u8; 512];
        let ok = unsafe {
            CFStringGetCString(
                cf_ref,
                buf.as_mut_ptr().cast::<c_char>(),
                buf.len() as CFIndex,
                K_CFSTRING_ENCODING_UTF8,
            )
        };
        unsafe { CFRelease(cf_ref) };
        if ok == 0 {
            return None;
        }
        let cstr = unsafe { CStr::from_ptr(buf.as_ptr().cast::<c_char>()) };
        Some(cstr.to_string_lossy().into_owned())
    }

    fn has_output_streams(dev: AudioObjectID) -> bool {
        let addr = AudioObjectPropertyAddress {
            m_selector: K_AUDIO_DEVICE_PROPERTY_STREAMS,
            m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT,
            m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
        };
        let mut size: u32 = 0;
        let status =
            unsafe { AudioObjectGetPropertyDataSize(dev, &addr, 0, std::ptr::null(), &mut size) };
        status == 0 && size > 0
    }

    fn read_volume_and_support(dev: AudioObjectID) -> (Option<i32>, bool) {
        for elem in [0u32, 1u32] {
            let addr = AudioObjectPropertyAddress {
                m_selector: K_AUDIO_DEVICE_PROPERTY_VOLUME_SCALAR,
                m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT,
                m_element: elem,
            };
            if unsafe { AudioObjectHasProperty(dev, &addr) } == 0 {
                continue;
            }
            let mut settable: u8 = 0;
            let _ = unsafe { AudioObjectIsPropertySettable(dev, &addr, &mut settable) };
            let mut scalar: f32 = 0.0;
            let mut size = std::mem::size_of::<f32>() as u32;
            let status = unsafe {
                AudioObjectGetPropertyData(
                    dev,
                    &addr,
                    0,
                    std::ptr::null(),
                    &mut size,
                    (&mut scalar as *mut f32).cast::<c_void>(),
                )
            };
            if status == 0 {
                let pct = (scalar * 100.0).round().clamp(0.0, 100.0) as i32;
                return (Some(pct), settable != 0);
            }
        }
        (None, false)
    }

    fn read_mute(dev: AudioObjectID) -> Option<bool> {
        for elem in [0u32, 1u32] {
            let addr = AudioObjectPropertyAddress {
                m_selector: K_AUDIO_DEVICE_PROPERTY_MUTE,
                m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT,
                m_element: elem,
            };
            if unsafe { AudioObjectHasProperty(dev, &addr) } == 0 {
                continue;
            }
            let mut muted: u32 = 0;
            let mut size = std::mem::size_of::<u32>() as u32;
            let status = unsafe {
                AudioObjectGetPropertyData(
                    dev,
                    &addr,
                    0,
                    std::ptr::null(),
                    &mut size,
                    (&mut muted as *mut u32).cast::<c_void>(),
                )
            };
            if status == 0 {
                return Some(muted != 0);
            }
        }
        None
    }

    fn all_device_ids() -> Vec<AudioObjectID> {
        let addr = AudioObjectPropertyAddress {
            m_selector: K_AUDIO_HARDWARE_PROPERTY_DEVICES,
            m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
        };
        let mut size: u32 = 0;
        let status = unsafe {
            AudioObjectGetPropertyDataSize(
                K_AUDIO_OBJECT_SYSTEM_OBJECT,
                &addr,
                0,
                std::ptr::null(),
                &mut size,
            )
        };
        if status != 0 || size == 0 {
            return Vec::new();
        }
        let count = (size as usize) / std::mem::size_of::<AudioObjectID>();
        let mut ids = vec![0u32; count];
        let mut out_size = size;
        let status = unsafe {
            AudioObjectGetPropertyData(
                K_AUDIO_OBJECT_SYSTEM_OBJECT,
                &addr,
                0,
                std::ptr::null(),
                &mut out_size,
                ids.as_mut_ptr().cast::<c_void>(),
            )
        };
        if status != 0 {
            return Vec::new();
        }
        ids
    }

    fn default_output_device_id() -> Option<AudioObjectID> {
        let addr = AudioObjectPropertyAddress {
            m_selector: K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE,
            m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
        };
        let mut dev: AudioObjectID = 0;
        let mut size = std::mem::size_of::<AudioObjectID>() as u32;
        let status = unsafe {
            AudioObjectGetPropertyData(
                K_AUDIO_OBJECT_SYSTEM_OBJECT,
                &addr,
                0,
                std::ptr::null(),
                &mut size,
                (&mut dev as *mut AudioObjectID).cast::<c_void>(),
            )
        };
        if status == 0 && dev != 0 {
            Some(dev)
        } else {
            None
        }
    }

    pub fn list_output_devices(base: &Audio) -> Vec<AudioDeviceInfo> {
        let default_id = default_output_device_id();
        let mut out = Vec::new();
        for dev in all_device_ids() {
            if !has_output_streams(dev) {
                continue;
            }
            let name = get_cfstring(dev, K_AUDIO_DEVICE_PROPERTY_NAME_CFSTRING)
                .unwrap_or_else(|| format!("Output {dev}"));
            let uid =
                get_cfstring(dev, K_AUDIO_DEVICE_PROPERTY_UID).unwrap_or_else(|| dev.to_string());
            let is_default = default_id == Some(dev);
            let (vol_opt, supports_vol) = read_volume_and_support(dev);
            let mute_opt = read_mute(dev);
            out.push(AudioDeviceInfo {
                id: dev.to_string(),
                name,
                uid,
                is_default,
                volume_percent: vol_opt.or(if is_default {
                    Some(base.volume_percent)
                } else {
                    None
                }),
                muted: mute_opt.or(if is_default { Some(base.muted) } else { None }),
                supports_volume: supports_vol || is_default,
            });
        }
        out
    }

    pub fn set_default_output_device(id_or_uid: &str) -> Result<(), String> {
        let trimmed = id_or_uid.trim();
        let target = all_device_ids().into_iter().find(|&dev| {
            if !has_output_streams(dev) {
                return false;
            }
            if dev.to_string() == trimmed {
                return true;
            }
            get_cfstring(dev, K_AUDIO_DEVICE_PROPERTY_UID).as_deref() == Some(trimmed)
        });
        let Some(dev) = target else {
            return Err(format!("audio device {trimmed:?} not found"));
        };
        let addr = AudioObjectPropertyAddress {
            m_selector: K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE,
            m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
        };
        let status = unsafe {
            AudioObjectSetPropertyData(
                K_AUDIO_OBJECT_SYSTEM_OBJECT,
                &addr,
                0,
                std::ptr::null(),
                std::mem::size_of::<AudioObjectID>() as u32,
                (&dev as *const AudioObjectID).cast::<c_void>(),
            )
        };
        if status != 0 {
            return Err(format!(
                "CoreAudio refused device switch (OSStatus {status})"
            ));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Unified Media & Audio Controller + Phone Media / Volume Proxies
// ---------------------------------------------------------------------------

pub struct MediaAndAudioState {
    media_ops: Arc<dyn MediaOps>,
    audio_ops: Arc<dyn SystemAudioOps>,
}

impl Default for MediaAndAudioState {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaAndAudioState {
    pub fn new() -> Self {
        Self {
            media_ops: Arc::new(RealMediaOps),
            audio_ops: Arc::new(RealSystemAudioOps),
        }
    }

    pub fn with_ops(media_ops: Arc<dyn MediaOps>, audio_ops: Arc<dyn SystemAudioOps>) -> Self {
        Self {
            media_ops,
            audio_ops,
        }
    }

    /// `GET /v1/media` (read tier)
    pub fn handle_media_get(&self) -> HttpResponse {
        match self.media_ops.list_players() {
            Ok(players) => {
                HttpResponse::json(200, &MediaState::from_players(players).to_json_value())
            }
            Err(reason) => {
                let st = MediaState {
                    available: false,
                    reason,
                    active_player: String::new(),
                    players: Vec::new(),
                };
                HttpResponse::json(200, &st.to_json_value())
            }
        }
    }

    /// `POST /v1/media/control` (act tier)
    pub fn handle_media_control(&self, req: &HttpRequest) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let Some(obj) = val.as_object() else {
            return HttpResponse::json_error(400, "JSON object is required");
        };
        let action = obj.get_str("action").trim().to_ascii_lowercase();
        if !VALID_MEDIA_ACTIONS.contains(&action.as_str()) {
            return HttpResponse::json_error(
                400,
                "action must be play, pause, play_pause, next, prev, stop, or seek",
            );
        }
        let position_ms = obj.get("position_ms").and_then(|v| v.as_i64());
        if action == "seek" {
            match position_ms {
                Some(ms) if ms >= 0 => {}
                _ => {
                    return HttpResponse::json_error(
                        400,
                        "non-negative position_ms is required for seek",
                    )
                }
            }
        }

        let players = self.media_ops.list_players().unwrap_or_default();
        let state = MediaState::from_players(players);
        let requested_player = obj.get_str("player").trim().to_ascii_lowercase();
        let target_player = if !requested_player.is_empty() {
            if !matches!(
                requested_player.as_str(),
                "spotify" | "music" | "quicktime" | "vlc" | "nowplaying"
            ) {
                return HttpResponse::json_error(400, "unknown media player");
            }
            requested_player
        } else if !state.active_player.is_empty() {
            state.active_player.clone()
        } else {
            return HttpResponse::json(200, &state.to_json_value());
        };

        log_act("media", &format!("{action} player={target_player}"));
        if let Err(e) = self.media_ops.control(&target_player, &action, position_ms) {
            return HttpResponse::json_error(502, &e);
        }

        self.handle_media_get()
    }

    /// `GET /v1/audio` (read tier)
    pub fn handle_audio_get(&self, sampler: &Sampler) -> HttpResponse {
        let state = self.audio_ops.read_audio(sampler.audio());
        sampler.set_audio(Audio {
            volume_percent: state.volume_percent,
            muted: state.muted,
        });
        HttpResponse::json(200, &state.to_json_value())
    }

    /// `POST /v1/audio` (act tier)
    pub fn handle_audio_post(&self, sampler: &Sampler, req: &HttpRequest) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let Some(obj) = val.as_object() else {
            return HttpResponse::json_error(400, "JSON object is required");
        };
        let volume_percent = obj.get("volume_percent").and_then(|x| x.as_i32());
        let muted = obj.get_opt_bool("muted");
        if volume_percent.is_none() && muted.is_none() {
            return HttpResponse::json_error(400, "volume_percent or muted is required");
        }
        log_act(
            "audio",
            &format!("volume={volume_percent:?} muted={muted:?}"),
        );
        match self
            .audio_ops
            .apply_audio(volume_percent, muted, sampler.audio())
        {
            Ok(state) => {
                sampler.set_audio(Audio {
                    volume_percent: state.volume_percent,
                    muted: state.muted,
                });
                HttpResponse::json(200, &state.to_json_value())
            }
            Err(e) => HttpResponse::json_error(500, &format!("set audio: {e}")),
        }
    }

    /// `POST /v1/audio/device` (act tier)
    pub fn handle_audio_device_post(&self, sampler: &Sampler, req: &HttpRequest) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let id = val.get_str("id").trim().to_string();
        if id.is_empty() {
            return HttpResponse::json_error(400, "id is required");
        }
        log_act("audio-device", &id);
        match self.audio_ops.set_default_device(&id, sampler.audio()) {
            Ok(state) => {
                sampler.set_audio(Audio {
                    volume_percent: state.volume_percent,
                    muted: state.muted,
                });
                HttpResponse::json(200, &state.to_json_value())
            }
            Err(e) if e.contains("not found") => HttpResponse::json_error(404, &e),
            Err(e) => HttpResponse::json_error(500, &e),
        }
    }

    /// `GET /v1/phone/media` (act tier)
    pub fn handle_phone_media_get(&self, phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
        let dev = req.query_param("device_id");
        let dev_ref = dev.as_deref().map(str::trim).filter(|s| !s.is_empty());
        log_act("phone-media", "state");
        dispatch_phone_json(
            phone,
            dev_ref,
            "phone.media.state",
            JsonValue::empty_object(),
            "could not read phone media state",
        )
    }

    /// `POST /v1/phone/media` (act tier)
    pub fn handle_phone_media_post(&self, phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let Some(obj) = val.as_object() else {
            return HttpResponse::json_error(400, "JSON object is required");
        };
        let action = obj.get_str("action").trim().to_ascii_lowercase();
        if !VALID_MEDIA_ACTIONS.contains(&action.as_str()) {
            return HttpResponse::json_error(
                400,
                "action must be play, pause, play_pause, next, prev, stop, or seek",
            );
        }
        let pos_ms = obj.get("position_ms").and_then(|v| v.as_i64());
        if action == "seek" && !pos_ms.is_some_and(|p| p >= 0) {
            return HttpResponse::json_error(400, "non-negative position_ms is required for seek");
        }
        let dev = obj.get_str("device_id").trim().to_string();
        let dev_ref = (!dev.is_empty()).then_some(dev.as_str());
        let mut args = JsonObject::new();
        args.push("action", JsonValue::Str(action.clone()));
        let session_id = obj.get_str("session_id").trim();
        if !session_id.is_empty() {
            args.push("session_id", JsonValue::Str(session_id.to_string()));
        }
        if let Some(pos) = pos_ms {
            args.push("position_ms", JsonValue::Int(pos));
        }
        log_act("phone-media", &action);
        dispatch_phone_json(
            phone,
            dev_ref,
            "phone.media.control",
            args.into_value(),
            "phone media control failed",
        )
    }

    /// `GET /v1/phone/volume` (act tier)
    pub fn handle_phone_volume_get(&self, phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
        let dev = req.query_param("device_id");
        let dev_ref = dev.as_deref().map(str::trim).filter(|s| !s.is_empty());
        log_act("phone-volume", "get");
        dispatch_phone_json(
            phone,
            dev_ref,
            "phone.volume.get",
            JsonValue::empty_object(),
            "could not read phone volume",
        )
    }

    /// `POST /v1/phone/volume` (act tier)
    pub fn handle_phone_volume_post(&self, phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let Some(obj) = val.as_object() else {
            return HttpResponse::json_error(400, "JSON object is required");
        };
        let stream = obj.get_str("stream").trim().to_ascii_lowercase();
        if !VALID_PHONE_VOLUME_STREAMS.contains(&stream.as_str()) {
            return HttpResponse::json_error(
                400,
                "stream must be music, ring, notification, alarm, or voice_call",
            );
        }
        let percent = obj.get("percent").and_then(|v| v.as_i32());
        let muted = obj.get_opt_bool("muted");
        if percent.is_none() && muted.is_none() {
            return HttpResponse::json_error(400, "percent or muted is required");
        }
        let dev = obj.get_str("device_id").trim().to_string();
        let dev_ref = (!dev.is_empty()).then_some(dev.as_str());
        let mut args = JsonObject::new();
        args.push("stream", JsonValue::Str(stream.clone()));
        if let Some(p) = percent {
            args.push("percent", JsonValue::Int(p.clamp(0, 100) as i64));
        }
        if let Some(m) = muted {
            args.push("muted", JsonValue::Bool(m));
        }
        log_act(
            "phone-volume",
            &format!("{stream} pct={percent:?} muted={muted:?}"),
        );
        dispatch_phone_json(
            phone,
            dev_ref,
            "phone.volume.set",
            args.into_value(),
            "phone volume change failed",
        )
    }
}

pub(crate) fn dispatch_phone_json(
    phone: &PhoneBridge,
    device_id: Option<&str>,
    tool: &str,
    args: JsonValue,
    fallback_err: &str,
) -> HttpResponse {
    match phone.call_target(device_id, tool, args, PHONE_TOOL_TIMEOUT) {
        Ok(res) => {
            let text = first_text_content(&res);
            if res.is_error {
                let msg = if text.is_empty() { fallback_err } else { &text };
                return HttpResponse::json_error(502, msg);
            }
            let parsed = JsonValue::parse(&text).unwrap_or_else(|_| JsonValue::Str(text));
            HttpResponse::json(200, &parsed)
        }
        Err(e) if e == "phone not connected" => HttpResponse::json_error(404, &e),
        Err(e) => HttpResponse::json_error(502, &e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pair::Store;
    use crate::server::Server;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    struct MockMediaOps {
        players: Mutex<Vec<MediaPlayerInfo>>,
        controls: Mutex<Vec<(String, String, Option<i64>)>>,
    }

    impl MockMediaOps {
        fn new(players: Vec<MediaPlayerInfo>) -> Self {
            Self {
                players: Mutex::new(players),
                controls: Mutex::new(Vec::new()),
            }
        }
    }

    impl MediaOps for MockMediaOps {
        fn list_players(&self) -> Result<Vec<MediaPlayerInfo>, String> {
            Ok(self.players.lock().unwrap().clone())
        }

        fn control(
            &self,
            player_id: &str,
            action: &str,
            position_ms: Option<i64>,
        ) -> Result<(), String> {
            self.controls.lock().unwrap().push((
                player_id.to_string(),
                action.to_string(),
                position_ms,
            ));
            let mut players = self.players.lock().unwrap();
            if let Some(p) = players.iter_mut().find(|p| p.id == player_id) {
                match action {
                    "play" => p.playing = true,
                    "pause" | "stop" => p.playing = false,
                    "play_pause" => p.playing = !p.playing,
                    "seek" => {
                        if let Some(pos) = position_ms {
                            p.position_ms = pos.min(p.duration_ms);
                        }
                    }
                    _ => {}
                }
            }
            Ok(())
        }
    }

    struct MockAudioOps {
        state: Mutex<AudioState>,
    }

    impl MockAudioOps {
        fn new(state: AudioState) -> Self {
            Self {
                state: Mutex::new(state),
            }
        }
    }

    impl SystemAudioOps for MockAudioOps {
        fn read_audio(&self, _fallback: Audio) -> AudioState {
            self.state.lock().unwrap().clone()
        }

        fn apply_audio(
            &self,
            volume_percent: Option<i32>,
            muted: Option<bool>,
            _fallback: Audio,
        ) -> Result<AudioState, String> {
            let mut g = self.state.lock().unwrap();
            if let Some(v) = volume_percent {
                g.volume_percent = v.clamp(0, 100);
            }
            if let Some(m) = muted {
                g.muted = m;
            }
            let vol = g.volume_percent;
            let is_muted = g.muted;
            for d in &mut g.devices {
                if d.is_default {
                    d.volume_percent = Some(vol);
                    d.muted = Some(is_muted);
                }
            }
            Ok(g.clone())
        }

        fn set_default_device(&self, id: &str, _fallback: Audio) -> Result<AudioState, String> {
            let mut g = self.state.lock().unwrap();
            if !g.devices.iter().any(|d| d.id == id || d.uid == id) {
                return Err(format!("audio device {id:?} not found"));
            }
            for d in &mut g.devices {
                d.is_default = d.id == id || d.uid == id;
            }
            if let Some(def) = g.devices.iter().find(|d| d.is_default).cloned() {
                if let Some(v) = def.volume_percent {
                    g.volume_percent = v;
                }
                if let Some(m) = def.muted {
                    g.muted = m;
                }
            }
            Ok(g.clone())
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let d = std::env::temp_dir().join(format!(
            "macagent-media-{}-{}-{}",
            name,
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn test_parse_applescript_and_nowplaying_outputs() {
        let sp = parse_applescript_player_line(
            "spotify",
            "Spotify",
            "playing\x1fTime (Live)\x1fPink Floyd\x1fPulse\x1f410000\x1f123.4",
            true,
        )
        .unwrap();
        assert!(sp.playing);
        assert_eq!(sp.title, "Time (Live)");
        assert_eq!(sp.artist, "Pink Floyd");
        assert_eq!(sp.duration_ms, 410_000);
        assert_eq!(sp.position_ms, 123_400);

        let mu = parse_applescript_player_line(
            "music",
            "Music",
            "paused\x1fBlue in Green\x1fMiles Davis\x1fKind of Blue\x1f327.5\x1f500.0",
            false,
        )
        .unwrap();
        assert!(!mu.playing);
        assert_eq!(mu.duration_ms, 327_500);
        // Position clamped to duration.
        assert_eq!(mu.position_ms, 327_500);

        let np = parse_nowplaying_cli_output(
            "1\nMidnight City\nM83\nHurry Up, We're Dreaming\n243.5\n12.0\ncom.google.Chrome\n",
        )
        .unwrap();
        assert!(np.playing);
        assert_eq!(np.name, "Chrome");
        assert_eq!(np.duration_ms, 243_500);
        assert_eq!(np.position_ms, 12_000);
    }

    #[test]
    fn test_parse_system_profiler_audio_json() {
        let raw = r#"{
            "SPAudioDataType": [{
                "_items": [
                    {
                        "_name": "MacBook Pro Speakers",
                        "coreaudio_output_source": "Internal Speakers",
                        "coreaudio_default_audio_output_device": "spaudio_yes",
                        "coreaudio_device_uid": "BuiltInSpeakerDevice"
                    },
                    {
                        "_name": "Studio Display",
                        "coreaudio_output_source": "DisplayPort",
                        "coreaudio_device_uid": "StudioDisplayUID"
                    },
                    {
                        "_name": "MacBook Pro Microphone",
                        "coreaudio_input_source": "Internal Mic"
                    }
                ]
            }]
        }"#;
        let devices = parse_system_profiler_audio_json(
            raw,
            &Audio {
                volume_percent: 45,
                muted: false,
            },
        );
        assert_eq!(devices.len(), 2);
        assert!(devices[0].is_default);
        assert_eq!(devices[0].volume_percent, Some(45));
        assert!(!devices[1].is_default);
        assert_eq!(devices[1].uid, "StudioDisplayUID");
    }

    #[test]
    fn test_media_and_audio_http_routes() {
        let dir = temp_dir("routes");
        let store = Arc::new(Store::new(dir.clone()));
        let tok = store.ensure_token().unwrap();
        let sampler = Sampler::new(Duration::from_secs(60), "", "", Vec::new(), None);
        let media_ops = Arc::new(MockMediaOps::new(vec![MediaPlayerInfo {
            id: "spotify".to_string(),
            name: "Spotify".to_string(),
            playing: true,
            title: "Track One".to_string(),
            artist: "Artist".to_string(),
            album: "Album".to_string(),
            duration_ms: 180_000,
            position_ms: 10_000,
            can_seek: true,
        }]));
        let audio_ops = Arc::new(MockAudioOps::new(AudioState {
            volume_percent: 50,
            muted: false,
            devices: vec![
                AudioDeviceInfo {
                    id: "1".to_string(),
                    name: "Speakers".to_string(),
                    uid: "BuiltIn".to_string(),
                    is_default: true,
                    volume_percent: Some(50),
                    muted: Some(false),
                    supports_volume: true,
                },
                AudioDeviceInfo {
                    id: "2".to_string(),
                    name: "Headphones".to_string(),
                    uid: "USB-DAC".to_string(),
                    is_default: false,
                    volume_percent: Some(80),
                    muted: Some(false),
                    supports_volume: true,
                },
            ],
        }));

        let srv = Server::new(sampler, store, "", "").with_media_and_audio(Arc::new(
            MediaAndAudioState::with_ops(media_ops.clone(), audio_ops),
        ));

        // GET /v1/media works unauthenticated on loopback/Tailscale.
        let r_get = srv.handle(&HttpRequest::new_test("GET", "/v1/media", ""));
        assert_eq!(r_get.status, 200);
        let g = JsonValue::parse(&r_get.body_string()).unwrap();
        assert_eq!(g.get_bool("available"), true);
        assert_eq!(g.get_str("active_player"), "spotify");

        // POST /v1/media/control requires auth, rejects bad action, executes seek/pause.
        assert_eq!(
            srv.handle(&HttpRequest::new_test("POST", "/v1/media/control", "{}"))
                .status,
            401
        );
        let bad = HttpRequest::new_test("POST", "/v1/media/control", r#"{"action":"explode"}"#)
            .with_header("Authorization", &format!("Bearer {tok}"));
        assert_eq!(srv.handle(&bad).status, 400);

        let seek = HttpRequest::new_test(
            "POST",
            "/v1/media/control",
            r#"{"action":"seek","position_ms":42000}"#,
        )
        .with_header("Authorization", &format!("Bearer {tok}"));
        let r_seek = srv.handle(&seek);
        assert_eq!(r_seek.status, 200);
        let s_json = JsonValue::parse(&r_seek.body_string()).unwrap();
        assert_eq!(
            s_json.get_array("players").unwrap()[0].get_i64("position_ms"),
            42_000
        );

        // GET /v1/audio returns devices[], POST /v1/audio accepts muted only, POST /v1/audio/device switches default.
        let a_get = srv.handle(&HttpRequest::new_test("GET", "/v1/audio", ""));
        assert_eq!(a_get.status, 200);
        let a_json = JsonValue::parse(&a_get.body_string()).unwrap();
        assert_eq!(a_json.get_array("devices").unwrap().len(), 2);

        let a_mute = HttpRequest::new_test("POST", "/v1/audio", r#"{"muted":true}"#)
            .with_header("Authorization", &format!("Bearer {tok}"));
        let r_mute = srv.handle(&a_mute);
        assert_eq!(r_mute.status, 200);
        assert_eq!(
            JsonValue::parse(&r_mute.body_string())
                .unwrap()
                .get_bool("muted"),
            true
        );

        let dev_sw = HttpRequest::new_test("POST", "/v1/audio/device", r#"{"id":"2"}"#)
            .with_header("Authorization", &format!("Bearer {tok}"));
        let r_sw = srv.handle(&dev_sw);
        assert_eq!(r_sw.status, 200);
        let sw_json = JsonValue::parse(&r_sw.body_string()).unwrap();
        assert_eq!(sw_json.get_i32("volume_percent"), 80);
        assert_eq!(
            sw_json.get_array("devices").unwrap()[1].get_bool("is_default"),
            true
        );

        let dev_missing = HttpRequest::new_test("POST", "/v1/audio/device", r#"{"id":"999"}"#)
            .with_header("Authorization", &format!("Bearer {tok}"));
        assert_eq!(srv.handle(&dev_missing).status, 404);

        let _ = fs::remove_dir_all(&dir);
    }
}
