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

//! `NetworkPacket` JSON-line codec and typed builders/parsers for KDE Connect v7/v8.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::ProtocolError;
use crate::identity::{validate_device_id, DeviceType, PROTOCOL_VERSION_7};

/// Maximum allowed length of a single JSON-line `NetworkPacket` (including trailing `\n`).
pub const MAX_PACKET_LINE_BYTES: usize = 1024 * 1024;

/// Maximum length of a `packet.type` string.
pub const MAX_PACKET_TYPE_LEN: usize = 128;

pub const TYPE_IDENTITY: &str = "kdeconnect.identity";
pub const TYPE_PAIR: &str = "kdeconnect.pair";
pub const TYPE_PING: &str = "kdeconnect.ping";
pub const TYPE_BATTERY: &str = "kdeconnect.battery";
pub const TYPE_CONNECTIVITY_REPORT: &str = "kdeconnect.connectivity_report";
pub const TYPE_CLIPBOARD: &str = "kdeconnect.clipboard";
pub const TYPE_CLIPBOARD_CONNECT: &str = "kdeconnect.clipboard.connect";
pub const TYPE_SHARE_REQUEST: &str = "kdeconnect.share.request";
pub const TYPE_NOTIFICATION: &str = "kdeconnect.notification";
pub const TYPE_NOTIFICATION_REQUEST: &str = "kdeconnect.notification.request";
pub const TYPE_NOTIFICATION_ACTION: &str = "kdeconnect.notification.action";
pub const TYPE_NOTIFICATION_REPLY: &str = "kdeconnect.notification.reply";
pub const TYPE_FINDMYPHONE_REQUEST: &str = "kdeconnect.findmyphone.request";
pub const TYPE_TELEPHONY: &str = "kdeconnect.telephony";
pub const TYPE_SMS_MESSAGES: &str = "kdeconnect.sms.messages";
pub const TYPE_SMS_REQUEST: &str = "kdeconnect.sms.request";
pub const TYPE_SMS_REQUEST_CONVERSATIONS: &str = "kdeconnect.sms.request_conversations";
pub const TYPE_SMS_REQUEST_CONVERSATION: &str = "kdeconnect.sms.request_conversation";
pub const TYPE_SMS_REQUEST_ATTACHMENT: &str = "kdeconnect.sms.request_attachment";
pub const TYPE_SMS_ATTACHMENT_FILE: &str = "kdeconnect.sms.attachment_file";
pub const TYPE_CONTACTS_REQUEST_ALL_UIDS_TIMESTAMPS: &str =
    "kdeconnect.contacts.request_all_uids_timestamps";
pub const TYPE_CONTACTS_REQUEST_VCARDS_BY_UID: &str = "kdeconnect.contacts.request_vcards_by_uid";
pub const TYPE_CONTACTS_RESPONSE_UIDS_TIMESTAMPS: &str =
    "kdeconnect.contacts.response_uids_timestamps";
pub const TYPE_CONTACTS_RESPONSE_VCARDS: &str = "kdeconnect.contacts.response_vcards";
pub const TYPE_MPRIS: &str = "kdeconnect.mpris";
pub const TYPE_MPRIS_REQUEST: &str = "kdeconnect.mpris.request";
pub const TYPE_SYSTEMVOLUME: &str = "kdeconnect.systemvolume";
pub const TYPE_SYSTEMVOLUME_REQUEST: &str = "kdeconnect.systemvolume.request";
pub const TYPE_MOUSEPAD_REQUEST: &str = "kdeconnect.mousepad.request";
pub const TYPE_MOUSEPAD_KEYBOARDSTATE: &str = "kdeconnect.mousepad.keyboardstate";
pub const TYPE_PRESENTER: &str = "kdeconnect.presenter";
pub const TYPE_RUNCOMMAND: &str = "kdeconnect.runcommand";
pub const TYPE_RUNCOMMAND_REQUEST: &str = "kdeconnect.runcommand.request";
pub const TYPE_LOCK: &str = "kdeconnect.lock";
pub const TYPE_LOCK_REQUEST: &str = "kdeconnect.lock.request";
pub const TYPE_SFTP: &str = "kdeconnect.sftp";
pub const TYPE_SFTP_REQUEST: &str = "kdeconnect.sftp.request";

/// Transfer metadata attached to a `NetworkPacket` when a side-channel TCP/TLS
/// payload stream is present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PayloadTransferInfo {
    pub port: u16,
}

/// Wire-level KDE Connect `NetworkPacket`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkPacket {
    pub id: i64,
    #[serde(rename = "type")]
    pub packet_type: String,
    pub body: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_size: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_transfer_info: Option<PayloadTransferInfo>,
}

impl NetworkPacket {
    /// Constructs a validated `NetworkPacket` with an empty or given body map.
    pub fn new(
        id: i64,
        packet_type: impl Into<String>,
        body: Map<String, Value>,
    ) -> Result<Self, ProtocolError> {
        let packet = Self {
            id,
            packet_type: packet_type.into(),
            body,
            payload_size: None,
            payload_transfer_info: None,
        };
        packet.validate()?;
        Ok(packet)
    }

