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

//! Clean-room MIT implementation of the KDE Connect v7/v8 LAN protocol.
//!
//! Modules:
//! - [`error`]: Protocol, validation, cryptographic, and transfer errors.
//! - [`packet`]: `NetworkPacket` JSON-line codec and typed builders/parsers.
//! - [`identity`]: Device identity validation and UDP 1716 discovery socket.
//! - [`tls`]: ECDSA P-256 self-signed X.509 v3 certificates, `rustls` mutual-auth
//!   configs, TOFU/pinned certificate store, and v8 verification key derivation.
//! - [`pair`]: Explicit confirmation pairing state machine.
//! - [`transfer`]: Bounded TCP/TLS payload upload/download and filename sanitization.

pub mod error;
pub mod identity;
pub mod packet;
pub mod pair;
pub mod tls;
pub mod transfer;

pub use error::ProtocolError;
pub use identity::{
    generate_device_id, validate_device_id, DeviceIdentity, DeviceType, DiscoverySocket,
    DEFAULT_DISCOVERY_PORT, PROTOCOL_VERSION_7, PROTOCOL_VERSION_8, TCP_PORT_RANGE,
};
pub use packet::{
    ConnectivityEntry, ConnectivityReportBody, FindMyPhoneRequestBody, NetworkPacket,
    PayloadTransferInfo, SystemVolumeBody, SystemVolumeRequestBody, SystemVolumeSink,
    TelephonyBody, TypedPacket,
};
pub use pair::{PairingOutcome, PairingSession, PairingState};
pub use tls::{
    verification_key, verification_key_8_chunks, verification_key_digest, DeviceCertificate,
    ParsedCertInfo, PeerTrustPolicy, TrustedPeerRecord, TrustedPeerStore,
};
pub use transfer::{
    bind_payload_listener, download_payload_tls, read_payload_stream, receive_payload_to_dir_tls,
    resolve_safe_download_path, sanitize_filename, send_payload_tls, serve_payload_tls,
    write_payload_stream, DEFAULT_TRANSFER_TIMEOUT, MAX_PAYLOAD_SIZE, PAYLOAD_PORT_RANGE,
};

#[cfg(test)]
mod tests {
    use std::io::BufReader;
    use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
    use std::sync::{Arc, RwLock};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use rustls::{ClientConnection, ServerConnection, StreamOwned};

    use crate::identity::{DeviceIdentity, DeviceType, DiscoverySocket, PROTOCOL_VERSION_8};
    use crate::packet::{
        read_packet_line, write_packet_line, BatteryBody, ClipboardBody, PairBody,
        PayloadTransferInfo, ShareRequestBody, TypedPacket,
    };
    use crate::pair::{PairingOutcome, PairingSession, PairingState};
    use crate::tls::{
        build_client_config, build_server_config, placeholder_server_name, verification_key,
        DeviceCertificate, PeerTrustPolicy, TrustedPeerStore,
    };
    use crate::transfer::{
        receive_payload_to_dir_tls, serve_payload_tls, DEFAULT_TRANSFER_TIMEOUT,
    };

    #[test]
    fn end_to_end_discovery_tls_pairing_and_payload_loopback() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let alice_id = DeviceIdentity::new(
            "alice_macbook_01",
            "Alice MacBook",
            DeviceType::Laptop,
            PROTOCOL_VERSION_8,
            1716,
        )
        .unwrap();
        let bob_id = DeviceIdentity::new(
            "bob_linux_02",
            "Bob Desktop",
            DeviceType::Desktop,
            PROTOCOL_VERSION_8,
            1716,
        )
        .unwrap();

