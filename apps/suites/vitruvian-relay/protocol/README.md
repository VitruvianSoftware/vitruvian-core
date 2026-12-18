<!--
Copyright (c) 2026 VitruvianSoftware

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
-->

# Vitruvian Desktop Relay protocol

The JSON frames the relay and `vrelay` send each other over the
`/connect` WebSocket (`src/lib.rs`), and the numbers both ends must agree
on, so neither can drift:

| Constant | Value | Meaning |
|---|---|---|
| `PROTOCOL` | 2 | Protocol version spoken on `/connect` |
| `MAX_FRAME_BYTES` | 4 MiB | Largest frame; bigger tool output is cut with a note |
| `PING_SECS` | 20 | Ping interval when idle |
| `IN_CALL_PING_SECS` | 2 | Ping interval while a call is in flight |
| `MAX_MISSED_PINGS` | 3 | Missed pings (or silent intervals) that mean the link is gone |
| `CALL_BUDGET_SECS` | 90 | Longest a call may take, dialog included (under the tunnel's ~100 s limit) |
| `ACK_SECS` | 5 | How long the relay waits for `ack` after sending `call` |
| `APPROVAL_REPLY_SECS` | 10 | How long the relay waits on `pending` before returning `check_request` |
| `RECONNECT_GRACE_SECS` | 10 | How long calls and dialogs survive a dropped link |

Frames: `hello`, `welcome` / `reject`, `call`, `ack`, `start`, `pending`,
`result`, `result_ack`, `cancel`, `tools_changed`, `ping` / `pong`,
`read_resource` and `resource_result`. The `hello` is signed with the device
key over the token's hash (`hello_message`).

Tools (`hello`, `tools_changed`) are MCP tool definitions: `name`,
`description` and `inputSchema`, and, when the computer's server gave them,
`title`, `annotations`, `_meta` (which names a tool's panel in
`_meta.ui.resourceUri`) and `outputSchema`, left out when there are none.

### Adding to the protocol

Only a break an old peer cannot live with changes `PROTOCOL`: the relay refuses
a connector whose number differs from its own, so a bump locks out every
connector (or relay) not yet updated. Anything an old peer can ignore is added
without a bump: a new optional field (every reader ignores fields it does not
know), or a new frame. A new frame is sent only to a peer that said it
understands it, because an old peer logs "bad frame" and drops it. The
`hello` carries that as `features`:

| Added | Where | Rule |
|---|---|---|
| `platform` | `hello` | The computer's system for `list_devices` ("macOS 27.3, arm64"); informational, never acted on; absent from an older connector |
| `features` | `hello` | What the connector can do beyond the base: `read_resource`. Empty (and left out) from an older connector |
| `read_resource` | relay to connector: `call_id`, `uri`, `deadline_ms` | Ask for one resource (a tool's panel). Sent only to a connector whose `features` has `read_resource` |
| `resource_result` | connector to relay: `call_id`, `contents`, `is_error` | The MCP `contents` array as the server returned it; when `is_error`, a JSON string saying why. A page is never cut: one over `MAX_FRAME_BYTES` is an error |
| `structured_content`, `meta` | `result` | The tool's `structuredContent` and `_meta` objects, which a tool panel reads (the review panel's command, one-time code and "it ran" all come from them). Left out of the frame when there is none, so a result without them is byte for byte what it was; an older relay ignores them and an older connector never sends them. The connector drops them first when a result is too big for one frame, before it cuts any text |

Because the number stays 2, a new connector works with an old relay (which
ignores the new `hello` fields and never sends `read_resource`) and an old
connector works with a new relay (which sees no feature and never asks).

`bazel test //apps/suites/vitruvian-relay/protocol:unit_tests`
