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

//! ECDSA P-256 self-signed X.509 v3 certificates, `rustls` TLS 1.2/1.3
//! mutual-authentication configs, TOFU/pinning peer store, and KDE Connect v8
//! pairing verification key derivation.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use ring::digest::{digest, SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{
    ClientConfig, DigitallySignedStruct, DistinguishedName, Error as TlsError, ServerConfig,
    SignatureScheme,
};
use serde::{Deserialize, Serialize};

use crate::error::ProtocolError;
use crate::identity::validate_device_id;

// ASN.1 DER OIDs (value bytes without tag/length).
const OID_COMMON_NAME: &[u8] = &[0x55, 0x04, 0x03]; // 2.5.4.3
const OID_EC_PUBLIC_KEY: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01]; // 1.2.840.10045.2.1
const OID_PRIME256V1: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07]; // 1.2.840.10045.3.1.7
const OID_ECDSA_WITH_SHA256: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02]; // 1.2.840.10045.4.3.2
const OID_KEY_USAGE: &[u8] = &[0x55, 0x1D, 0x0F]; // 2.5.29.15
const OID_SUBJECT_ALT_NAME: &[u8] = &[0x55, 0x1D, 0x11]; // 2.5.29.17
const OID_BASIC_CONSTRAINTS: &[u8] = &[0x55, 0x1D, 0x13]; // 2.5.29.19
const OID_EXT_KEY_USAGE: &[u8] = &[0x55, 0x1D, 0x25]; // 2.5.29.37
const OID_SERVER_AUTH: &[u8] = &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01]; // 1.3.6.1.5.5.7.3.1
const OID_CLIENT_AUTH: &[u8] = &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x02]; // 1.3.6.1.5.5.7.3.2

const DEFAULT_VALIDITY_YEARS_SECS: u64 = 10 * 365 * 86_400;
const CLOCK_SKEW_LEEWAY_SECS: u64 = 86_400;

/// Local ECDSA P-256 identity keypair and self-signed X.509 v3 certificate.
#[derive(Clone)]
pub struct DeviceCertificate {
    pub device_id: String,
    pub cert_der: Vec<u8>,
    pub pkcs8_der: Vec<u8>,
    pub spki_der: Vec<u8>,
}

impl std::fmt::Debug for DeviceCertificate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceCertificate")
            .field("device_id", &self.device_id)
            .field("cert_sha256", &hex::encode(sha256(&self.cert_der)))
            .field("spki_sha256", &hex::encode(sha256(&self.spki_der)))
            .finish()
    }
}

impl DeviceCertificate {
    /// Generates a fresh ECDSA P-256 keypair and self-signed X.509 v3 DER certificate
    /// carrying `device_id` in both Subject `CN` and `SubjectAltName` (`dNSName`).
    pub fn generate(device_id: &str) -> Result<Self, ProtocolError> {
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(1_700_000_000);
        Self::generate_at(device_id, now_secs)
    }

    /// Generates a certificate anchored at `now_epoch_secs` (useful for deterministic validity tests).
    pub fn generate_at(device_id: &str, now_epoch_secs: u64) -> Result<Self, ProtocolError> {
        validate_device_id(device_id)?;
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng)
            .map_err(|_| ProtocolError::Crypto("ECDSA P-256 key generation failed".into()))?;
        let pkcs8_der = pkcs8.as_ref().to_vec();
        Self::from_pkcs8_at(device_id, pkcs8_der, now_epoch_secs)
    }

    /// Rebuilds a self-signed certificate from an existing PKCS#8 v1 DER private key.
    pub fn from_pkcs8_at(
        device_id: &str,
        pkcs8_der: Vec<u8>,
        now_epoch_secs: u64,
    ) -> Result<Self, ProtocolError> {
        validate_device_id(device_id)?;
        let rng = SystemRandom::new();
        let key_pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &pkcs8_der, &rng)
            .map_err(|_| ProtocolError::Crypto("invalid ECDSA P-256 PKCS#8 private key".into()))?;

        let spki_der = build_ec_p256_spki_der(key_pair.public_key().as_ref());
        let mut serial = [0u8; 16];
        rng.fill(&mut serial)
            .map_err(|_| ProtocolError::Crypto("failed to generate certificate serial".into()))?;
        // Ensure positive non-zero DER INTEGER with MSB clear and high bit in [0x40..0x7F].
        serial[0] = (serial[0] & 0x3F) | 0x40;

        let not_before = now_epoch_secs.saturating_sub(CLOCK_SKEW_LEEWAY_SECS);
        let not_after = now_epoch_secs.saturating_add(DEFAULT_VALIDITY_YEARS_SECS);

        let tbs_der =
            build_tbs_certificate_der(&serial, device_id, not_before, not_after, &spki_der);
        let sig = key_pair
            .sign(&rng, &tbs_der)
            .map_err(|_| ProtocolError::Crypto("failed to sign X.509 TBS certificate".into()))?;

        let alg_id = der_sequence(&der_oid(OID_ECDSA_WITH_SHA256));
        let mut cert_inner = Vec::new();
        cert_inner.extend_from_slice(&tbs_der);
        cert_inner.extend_from_slice(&alg_id);
        cert_inner.extend_from_slice(&der_bit_string(0, sig.as_ref()));
        let cert_der = der_sequence(&cert_inner);

        Ok(Self {
            device_id: device_id.to_string(),
            cert_der,
            pkcs8_der,
            spki_der,
        })
    }

    /// Returns `rustls` certificate DER wrapper.
    pub fn certificate_der(&self) -> CertificateDer<'static> {
        CertificateDer::from(self.cert_der.clone())
    }

    /// Returns `rustls` private key DER wrapper.
    pub fn private_key_der(&self) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.pkcs8_der.clone()))
    }

    /// SHA-256 digest of the certificate DER.
    pub fn cert_sha256(&self) -> [u8; 32] {
        sha256(&self.cert_der)
    }

    /// SHA-256 digest of the SubjectPublicKeyInfo DER.
    pub fn spki_sha256(&self) -> [u8; 32] {
        sha256(&self.spki_der)
    }
}