        // 1. UDP discovery roundtrip on loopback
        let udp_bob =
            DiscoverySocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).unwrap();
        udp_bob
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let udp_alice =
            DiscoverySocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).unwrap();
        udp_alice
            .send_identity(&alice_id, udp_bob.local_addr().unwrap())
            .unwrap();
        let (discovered, _) = udp_bob.recv_identity().unwrap();
        assert_eq!(discovered, alice_id);

        // 2. ECDSA P-256 certs + TOFU mutual-TLS pairing handshake
        let alice_cert = DeviceCertificate::generate_at(&alice_id.device_id, now).unwrap();
        let bob_cert = DeviceCertificate::generate_at(&bob_id.device_id, now).unwrap();
        let alice_store = Arc::new(RwLock::new(TrustedPeerStore::default()));
        let bob_store = Arc::new(RwLock::new(TrustedPeerStore::default()));

        let bob_tofu_srv = build_server_config(
            &bob_cert,
            PeerTrustPolicy::TofuOrPinned {
                expected_device_id: alice_id.device_id.clone(),
                store: Arc::clone(&bob_store),
            },
        )
        .unwrap();
        let alice_tofu_cli = build_client_config(
            &alice_cert,
            PeerTrustPolicy::TofuOrPinned {
                expected_device_id: bob_id.device_id.clone(),
                store: Arc::clone(&alice_store),
            },
        )
        .unwrap();

        let listener =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).unwrap();
        let tls_port = listener.local_addr().unwrap().port();

        let bob_cert_clone = bob_cert.clone();
        let alice_cert_clone = alice_cert.clone();
        let bob_store_clone = Arc::clone(&bob_store);

        let bob_thread = std::thread::spawn(move || {
            let (sock, _) = listener.accept().unwrap();
            let mut conn = ServerConnection::new(bob_tofu_srv).unwrap();
            let mut stream = sock;
            conn.complete_io(&mut stream).unwrap();
            let peer_der = conn.peer_certificates().unwrap()[0].as_ref().to_vec();
            let mut tls = StreamOwned::new(conn, stream);

            let mut bob_pair = PairingSession::new(
                "alice_macbook_01",
                &bob_cert_clone,
                &bob_store_clone.read().unwrap(),
            )
            .unwrap();
            let mut reader = BufReader::new(&mut tls);
            let req = read_packet_line(&mut reader).unwrap().unwrap();
            let TypedPacket::Pair(PairBody { pair: true, .. }) =
                TypedPacket::from_packet(&req).unwrap()
            else {
                panic!("expected pair=true");
            };

            let outcome = {
                let mut guard = bob_store_clone.write().unwrap();
                bob_pair
                    .on_peer_pair_packet(
                        &PairBody {
                            pair: true,
                            timestamp: None,
                        },
                        &peer_der,
                        &mut guard,
                        now,
                    )
                    .unwrap()
            };
            let vkey = match outcome {
                PairingOutcome::AwaitingLocalConfirmation {
                    verification_key, ..
                } => verification_key,
                other => panic!("unexpected outcome: {other:?}"),
            };

            let accept = {
                let mut guard = bob_store_clone.write().unwrap();
                bob_pair.accept_pair(&mut guard, now).unwrap()
            };
            assert_eq!(bob_pair.state(), PairingState::Paired);
            write_packet_line(reader.get_mut(), &accept).unwrap();
            vkey
        });

        let mut cli_sock =
            TcpStream::connect(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), tls_port)).unwrap();
        let mut cli_conn =
            ClientConnection::new(alice_tofu_cli, placeholder_server_name()).unwrap();
        cli_conn.complete_io(&mut cli_sock).unwrap();
        let bob_presented_der = cli_conn.peer_certificates().unwrap()[0].as_ref().to_vec();
        let mut cli_tls = StreamOwned::new(cli_conn, cli_sock);

        let mut alice_pair = PairingSession::new(
            &bob_id.device_id,
            &alice_cert_clone,
            &alice_store.read().unwrap(),
        )
        .unwrap();
        let req_pkt = alice_pair.request_pair(&bob_presented_der, now).unwrap();
        write_packet_line(&mut cli_tls, &req_pkt).unwrap();

        let mut cli_reader = BufReader::new(&mut cli_tls);
        let resp_pkt = read_packet_line(&mut cli_reader).unwrap().unwrap();
        let TypedPacket::Pair(resp_body) = TypedPacket::from_packet(&resp_pkt).unwrap() else {
            panic!("expected pair response");
        };
        let outcome = {
            let mut guard = alice_store.write().unwrap();
            alice_pair
                .on_peer_pair_packet(&resp_body, &bob_presented_der, &mut guard, now)
                .unwrap()
        };
        assert_eq!(outcome, PairingOutcome::Paired);
        let bob_vkey = bob_thread.join().unwrap();
        let alice_vkey = verification_key(&alice_cert.spki_der, &bob_cert.spki_der);
        assert_eq!(alice_vkey, bob_vkey);

        // 3. Pinned-only steady-state packet + payload transfer
        let bob_pinned_srv = build_server_config(
            &bob_cert,
            PeerTrustPolicy::PinnedOnly {
                expected_device_id: alice_id.device_id.clone(),
                store: Arc::clone(&bob_store),
            },
        )
        .unwrap();
        let alice_pinned_cli = build_client_config(
            &alice_cert,
            PeerTrustPolicy::PinnedOnly {
                expected_device_id: bob_id.device_id.clone(),
                store: Arc::clone(&alice_store),
            },
        )
        .unwrap();

        let data_listener =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).unwrap();
        let data_port = data_listener.local_addr().unwrap().port();
        let payload_listener =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).unwrap();
        let payload_port = payload_listener.local_addr().unwrap().port();

        let bob_pinned_srv_payload = Arc::clone(&bob_pinned_srv);
        let bob_data_thread = std::thread::spawn(move || {
            let (sock, _) = data_listener.accept().unwrap();
            let conn = ServerConnection::new(bob_pinned_srv).unwrap();
            let mut tls = StreamOwned::new(conn, sock);
            let mut reader = BufReader::new(&mut tls);

            let p1 = read_packet_line(&mut reader).unwrap().unwrap();
            assert!(matches!(
                TypedPacket::from_packet(&p1).unwrap(),
                TypedPacket::Battery(BatteryBody {
                    current_charge: 95,
                    is_charging: false,
                    ..
                })
            ));

            let p2 = read_packet_line(&mut reader).unwrap().unwrap();
            assert!(matches!(
                TypedPacket::from_packet(&p2).unwrap(),
                TypedPacket::Clipboard(ClipboardBody { ref content }) if content == "hello kde"
            ));

            let p3 = read_packet_line(&mut reader).unwrap().unwrap();
            assert_eq!(
                p3.payload_transfer_info.as_ref().unwrap().port,
                payload_port
            );

            serve_payload_tls(
                &payload_listener,
                bob_pinned_srv_payload,
                b"shared-doc-bytes",
                DEFAULT_TRANSFER_TIMEOUT,
            )
            .unwrap()
        });

        let cli_sock2 =
            TcpStream::connect(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), data_port))
                .unwrap();
        let cli_conn2 =
            ClientConnection::new(Arc::clone(&alice_pinned_cli), placeholder_server_name())
                .unwrap();
        let mut cli_tls2 = StreamOwned::new(cli_conn2, cli_sock2);

        write_packet_line(
            &mut cli_tls2,
            &TypedPacket::Battery(BatteryBody {
                current_charge: 95,
                is_charging: false,
                threshold_event: 0,
            })
            .into_packet(1)
            .unwrap(),
        )
        .unwrap();
        write_packet_line(
            &mut cli_tls2,
            &TypedPacket::Clipboard(ClipboardBody {
                content: "hello kde".into(),
            })
            .into_packet(2)
            .unwrap(),
        )
        .unwrap();

        let share_pkt = TypedPacket::ShareRequest(ShareRequestBody {
            filename: Some("doc.txt".into()),
            number_of_files: Some(1),
            total_payload_size: Some(16),
            ..Default::default()
        })
        .into_packet(3)
        .unwrap()
        .with_payload(16, payload_port)
        .unwrap();
        write_packet_line(&mut cli_tls2, &share_pkt).unwrap();

        let dl_dir = std::env::temp_dir().join(format!("kdec_e2e_{}", std::process::id()));
        let (saved, n) = receive_payload_to_dir_tls(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 1716),
            &PayloadTransferInfo { port: payload_port },
            alice_pinned_cli,
            &dl_dir,
            "doc.txt",
            Some(16),
            DEFAULT_TRANSFER_TIMEOUT,
        )
        .unwrap();
        assert_eq!(n, 16);
        assert_eq!(std::fs::read(&saved).unwrap(), b"shared-doc-bytes");
        assert_eq!(bob_data_thread.join().unwrap(), 16);
        let _ = std::fs::remove_dir_all(&dl_dir);
    }
}