    /// Attaches payload metadata (`payloadSize` and `payloadTransferInfo.port`).
    pub fn with_payload(mut self, payload_size: i64, port: u16) -> Result<Self, ProtocolError> {
        self.payload_size = Some(payload_size);
        self.payload_transfer_info = Some(PayloadTransferInfo { port });
        self.validate()?;
        Ok(self)
    }

    /// Validates structural bounds and wire invariants on the packet.
    pub fn validate(&self) -> Result<(), ProtocolError> {
        validate_packet_type(&self.packet_type)?;
        if let Some(size) = self.payload_size {
            if size < -1 {
                return Err(ProtocolError::InvalidField {
                    field: "payloadSize",
                    detail: format!("must be >= -1, got {size}"),
                });
            }
        }
        if let Some(info) = &self.payload_transfer_info {
            if info.port == 0 {
                return Err(ProtocolError::InvalidField {
                    field: "payloadTransferInfo.port",
                    detail: "port must be non-zero".to_string(),
                });
            }
        }
        Ok(())
    }

    /// Serializes this packet as a single `\n`-terminated JSON line within [`MAX_PACKET_LINE_BYTES`].
    pub fn to_json_line(&self) -> Result<String, ProtocolError> {
        self.validate()?;
        let mut line = serde_json::to_string(self)?;
        if line.contains('\n') || line.contains('\r') {
            return Err(ProtocolError::InvalidLine(
                "serialized packet contained raw newline".to_string(),
            ));
        }
        line.push('\n');
        if line.len() > MAX_PACKET_LINE_BYTES {
            return Err(ProtocolError::PacketTooLarge {
                size: line.len(),
                max: MAX_PACKET_LINE_BYTES,
            });
        }
        Ok(line)
    }

    /// Parses and validates a single JSON-line packet (trailing `\n` or `\r\n` allowed).
    pub fn from_json_line(raw: &str) -> Result<Self, ProtocolError> {
        if raw.len() > MAX_PACKET_LINE_BYTES {
            return Err(ProtocolError::PacketTooLarge {
                size: raw.len(),
                max: MAX_PACKET_LINE_BYTES,
            });
        }
        let trimmed = raw
            .strip_suffix('\n')
            .unwrap_or(raw)
            .strip_suffix('\r')
            .unwrap_or_else(|| raw.strip_suffix('\n').unwrap_or(raw));
        if trimmed.is_empty() {
            return Err(ProtocolError::InvalidLine("empty packet line".to_string()));
        }
        if trimmed.contains('\n') || trimmed.contains('\r') {
            return Err(ProtocolError::InvalidLine(
                "embedded newline in packet line".to_string(),
            ));
        }
        let packet: Self = serde_json::from_str(trimmed)?;
        packet.validate()?;
        Ok(packet)
    }
}

/// Validates a KDE Connect packet type identifier.
pub fn validate_packet_type(packet_type: &str) -> Result<(), ProtocolError> {
    if packet_type.is_empty() || packet_type.len() > MAX_PACKET_TYPE_LEN {
        return Err(ProtocolError::InvalidField {
            field: "type",
            detail: format!(
                "length {} out of bounds (1..={MAX_PACKET_TYPE_LEN})",
                packet_type.len()
            ),
        });
    }
    if !packet_type
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(ProtocolError::InvalidField {
            field: "type",
            detail: "contains disallowed characters".to_string(),
        });
    }
    if !packet_type.starts_with("kdeconnect.") {
        return Err(ProtocolError::InvalidField {
            field: "type",
            detail: "must start with 'kdeconnect.'".to_string(),
        });
    }
    Ok(())
}

/// Reads a single bounded JSON-line packet from `reader`. Returns `Ok(None)` on clean EOF.
pub fn read_packet_line<R: BufRead>(
    reader: &mut R,
) -> Result<Option<NetworkPacket>, ProtocolError> {
    let mut buf = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            break;
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            let needed = pos + 1;
            if buf.len() + needed > MAX_PACKET_LINE_BYTES {
                return Err(ProtocolError::PacketTooLarge {
                    size: buf.len() + needed,
                    max: MAX_PACKET_LINE_BYTES,
                });
            }
            buf.extend_from_slice(&available[..needed]);
            reader.consume(needed);
            break;
        } else {
            if buf.len() + available.len() > MAX_PACKET_LINE_BYTES {
                return Err(ProtocolError::PacketTooLarge {
                    size: buf.len() + available.len(),
                    max: MAX_PACKET_LINE_BYTES,
                });
            }
            let len = available.len();
            buf.extend_from_slice(available);
            reader.consume(len);
        }
    }
    let line = std::str::from_utf8(&buf)
        .map_err(|_| ProtocolError::InvalidLine("packet line is not valid UTF-8".to_string()))?;
    NetworkPacket::from_json_line(line).map(Some)
}