/// Extracted fields from an X.509 DER certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCertInfo {
    pub spki_der: Vec<u8>,
    pub cert_sha256: [u8; 32],
    pub spki_sha256: [u8; 32],
    pub common_name: Option<String>,
    pub san_dns_names: Vec<String>,
    pub not_before_epoch_secs: u64,
    pub not_after_epoch_secs: u64,
}

impl ParsedCertInfo {
    /// Returns `true` if `device_id` matches the certificate's SAN `dNSName` or Subject `CN`.
    /// When SAN `dNSName` entries are present, at least one SAN must match (and if CN is also
    /// present, CN must agree as well).
    pub fn matches_device_id(&self, device_id: &str) -> bool {
        if !self.san_dns_names.is_empty() {
            let san_ok = self.san_dns_names.iter().any(|s| s == device_id);
            let cn_ok = self.common_name.as_deref().is_none_or(|cn| cn == device_id);
            san_ok && cn_ok
        } else {
            self.common_name.as_deref() == Some(device_id)
        }
    }

    /// Returns `true` if `now_epoch_secs` falls within `[notBefore, notAfter]`.
    pub fn is_valid_at(&self, now_epoch_secs: u64) -> bool {
        now_epoch_secs >= self.not_before_epoch_secs && now_epoch_secs <= self.not_after_epoch_secs
    }
}

/// Parses an X.509 DER certificate and extracts SPKI, digests, CN, SAN `dNSName`s, and validity.
pub fn parse_cert_info(cert_der: &[u8]) -> Result<ParsedCertInfo, ProtocolError> {
    let cert_sha256 = sha256(cert_der);
    let (cert_body, rest) = read_tlv(cert_der, 0x30)?;
    if !rest.is_empty() {
        return Err(ProtocolError::Crypto(
            "trailing bytes after X.509 Certificate".into(),
        ));
    }

    let (tbs_tlv_bytes, after_tbs) = split_next_tlv(cert_body)?;
    // Verify signatureAlgorithm and signatureValue exist cleanly.
    let (_sig_alg, after_alg) = read_tlv(after_tbs, 0x30)?;
    let (_sig_val, trailing) = read_tlv(after_alg, 0x03)?;
    if !trailing.is_empty() {
        return Err(ProtocolError::Crypto(
            "trailing bytes inside X.509 Certificate".into(),
        ));
    }

    let (tbs_body, _) = read_tlv(tbs_tlv_bytes, 0x30)?;
    let mut cursor = tbs_body;

    // Optional explicit [0] version
    if cursor.first() == Some(&0xA0) {
        let (_ver, rest) = read_tlv(cursor, 0xA0)?;
        cursor = rest;
    }
    // serialNumber (INTEGER)
    let (_serial, rest) = read_tlv(cursor, 0x02)?;
    cursor = rest;
    // signature (SEQUENCE)
    let (_inner_alg, rest) = read_tlv(cursor, 0x30)?;
    cursor = rest;
    // issuer (Name SEQUENCE)
    let (_issuer, rest) = read_tlv(cursor, 0x30)?;
    cursor = rest;
    // validity (SEQUENCE { notBefore, notAfter })
    let (validity_body, rest) = read_tlv(cursor, 0x30)?;
    cursor = rest;
    let (not_before_epoch_secs, not_after_epoch_secs) = parse_validity_pair(validity_body)?;

    // subject (Name SEQUENCE)
    let (subject_body, rest) = read_tlv(cursor, 0x30)?;
    cursor = rest;
    let common_name = extract_common_name(subject_body)?;

    // subjectPublicKeyInfo (exact TLV bytes)
    let (spki_tlv, mut ext_cursor) = split_next_tlv(cursor)?;
    if spki_tlv.first() != Some(&0x30) {
        return Err(ProtocolError::Crypto(
            "SubjectPublicKeyInfo is not a SEQUENCE".into(),
        ));
    }
    let spki_der = spki_tlv.to_vec();
    let spki_sha256 = sha256(&spki_der);

    // Skip optional issuerUniqueID [1] / subjectUniqueID [2], parse extensions [3]
    let mut san_dns_names = Vec::new();
    while !ext_cursor.is_empty() {
        let (tlv, rest) = split_next_tlv(ext_cursor)?;
        ext_cursor = rest;
        if tlv.first() == Some(&0xA3) {
            let (exts_wrapper, _) = read_tlv(tlv, 0xA3)?;
            let (exts_seq, _) = read_tlv(exts_wrapper, 0x30)?;
            san_dns_names = extract_san_dns_names(exts_seq)?;
        }
    }

    Ok(ParsedCertInfo {
        spki_der,
        cert_sha256,
        spki_sha256,
        common_name,
        san_dns_names,
        not_before_epoch_secs,
        not_after_epoch_secs,
    })
}

