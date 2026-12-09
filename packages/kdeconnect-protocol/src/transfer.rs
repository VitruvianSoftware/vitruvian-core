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

//! Bounded TCP/TLS payload upload and download helpers with strict size limits,
//! socket timeouts, and path-traversal-safe filename sanitization.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::{ClientConfig, ClientConnection, ServerConfig, ServerConnection, StreamOwned};

use crate::error::ProtocolError;
use crate::packet::PayloadTransferInfo;
use crate::tls::placeholder_server_name;

/// Hard upper bound for a single KDE Connect payload transfer (256 MiB).
pub const MAX_PAYLOAD_SIZE: u64 = 256 * 1024 * 1024;

/// Default connect/read/write timeout for payload sockets.
pub const DEFAULT_TRANSFER_TIMEOUT: Duration = Duration::from_secs(30);

const MAX_FILENAME_LEN: usize = 255;
const COPY_BUF_SIZE: usize = 64 * 1024;

/// Validates a received filename for safe storage inside a download directory.
///
/// Rejects empty strings, path separators (`/` and `\`), traversal components (`.` and `..`),
/// drive/colon prefixes, leading dots (hidden dotfiles), NUL bytes, and ASCII control chars.
/// Never auto-executes or assigns executable permissions.
pub fn sanitize_filename(raw: &str) -> Result<String, ProtocolError> {
    if raw.is_empty() || raw.len() > MAX_FILENAME_LEN {
        return Err(ProtocolError::UnsafeFilename(raw.to_string()));
    }
    if raw == "." || raw == ".." || raw.starts_with('.') {
        return Err(ProtocolError::UnsafeFilename(raw.to_string()));
    }
    if raw
        .chars()
        .any(|c| c == '/' || c == '\\' || c == ':' || c == '\0' || c.is_control())
    {
        return Err(ProtocolError::UnsafeFilename(raw.to_string()));
    }
    let mut components = Path::new(raw).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) => Ok(raw.to_string()),
        _ => Err(ProtocolError::UnsafeFilename(raw.to_string())),
    }
}

/// Resolves `raw_filename` strictly inside `base_dir`, refusing traversal or non-directory bases.
pub fn resolve_safe_download_path(
    base_dir: &Path,
    raw_filename: &str,
) -> Result<PathBuf, ProtocolError> {
    let clean = sanitize_filename(raw_filename)?;
    let joined = base_dir.join(&clean);
    if joined.parent() != Some(base_dir) {
        return Err(ProtocolError::UnsafeFilename(raw_filename.to_string()));
    }
    Ok(joined)
}

/// Writes up to `MAX_PAYLOAD_SIZE` bytes from `reader` into `writer`, validating exact `expected_size`
/// when provided.
pub fn write_payload_stream<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    expected_size: Option<u64>,
) -> Result<u64, ProtocolError> {
    if let Some(expected) = expected_size {
        if expected > MAX_PAYLOAD_SIZE {
            return Err(ProtocolError::PayloadTooLarge {
                size: expected,
                max: MAX_PAYLOAD_SIZE,
            });
        }
    }
    let mut buf = [0u8; COPY_BUF_SIZE];
    let mut total: u64 = 0;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > MAX_PAYLOAD_SIZE {
            return Err(ProtocolError::PayloadTooLarge {
                size: total,
                max: MAX_PAYLOAD_SIZE,
            });
        }
        if let Some(expected) = expected_size {
            if total > expected {
                return Err(ProtocolError::PayloadTooLarge {
                    size: total,
                    max: expected,
                });
            }
        }
        writer.write_all(&buf[..n])?;
    }
    writer.flush()?;
    if let Some(expected) = expected_size {
        if total != expected {
            return Err(ProtocolError::InvalidField {
                field: "payloadSize",
                detail: format!("expected {expected} bytes, sent {total}"),
            });
        }
    }
    Ok(total)
}

