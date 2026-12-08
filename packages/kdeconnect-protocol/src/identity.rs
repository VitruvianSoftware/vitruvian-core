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

//! Device identity validation and UDP port 1716 discovery datagram socket.

use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

use crate::error::ProtocolError;
use crate::packet::{IdentityBody, NetworkPacket, TypedPacket, TYPE_IDENTITY};

/// Default UDP discovery and TCP listener port for KDE Connect.
pub const DEFAULT_DISCOVERY_PORT: u16 = 1716;

/// Standard KDE Connect fallback TCP port range.
pub const TCP_PORT_RANGE: std::ops::RangeInclusive<u16> = 1716..=1764;

/// KDE Connect protocol version 7 (TLS over TCP + JSON line packets).
pub const PROTOCOL_VERSION_7: u32 = 7;

/// KDE Connect protocol version 8 (adds sorted SPKI verification key).
pub const PROTOCOL_VERSION_8: u32 = 8;

/// Maximum accepted UDP discovery datagram payload size.
pub const MAX_UDP_DATAGRAM_BYTES: usize = 64 * 1024;

/// Maximum permitted `deviceId` length.
pub const MAX_DEVICE_ID_LEN: usize = 128;

/// KDE Connect `deviceType` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceType {
    Desktop,
    Laptop,
    Phone,
    Tablet,
    Tv,
}

/// Local or remote KDE Connect peer identity announced in `kdeconnect.identity`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceIdentity {
    pub device_id: String,
    pub device_name: String,
    pub device_type: DeviceType,
    pub protocol_version: u32,
    pub tcp_port: u16,
    pub incoming_capabilities: Vec<String>,
    pub outgoing_capabilities: Vec<String>,
}

impl DeviceIdentity {
    /// Creates and validates a [`DeviceIdentity`].
    pub fn new(
        device_id: impl Into<String>,
        device_name: impl Into<String>,
        device_type: DeviceType,
        protocol_version: u32,
        tcp_port: u16,
    ) -> Result<Self, ProtocolError> {
        let identity = Self {
            device_id: device_id.into(),
            device_name: device_name.into(),
            device_type,
            protocol_version,
            tcp_port,
            incoming_capabilities: Vec::new(),
            outgoing_capabilities: Vec::new(),
        };
        identity.validate()?;
        Ok(identity)
    }

    /// Sets supported incoming/outgoing capability packet types.
    pub fn with_capabilities(mut self, incoming: Vec<String>, outgoing: Vec<String>) -> Self {
        self.incoming_capabilities = incoming;
        self.outgoing_capabilities = outgoing;
        self
    }

    /// Validates identity fields (ID charset, non-empty name, version >= 7, non-zero TCP port).
    pub fn validate(&self) -> Result<(), ProtocolError> {
        self.to_body().validate()
    }

    /// Converts to the wire [`IdentityBody`].
    pub fn to_body(&self) -> IdentityBody {
        IdentityBody {
            device_id: self.device_id.clone(),
            device_name: self.device_name.clone(),
            device_type: self.device_type,
            protocol_version: self.protocol_version,
            tcp_port: self.tcp_port,
            incoming_capabilities: self.incoming_capabilities.clone(),
            outgoing_capabilities: self.outgoing_capabilities.clone(),
        }
    }

    /// Constructs a validated [`DeviceIdentity`] from a wire [`IdentityBody`].
    pub fn from_body(body: IdentityBody) -> Result<Self, ProtocolError> {
        body.validate()?;
        Ok(Self {
            device_id: body.device_id,
            device_name: body.device_name,
            device_type: body.device_type,
            protocol_version: body.protocol_version,
            tcp_port: body.tcp_port,
            incoming_capabilities: body.incoming_capabilities,
            outgoing_capabilities: body.outgoing_capabilities,
        })
    }

    /// Serializes this identity as a `\n`-terminated `kdeconnect.identity` UDP datagram.
    pub fn to_datagram_bytes(&self) -> Result<Vec<u8>, ProtocolError> {
        self.validate()?;
        let packet = TypedPacket::Identity(self.to_body()).into_packet(now_epoch_millis())?;
        let line = packet.to_json_line()?;
        if line.len() > MAX_UDP_DATAGRAM_BYTES {
            return Err(ProtocolError::PacketTooLarge {
                size: line.len(),
                max: MAX_UDP_DATAGRAM_BYTES,
            });
        }
        Ok(line.into_bytes())
    }

    /// Parses and validates a received UDP discovery datagram.
    pub fn from_datagram_bytes(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() > MAX_UDP_DATAGRAM_BYTES {
            return Err(ProtocolError::PacketTooLarge {
                size: bytes.len(),
                max: MAX_UDP_DATAGRAM_BYTES,
            });
        }
        let text = std::str::from_utf8(bytes)
            .map_err(|_| ProtocolError::InvalidLine("UDP datagram is not valid UTF-8".into()))?;
        let packet = NetworkPacket::from_json_line(text)?;
        if packet.packet_type != TYPE_IDENTITY {
            return Err(ProtocolError::InvalidField {
                field: "type",
                detail: format!("expected {TYPE_IDENTITY}, got {}", packet.packet_type),
            });
        }
        match TypedPacket::from_packet(&packet)? {
            TypedPacket::Identity(body) => Self::from_body(body),
            _ => Err(ProtocolError::InvalidField {
                field: "type",
                detail: "unexpected packet variant".to_string(),
            }),
        }
    }
}

