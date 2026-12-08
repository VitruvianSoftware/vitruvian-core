# kdeconnect-protocol

## What it gives you

A clean-room, MIT-licensed Rust crate (`kdeconnect_protocol`) implementing the KDE Connect v7/v8 LAN network protocol for Linux, Windows, macOS, and Android interoperability:

- **Packet codec (`packet`)**: `NetworkPacket` JSON-line serializer/parser with strict line-length and schema bounds, plus typed builders and parsers for KDE Connect v7/v8 packet types (`identity`, `pair`, `ping`, `battery`, `connectivity_report`, `clipboard`, `clipboard.connect`, `share.request`, `notification*`, `findmyphone.request`, `telephony`, `sms.*`, `contacts.*`, `mpris*`, `systemvolume*`, `mousepad.*`, `presenter`, `runcommand*`, `lock*`, `sftp*`).
- **UDP discovery (`identity`)**: UDP port 1716 `kdeconnect.identity` datagram validation, serialization, and socket listener/broadcaster.
- **Mutual-TLS & TOFU pinning (`tls`)**: ECDSA P-256 X.509 v3 self-signed certificate generation with `ring`, `rustls` TLS 1.2/1.3 mutual-auth client/server configurations, SPKI/cert SHA-256 extraction, persistent TOFU/pinned peer store, and KDE Connect v8 pairing verification key derivation.
- **Pairing state machine (`pair`)**: Explicit `Unpaired` / `RequestedByUs` / `RequestedByPeer` / `Paired` transitions requiring user confirmation and blocking mid-handshake certificate swaps.
- **Payload transfer (`transfer`)**: Bounded TCP/TLS payload upload and download helpers respecting `payloadTransferInfo.port`, enforcing a strict 256 MiB transfer limit, socket timeouts, path-traversal rejection, and non-executable file creation.

## When to use it

- Interoperating over a trusted LAN with KDE Connect, GSConnect, or Windows/Linux KDE Connect clients from Rust daemons such as `apps/mobile/vitruvian-remote/macagent`.
- Parsing, constructing, or verifying KDE Connect v7/v8 JSON-line packets, pairing handshakes, or TLS-pinned payload transfers without pulling in GPL/LGPL KDE libraries.

## When not to use it

- Tailscale-routed Vitruvian Remote HTTP/SSE phone-bridge communication between `vitruvian-remote` (Android) and `macagent`; use the authenticated `/v1/phone/*` HTTP + SSE contract directly.
- General-purpose HTTP/TLS clients or OAuth bearer verification; use `//packages/mcp-auth:vitruvian_mcp_auth` or `ureq`.

## Example

```rust
use kdeconnect_protocol::identity::{DeviceIdentity, DeviceType, PROTOCOL_VERSION_8};
use kdeconnect_protocol::packet::{PingBody, TypedPacket};
use kdeconnect_protocol::tls::{DeviceCertificate, TrustedPeerStore, verification_key};

let alice_id = DeviceIdentity::new(
    "alice_0001",
    "MacBook Pro",
    DeviceType::Laptop,
    PROTOCOL_VERSION_8,
    1716,
)?;
let alice_cert = DeviceCertificate::generate(&alice_id.device_id)?;
let ping = TypedPacket::Ping(PingBody {
    message: Some("hello".to_string()),
})
.into_packet(1_700_000_000_000)?;
let line = ping.to_json_line()?;
```

## Depend on it

- `//packages/kdeconnect-protocol:kdeconnect_protocol`

## Constraints

- **Clean-room MIT only**: Zero GPL/KDE code or KDE branding assets.
- **Crate hub coupling**: Depends on `@crates//:rustls`, `@crates//:ring-0.17.14`, `@crates//:serde`, `@crates//:serde_json`, `@crates//:base64-0.22.1`, and `@crates//:hex-0.4.3` from the root `@crates` universe.
- **Safety invariants**: Callers enabling LAN discovery in host daemons should gate it behind an explicit opt-in switch (e.g., `VITRUVIAN_REMOTE_KDECONNECT_LAN=1`), never auto-accept incoming `RequestedByPeer` pairings, never auto-execute received files, and keep received payloads inside a sanitized download root capped at 256 MiB.
