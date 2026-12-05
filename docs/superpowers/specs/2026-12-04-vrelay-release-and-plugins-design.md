---
status: in-progress
---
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

# vrelay: releases, auto-update and agent plugins

## Why

Today the Mac connector (`vrelay`, `apps/suites/vitruvian-relay/connector/`)
reaches a Mac only when someone runs
`bazel run //apps/suites/vitruvian-relay/connector/scripts:install` from a
checkout. A merged fix (PR #5815) sat unused until it was installed by hand.
The relay server already deploys on merge; the connector is the last manual
step. James also asked that it ship as agent-harness plugins, the way
Desktop Commander does (a Claude Code plugin, a Gemini CLI extension and
others, each starting its server from the plugin).

## Goals

1. A merged `fix`/`feat` to the connector cuts a release with a signed,
   notarized download, with no person involved.
2. A Mac running vrelay installs that release by itself, keeping its sign-in,
   device key, rules and Claude URL.
3. A Mac with no checkout and no Bazel can install vrelay from the release.
4. vrelay ships as a plugin for Claude Code, Claude Desktop, Codex, Antigravity,
   Gemini CLI and OpenCode: skills that explain setup and control, plus a local MCP server
   (`vrelay mcp`) the agent uses to check and control the connector.

## Non-goals

- Intel Macs. The bundled ripgrep and node modules are arm64; releases are
  `darwin-arm64` only, and the updater refuses to install on another arch.
- Moving remote calls into the plugin process. Desktop Commander's remote
  mode only answers while its process runs; vrelay stays a LaunchAgent so a
  Mac answers whether or not an agent is open.
- An Atrium catalog tool. Catalog tools are programs Atrium runs and supervises
  (protocol 1, commands, panels); vrelay must run without Atrium.

## Anti-goals

- An update that loses the sign-in, swaps in an unsigned or foreign binary, or
  leaves the Mac with no working connector. Each is a failure even if the
  update "succeeds".

## Approaches considered

| | What | Verdict |
|---|---|---|
| A | GitHub release + self-update (`vrelay update`, run every 6 h by a second LaunchAgent) | **Picked.** Works with no agent installed, matches how the relay server deploys itself |
| B | Updates only through plugin updates (plugin pins a release, its launcher upgrades on start) | Rejected as the only path: Claude Code marketplaces from a directory never refresh, and a Mac with no agent open never updates |
| C | Atrium catalog tool | Rejected: wrong runtime model (see non-goals) |
| D | Homebrew formula | Rejected: `brew upgrade` is still a manual step |

The plugins (goal 4) sit on top of A: they call the installed `vrelay` by its
full path, as the Tesla plugin calls `teslactl`.

## Design

### Release (component `vitruvian-relay-connector`)

- release-please config + manifest in the connector folder, `release-type:
  simple`, tag `vitruvian-relay-connector-v<version>`. The version lives in
  `src/version.rs` (`// x-release-please-version`), not `Cargo.toml`: changing
  a workspace member's Cargo version would make crate_universe's lock stale.
  Start at `0.1.0`.
- `.github/workflows/vitruvian-relay-connector-release.yaml`, modelled on
  `vitruvian-speaker-release.yaml`: a release-please job (with the
  release-PR dequeue/rearm steps), then a publish job on the macOS runner that
  builds `//apps/suites/vitruvian-relay/connector/scripts:package`, signs with
  `VITRUVIAN_SIGNING_CERT_P12`/`_PASSWORD`, notarizes with
  `VITRUVIAN_NOTARY_*` (as `vitruvian-courier-release.yaml` does), uploads
  `vrelay-<v>-darwin-arm64.tar.gz` and its `.sha256`, and ends by checking
  both are on the release. This file is protected: James approves the PR.
- The tarball holds one folder, `vrelay-<v>/`: `vrelay`, `install`,
  `com.vitruvian.vrelay.plist`, `com.vitruvian.vrelay.update.plist`,
  desktop-commander's `node_modules`, and `plugin/`.

### Installing from a release

- The existing installer gains `--from <dir>`: install from an unpacked
  release folder instead of Bazel runfiles. Binaries that already carry a valid
  Developer ID signature are not re-signed; ones that do not are refused in
  this mode.
- Everything else stays as it is: copy, check search works, and only then
  replace the running agent. Sign-in, device key and rules are untouched.
- First install with no checkout: download, check the `.sha256`, unpack, run
  `vrelay-<v>/install --from vrelay-<v>`. The connector README gives the
  four commands.

### Auto-update

- `vrelay version` prints the version.
- `vrelay update [--check]` reads the newest `vitruvian-relay-connector-v*`
  release from the public GitHub API (no token), and does nothing if it is not
  newer. Otherwise it downloads the tarball and `.sha256` to a 0700 temp
  folder, checks the checksum, unpacks, checks that `vrelay` and `install`
  pass `codesign --verify --strict` and carry the same Team ID as the running
  binary, then runs the staged `install --from`. It refuses a different arch,
  a downgrade and a non-semver tag.
- The installer adds `com.vitruvian.vrelay.update`, a LaunchAgent that runs
  `vrelay update` at load and every 6 hours (`StartInterval` 21600). The
  uninstaller removes it. `VRELAY_AUTO_UPDATE=0` in the environment, or
  `vrelay update --disable`/`--enable`, turns it off/on.
- Each attempt logs one line to `~/Library/Logs/vrelay/update.log`.

### Agent plugins

- `connector/plugin/`, laid out like `apps/mcp/vitruvian-tesla-mcp/plugin/`:
  `.claude-plugin/plugin.json`, `.mcp.json` (Claude Code), `mcp_config.json`
  (Antigravity), `gemini-extension.json` (Gemini CLI), `plugin.json`, and
  `skills/vrelay-setup/` and `skills/vrelay-control/`. Each server entry runs
  `vrelay mcp` and fails with an install link when vrelay is missing.
- `vrelay mcp`: a stdio MCP server with `status`, `pause`,
  `reload_rules`, `list_tools` (what the rules do with each), `recent_calls`
  (from `calls.log`, newest first, capped), and `check_for_update`. It never
  signs in or out and never edits rules: those stay with the person, at a
  terminal. It has no `resume` either, on purpose: pause is the person's kill
  switch, an agent (possibly prompt-injected) must not be able to undo it, so
  `vrelay resume` is terminal-only.
- `vrelay agents install|uninstall [--agents ...]` registers the plugin with
  Claude Code, Claude Desktop, Codex, Antigravity, Gemini CLI and OpenCode,
  pointing each at the installed binary by full path. Codex uses its own plugin
  commands (`codex plugin marketplace add`, `codex plugin add`). Claude Desktop
  has no installer, so one `mcpServers` entry is added to its config file in
  place and only that entry is ever removed. Same rules as `teslactl install`: never
  overwrite a folder that is not this plugin's, refuse a binary in a build or
  temp folder, safe to repeat. The installer runs it after a successful
  install, and the update re-runs it so the plugin files track the version.
- The release also holds `vitruvian-desktop-relay-mcp-<v>.mcpb`, a Claude Desktop extension (a zip
  of `plugin/claude-desktop/`: an MCPB 0.3 manifest of type `binary` and a
  launcher that runs the installed `vrelay mcp`). `package` builds it from the
  sealed release folder, `publish` uploads and checks it. It holds no binary and
  is not read by `install --from` or `vrelay update`, so it needs no place in
  the payload hash.
- Naming: the plugin's id, in every agent, the `.mcpb` manifest and the registry,
  is `vitruvian-desktop-relay-mcp` (title "Vitruvian Desktop Relay MCP"), the repository's
  `vitruvian-<product>-mcp` convention for the product's current name; one
  description everywhere. The Mac program keeps `vrelay`, the tarball name, the
  `vitruvian-relay-connector` tag, the LaunchAgent labels, the Keychain service
  and the paths. `agents install` and `uninstall` also remove what an earlier
  version wrote as `vitruvian-relay`.
- Each release is listed in the Official MCP Registry
  (`io.github.VitruvianSoftware/vitruvian-desktop-relay-mcp`) by the last job of the release workflow,
  from `server.json` (an `mcpb` package of the release's `.mcpb`).
- The plugin is listed in the root `.claude-plugin/marketplace.json` and the
  site's marketplace, and the site lists the product, the connector download and
  the plugin.

### Changes after 0.1.1 (2026-12-05)

Gemini CLI is no longer a target (Google deprecated it), so everything above
that names it is superseded: there is no `gemini-extension.json`, `--agents
gemini` is refused, and `agents install` and `uninstall` only remove a Gemini
CLI extension that an earlier vrelay installed (one it did not install is left
alone). Antigravity, the `agy` CLI, stays. The Gemini app that connects to the
relay by URL is unrelated and unchanged.

Antigravity names each plugin tool `mcp_<plugin>_<server>_<tool>` and drops any
name over 64 characters. With the server keyed by the plugin's name that left
four characters for the tool, so 0.1.1 loaded none of its six tools there
(`agy plugin validate` says so). The plugin keeps its name; only the server key
in Antigravity's `mcp_config.json` is shortened, to `vrelay`, and every other
agent keeps the long key. `agents install` rewrites a folder written with the
old key in place. A test holds every tool `vrelay mcp` lists to the limit.

Codex can also install the plugin from GitHub without vrelay, from the root
marketplace (`codex plugin marketplace add VitruvianSoftware/vitruvian-core
--sparse .claude-plugin --sparse apps/suites/vitruvian-relay/connector/plugin`,
then `codex plugin add vitruvian-desktop-relay-mcp@vitruvian-core`). The
connector must still be installed and signed in first. `vrelay agents install
--agents codex` stays the primary step.

## What's left to the builder

Names of internal functions, the MCP tool schemas, how the GitHub API is
called (any HTTP client the connector already uses), and test layout.