/// Reads a payload from `reader` into `writer`, enforcing [`MAX_PAYLOAD_SIZE`] and optional
/// declared `expected_size`.
pub fn read_payload_stream<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    expected_size: Option<u64>,
) -> Result<u64, ProtocolError> {
    if let Some(expected) = expected_size {
        if expected > MAX_PAYLOAD_SIZE {
            return Err(ProtocolError::PayloadTooLarge {
                size: expected,
                max: MAX_PAYLOAD_SIZE,
            });
        }
    }
    let limit = expected_size.unwrap_or(MAX_PAYLOAD_SIZE);
    let mut bounded = reader.take(limit.saturating_add(1));
    let mut buf = [0u8; COPY_BUF_SIZE];
    let mut total: u64 = 0;
    loop {
        let n = bounded.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > MAX_PAYLOAD_SIZE {
            return Err(ProtocolError::PayloadTooLarge {
                size: total,
                max: MAX_PAYLOAD_SIZE,
            });
        }
        if let Some(expected) = expected_size {
            if total > expected {
                return Err(ProtocolError::PayloadTooLarge {
                    size: total,
                    max: expected,
                });
            }
        }
        writer.write_all(&buf[..n])?;
    }
    writer.flush()?;
    if let Some(expected) = expected_size {
        if total != expected {
            return Err(ProtocolError::InvalidField {
                field: "payloadSize",
                detail: format!("expected {expected} bytes, received {total}"),
            });
        }
    }
    Ok(total)
}

/// Standard KDE Connect payload transfer TCP port range.
pub const PAYLOAD_PORT_RANGE: std::ops::RangeInclusive<u16> = 1739..=1764;

/// Binds a TCP listener for an outbound KDE Connect payload transfer, preferring `1739..=1764`
/// and falling back to an OS-assigned ephemeral port on `bind_ip`.
pub fn bind_payload_listener(bind_ip: IpAddr) -> Result<TcpListener, ProtocolError> {
    for port in PAYLOAD_PORT_RANGE {
        if let Ok(listener) = TcpListener::bind(SocketAddr::new(bind_ip, port)) {
            return Ok(listener);
        }
    }
    Ok(TcpListener::bind(SocketAddr::new(bind_ip, 0))?)
}

/// Accepts one mutual-TLS connection on an already-bound `listener` and streams `payload` bytes.
pub fn serve_payload_tls(
    listener: &TcpListener,
    server_config: Arc<ServerConfig>,
    payload: &[u8],
    timeout: Duration,
) -> Result<u64, ProtocolError> {
    send_payload_tls(listener, server_config, payload, timeout)
}

/// Accepts one mutual-TLS connection on `listener` within `timeout` and streams `payload` bytes
/// (`<= MAX_PAYLOAD_SIZE`) to the authenticated peer.
pub fn send_payload_tls(
    listener: &TcpListener,
    server_config: Arc<ServerConfig>,
    payload: &[u8],
    timeout: Duration,
) -> Result<u64, ProtocolError> {
    let payload_len = u64::try_from(payload.len()).unwrap_or(u64::MAX);
    if payload_len > MAX_PAYLOAD_SIZE {
        return Err(ProtocolError::PayloadTooLarge {
            size: payload_len,
            max: MAX_PAYLOAD_SIZE,
        });
    }
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + timeout;
    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    let _ = listener.set_nonblocking(false);
                    return Err(ProtocolError::Io(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "timed out waiting for peer payload connection",
                    )));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                let _ = listener.set_nonblocking(false);
                return Err(ProtocolError::Io(err));
            }
        }
    };
    let _ = listener.set_nonblocking(false);
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    let mut conn =
        ServerConnection::new(server_config).map_err(|e| ProtocolError::Tls(e.to_string()))?;
    let mut sock = stream;
    conn.complete_io(&mut sock)
        .map_err(|e| ProtocolError::Tls(e.to_string()))?;
    let mut tls = StreamOwned::new(conn, sock);
    let mut cursor = std::io::Cursor::new(payload);
    let sent = write_payload_stream(&mut cursor, &mut tls, Some(payload_len))?;
    tls.conn.send_close_notify();
    let _ = tls.flush();
    Ok(sent)
}

