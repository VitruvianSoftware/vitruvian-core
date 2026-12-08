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

//! KDE Connect pairing state machine enforcing explicit user confirmation
//! and persistent certificate pinning.

use crate::error::ProtocolError;
use crate::identity::{now_epoch_millis, validate_device_id};
use crate::packet::{NetworkPacket, PairBody, TypedPacket};
use crate::tls::{
    parse_cert_info, verification_key, verification_key_8_chunks, DeviceCertificate,
    TrustedPeerStore,
};

/// Pairing state for a single remote KDE Connect device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingState {
    Unpaired,
    RequestedByUs,
    RequestedByPeer,
    Paired,
}

impl PairingState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Unpaired => "Unpaired",
            Self::RequestedByUs => "RequestedByUs",
            Self::RequestedByPeer => "RequestedByPeer",
            Self::Paired => "Paired",
        }
    }
}

/// Result of processing an incoming `kdeconnect.pair` packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairingOutcome {
    /// Peer initiated pairing; local user MUST inspect the verification key and call `accept_pair`.
    AwaitingLocalConfirmation {
        verification_key: String,
        verification_key_chunks: String,
    },
    /// Pairing completed and peer certificate has been pinned in [`TrustedPeerStore`].
    Paired,
    /// Peer rejected or unpaired; any trust pin for this peer has been removed.
    Unpaired,
}

/// Explicit-confirmation pairing state machine for one remote peer.
#[derive(Debug, Clone)]
pub struct PairingSession {
    peer_device_id: String,
    local_spki_der: Vec<u8>,
    state: PairingState,
    pending_peer_cert_der: Option<Vec<u8>>,
}

impl PairingSession {
    /// Creates a new pairing session starting in `Paired` if `peer_device_id` is already pinned
    /// in `store`, or `Unpaired` otherwise.
    pub fn new(
        peer_device_id: impl Into<String>,
        local_cert: &DeviceCertificate,
        store: &TrustedPeerStore,
    ) -> Result<Self, ProtocolError> {
        let peer_device_id = peer_device_id.into();
        validate_device_id(&peer_device_id)?;
        let initial_state = if store.get(&peer_device_id).is_some() {
            PairingState::Paired
        } else {
            PairingState::Unpaired
        };
        Ok(Self {
            peer_device_id,
            local_spki_der: local_cert.spki_der.clone(),
            state: initial_state,
            pending_peer_cert_der: None,
        })
    }

    pub fn state(&self) -> PairingState {
        self.state
    }

    pub fn peer_device_id(&self) -> &str {
        &self.peer_device_id
    }

    /// Initiates a pairing request from the local user (`Unpaired -> RequestedByUs`).
    /// Binds `peer_cert_der` from the active TLS session so a mid-handshake cert swap is rejected.
    pub fn request_pair(
        &mut self,
        peer_cert_der: &[u8],
        now_epoch_secs: u64,
    ) -> Result<NetworkPacket, ProtocolError> {
        if self.state != PairingState::Unpaired {
            return Err(ProtocolError::InvalidPairingTransition {
                from: self.state.as_str(),
                action: "request_pair",
            });
        }
        let info = parse_cert_info(peer_cert_der)?;
        if !info.is_valid_at(now_epoch_secs) {
            return Err(ProtocolError::Tls(
                "peer certificate is expired or not yet valid".into(),
            ));
        }
        if !info.matches_device_id(&self.peer_device_id) {
            return Err(ProtocolError::IdentityMismatch {
                expected: self.peer_device_id.clone(),
                actual: info.common_name.unwrap_or_else(|| "<missing>".into()),
            });
        }
        self.pending_peer_cert_der = Some(peer_cert_der.to_vec());
        self.state = PairingState::RequestedByUs;
        TypedPacket::Pair(PairBody {
            pair: true,
            timestamp: Some(i64::try_from(now_epoch_secs).unwrap_or(i64::MAX)),
        })
        .into_packet(now_epoch_millis())
    }

