# vitruvian-mcp-server

## What it gives you

The JSON-RPC 2.0 and MCP plumbing every Vitruvian MCP server writes again:

- the standard error codes (`PARSE_ERROR`, `INVALID_REQUEST`, `METHOD_NOT_FOUND`, `INVALID_PARAMS`, `INTERNAL_ERROR`);
- `Method`, which sorts a method name into `initialize`, `notifications/initialized`, `ping`, `tools/list`, `tools/call`, `resources/list`, `resources/read` or `Other`;
- `negotiate_version`, which answers `initialize` with the client's version when the server speaks it and the server's preferred one otherwise;
- `result_envelope` and `error_envelope`, which wrap already-serialized JSON in the response object, plus serde_json-compatible string escaping;
- `is_batch`, to turn away JSON-RPC batches before parsing;
- `stdio::serve` and `stdio::read_frame`: newline-framed stdio with a cap on line length, one flushed write per reply.

## When to use it

Writing or maintaining a Rust MCP server in this repo, over stdio or HTTP, whichever JSON library it uses.

## When not to use it

For tool logic, schemas and transport-specific rules (HTTP sessions, auth, rate limits): those stay in each server. For token checking, use `//packages/mcp-auth`.

## Example

```rust
use vitruvian_mcp_server::{error_envelope, result_envelope, stdio, Method, METHOD_NOT_FOUND};

stdio::serve(&mut stdin.lock(), &mut stdout.lock(), 1 << 20, |msg| match msg {
    stdio::Incoming::Message(text) => {
        let req: serde_json::Value = serde_json::from_str(text).ok()?;
        let id = req.get("id")?.to_string();
        Some(match Method::parse(req["method"].as_str()?) {
            Method::Ping => result_envelope(&id, "{}"),
            other => error_envelope(&id, METHOD_NOT_FOUND, &format!("method not found: {}", other.as_str())),
        })
    }
    _ => None,
})?;
```

## Depend on it

Add `//packages/mcp-server:vitruvian_mcp_server` to the target's `deps` in `BUILD`, then `use vitruvian_mcp_server`.

## Constraints

- **Standard library only, and no JSON type in the public API.** Each crate hub (`@crates`, `@vitruvian_relay_crates`, `@vitruvian_roborock_mcp_crates`, ...) has its own `serde_json`, and their `Value` types are different Rust types. Passing JSON as text keeps one build of this crate usable from all of them, and from servers with their own parser (the Remote mac agent).
- Error messages stay with each server. Clients and tests match on them, so this crate never writes one for you.

## Who uses it

- `apps/mobile/vitruvian-remote/macagent` (`POST /mcp/phone`).

Not yet: the Relay server and connector (`apps/suites/vitruvian-relay`) and the Roborock MCP (`apps/mcp/vitruvian-roborock-mcp`). All three are also built by `cargo build --locked` outside Bazel (the Relay image and the Roborock mirror's `cargo install`), so moving them needs a Cargo path dependency, a re-lock of their `Cargo.lock`, the crate in the Relay image's build context, and a Copybara `extra_exports` entry for the Roborock mirror, as `packages/mcp-auth` has for the Slack MCP.