/// Computes the raw 32-byte KDE Connect v8 verification digest:
/// `SHA-256(min(local_spki, peer_spki) || max(local_spki, peer_spki))`.
pub fn verification_key_digest(local_spki_der: &[u8], peer_spki_der: &[u8]) -> [u8; 32] {
    let (first, second) = if local_spki_der <= peer_spki_der {
        (local_spki_der, peer_spki_der)
    } else {
        (peer_spki_der, local_spki_der)
    };
    let mut combined = Vec::with_capacity(first.len() + second.len());
    combined.extend_from_slice(first);
    combined.extend_from_slice(second);
    sha256(&combined)
}

/// Formats the KDE Connect v8 pairing verification key as 8 uppercase hex chars (first 4 digest bytes).
pub fn verification_key(local_spki_der: &[u8], peer_spki_der: &[u8]) -> String {
    let digest = verification_key_digest(local_spki_der, peer_spki_der);
    hex::encode_upper(&digest[..4])
}

/// Formats the KDE Connect v8 pairing verification key as 8 colon-separated uppercase byte chunks
/// (first 8 digest bytes, e.g., `A1:B2:C3:D4:E5:F6:07:18`).
pub fn verification_key_8_chunks(local_spki_der: &[u8], peer_spki_der: &[u8]) -> String {
    let digest = verification_key_digest(local_spki_der, peer_spki_der);
    digest[..8]
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Persisted trust record for a paired KDE Connect peer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedPeerRecord {
    pub device_id: String,
    pub cert_sha256_hex: String,
    pub spki_sha256_hex: String,
    pub cert_der_base64: String,
    pub paired_at_epoch_secs: u64,
}

impl TrustedPeerRecord {
    /// Builds a trust record from a validated peer certificate DER.
    pub fn from_cert_der(
        device_id: &str,
        cert_der: &[u8],
        paired_at_epoch_secs: u64,
    ) -> Result<Self, ProtocolError> {
        validate_device_id(device_id)?;
        let info = parse_cert_info(cert_der)?;
        if !info.matches_device_id(device_id) {
            return Err(ProtocolError::IdentityMismatch {
                expected: device_id.to_string(),
                actual: info.common_name.unwrap_or_else(|| "<missing>".to_string()),
            });
        }
        Ok(Self {
            device_id: device_id.to_string(),
            cert_sha256_hex: hex::encode(info.cert_sha256),
            spki_sha256_hex: hex::encode(info.spki_sha256),
            cert_der_base64: BASE64.encode(cert_der),
            paired_at_epoch_secs,
        })
    }

    /// Decodes the stored certificate DER bytes.
    pub fn cert_der(&self) -> Result<Vec<u8>, ProtocolError> {
        BASE64
            .decode(&self.cert_der_base64)
            .map_err(|e| ProtocolError::Crypto(format!("invalid base64 cert in store: {e}")))
    }
}

/// Persistent TOFU / pinned certificate store keyed by `device_id`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedPeerStore {
    #[serde(default)]
    pub peers: BTreeMap<String, TrustedPeerRecord>,
}

impl TrustedPeerStore {
    /// Loads a JSON trust store from disk, returning an empty store if the file does not exist.
    pub fn load_from_path(path: &Path) -> Result<Self, ProtocolError> {
        match fs::read_to_string(path) {
            Ok(raw) => Ok(serde_json::from_str(&raw)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(ProtocolError::Io(e)),
        }
    }

    /// Persists the trust store atomically to `path` with owner-only (`0600`) permissions on Unix.
    pub fn save_to_path(&self, path: &Path) -> Result<(), ProtocolError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let json = serde_json::to_string_pretty(self)?;
        let tmp_name = format!(
            ".{}.tmp",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("trusted_peers")
        );
        let tmp_path = path.with_file_name(tmp_name);
        fs::write(&tmp_path, json.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600))?;
        }
        fs::rename(&tmp_path, path)?;
        Ok(())
    }

    /// Pins a peer certificate for `device_id`.
    pub fn pin_peer(
        &mut self,
        device_id: &str,
        cert_der: &[u8],
        paired_at_epoch_secs: u64,
    ) -> Result<TrustedPeerRecord, ProtocolError> {
        let record = TrustedPeerRecord::from_cert_der(device_id, cert_der, paired_at_epoch_secs)?;
        self.peers.insert(device_id.to_string(), record.clone());
        Ok(record)
    }

    /// Removes a peer from the trust store.
    pub fn unpin_peer(&mut self, device_id: &str) -> Option<TrustedPeerRecord> {
        self.peers.remove(device_id)
    }

    /// Looks up a pinned peer record.
    pub fn get(&self, device_id: &str) -> Option<&TrustedPeerRecord> {
        self.peers.get(device_id)
    }

    /// Verifies a presented certificate against the trust store under `allow_unpinned` (TOFU).
    /// - Always validates certificate structure, `device_id` match (CN/SAN), and validity window.
    /// - If `device_id` is pinned, requires exact `cert_sha256` and `spki_sha256` match.
    /// - If `device_id` is not pinned, allows only when `allow_unpinned` is `true` (and does NOT
    ///   auto-pin; caller must explicitly confirm pairing).
    pub fn verify_presented_cert(
        &self,
        expected_device_id: &str,
        cert_der: &[u8],
        now_epoch_secs: u64,
        allow_unpinned: bool,
    ) -> Result<ParsedCertInfo, ProtocolError> {
        let info = parse_cert_info(cert_der)?;
        if !info.is_valid_at(now_epoch_secs) {
            return Err(ProtocolError::Tls(format!(
                "certificate for {expected_device_id} expired or not yet valid"
            )));
        }
        if !info.matches_device_id(expected_device_id) {
            return Err(ProtocolError::IdentityMismatch {
                expected: expected_device_id.to_string(),
                actual: info
                    .common_name
                    .clone()
                    .unwrap_or_else(|| "<missing>".to_string()),
            });
        }
        if let Some(pinned) = self.peers.get(expected_device_id) {
            let got_cert = hex::encode(info.cert_sha256);
            let got_spki = hex::encode(info.spki_sha256);
            if pinned.cert_sha256_hex != got_cert || pinned.spki_sha256_hex != got_spki {
                return Err(ProtocolError::CertificateMismatch {
                    device_id: expected_device_id.to_string(),
                });
            }
            return Ok(info);
        }
        if allow_unpinned {
            Ok(info)
        } else {
            Err(ProtocolError::UntrustedPeer(expected_device_id.to_string()))
        }
    }
}