    /// Processes an incoming `kdeconnect.pair` packet from the peer on the active TLS connection.
    pub fn on_peer_pair_packet(
        &mut self,
        body: &PairBody,
        peer_cert_der: &[u8],
        store: &mut TrustedPeerStore,
        now_epoch_secs: u64,
    ) -> Result<PairingOutcome, ProtocolError> {
        if !body.pair {
            self.state = PairingState::Unpaired;
            self.pending_peer_cert_der = None;
            store.unpin_peer(&self.peer_device_id);
            return Ok(PairingOutcome::Unpaired);
        }

        let info = parse_cert_info(peer_cert_der)?;
        if !info.is_valid_at(now_epoch_secs) {
            return Err(ProtocolError::Tls(
                "peer certificate is expired or not yet valid".into(),
            ));
        }
        if !info.matches_device_id(&self.peer_device_id) {
            return Err(ProtocolError::IdentityMismatch {
                expected: self.peer_device_id.clone(),
                actual: info.common_name.unwrap_or_else(|| "<missing>".into()),
            });
        }

        match self.state {
            PairingState::Unpaired => {
                // Never auto-accept incoming pair requests; require explicit local confirmation.
                self.pending_peer_cert_der = Some(peer_cert_der.to_vec());
                self.state = PairingState::RequestedByPeer;
                Ok(PairingOutcome::AwaitingLocalConfirmation {
                    verification_key: verification_key(&self.local_spki_der, &info.spki_der),
                    verification_key_chunks: verification_key_8_chunks(
                        &self.local_spki_der,
                        &info.spki_der,
                    ),
                })
            }
            PairingState::RequestedByUs => {
                if let Some(expected_cert) = &self.pending_peer_cert_der {
                    if expected_cert.as_slice() != peer_cert_der {
                        self.state = PairingState::Unpaired;
                        self.pending_peer_cert_der = None;
                        return Err(ProtocolError::CertificateMismatch {
                            device_id: self.peer_device_id.clone(),
                        });
                    }
                }
                store.pin_peer(&self.peer_device_id, peer_cert_der, now_epoch_secs)?;
                self.pending_peer_cert_der = None;
                self.state = PairingState::Paired;
                Ok(PairingOutcome::Paired)
            }
            PairingState::RequestedByPeer => Ok(PairingOutcome::AwaitingLocalConfirmation {
                verification_key: verification_key(&self.local_spki_der, &info.spki_der),
                verification_key_chunks: verification_key_8_chunks(
                    &self.local_spki_der,
                    &info.spki_der,
                ),
            }),
            PairingState::Paired => {
                // Verify peer certificate still matches pinned certificate.
                store.verify_presented_cert(
                    &self.peer_device_id,
                    peer_cert_der,
                    now_epoch_secs,
                    false,
                )?;
                Ok(PairingOutcome::Paired)
            }
        }
    }

    /// Explicitly confirms an incoming pairing request (`RequestedByPeer -> Paired`) and pins
    /// the peer's certificate in `store`.
    pub fn accept_pair(
        &mut self,
        store: &mut TrustedPeerStore,
        now_epoch_secs: u64,
    ) -> Result<NetworkPacket, ProtocolError> {
        if self.state != PairingState::RequestedByPeer {
            return Err(ProtocolError::InvalidPairingTransition {
                from: self.state.as_str(),
                action: "accept_pair",
            });
        }
        let peer_cert_der = self
            .pending_peer_cert_der
            .take()
            .ok_or(ProtocolError::MissingField("pending_peer_cert_der"))?;
        store.pin_peer(&self.peer_device_id, &peer_cert_der, now_epoch_secs)?;
        self.state = PairingState::Paired;
        TypedPacket::Pair(PairBody {
            pair: true,
            timestamp: Some(i64::try_from(now_epoch_secs).unwrap_or(i64::MAX)),
        })
        .into_packet(now_epoch_millis())
    }

