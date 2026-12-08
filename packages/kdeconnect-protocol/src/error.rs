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

//! Error types for the KDE Connect v7/v8 LAN protocol crate.

use std::fmt;
use std::io;

/// Errors returned by packet, discovery, TLS, pairing, and transfer operations.
#[derive(Debug)]
pub enum ProtocolError {
    /// Serialized or incoming packet line exceeded the configured byte bound.
    PacketTooLarge { size: usize, max: usize },
    /// Malformed line framing (empty line, invalid UTF-8, embedded newline).
    InvalidLine(String),
    /// JSON parsing or serialization failed.
    InvalidJson(String),
    /// Required packet or certificate field is missing.
    MissingField(&'static str),
    /// Field failed validation (invalid device ID, port 0, out-of-range value).
    InvalidField { field: &'static str, detail: String },
    /// Unsupported KDE Connect protocol version.
    UnsupportedVersion(u32),
    /// Cryptographic key generation, signing, or DER parsing error.
    Crypto(String),
    /// `rustls` TLS configuration or handshake error.
    Tls(String),
    /// Presented certificate CN/SAN did not match the expected device ID.
    IdentityMismatch { expected: String, actual: String },
    /// Peer is not pinned in the trusted certificate store.
    UntrustedPeer(String),
    /// Peer presented a different certificate or public key than what was pinned.
    CertificateMismatch { device_id: String },
    /// Invalid pairing state machine transition.
    InvalidPairingTransition {
        from: &'static str,
        action: &'static str,
    },
    /// Payload exceeded the 256 MiB cap or did not match declared `payloadSize`.
    PayloadTooLarge { size: u64, max: u64 },
    /// Received filename failed path-traversal or safety checks.
    UnsafeFilename(String),
    /// Socket or filesystem I/O failure.
    Io(io::Error),
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PacketTooLarge { size, max } => {
                write!(f, "packet line size {size} exceeds max {max} bytes")
            }
            Self::InvalidLine(msg) => write!(f, "invalid packet line: {msg}"),
            Self::InvalidJson(msg) => write!(f, "invalid JSON: {msg}"),
            Self::MissingField(field) => write!(f, "missing required field: {field}"),
            Self::InvalidField { field, detail } => {
                write!(f, "invalid field {field}: {detail}")
            }
            Self::UnsupportedVersion(ver) => write!(f, "unsupported protocol version: {ver}"),
            Self::Crypto(msg) => write!(f, "crypto error: {msg}"),
            Self::Tls(msg) => write!(f, "TLS error: {msg}"),
            Self::IdentityMismatch { expected, actual } => {
                write!(f, "identity mismatch: expected {expected}, got {actual}")
            }
            Self::UntrustedPeer(id) => write!(f, "untrusted peer: {id}"),
            Self::CertificateMismatch { device_id } => {
                write!(f, "certificate mismatch for pinned peer {device_id}")
            }
            Self::InvalidPairingTransition { from, action } => {
                write!(f, "invalid pairing transition from {from} on {action}")
            }
            Self::PayloadTooLarge { size, max } => {
                write!(f, "payload size {size} exceeds max {max} bytes")
            }
            Self::UnsafeFilename(name) => write!(f, "unsafe filename rejected: {name}"),
            Self::Io(err) => write!(f, "I/O error: {err}"),
        }
    }
}

impl std::error::Error for ProtocolError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for ProtocolError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<serde_json::Error> for ProtocolError {
    fn from(err: serde_json::Error) -> Self {
        Self::InvalidJson(err.to_string())
    }
}