/// Policy passed to `rustls` mutual-TLS client/server builders.
#[derive(Clone)]
pub enum PeerTrustPolicy {
    /// Pairing handshake mode: if `expected_device_id` is pinned, enforces the pin; if unpinned,
    /// allows the TLS handshake so the app can compute the v8 verification key and ask the user.
    TofuOrPinned {
        expected_device_id: String,
        store: Arc<RwLock<TrustedPeerStore>>,
    },
    /// Steady-state mode: peer MUST already be pinned in `store` with matching cert & SPKI.
    PinnedOnly {
        expected_device_id: String,
        store: Arc<RwLock<TrustedPeerStore>>,
    },
}

/// Builds a `rustls::ClientConfig` enforcing TLS 1.2/1.3 mutual auth and `policy`.
pub fn build_client_config(
    local_cert: &DeviceCertificate,
    policy: PeerTrustPolicy,
) -> Result<Arc<ClientConfig>, ProtocolError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let supported_algs = provider.signature_verification_algorithms;
    let verifier = Arc::new(KdePeerVerifier {
        policy,
        supported_algs,
    });
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(|e| ProtocolError::Tls(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(
            vec![local_cert.certificate_der()],
            local_cert.private_key_der(),
        )
        .map_err(|e| ProtocolError::Tls(e.to_string()))?;
    Ok(Arc::new(config))
}

/// Builds a `rustls::ServerConfig` enforcing TLS 1.2/1.3 mandatory client auth and `policy`.
pub fn build_server_config(
    local_cert: &DeviceCertificate,
    policy: PeerTrustPolicy,
) -> Result<Arc<ServerConfig>, ProtocolError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let supported_algs = provider.signature_verification_algorithms;
    let verifier = Arc::new(KdePeerVerifier {
        policy,
        supported_algs,
    });
    let config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(|e| ProtocolError::Tls(e.to_string()))?
        .with_client_cert_verifier(verifier)
        .with_single_cert(
            vec![local_cert.certificate_der()],
            local_cert.private_key_der(),
        )
        .map_err(|e| ProtocolError::Tls(e.to_string()))?;
    Ok(Arc::new(config))
}

/// Returns a placeholder `ServerName` for `rustls::ClientConnection::new`.
/// Real identity & pinning enforcement happens inside `KdePeerVerifier`.
pub fn placeholder_server_name() -> ServerName<'static> {
    ServerName::try_from("peer.kdeconnect.invalid").expect("static DNS name is valid")
}

#[derive(Debug)]
struct KdePeerVerifier {
    policy: PeerTrustPolicy,
    supported_algs: WebPkiSupportedAlgorithms,
}

impl std::fmt::Debug for PeerTrustPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TofuOrPinned {
                expected_device_id, ..
            } => f
                .debug_struct("TofuOrPinned")
                .field("expected_device_id", expected_device_id)
                .finish(),
            Self::PinnedOnly {
                expected_device_id, ..
            } => f
                .debug_struct("PinnedOnly")
                .field("expected_device_id", expected_device_id)
                .finish(),
        }
    }
}

impl KdePeerVerifier {
    fn verify_leaf(&self, end_entity: &CertificateDer<'_>, now: UnixTime) -> Result<(), TlsError> {
        let (expected_id, store_lock, allow_unpinned) = match &self.policy {
            PeerTrustPolicy::TofuOrPinned {
                expected_device_id,
                store,
            } => (expected_device_id.as_str(), store, true),
            PeerTrustPolicy::PinnedOnly {
                expected_device_id,
                store,
            } => (expected_device_id.as_str(), store, false),
        };
        let store = store_lock
            .read()
            .map_err(|_| TlsError::General("trusted peer store lock poisoned".into()))?;
        store
            .verify_presented_cert(
                expected_id,
                end_entity.as_ref(),
                now.as_secs(),
                allow_unpinned,
            )
            .map_err(|e| match e {
                ProtocolError::IdentityMismatch { .. }
                | ProtocolError::CertificateMismatch { .. }
                | ProtocolError::UntrustedPeer(_) => TlsError::InvalidCertificate(
                    rustls::CertificateError::Other(rustls::OtherError(Arc::new(e))),
                ),
                other => TlsError::General(other.to_string()),
            })?;
        Ok(())
    }
}