    /// Rejects a pending pairing or unpairs an existing peer, clearing any trust store entry.
    pub fn reject_or_unpair(
        &mut self,
        store: &mut TrustedPeerStore,
    ) -> Result<NetworkPacket, ProtocolError> {
        self.state = PairingState::Unpaired;
        self.pending_peer_cert_der = None;
        store.unpin_peer(&self.peer_device_id);
        TypedPacket::Pair(PairBody {
            pair: false,
            timestamp: None,
        })
        .into_packet(now_epoch_millis())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_state_machine_requires_explicit_confirmation_and_pins_store() {
        let now = 1_765_000_000;
        let alice_cert = DeviceCertificate::generate_at("alice", now).unwrap();
        let bob_cert = DeviceCertificate::generate_at("bob", now).unwrap();

        let mut alice_store = TrustedPeerStore::default();
        let mut bob_store = TrustedPeerStore::default();

        let mut alice = PairingSession::new("bob", &alice_cert, &alice_store).unwrap();
        let mut bob = PairingSession::new("alice", &bob_cert, &bob_store).unwrap();

        // Alice initiates -> RequestedByUs
        let req_pkt = alice.request_pair(&bob_cert.cert_der, now).unwrap();
        assert_eq!(alice.state(), PairingState::RequestedByUs);
        let TypedPacket::Pair(req_body) = TypedPacket::from_packet(&req_pkt).unwrap() else {
            panic!("expected pair packet");
        };

        // Bob receives -> RequestedByPeer (NOT Paired yet, NOT pinned yet)
        let outcome = bob
            .on_peer_pair_packet(&req_body, &alice_cert.cert_der, &mut bob_store, now)
            .unwrap();
        assert!(matches!(
            outcome,
            PairingOutcome::AwaitingLocalConfirmation { .. }
        ));
        assert_eq!(bob.state(), PairingState::RequestedByPeer);
        assert!(bob_store.get("alice").is_none());

        // Bob explicitly confirms -> Paired + pinned
        let accept_pkt = bob.accept_pair(&mut bob_store, now).unwrap();
        assert_eq!(bob.state(), PairingState::Paired);
        assert!(bob_store.get("alice").is_some());
        let TypedPacket::Pair(accept_body) = TypedPacket::from_packet(&accept_pkt).unwrap() else {
            panic!("expected pair packet");
        };

        // Alice receives Bob's acceptance -> Paired + pinned
        let outcome = alice
            .on_peer_pair_packet(&accept_body, &bob_cert.cert_der, &mut alice_store, now)
            .unwrap();
        assert_eq!(outcome, PairingOutcome::Paired);
        assert_eq!(alice.state(), PairingState::Paired);
        assert!(alice_store.get("bob").is_some());

        // Unpair removes pin
        let unpair_pkt = alice.reject_or_unpair(&mut alice_store).unwrap();
        assert_eq!(alice.state(), PairingState::Unpaired);
        assert!(alice_store.get("bob").is_none());
        let TypedPacket::Pair(unpair_body) = TypedPacket::from_packet(&unpair_pkt).unwrap() else {
            panic!("expected pair packet");
        };
        let bob_outcome = bob
            .on_peer_pair_packet(&unpair_body, &alice_cert.cert_der, &mut bob_store, now)
            .unwrap();
        assert_eq!(bob_outcome, PairingOutcome::Unpaired);
        assert_eq!(bob.state(), PairingState::Unpaired);
        assert!(bob_store.get("alice").is_none());
    }

    #[test]
    fn rejects_invalid_transitions_and_mid_pairing_cert_swap() {
        let now = 1_765_000_000;
        let alice_cert = DeviceCertificate::generate_at("alice", now).unwrap();
        let bob_cert = DeviceCertificate::generate_at("bob", now).unwrap();
        let rogue_bob = DeviceCertificate::generate_at("bob", now).unwrap();

        let mut alice_store = TrustedPeerStore::default();
        let mut alice = PairingSession::new("bob", &alice_cert, &alice_store).unwrap();

        // Cannot accept before receiving a peer request.
        assert!(matches!(
            alice.accept_pair(&mut alice_store, now),
            Err(ProtocolError::InvalidPairingTransition { .. })
        ));

        alice.request_pair(&bob_cert.cert_der, now).unwrap();
        let err = alice
            .on_peer_pair_packet(
                &PairBody {
                    pair: true,
                    timestamp: None,
                },
                &rogue_bob.cert_der,
                &mut alice_store,
                now,
            )
            .unwrap_err();
        assert!(matches!(err, ProtocolError::CertificateMismatch { .. }));
        assert_eq!(alice.state(), PairingState::Unpaired);
        assert!(alice_store.get("bob").is_none());
    }
}