/// Validates a KDE Connect `deviceId` (1..=128 ASCII `[A-Za-z0-9_-]`, safe for certs and paths).
pub fn validate_device_id(id: &str) -> Result<(), ProtocolError> {
    if id.is_empty() || id.len() > MAX_DEVICE_ID_LEN {
        return Err(ProtocolError::InvalidField {
            field: "deviceId",
            detail: format!(
                "length {} out of bounds (1..={MAX_DEVICE_ID_LEN})",
                id.len()
            ),
        });
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(ProtocolError::InvalidField {
            field: "deviceId",
            detail: "must contain only ASCII alphanumeric, '-' or '_'".to_string(),
        });
    }
    Ok(())
}

/// Generates a random RFC 4122 UUID v4 string suitable for a KDE Connect `deviceId`.
pub fn generate_device_id() -> Result<String, ProtocolError> {
    let rng = SystemRandom::new();
    let mut bytes = [0u8; 16];
    rng.fill(&mut bytes)
        .map_err(|_| ProtocolError::Crypto("failed to generate random UUID bytes".into()))?;
    bytes[6] = (bytes[6] & 0x0F) | 0x40;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;
    let hex_str = hex::encode(bytes);
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex_str[0..8],
        &hex_str[8..12],
        &hex_str[12..16],
        &hex_str[16..20],
        &hex_str[20..32]
    ))
}

/// UDP socket for broadcasting and receiving KDE Connect `kdeconnect.identity` datagrams.
pub struct DiscoverySocket {
    socket: UdpSocket,
}

impl DiscoverySocket {
    /// Binds a UDP discovery socket (typically `0.0.0.0:1716` or `127.0.0.1:0` in tests).
    pub fn bind(addr: SocketAddr) -> Result<Self, ProtocolError> {
        let socket = UdpSocket::bind(addr)?;
        socket.set_broadcast(true)?;
        Ok(Self { socket })
    }

    /// Sets an optional socket read timeout.
    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> Result<(), ProtocolError> {
        self.socket.set_read_timeout(timeout)?;
        Ok(())
    }

    /// Returns the local bound socket address.
    pub fn local_addr(&self) -> Result<SocketAddr, ProtocolError> {
        Ok(self.socket.local_addr()?)
    }

    /// Sends an identity datagram to `target` (e.g. `255.255.255.255:1716` or a unicast peer).
    pub fn send_identity(
        &self,
        identity: &DeviceIdentity,
        target: SocketAddr,
    ) -> Result<usize, ProtocolError> {
        let bytes = identity.to_datagram_bytes()?;
        Ok(self.socket.send_to(&bytes, target)?)
    }

    /// Receives and validates one `kdeconnect.identity` datagram.
    pub fn recv_identity(&self) -> Result<(DeviceIdentity, SocketAddr), ProtocolError> {
        let mut buf = vec![0u8; MAX_UDP_DATAGRAM_BYTES + 1];
        let (len, peer_addr) = self.socket.recv_from(&mut buf)?;
        if len > MAX_UDP_DATAGRAM_BYTES {
            return Err(ProtocolError::PacketTooLarge {
                size: len,
                max: MAX_UDP_DATAGRAM_BYTES,
            });
        }
        let identity = DeviceIdentity::from_datagram_bytes(&buf[..len])?;
        Ok((identity, peer_addr))
    }
}

pub(crate) fn now_epoch_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn device_id_validation_rejects_traversal_and_generates_valid_uuid() {
        let generated = generate_device_id().expect("uuid");
        assert_eq!(generated.len(), 36);
        assert!(validate_device_id(&generated).is_ok());
        assert!(validate_device_id("mac_mini-01").is_ok());

        assert!(validate_device_id("").is_err());
        assert!(validate_device_id("../etc").is_err());
        assert!(validate_device_id("a/b").is_err());
        assert!(validate_device_id("bad id").is_err());
        assert!(validate_device_id(&"x".repeat(129)).is_err());
    }

    #[test]
    fn udp_loopback_discovery_roundtrip() {
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let receiver = DiscoverySocket::bind(addr).expect("bind receiver");
        receiver
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("timeout");
        let sender = DiscoverySocket::bind(addr).expect("bind sender");

        let id = DeviceIdentity::new(
            generate_device_id().unwrap(),
            "Linux Workstation",
            DeviceType::Desktop,
            PROTOCOL_VERSION_8,
            1716,
        )
        .unwrap()
        .with_capabilities(
            vec!["kdeconnect.ping".into()],
            vec!["kdeconnect.ping".into()],
        );

        let target = receiver.local_addr().unwrap();
        sender.send_identity(&id, target).unwrap();
        let (received, from) = receiver.recv_identity().unwrap();
        assert_eq!(received, id);
        assert_eq!(from, sender.local_addr().unwrap());
    }

    #[test]
    fn rejects_non_identity_udp_datagram_and_v6_version() {
        let ping_packet = NetworkPacket::new(1, "kdeconnect.ping", Default::default())
            .unwrap()
            .to_json_line()
            .unwrap();
        assert!(DeviceIdentity::from_datagram_bytes(ping_packet.as_bytes()).is_err());

        let old = DeviceIdentity::new("dev_1", "Old", DeviceType::Phone, 6, 1716);
        assert!(matches!(old, Err(ProtocolError::UnsupportedVersion(6))));
    }
}