impl ServerCertVerifier for KdePeerVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        self.verify_leaf(end_entity, now)?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.supported_algs)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.supported_algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.supported_algs.supported_schemes()
    }
}

impl ClientCertVerifier for KdePeerVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Result<ClientCertVerified, TlsError> {
        self.verify_leaf(end_entity, now)?;
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.supported_algs)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.supported_algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.supported_algs.supported_schemes()
    }

    fn client_auth_mandatory(&self) -> bool {
        true
    }
}

fn sha256(data: &[u8]) -> [u8; 32] {
    let d = digest(&SHA256, data);
    let mut out = [0u8; 32];
    out.copy_from_slice(d.as_ref());
    out
}

// --- Minimal clean-room ASN.1 DER encoder ---

fn der_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 5 + content.len());
    out.push(tag);
    let len = content.len();
    if len < 0x80 {
        out.push(len as u8);
    } else if len <= 0xFF {
        out.push(0x81);
        out.push(len as u8);
    } else if len <= 0xFFFF {
        out.push(0x82);
        out.push((len >> 8) as u8);
        out.push(len as u8);
    } else {
        out.push(0x83);
        out.push((len >> 16) as u8);
        out.push((len >> 8) as u8);
        out.push(len as u8);
    }
    out.extend_from_slice(content);
    out
}

fn der_sequence(content: &[u8]) -> Vec<u8> {
    der_tlv(0x30, content)
}

fn der_set(content: &[u8]) -> Vec<u8> {
    der_tlv(0x31, content)
}

fn der_oid(oid_bytes: &[u8]) -> Vec<u8> {
    der_tlv(0x06, oid_bytes)
}

fn der_octet_string(bytes: &[u8]) -> Vec<u8> {
    der_tlv(0x04, bytes)
}

fn der_utf8_string(s: &str) -> Vec<u8> {
    der_tlv(0x0C, s.as_bytes())
}

fn der_bit_string(unused_bits: u8, bytes: &[u8]) -> Vec<u8> {
    let mut inner = Vec::with_capacity(1 + bytes.len());
    inner.push(unused_bits);
    inner.extend_from_slice(bytes);
    der_tlv(0x03, &inner)
}

fn der_integer_bytes(bytes: &[u8]) -> Vec<u8> {
    der_tlv(0x02, bytes)
}

fn der_boolean_true() -> Vec<u8> {
    der_tlv(0x01, &[0xFF])
}

fn build_ec_p256_spki_der(uncompressed_point: &[u8]) -> Vec<u8> {
    let mut alg_inner = Vec::new();
    alg_inner.extend_from_slice(&der_oid(OID_EC_PUBLIC_KEY));
    alg_inner.extend_from_slice(&der_oid(OID_PRIME256V1));
    let alg = der_sequence(&alg_inner);

    let mut spki_inner = Vec::new();
    spki_inner.extend_from_slice(&alg);
    spki_inner.extend_from_slice(&der_bit_string(0, uncompressed_point));
    der_sequence(&spki_inner)
}

fn build_cn_name_der(cn: &str) -> Vec<u8> {
    let mut atv = Vec::new();
    atv.extend_from_slice(&der_oid(OID_COMMON_NAME));
    atv.extend_from_slice(&der_utf8_string(cn));
    let rdn = der_set(&der_sequence(&atv));
    der_sequence(&rdn)
}

fn der_x509_time(epoch_secs: u64) -> Vec<u8> {
    let (year, month, day, hour, min, sec) = epoch_secs_to_utc(epoch_secs);
    if (1950..=2049).contains(&year) {
        let yy = (year % 100) as u32;
        let s = format!("{yy:02}{month:02}{day:02}{hour:02}{min:02}{sec:02}Z");
        der_tlv(0x17, s.as_bytes())
    } else {
        let s = format!("{year:04}{month:02}{day:02}{hour:02}{min:02}{sec:02}Z");
        der_tlv(0x18, s.as_bytes())
    }
}

fn build_extension_der(oid: &[u8], critical: bool, value_der: &[u8]) -> Vec<u8> {
    let mut inner = Vec::new();
    inner.extend_from_slice(&der_oid(oid));
    if critical {
        inner.extend_from_slice(&der_boolean_true());
    }
    inner.extend_from_slice(&der_octet_string(value_der));
    der_sequence(&inner)
}