/// Connects over TCP+mutual-TLS to `(peer_ip, transfer_info.port)` and downloads the payload
/// into `writer`, enforcing [`MAX_PAYLOAD_SIZE`], `expected_size`, and `timeout`.
pub fn download_payload_tls<W: Write>(
    peer_addr: SocketAddr,
    transfer_info: &PayloadTransferInfo,
    client_config: Arc<ClientConfig>,
    expected_size: Option<u64>,
    timeout: Duration,
    writer: &mut W,
) -> Result<u64, ProtocolError> {
    if transfer_info.port == 0 {
        return Err(ProtocolError::InvalidField {
            field: "payloadTransferInfo.port",
            detail: "port must be non-zero".to_string(),
        });
    }
    let target = SocketAddr::new(peer_addr.ip(), transfer_info.port);
    let stream = TcpStream::connect_timeout(&target, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    let conn = ClientConnection::new(client_config, placeholder_server_name())
        .map_err(|e| ProtocolError::Tls(e.to_string()))?;
    let mut tls = StreamOwned::new(conn, stream);
    read_payload_stream(&mut tls, writer, expected_size)
}

/// Downloads a payload over TLS into a sanitized, non-executable (`0644`) file inside `download_dir`.
/// Cleans up partial files on any error and never executes the received file.
pub fn receive_payload_to_dir_tls(
    peer_addr: SocketAddr,
    transfer_info: &PayloadTransferInfo,
    client_config: Arc<ClientConfig>,
    download_dir: &Path,
    raw_filename: &str,
    expected_size: Option<u64>,
    timeout: Duration,
) -> Result<(PathBuf, u64), ProtocolError> {
    let dest = resolve_safe_download_path(download_dir, raw_filename)?;
    fs::create_dir_all(download_dir)?;
    let tmp_name = format!(
        ".{}.part",
        dest.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("payload")
    );
    let tmp_path = download_dir.join(tmp_name);

    let result = (|| -> Result<u64, ProtocolError> {
        let mut file = open_non_executable_file(&tmp_path)?;
        download_payload_tls(
            peer_addr,
            transfer_info,
            client_config,
            expected_size,
            timeout,
            &mut file,
        )
    })();

    match result {
        Ok(bytes) => {
            fs::rename(&tmp_path, &dest)?;
            Ok((dest, bytes))
        }
        Err(err) => {
            let _ = fs::remove_file(&tmp_path);
            Err(err)
        }
    }
}

fn open_non_executable_file(path: &Path) -> Result<fs::File, ProtocolError> {
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o644);
    }
    Ok(opts.open(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tls::{
        build_client_config, build_server_config, DeviceCertificate, PeerTrustPolicy,
        TrustedPeerStore,
    };
    use std::io::Cursor;
    use std::net::{IpAddr, Ipv4Addr};
    use std::sync::RwLock;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn sanitize_filename_blocks_traversal_and_special_names() {
        assert_eq!(sanitize_filename("photo.jpg").unwrap(), "photo.jpg");
        assert_eq!(
            sanitize_filename("my report (1).pdf").unwrap(),
            "my report (1).pdf"
        );

        for bad in [
            "",
            ".",
            "..",
            "../etc/passwd",
            "sub/file.txt",
            "sub\\file.txt",
            "C:evil.exe",
            ".bashrc",
            "bad\0name",
            "bad\nname",
        ] {
            assert!(
                matches!(
                    sanitize_filename(bad),
                    Err(ProtocolError::UnsafeFilename(_))
                ),
                "expected UnsafeFilename for {bad:?}"
            );
        }
    }

    #[test]
    fn enforces_256_mib_limit_and_exact_declared_size() {
        let mut out = Vec::new();
        let err = read_payload_stream(
            &mut Cursor::new(b"hello"),
            &mut out,
            Some(MAX_PAYLOAD_SIZE + 1),
        )
        .unwrap_err();
        assert!(matches!(err, ProtocolError::PayloadTooLarge { .. }));

        let mut out2 = Vec::new();
        let err2 =
            read_payload_stream(&mut Cursor::new(b"hello world"), &mut out2, Some(5)).unwrap_err();
        assert!(matches!(err2, ProtocolError::PayloadTooLarge { .. }));

        let mut out3 = Vec::new();
        let err3 = read_payload_stream(&mut Cursor::new(b"hi"), &mut out3, Some(5)).unwrap_err();
        assert!(matches!(err3, ProtocolError::InvalidField { .. }));
    }

    #[test]
    fn loopback_tls_payload_transfer_saves_non_executable_file() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let sender_cert = DeviceCertificate::generate_at("sender_dev", now).unwrap();
        let recv_cert = DeviceCertificate::generate_at("recv_dev", now).unwrap();

        let sender_store = Arc::new(RwLock::new(TrustedPeerStore::default()));
        let recv_store = Arc::new(RwLock::new(TrustedPeerStore::default()));
        sender_store
            .write()
            .unwrap()
            .pin_peer("recv_dev", &recv_cert.cert_der, now)
            .unwrap();
        recv_store
            .write()
            .unwrap()
            .pin_peer("sender_dev", &sender_cert.cert_der, now)
            .unwrap();

        let srv_cfg = build_server_config(
            &sender_cert,
            PeerTrustPolicy::PinnedOnly {
                expected_device_id: "recv_dev".into(),
                store: sender_store,
            },
        )
        .unwrap();
        let cli_cfg = build_client_config(
            &recv_cert,
            PeerTrustPolicy::PinnedOnly {
                expected_device_id: "sender_dev".into(),
                store: recv_store,
            },
        )
        .unwrap();

        let listener =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let payload = b"clean-room-kdeconnect-payload-bytes".to_vec();
        let expected_len = payload.len() as u64;

        let handle = std::thread::spawn(move || {
            serve_payload_tls(&listener, srv_cfg, &payload, DEFAULT_TRANSFER_TIMEOUT).unwrap()
        });

        let download_dir = std::env::temp_dir().join(format!("kdec_dl_{}", std::process::id()));
        let peer_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 1716);
        let info = PayloadTransferInfo { port };

        let (saved_path, received_len) = receive_payload_to_dir_tls(
            peer_addr,
            &info,
            cli_cfg,
            &download_dir,
            "greeting.txt",
            Some(expected_len),
            DEFAULT_TRANSFER_TIMEOUT,
        )
        .unwrap();

        let sent_len = handle.join().unwrap();
        assert_eq!(sent_len, expected_len);
        assert_eq!(received_len, expected_len);
        assert_eq!(
            fs::read(&saved_path).unwrap(),
            b"clean-room-kdeconnect-payload-bytes"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&saved_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode & 0o111, 0, "received file must never be executable");
        }
        let _ = fs::remove_dir_all(&download_dir);
    }

    #[test]
    fn send_payload_tls_streams_and_times_out_cleanly() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let sender_cert = DeviceCertificate::generate_at("sender_dev_2", now).unwrap();
        let recv_cert = DeviceCertificate::generate_at("recv_dev_2", now).unwrap();

        let sender_store = Arc::new(RwLock::new(TrustedPeerStore::default()));
        let recv_store = Arc::new(RwLock::new(TrustedPeerStore::default()));
        sender_store
            .write()
            .unwrap()
            .pin_peer("recv_dev_2", &recv_cert.cert_der, now)
            .unwrap();
        recv_store
            .write()
            .unwrap()
            .pin_peer("sender_dev_2", &sender_cert.cert_der, now)
            .unwrap();

        let srv_cfg = build_server_config(
            &sender_cert,
            PeerTrustPolicy::PinnedOnly {
                expected_device_id: "recv_dev_2".into(),
                store: sender_store,
            },
        )
        .unwrap();
        let cli_cfg = build_client_config(
            &recv_cert,
            PeerTrustPolicy::PinnedOnly {
                expected_device_id: "sender_dev_2".into(),
                store: recv_store,
            },
        )
        .unwrap();

        // Timeout when no peer connects
        let idle_listener =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).unwrap();
        let err = send_payload_tls(
            &idle_listener,
            Arc::clone(&srv_cfg),
            b"never-read",
            Duration::from_millis(40),
        )
        .unwrap_err();
        assert!(matches!(err, ProtocolError::Io(ref e) if e.kind() == io::ErrorKind::TimedOut));

        // Successful pinned transfer via bind_payload_listener + send_payload_tls
        let listener = bind_payload_listener(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let payload = b"outbound-kdeconnect-stream".to_vec();
        let expected_len = payload.len() as u64;
        let handle = std::thread::spawn(move || {
            send_payload_tls(&listener, srv_cfg, &payload, DEFAULT_TRANSFER_TIMEOUT).unwrap()
        });

        let mut out = Vec::new();
        let received = download_payload_tls(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 1716),
            &PayloadTransferInfo { port },
            cli_cfg,
            Some(expected_len),
            DEFAULT_TRANSFER_TIMEOUT,
            &mut out,
        )
        .unwrap();
        assert_eq!(handle.join().unwrap(), expected_len);
        assert_eq!(received, expected_len);
        assert_eq!(out, b"outbound-kdeconnect-stream");
    }
}