/// Writes a single JSON-line packet to `writer` and flushes.
pub fn write_packet_line<W: Write>(
    writer: &mut W,
    packet: &NetworkPacket,
) -> Result<(), ProtocolError> {
    let line = packet.to_json_line()?;
    writer.write_all(line.as_bytes())?;
    writer.flush()?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityBody {
    pub device_id: String,
    pub device_name: String,
    pub device_type: DeviceType,
    pub protocol_version: u32,
    pub tcp_port: u16,
    #[serde(default)]
    pub incoming_capabilities: Vec<String>,
    #[serde(default)]
    pub outgoing_capabilities: Vec<String>,
}

impl IdentityBody {
    pub fn validate(&self) -> Result<(), ProtocolError> {
        validate_device_id(&self.device_id)?;
        if self.device_name.trim().is_empty() || self.device_name.len() > 256 {
            return Err(ProtocolError::InvalidField {
                field: "deviceName",
                detail: "must be 1..=256 non-whitespace characters".to_string(),
            });
        }
        if self.protocol_version < PROTOCOL_VERSION_7 {
            return Err(ProtocolError::UnsupportedVersion(self.protocol_version));
        }
        if self.tcp_port == 0 {
            return Err(ProtocolError::InvalidField {
                field: "tcpPort",
                detail: "must be non-zero".to_string(),
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairBody {
    pub pair: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PingBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatteryBody {
    pub current_charge: i32,
    pub is_charging: bool,
    #[serde(default)]
    pub threshold_event: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectivityEntry {
    pub network_type: String,
    pub signal_strength: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectivityReportBody {
    #[serde(default)]
    pub signal_strengths: BTreeMap<String, ConnectivityEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardBody {
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardConnectBody {
    pub content: String,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareRequestBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_of_files: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_payload_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creation_time: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationBody {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_clearable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_cancel: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silent: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_reply_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_hash: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationRequestBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationActionBody {
    pub key: String,
    pub action: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationReplyBody {
    pub request_reply_id: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindMyPhoneRequestBody {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelephonyBody {
    pub event: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_cancel: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone_thumbnail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmsAddress {
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmsAttachmentMeta {
    #[serde(rename = "part_id")]
    pub part_id: i64,
    #[serde(rename = "mime_type")]
    pub mime_type: String,
    #[serde(rename = "unique_identifier")]
    pub unique_identifier: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoded_thumbnail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmsMessage {
    #[serde(rename = "_id")]
    pub id: i64,
    #[serde(rename = "thread_id")]
    pub thread_id: i64,
    pub addresses: Vec<SmsAddress>,
    pub body: String,
    pub date: i64,
    pub read: i32,
    #[serde(rename = "type")]
    pub message_type: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<i32>,
    #[serde(default, rename = "sub_id", skip_serializing_if = "Option::is_none")]
    pub sub_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<SmsAttachmentMeta>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmsMessagesBody {
    #[serde(default)]
    pub messages: Vec<SmsMessage>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmsRequestBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send_sms: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_body: Option<String>,
    #[serde(default, rename = "subID", skip_serializing_if = "Option::is_none")]
    pub sub_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addresses: Option<Vec<SmsAddress>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmsRequestConversationsBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_start_timestamp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_to_request: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmsRequestConversationBody {
    #[serde(rename = "threadID")]
    pub thread_id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_start_timestamp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_to_request: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmsRequestAttachmentBody {
    #[serde(rename = "part_id")]
    pub part_id: i64,
    #[serde(rename = "unique_identifier")]
    pub unique_identifier: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmsAttachmentFileBody {
    pub filename: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_encoded_thumbnail: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactsRequestAllUidsTimestampsBody {}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactsRequestVcardsByUidBody {
    pub uids: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactsResponseUidsTimestampsBody {
    #[serde(default)]
    pub uids: Vec<String>,
    #[serde(flatten)]
    pub timestamps: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactsResponseVcardsBody {
    #[serde(default)]
    pub uids: Vec<String>,
    #[serde(flatten)]
    pub vcards: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MprisBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_list: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_playing: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_pause: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_play: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_go_next: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_go_previous: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_seek: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shuffle: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_player_list: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support_album_art_payload: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transferring_album_art: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album_art_url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MprisRequestBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_player_list: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_now_playing: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_volume: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(default, rename = "Seek", skip_serializing_if = "Option::is_none")]
    pub seek: Option<i64>,
    #[serde(
        default,
        rename = "SetPosition",
        skip_serializing_if = "Option::is_none"
    )]
    pub set_position: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_volume: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_loop_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_shuffle: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album_art_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemVolumeSink {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_volume: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemVolumeBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sink_list: Option<Vec<SystemVolumeSink>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemVolumeRequestBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_sinks: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MousepadRequestBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dx: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dy: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub singleclick: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doubleclick: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub middleclick: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rightclick: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub singlehold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub singlerelease: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub special_key: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shift: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ctrl: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub super_key: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send_ack: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MousepadKeyboardStateBody {
    pub state: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenterBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dx: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dy: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunCommandEntry {
    pub name: String,
    pub command: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunCommandBody {
    /// JSON-encoded map of `command_key -> { name, command }` per KDE Connect wire format.
    pub command_list: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_add_command: Option<bool>,
}

impl RunCommandBody {
    pub fn from_commands(
        commands: &BTreeMap<String, RunCommandEntry>,
        can_add_command: Option<bool>,
    ) -> Result<Self, ProtocolError> {
        Ok(Self {
            command_list: serde_json::to_string(commands)?,
            can_add_command,
        })
    }

    pub fn parse_commands(&self) -> Result<BTreeMap<String, RunCommandEntry>, ProtocolError> {
        Ok(serde_json::from_str(&self.command_list)?)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunCommandRequestBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_command_list: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockBody {
    pub is_locked: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockRequestBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_locked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_locked: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SftpBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multi_paths: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_names: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SftpRequestBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_browsing: Option<bool>,
}

/// Typed representation of all supported KDE Connect v7/v8 packet types.
#[derive(Debug, Clone, PartialEq)]
pub enum TypedPacket {
    Identity(IdentityBody),
    Pair(PairBody),
    Ping(PingBody),
    Battery(BatteryBody),
    ConnectivityReport(ConnectivityReportBody),
    Clipboard(ClipboardBody),
    ClipboardConnect(ClipboardConnectBody),
    ShareRequest(ShareRequestBody),
    Notification(NotificationBody),
    NotificationRequest(NotificationRequestBody),
    NotificationAction(NotificationActionBody),
    NotificationReply(NotificationReplyBody),
    FindMyPhoneRequest(FindMyPhoneRequestBody),
    Telephony(TelephonyBody),
    SmsMessages(SmsMessagesBody),
    SmsRequest(SmsRequestBody),
    SmsRequestConversations(SmsRequestConversationsBody),
    SmsRequestConversation(SmsRequestConversationBody),
    SmsRequestAttachment(SmsRequestAttachmentBody),
    SmsAttachmentFile(SmsAttachmentFileBody),
    ContactsRequestAllUidsTimestamps(ContactsRequestAllUidsTimestampsBody),
    ContactsRequestVcardsByUid(ContactsRequestVcardsByUidBody),
    ContactsResponseUidsTimestamps(ContactsResponseUidsTimestampsBody),
    ContactsResponseVcards(ContactsResponseVcardsBody),
    Mpris(MprisBody),
    MprisRequest(MprisRequestBody),
    SystemVolume(SystemVolumeBody),
    SystemVolumeRequest(SystemVolumeRequestBody),
    MousepadRequest(MousepadRequestBody),
    MousepadKeyboardState(MousepadKeyboardStateBody),
    Presenter(PresenterBody),
    RunCommand(RunCommandBody),
    RunCommandRequest(RunCommandRequestBody),
    Lock(LockBody),
    LockRequest(LockRequestBody),
    Sftp(SftpBody),
    SftpRequest(SftpRequestBody),
    Unknown {
        packet_type: String,
        body: Map<String, Value>,
    },
}

fn serialize_body<T: Serialize>(body: &T) -> Result<Map<String, Value>, ProtocolError> {
    match serde_json::to_value(body)? {
        Value::Object(map) => Ok(map),
        _ => Err(ProtocolError::InvalidJson(
            "typed packet body must serialize to a JSON object".to_string(),
        )),
    }
}

fn deserialize_body<T: for<'de> Deserialize<'de>>(
    body: &Map<String, Value>,
) -> Result<T, ProtocolError> {
    Ok(serde_json::from_value(Value::Object(body.clone()))?)
}

impl TypedPacket {
    /// Returns the wire `type` string for this packet variant.
    pub fn packet_type(&self) -> &str {
        match self {
            Self::Identity(_) => TYPE_IDENTITY,
            Self::Pair(_) => TYPE_PAIR,
            Self::Ping(_) => TYPE_PING,
            Self::Battery(_) => TYPE_BATTERY,
            Self::ConnectivityReport(_) => TYPE_CONNECTIVITY_REPORT,
            Self::Clipboard(_) => TYPE_CLIPBOARD,
            Self::ClipboardConnect(_) => TYPE_CLIPBOARD_CONNECT,
            Self::ShareRequest(_) => TYPE_SHARE_REQUEST,
            Self::Notification(_) => TYPE_NOTIFICATION,
            Self::NotificationRequest(_) => TYPE_NOTIFICATION_REQUEST,
            Self::NotificationAction(_) => TYPE_NOTIFICATION_ACTION,
            Self::NotificationReply(_) => TYPE_NOTIFICATION_REPLY,
            Self::FindMyPhoneRequest(_) => TYPE_FINDMYPHONE_REQUEST,
            Self::Telephony(_) => TYPE_TELEPHONY,
            Self::SmsMessages(_) => TYPE_SMS_MESSAGES,
            Self::SmsRequest(_) => TYPE_SMS_REQUEST,
            Self::SmsRequestConversations(_) => TYPE_SMS_REQUEST_CONVERSATIONS,
            Self::SmsRequestConversation(_) => TYPE_SMS_REQUEST_CONVERSATION,
            Self::SmsRequestAttachment(_) => TYPE_SMS_REQUEST_ATTACHMENT,
            Self::SmsAttachmentFile(_) => TYPE_SMS_ATTACHMENT_FILE,
            Self::ContactsRequestAllUidsTimestamps(_) => TYPE_CONTACTS_REQUEST_ALL_UIDS_TIMESTAMPS,
            Self::ContactsRequestVcardsByUid(_) => TYPE_CONTACTS_REQUEST_VCARDS_BY_UID,
            Self::ContactsResponseUidsTimestamps(_) => TYPE_CONTACTS_RESPONSE_UIDS_TIMESTAMPS,
            Self::ContactsResponseVcards(_) => TYPE_CONTACTS_RESPONSE_VCARDS,
            Self::Mpris(_) => TYPE_MPRIS,
            Self::MprisRequest(_) => TYPE_MPRIS_REQUEST,
            Self::SystemVolume(_) => TYPE_SYSTEMVOLUME,
            Self::SystemVolumeRequest(_) => TYPE_SYSTEMVOLUME_REQUEST,
            Self::MousepadRequest(_) => TYPE_MOUSEPAD_REQUEST,
            Self::MousepadKeyboardState(_) => TYPE_MOUSEPAD_KEYBOARDSTATE,
            Self::Presenter(_) => TYPE_PRESENTER,
            Self::RunCommand(_) => TYPE_RUNCOMMAND,
            Self::RunCommandRequest(_) => TYPE_RUNCOMMAND_REQUEST,
            Self::Lock(_) => TYPE_LOCK,
            Self::LockRequest(_) => TYPE_LOCK_REQUEST,
            Self::Sftp(_) => TYPE_SFTP,
            Self::SftpRequest(_) => TYPE_SFTP_REQUEST,
            Self::Unknown { packet_type, .. } => packet_type,
        }
    }

    /// Converts this typed packet into a wire [`NetworkPacket`].
    pub fn into_packet(&self, id: i64) -> Result<NetworkPacket, ProtocolError> {
        let body = match self {
            Self::Identity(b) => {
                b.validate()?;
                serialize_body(b)?
            }
            Self::Pair(b) => serialize_body(b)?,
            Self::Ping(b) => serialize_body(b)?,
            Self::Battery(b) => serialize_body(b)?,
            Self::ConnectivityReport(b) => serialize_body(b)?,
            Self::Clipboard(b) => serialize_body(b)?,
            Self::ClipboardConnect(b) => serialize_body(b)?,
            Self::ShareRequest(b) => serialize_body(b)?,
            Self::Notification(b) => serialize_body(b)?,
            Self::NotificationRequest(b) => serialize_body(b)?,
            Self::NotificationAction(b) => serialize_body(b)?,
            Self::NotificationReply(b) => serialize_body(b)?,
            Self::FindMyPhoneRequest(b) => serialize_body(b)?,
            Self::Telephony(b) => serialize_body(b)?,
            Self::SmsMessages(b) => serialize_body(b)?,
            Self::SmsRequest(b) => serialize_body(b)?,
            Self::SmsRequestConversations(b) => serialize_body(b)?,
            Self::SmsRequestConversation(b) => serialize_body(b)?,
            Self::SmsRequestAttachment(b) => serialize_body(b)?,
            Self::SmsAttachmentFile(b) => serialize_body(b)?,
            Self::ContactsRequestAllUidsTimestamps(b) => serialize_body(b)?,
            Self::ContactsRequestVcardsByUid(b) => serialize_body(b)?,
            Self::ContactsResponseUidsTimestamps(b) => serialize_body(b)?,
            Self::ContactsResponseVcards(b) => serialize_body(b)?,
            Self::Mpris(b) => serialize_body(b)?,
            Self::MprisRequest(b) => serialize_body(b)?,
            Self::SystemVolume(b) => serialize_body(b)?,
            Self::SystemVolumeRequest(b) => serialize_body(b)?,
            Self::MousepadRequest(b) => {
                let mut map = serialize_body(b)?;
                if let Some(v) = map.remove("superKey") {
                    map.insert("super".to_string(), v);
                }
                map
            }
            Self::MousepadKeyboardState(b) => serialize_body(b)?,
            Self::Presenter(b) => serialize_body(b)?,
            Self::RunCommand(b) => serialize_body(b)?,
            Self::RunCommandRequest(b) => serialize_body(b)?,
            Self::Lock(b) => serialize_body(b)?,
            Self::LockRequest(b) => serialize_body(b)?,
            Self::Sftp(b) => serialize_body(b)?,
            Self::SftpRequest(b) => serialize_body(b)?,
            Self::Unknown { body, .. } => body.clone(),
        };
        NetworkPacket::new(id, self.packet_type(), body)
    }

    /// Parses a wire [`NetworkPacket`] into its typed representation.
    pub fn from_packet(packet: &NetworkPacket) -> Result<Self, ProtocolError> {
        packet.validate()?;
        let body = &packet.body;
        match packet.packet_type.as_str() {
            TYPE_IDENTITY => {
                let parsed: IdentityBody = deserialize_body(body)?;
                parsed.validate()?;
                Ok(Self::Identity(parsed))
            }
            TYPE_PAIR => Ok(Self::Pair(deserialize_body(body)?)),
            TYPE_PING => Ok(Self::Ping(deserialize_body(body)?)),
            TYPE_BATTERY => Ok(Self::Battery(deserialize_body(body)?)),
            TYPE_CONNECTIVITY_REPORT => Ok(Self::ConnectivityReport(deserialize_body(body)?)),
            TYPE_CLIPBOARD => Ok(Self::Clipboard(deserialize_body(body)?)),
            TYPE_CLIPBOARD_CONNECT => Ok(Self::ClipboardConnect(deserialize_body(body)?)),
            TYPE_SHARE_REQUEST => Ok(Self::ShareRequest(deserialize_body(body)?)),
            TYPE_NOTIFICATION => Ok(Self::Notification(deserialize_body(body)?)),
            TYPE_NOTIFICATION_REQUEST => Ok(Self::NotificationRequest(deserialize_body(body)?)),
            TYPE_NOTIFICATION_ACTION => Ok(Self::NotificationAction(deserialize_body(body)?)),
            TYPE_NOTIFICATION_REPLY => Ok(Self::NotificationReply(deserialize_body(body)?)),
            TYPE_FINDMYPHONE_REQUEST => Ok(Self::FindMyPhoneRequest(deserialize_body(body)?)),
            TYPE_TELEPHONY => Ok(Self::Telephony(deserialize_body(body)?)),
            TYPE_SMS_MESSAGES => Ok(Self::SmsMessages(deserialize_body(body)?)),
            TYPE_SMS_REQUEST => Ok(Self::SmsRequest(deserialize_body(body)?)),
            TYPE_SMS_REQUEST_CONVERSATIONS => {
                Ok(Self::SmsRequestConversations(deserialize_body(body)?))
            }
            TYPE_SMS_REQUEST_CONVERSATION => {
                Ok(Self::SmsRequestConversation(deserialize_body(body)?))
            }
            TYPE_SMS_REQUEST_ATTACHMENT => Ok(Self::SmsRequestAttachment(deserialize_body(body)?)),
            TYPE_SMS_ATTACHMENT_FILE => Ok(Self::SmsAttachmentFile(deserialize_body(body)?)),
            TYPE_CONTACTS_REQUEST_ALL_UIDS_TIMESTAMPS => Ok(
                Self::ContactsRequestAllUidsTimestamps(deserialize_body(body)?),
            ),
            TYPE_CONTACTS_REQUEST_VCARDS_BY_UID => {
                Ok(Self::ContactsRequestVcardsByUid(deserialize_body(body)?))
            }
            TYPE_CONTACTS_RESPONSE_UIDS_TIMESTAMPS => Ok(Self::ContactsResponseUidsTimestamps(
                deserialize_body(body)?,
            )),
            TYPE_CONTACTS_RESPONSE_VCARDS => {
                Ok(Self::ContactsResponseVcards(deserialize_body(body)?))
            }
            TYPE_MPRIS => Ok(Self::Mpris(deserialize_body(body)?)),
            TYPE_MPRIS_REQUEST => Ok(Self::MprisRequest(deserialize_body(body)?)),
            TYPE_SYSTEMVOLUME => Ok(Self::SystemVolume(deserialize_body(body)?)),
            TYPE_SYSTEMVOLUME_REQUEST => Ok(Self::SystemVolumeRequest(deserialize_body(body)?)),
            TYPE_MOUSEPAD_REQUEST => {
                let mut normalized = body.clone();
                if let Some(v) = normalized.remove("super") {
                    normalized.insert("superKey".to_string(), v);
                }
                Ok(Self::MousepadRequest(deserialize_body(&normalized)?))
            }
            TYPE_MOUSEPAD_KEYBOARDSTATE => Ok(Self::MousepadKeyboardState(deserialize_body(body)?)),
            TYPE_PRESENTER => Ok(Self::Presenter(deserialize_body(body)?)),
            TYPE_RUNCOMMAND => Ok(Self::RunCommand(deserialize_body(body)?)),
            TYPE_RUNCOMMAND_REQUEST => Ok(Self::RunCommandRequest(deserialize_body(body)?)),
            TYPE_LOCK => Ok(Self::Lock(deserialize_body(body)?)),
            TYPE_LOCK_REQUEST => Ok(Self::LockRequest(deserialize_body(body)?)),
            TYPE_SFTP => Ok(Self::Sftp(deserialize_body(body)?)),
            TYPE_SFTP_REQUEST => Ok(Self::SftpRequest(deserialize_body(body)?)),
            other => Ok(Self::Unknown {
                packet_type: other.to_string(),
                body: body.clone(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn roundtrip(typed: TypedPacket) -> TypedPacket {
        let pkt = typed.into_packet(1_700_000_000_001).expect("into_packet");
        let line = pkt.to_json_line().expect("to_json_line");
        assert!(line.ends_with('\n'));
        let decoded = NetworkPacket::from_json_line(&line).expect("from_json_line");
        assert_eq!(decoded, pkt);
        TypedPacket::from_packet(&decoded).expect("from_packet")
    }

    #[test]
    fn roundtrip_all_core_and_plugin_packet_types() {
        let mut sigs = BTreeMap::new();
        sigs.insert(
            "0".to_string(),
            ConnectivityEntry {
                network_type: "5G".to_string(),
                signal_strength: 4,
            },
        );
        let mut ts_map = BTreeMap::new();
        ts_map.insert("uid-1".to_string(), 1700000000);
        let mut vcards = BTreeMap::new();
        vcards.insert(
            "uid-1".to_string(),
            "BEGIN:VCARD\nFN:Alice\nEND:VCARD".to_string(),
        );
        let mut cmds = BTreeMap::new();
        cmds.insert(
            "cmd-lock".to_string(),
            RunCommandEntry {
                name: "Lock".to_string(),
                command: "loginctl lock-session".to_string(),
            },
        );

        let samples = vec![
            TypedPacket::Identity(IdentityBody {
                device_id: "alice_dev_1".to_string(),
                device_name: "Alice Desktop".to_string(),
                device_type: DeviceType::Desktop,
                protocol_version: 8,
                tcp_port: 1716,
                incoming_capabilities: vec![TYPE_PING.to_string()],
                outgoing_capabilities: vec![TYPE_PING.to_string()],
            }),
            TypedPacket::Pair(PairBody {
                pair: true,
                timestamp: Some(1700000000),
            }),
            TypedPacket::Ping(PingBody {
                message: Some("hi".to_string()),
            }),
            TypedPacket::Battery(BatteryBody {
                current_charge: 87,
                is_charging: true,
                threshold_event: 0,
            }),
            TypedPacket::ConnectivityReport(ConnectivityReportBody {
                signal_strengths: sigs,
            }),
            TypedPacket::Clipboard(ClipboardBody {
                content: "copied text".to_string(),
            }),
            TypedPacket::ClipboardConnect(ClipboardConnectBody {
                content: "sync text".to_string(),
                timestamp: 1700000000123,
            }),
            TypedPacket::ShareRequest(ShareRequestBody {
                filename: Some("notes.txt".to_string()),
                number_of_files: Some(1),
                total_payload_size: Some(42),
                ..Default::default()
            }),
            TypedPacket::Notification(NotificationBody {
                id: "n1".to_string(),
                app_name: Some("Signal".to_string()),
                title: Some("Bob".to_string()),
                text: Some("Ping".to_string()),
                is_clearable: Some(true),
                actions: Some(vec!["Reply".to_string()]),
                ..Default::default()
            }),
            TypedPacket::NotificationRequest(NotificationRequestBody {
                request: Some(true),
                cancel: None,
            }),
            TypedPacket::NotificationAction(NotificationActionBody {
                key: "n1".to_string(),
                action: "Archive".to_string(),
            }),
            TypedPacket::NotificationReply(NotificationReplyBody {
                request_reply_id: "reply-1".to_string(),
                message: "On my way".to_string(),
            }),
            TypedPacket::FindMyPhoneRequest(FindMyPhoneRequestBody {}),
            TypedPacket::Telephony(TelephonyBody {
                event: "ringing".to_string(),
                phone_number: Some("+15551234567".to_string()),
                contact_name: Some("Bob".to_string()),
                is_cancel: Some(false),
                phone_thumbnail: None,
            }),
            TypedPacket::SmsMessages(SmsMessagesBody {
                messages: vec![SmsMessage {
                    id: 1,
                    thread_id: 10,
                    addresses: vec![SmsAddress {
                        address: "+15551234567".to_string(),
                    }],
                    body: "hello".to_string(),
                    date: 1700000000000,
                    read: 1,
                    message_type: 1,
                    event: Some(1),
                    sub_id: None,
                    attachments: None,
                }],
            }),
            TypedPacket::SmsRequest(SmsRequestBody {
                send_sms: Some(true),
                phone_number: Some("+15551234567".to_string()),
                message_body: Some("hi".to_string()),
                ..Default::default()
            }),
            TypedPacket::SmsRequestConversations(SmsRequestConversationsBody {
                range_start_timestamp: Some(0),
                number_to_request: Some(25),
            }),
            TypedPacket::SmsRequestConversation(SmsRequestConversationBody {
                thread_id: 10,
                range_start_timestamp: None,
                number_to_request: Some(50),
            }),
            TypedPacket::SmsRequestAttachment(SmsRequestAttachmentBody {
                part_id: 2,
                unique_identifier: "att-1".to_string(),
            }),
            TypedPacket::SmsAttachmentFile(SmsAttachmentFileBody {
                filename: "photo.jpg".to_string(),
                payload_encoded_thumbnail: None,
            }),
            TypedPacket::ContactsRequestAllUidsTimestamps(ContactsRequestAllUidsTimestampsBody {}),
            TypedPacket::ContactsRequestVcardsByUid(ContactsRequestVcardsByUidBody {
                uids: vec!["uid-1".to_string()],
            }),
            TypedPacket::ContactsResponseUidsTimestamps(ContactsResponseUidsTimestampsBody {
                uids: vec!["uid-1".to_string()],
                timestamps: ts_map,
            }),
            TypedPacket::ContactsResponseVcards(ContactsResponseVcardsBody {
                uids: vec!["uid-1".to_string()],
                vcards,
            }),
            TypedPacket::Mpris(MprisBody {
                player: Some("Spotify".to_string()),
                title: Some("Track".to_string()),
                is_playing: Some(true),
                ..Default::default()
            }),
            TypedPacket::MprisRequest(MprisRequestBody {
                player: Some("Spotify".to_string()),
                action: Some("PlayPause".to_string()),
                ..Default::default()
            }),
            TypedPacket::SystemVolume(SystemVolumeBody {
                sink_list: Some(vec![SystemVolumeSink {
                    name: "default".to_string(),
                    description: Some("Speakers".to_string()),
                    muted: Some(false),
                    volume: Some(60),
                    max_volume: Some(100),
                    enabled: Some(true),
                }]),
                ..Default::default()
            }),
            TypedPacket::SystemVolumeRequest(SystemVolumeRequestBody {
                request_sinks: Some(true),
                ..Default::default()
            }),
            TypedPacket::MousepadRequest(MousepadRequestBody {
                dx: Some(12.5),
                dy: Some(-3.0),
                super_key: Some(true),
                ..Default::default()
            }),
            TypedPacket::MousepadKeyboardState(MousepadKeyboardStateBody { state: true }),
            TypedPacket::Presenter(PresenterBody {
                dx: Some(0.25),
                dy: Some(-0.5),
                stop: Some(false),
            }),
            TypedPacket::RunCommand(
                RunCommandBody::from_commands(&cmds, Some(false)).expect("runcommand"),
            ),
            TypedPacket::RunCommandRequest(RunCommandRequestBody {
                key: Some("cmd-lock".to_string()),
                ..Default::default()
            }),
            TypedPacket::Lock(LockBody { is_locked: true }),
            TypedPacket::LockRequest(LockRequestBody {
                set_locked: Some(true),
                ..Default::default()
            }),
            TypedPacket::Sftp(SftpBody {
                ip: Some("192.168.1.50".to_string()),
                port: Some(1739),
                user: Some("kdeconnect".to_string()),
                multi_paths: Some(vec!["/storage/emulated/0".to_string()]),
                ..Default::default()
            }),
            TypedPacket::SftpRequest(SftpRequestBody {
                start_browsing: Some(true),
            }),
        ];

        for sample in samples {
            let back = roundtrip(sample.clone());
            assert_eq!(back, sample);
        }
    }

    #[test]
    fn rejects_oversized_and_malformed_lines() {
        let huge = format!(
            "{{\"id\":1,\"type\":\"kdeconnect.ping\",\"body\":{{\"message\":\"{}\"}}}}\n",
            "a".repeat(MAX_PACKET_LINE_BYTES)
        );
        let err = NetworkPacket::from_json_line(&huge).unwrap_err();
        assert!(matches!(err, ProtocolError::PacketTooLarge { .. }));

        assert!(NetworkPacket::from_json_line("").is_err());
        assert!(
            NetworkPacket::from_json_line("{\"id\":1,\"type\":\"bad\",\"body\":{}}\n").is_err()
        );
        assert!(NetworkPacket::from_json_line(
            "{\"id\":1,\"type\":\"kdeconnect.ping\",\"body\":[]}\n"
        )
        .is_err());

        let mut cursor = Cursor::new(huge.as_bytes());
        let read_err = read_packet_line(&mut cursor).unwrap_err();
        assert!(matches!(read_err, ProtocolError::PacketTooLarge { .. }));
    }

    #[test]
    fn stream_reader_handles_multiple_lines_and_eof() {
        let p1 = TypedPacket::Ping(PingBody {
            message: Some("one".into()),
        })
        .into_packet(1)
        .unwrap();
        let p2 = TypedPacket::Ping(PingBody {
            message: Some("two".into()),
        })
        .into_packet(2)
        .unwrap();

        let mut wire = Vec::new();
        write_packet_line(&mut wire, &p1).unwrap();
        write_packet_line(&mut wire, &p2).unwrap();

        let mut reader = Cursor::new(wire);
        assert_eq!(read_packet_line(&mut reader).unwrap(), Some(p1));
        assert_eq!(read_packet_line(&mut reader).unwrap(), Some(p2));
        assert_eq!(read_packet_line(&mut reader).unwrap(), None);
    }

    #[test]
    fn roundtrip_extended_lan_packets_wire_shapes() {
        // systemvolume sink list + single-sink update + request
        let sv_update = TypedPacket::SystemVolume(SystemVolumeBody {
            name: Some("Built-in Output".into()),
            volume: Some(72),
            muted: Some(false),
            enabled: Some(true),
            sink_list: None,
        });
        assert_eq!(roundtrip(sv_update.clone()), sv_update);

        let sv_req = TypedPacket::SystemVolumeRequest(SystemVolumeRequestBody {
            request_sinks: Some(true),
            name: Some("Built-in Output".into()),
            volume: Some(50),
            muted: Some(true),
            enabled: Some(true),
        });
        assert_eq!(roundtrip(sv_req.clone()), sv_req);

        // connectivity_report empty and multi-SIM
        let empty_conn = TypedPacket::ConnectivityReport(ConnectivityReportBody::default());
        assert_eq!(roundtrip(empty_conn.clone()), empty_conn);

        // telephony missedCall + cancel without optional fields
        let missed = TypedPacket::Telephony(TelephonyBody {
            event: "missedCall".into(),
            phone_number: None,
            contact_name: None,
            is_cancel: Some(true),
            phone_thumbnail: None,
        });
        assert_eq!(roundtrip(missed.clone()), missed);

        // findmyphone.request empty JSON body
        let fmp = TypedPacket::FindMyPhoneRequest(FindMyPhoneRequestBody {});
        let fmp_pkt = fmp.into_packet(42).unwrap();
        assert_eq!(fmp_pkt.packet_type, TYPE_FINDMYPHONE_REQUEST);
        assert!(fmp_pkt.body.is_empty());
        assert_eq!(roundtrip(fmp.clone()), fmp);
    }
}