fn build_tbs_certificate_der(
    serial: &[u8],
    device_id: &str,
    not_before_secs: u64,
    not_after_secs: u64,
    spki_der: &[u8],
) -> Vec<u8> {
    let mut tbs = Vec::new();
    // version [0] EXPLICIT INTEGER 2 (v3)
    tbs.extend_from_slice(&der_tlv(0xA0, &der_integer_bytes(&[0x02])));
    // serialNumber
    tbs.extend_from_slice(&der_integer_bytes(serial));
    // signature algorithm
    tbs.extend_from_slice(&der_sequence(&der_oid(OID_ECDSA_WITH_SHA256)));
    // issuer == subject
    let name = build_cn_name_der(device_id);
    tbs.extend_from_slice(&name);
    // validity
    let mut validity = Vec::new();
    validity.extend_from_slice(&der_x509_time(not_before_secs));
    validity.extend_from_slice(&der_x509_time(not_after_secs));
    tbs.extend_from_slice(&der_sequence(&validity));
    // subject
    tbs.extend_from_slice(&name);
    // subjectPublicKeyInfo
    tbs.extend_from_slice(spki_der);

    // extensions [3] EXPLICIT SEQUENCE
    let mut exts = Vec::new();
    // BasicConstraints: cA=FALSE
    exts.extend_from_slice(&build_extension_der(
        OID_BASIC_CONSTRAINTS,
        true,
        &der_sequence(&[]),
    ));
    // KeyUsage: digitalSignature (bit 0) | keyEncipherment (bit 2) => 0xA0, 5 unused bits
    exts.extend_from_slice(&build_extension_der(
        OID_KEY_USAGE,
        true,
        &der_bit_string(5, &[0xA0]),
    ));
    // ExtKeyUsage: serverAuth + clientAuth
    let mut eku = Vec::new();
    eku.extend_from_slice(&der_oid(OID_SERVER_AUTH));
    eku.extend_from_slice(&der_oid(OID_CLIENT_AUTH));
    exts.extend_from_slice(&build_extension_der(
        OID_EXT_KEY_USAGE,
        false,
        &der_sequence(&eku),
    ));
    // SubjectAltName: dNSName [2] IMPLICIT IA5String
    let san_seq = der_sequence(&der_tlv(0x82, device_id.as_bytes()));
    exts.extend_from_slice(&build_extension_der(OID_SUBJECT_ALT_NAME, false, &san_seq));

    tbs.extend_from_slice(&der_tlv(0xA3, &der_sequence(&exts)));
    der_sequence(&tbs)
}

// --- Minimal clean-room ASN.1 DER parser ---

fn parse_der_header(input: &[u8]) -> Result<(u8, usize, usize), ProtocolError> {
    if input.len() < 2 {
        return Err(ProtocolError::Crypto("truncated DER TLV".into()));
    }
    let tag = input[0];
    let first_len = input[1];
    let (header_len, value_len) = if first_len < 0x80 {
        (2, first_len as usize)
    } else {
        let count = (first_len & 0x7F) as usize;
        if count == 0 || count > 4 || input.len() < 2 + count {
            return Err(ProtocolError::Crypto("invalid DER length encoding".into()));
        }
        let mut len = 0usize;
        for &b in &input[2..2 + count] {
            len = (len << 8) | (b as usize);
        }
        (2 + count, len)
    };
    let total = header_len
        .checked_add(value_len)
        .ok_or_else(|| ProtocolError::Crypto("DER length overflow".into()))?;
    if total > input.len() {
        return Err(ProtocolError::Crypto("DER value exceeds buffer".into()));
    }
    Ok((tag, header_len, total))
}

fn read_tlv(input: &[u8], expected_tag: u8) -> Result<(&[u8], &[u8]), ProtocolError> {
    let (tag, header_len, total) = parse_der_header(input)?;
    if tag != expected_tag {
        return Err(ProtocolError::Crypto(format!(
            "unexpected DER tag 0x{tag:02X}, expected 0x{expected_tag:02X}"
        )));
    }
    Ok((&input[header_len..total], &input[total..]))
}

fn split_next_tlv(input: &[u8]) -> Result<(&[u8], &[u8]), ProtocolError> {
    let (_tag, _header_len, total) = parse_der_header(input)?;
    Ok((&input[..total], &input[total..]))
}

fn extract_common_name(name_body: &[u8]) -> Result<Option<String>, ProtocolError> {
    let mut cursor = name_body;
    while !cursor.is_empty() {
        let (set_body, rest) = read_tlv(cursor, 0x31)?;
        cursor = rest;
        let mut rdn_cursor = set_body;
        while !rdn_cursor.is_empty() {
            let (atv_body, rdn_rest) = read_tlv(rdn_cursor, 0x30)?;
            rdn_cursor = rdn_rest;
            let (oid_val, after_oid) = read_tlv(atv_body, 0x06)?;
            if oid_val == OID_COMMON_NAME {
                let (tag, header_len, total) = parse_der_header(after_oid)?;
                if matches!(tag, 0x0C | 0x13 | 0x16) {
                    let s = std::str::from_utf8(&after_oid[header_len..total]).map_err(|_| {
                        ProtocolError::Crypto("non-UTF8 certificate CommonName".into())
                    })?;
                    return Ok(Some(s.to_string()));
                }
            }
        }
    }
    Ok(None)
}

fn extract_san_dns_names(exts_seq: &[u8]) -> Result<Vec<String>, ProtocolError> {
    let mut out = Vec::new();
    let mut cursor = exts_seq;
    while !cursor.is_empty() {
        let (ext_body, rest) = read_tlv(cursor, 0x30)?;
        cursor = rest;
        let (oid_val, mut ext_rest) = read_tlv(ext_body, 0x06)?;
        if ext_rest.first() == Some(&0x01) {
            let (_crit, after_crit) = read_tlv(ext_rest, 0x01)?;
            ext_rest = after_crit;
        }
        let (octets, _) = read_tlv(ext_rest, 0x04)?;
        if oid_val == OID_SUBJECT_ALT_NAME {
            let (san_seq, _) = read_tlv(octets, 0x30)?;
            let mut san_cursor = san_seq;
            while !san_cursor.is_empty() {
                let (tag, header_len, total) = parse_der_header(san_cursor)?;
                let val = &san_cursor[header_len..total];
                san_cursor = &san_cursor[total..];
                if tag == 0x82 {
                    let s = std::str::from_utf8(val)
                        .map_err(|_| ProtocolError::Crypto("non-UTF8 SAN dNSName".into()))?;
                    out.push(s.to_string());
                }
            }
        }
    }
    Ok(out)
}

fn parse_validity_pair(validity_body: &[u8]) -> Result<(u64, u64), ProtocolError> {
    let (nb_tlv, rest) = split_next_tlv(validity_body)?;
    let (na_tlv, trailing) = split_next_tlv(rest)?;
    if !trailing.is_empty() {
        return Err(ProtocolError::Crypto(
            "unexpected trailing bytes in Validity".into(),
        ));
    }
    Ok((parse_x509_time_tlv(nb_tlv)?, parse_x509_time_tlv(na_tlv)?))
}

fn parse_x509_time_tlv(tlv: &[u8]) -> Result<u64, ProtocolError> {
    let (tag, header_len, total) = parse_der_header(tlv)?;
    let raw = std::str::from_utf8(&tlv[header_len..total])
        .map_err(|_| ProtocolError::Crypto("non-UTF8 X.509 time".into()))?;
    let (year, rest) = match tag {
        0x17 => {
            if raw.len() != 13 || !raw.ends_with('Z') {
                return Err(ProtocolError::Crypto("malformed UTCTime".into()));
            }
            let yy: i64 = raw[0..2]
                .parse()
                .map_err(|_| ProtocolError::Crypto("invalid UTCTime year".into()))?;
            let year = if yy >= 50 { 1900 + yy } else { 2000 + yy };
            (year, &raw[2..12])
        }
        0x18 => {
            if raw.len() != 15 || !raw.ends_with('Z') {
                return Err(ProtocolError::Crypto("malformed GeneralizedTime".into()));
            }
            let year: i64 = raw[0..4]
                .parse()
                .map_err(|_| ProtocolError::Crypto("invalid GeneralizedTime year".into()))?;
            (year, &raw[4..14])
        }
        _ => {
            return Err(ProtocolError::Crypto(
                "expected UTCTime or GeneralizedTime".into(),
            ))
        }
    };
    let month: u32 = rest[0..2]
        .parse()
        .map_err(|_| ProtocolError::Crypto("invalid X.509 month".into()))?;
    let day: u32 = rest[2..4]
        .parse()
        .map_err(|_| ProtocolError::Crypto("invalid X.509 day".into()))?;
    let hour: u32 = rest[4..6]
        .parse()
        .map_err(|_| ProtocolError::Crypto("invalid X.509 hour".into()))?;
    let min: u32 = rest[6..8]
        .parse()
        .map_err(|_| ProtocolError::Crypto("invalid X.509 minute".into()))?;
    let sec: u32 = rest[8..10]
        .parse()
        .map_err(|_| ProtocolError::Crypto("invalid X.509 second".into()))?;

    utc_to_epoch_secs(year, month, day, hour, min, sec)
}

// Howard Hinnant civil-from-days / days-from-civil algorithms (public domain).
fn epoch_secs_to_utc(epoch_secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (epoch_secs / 86_400) as i64;
    let rem = (epoch_secs % 86_400) as u32;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m as u32, d as u32, hour, min, sec)
}

fn utc_to_epoch_secs(
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    min: u32,
    sec: u32,
) -> Result<u64, ProtocolError> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 59 {
        return Err(ProtocolError::Crypto("out-of-range X.509 date/time".into()));
    }
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = month as i64;
    let d = day as i64;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    if days < 0 {
        return Err(ProtocolError::Crypto("pre-epoch X.509 timestamp".into()));
    }
    Ok((days as u64) * 86_400 + (hour as u64) * 3600 + (min as u64) * 60 + (sec as u64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::{ClientConnection, ServerConnection, Stream};
    use std::io::{Read, Write};
    use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};

    #[test]
    fn cert_generation_and_der_parsing_roundtrip() {
        let now = 1_765_000_000;
        let cert = DeviceCertificate::generate_at("device_alpha-1", now).expect("generate cert");
        let parsed = parse_cert_info(&cert.cert_der).expect("parse cert");

        assert_eq!(parsed.spki_der, cert.spki_der);
        assert_eq!(parsed.cert_sha256, cert.cert_sha256());
        assert_eq!(parsed.spki_sha256, cert.spki_sha256());
        assert_eq!(parsed.common_name.as_deref(), Some("device_alpha-1"));
        assert_eq!(parsed.san_dns_names, vec!["device_alpha-1".to_string()]);
        assert!(parsed.matches_device_id("device_alpha-1"));
        assert!(!parsed.matches_device_id("device_beta"));
        assert!(parsed.is_valid_at(now));
        assert!(!parsed.is_valid_at(now + DEFAULT_VALIDITY_YEARS_SECS + 100));
    }

    #[test]
    fn verification_key_is_symmetric_and_order_independent() {
        let a = DeviceCertificate::generate_at("peer_a", 1_765_000_000).unwrap();
        let b = DeviceCertificate::generate_at("peer_b", 1_765_000_000).unwrap();

        assert_eq!(
            verification_key(&a.spki_der, &b.spki_der),
            verification_key(&b.spki_der, &a.spki_der)
        );
        assert_eq!(verification_key(&a.spki_der, &b.spki_der).len(), 8);

        let chunks = verification_key_8_chunks(&a.spki_der, &b.spki_der);
        assert_eq!(chunks, verification_key_8_chunks(&b.spki_der, &a.spki_der));
        assert_eq!(chunks.split(':').count(), 8);
    }

    #[test]
    fn loopback_mutual_tls_handshake_and_pin_enforcement() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let client_cert = DeviceCertificate::generate_at("client_dev_1", now).unwrap();
        let server_cert = DeviceCertificate::generate_at("server_dev_2", now).unwrap();
        let rogue_cert = DeviceCertificate::generate_at("server_dev_2", now).unwrap();

        let client_store = Arc::new(RwLock::new(TrustedPeerStore::default()));
        let server_store = Arc::new(RwLock::new(TrustedPeerStore::default()));

        // Phase 1: TOFU pairing handshake succeeds for unpinned peers.
        let srv_cfg = build_server_config(
            &server_cert,
            PeerTrustPolicy::TofuOrPinned {
                expected_device_id: "client_dev_1".into(),
                store: Arc::clone(&server_store),
            },
        )
        .unwrap();
        let cli_cfg = build_client_config(
            &client_cert,
            PeerTrustPolicy::TofuOrPinned {
                expected_device_id: "server_dev_2".into(),
                store: Arc::clone(&client_store),
            },
        )
        .unwrap();

        let listener =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).unwrap();
        let addr = listener.local_addr().unwrap();

        let srv_handle = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut conn = ServerConnection::new(srv_cfg).unwrap();
            let mut tls = Stream::new(&mut conn, &mut sock);
            let mut buf = [0u8; 4];
            tls.read_exact(&mut buf).unwrap();
            assert_eq!(&buf, b"ping");
            tls.write_all(b"pong").unwrap();
        });

        let mut cli_sock = TcpStream::connect(addr).unwrap();
        let mut cli_conn = ClientConnection::new(cli_cfg, placeholder_server_name()).unwrap();
        let mut tls = Stream::new(&mut cli_conn, &mut cli_sock);
        tls.write_all(b"ping").unwrap();
        let mut reply = [0u8; 4];
        tls.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"pong");
        srv_handle.join().unwrap();

        // Phase 2: Pin certs, then reject rogue cert for the same device_id.
        client_store
            .write()
            .unwrap()
            .pin_peer("server_dev_2", &server_cert.cert_der, now)
            .unwrap();
        server_store
            .write()
            .unwrap()
            .pin_peer("client_dev_1", &client_cert.cert_der, now)
            .unwrap();

        let pinned_cli_cfg = build_client_config(
            &client_cert,
            PeerTrustPolicy::PinnedOnly {
                expected_device_id: "server_dev_2".into(),
                store: Arc::clone(&client_store),
            },
        )
        .unwrap();
        let rogue_srv_cfg = build_server_config(
            &rogue_cert,
            PeerTrustPolicy::TofuOrPinned {
                expected_device_id: "client_dev_1".into(),
                store: Arc::clone(&server_store),
            },
        )
        .unwrap();

        let listener2 =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).unwrap();
        let addr2 = listener2.local_addr().unwrap();

        let srv_handle2 = std::thread::spawn(move || {
            let (mut sock, _) = listener2.accept().unwrap();
            let mut conn = ServerConnection::new(rogue_srv_cfg).unwrap();
            let _ = conn.complete_io(&mut sock);
        });

        let mut cli_sock2 = TcpStream::connect(addr2).unwrap();
        let mut cli_conn2 =
            ClientConnection::new(pinned_cli_cfg, placeholder_server_name()).unwrap();
        let res = cli_conn2.complete_io(&mut cli_sock2);
        assert!(res.is_err(), "pinned client must reject rogue server cert");
        srv_handle2.join().unwrap();
    }

    #[test]
    fn trust_store_persistence_roundtrip() {
        let now = 1_765_000_000;
        let cert = DeviceCertificate::generate_at("peer_persist", now).unwrap();
        let mut store = TrustedPeerStore::default();
        store.pin_peer("peer_persist", &cert.cert_der, now).unwrap();

        let unique = format!(
            "kdeconnect_store_{}_{}.json",
            std::process::id(),
            cert.cert_sha256()[0]
        );
        let path = std::env::temp_dir().join(unique);
        store.save_to_path(&path).unwrap();
        let loaded = TrustedPeerStore::load_from_path(&path).unwrap();
        assert_eq!(loaded, store);
        let _ = fs::remove_file(&path);
    }
}
