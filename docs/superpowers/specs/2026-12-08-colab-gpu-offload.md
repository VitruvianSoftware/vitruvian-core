---
status: approved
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
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
-->

# Google Colab GPU Offload Architecture & Design

## In short

Two macOS apps in `vitruvian-core` hit clear local hardware limits today:

1. **Vitruvian Scribe** (`apps/extensions/atrium/vitruvian-scribe`) runs fast local dictation via `transcribe-cpp`, but lacks GPU-accelerated batch meeting transcription with multi-speaker diarization (WhisperX + `pyannote.audio`).
2. **Vitruvian Speaker** (`apps/desktop/vitruvian-speaker`) runs Qwen3-TTS locally through Apple Silicon MLX (`AIVoiceRuntime`), leaving Intel Macs locked onto the Apple system voice (`AIVoicePlatform.isSupported == false`) and offering no fast GPU batch harness for iterating on `--sounded-wrong` flagged speech clips.

This design introduces a shared Swift foundation library (`packages/colab-gpu`, module `ColabGPU`), developer tooling support (`//tools/devtool` `uv-tool` method + `colab` entry), and opt-in Colab GPU workflows for both Scribe and Speaker. All cloud GPU access goes exclusively through Google's official `google-colab-cli` (`colab`), with strict loopback binding, guaranteed ephemeral VM teardown, and zero silent cloud fallback.

## Goals and Non-Goals

### Goals

- Provide one shared, Foundation-only Swift library (`packages/colab-gpu`) for driving `google-colab-cli` safely from any macOS app or CLI tool in `vitruvian-core`.
- Install and repair `google-colab-cli` reproducibly via `bazel run //tools/devtool -- install colab`.
- Enable explicit opt-in batch meeting/audio diarization offload in Vitruvian Scribe (`--transcribe-colab` and Atrium panel controls), importing finished transcripts into `SQLiteHistoryStore`.
- Enable explicit opt-in remote Qwen3-TTS work sessions in Vitruvian Speaker (`--colab-tts start|stop|status`) over a loopback-only SSH tunnel, unlocking Qwen3-TTS on Intel Macs while falling back gracefully to local MLX or Apple voice if disconnected.
- Enable an offline `--voice-lab eval|design|clone` runner in Vitruvian Speaker to benchmark flagged clips (`spoken-clips/flagged`) and generate side-by-side HTML/JSON reports.

### Non-Goals

- Silent or automatic offloading of user audio or text to the cloud without explicit user opt-in.
- Provisioning custom GCP/Cloud Run/Kubernetes GPU clusters or managing billing outside the user's own Colab Pro/Pro+ account.
- Replacing local real-time dictation in Scribe or default local MLX TTS on Apple Silicon.
- Supporting third-party reverse tunnels (`ngrok`, `colab-ssh`, `localtunnel`, `cloudflared`) or undocumented Colab web endpoints.

---

## Verified `google-colab-cli` Contract (v0.8.1)

Verified directly against PyPI `google-colab-cli` (`0.8.1`, `requires-python >= 3.12`) and upstream source (`src/colab_cli/`):

- **Version check**: `colab version` prints `Version: <ver>`. Note that `--version` does not exist on the root Typer app.
- **Usage & balance**: `colab usage` prints three lines (`Current balance: <N> compute units`, `Usage rate: <R>/hr`, `Active assignments: <C>`), exiting `1` if unauthenticated or unreachable.
- **Session lifecycle**:
  - `colab new [-s NAME] [--gpu GPU] [--tpu TPU] [--high-mem]`
  - Supported `--gpu`: `t4`, `l4`, `g4`, `h100`, `a100`. Supported `--tpu`: `v5e1`, `v6e1`.
  - `--high-mem` applies to CPU, T4, and A100; single-shape accelerators (`g4`, `l4`, `h100`, `v5e1`, `v6e1`) ignore `--high-mem`.
  - `colab sessions` and `colab status [-s NAME]` inspect active VMs.
  - `colab stop [-s NAME] [--all]` shuts down the remote kernel and unassigns the VM.
- **File & execution commands**:
  - `colab upload [-s NAME] LOCAL REMOTE` and `colab download [-s NAME] REMOTE LOCAL`.
  - `colab exec [-s NAME] [-f FILE] [-e KEY=VAL]` transmits local `.py` / `.ipynb` scripts directly to the remote kernel without a separate upload.
  - `colab install [-s NAME] [-r FILE | PKG...]` installs Python dependencies on the VM via `uv` (falling back to `pip`).
  - `colab run [--gpu ...] [--tpu ...] [--high-mem] [--keep] [-e ...] [--timeout SEC] SCRIPT [ARGS...]` runs an ephemeral job with automatic teardown.
- **SSH ProxyCommand bridge (`colab ssh --proxy-mode`)**:
  - Bridges OpenSSH stdio to the runtime's `/colab/ssh` WebSocket endpoint.
  - Upstream OpenSSH invocation format:
    `ssh -N -o ExitOnForwardFailure=yes -o ServerAliveInterval=30 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o ProxyCommand="<colab> ssh --proxy-mode -s <name>" -L 127.0.0.1:<localPort>:127.0.0.1:<remotePort> root@colab-runtime`
  - **Accepted SSH keys**: Server accepts ONLY `ssh-ed25519` and `ecdsa-sha2-nistp{256,384,521}` (`~/.ssh/id_ed25519.pub`, `id_ecdsa.pub`). RSA keys (`ssh-rsa`) are rejected server-side with HTTP 400.
  - **Auto-creation & reuse**: With `-s NAME`, `--proxy-mode` creates the session if missing (printing creation progress to stderr so stdout stays a clean SSH byte stream) or reuses an existing session.
  - **Concurrency limit**: Max 5 concurrent SSH connections per runtime (HTTP 429 `already-active-session`; `--force` kills stale remote `sshd` processes).

---

## Security, Privacy, and Terms-of-Service Guardrails

| Guardrail | Mechanism | Enforcement |
|---|---|---|
| **Official CLI & transport only** | Shell out exclusively to `colab` (`google-colab-cli`) and system `ssh` with `ProxyCommand="<colab> ssh --proxy-mode -s <name>"`. | Never invoke `ngrok`, `colab-ssh`, or direct Colab tunnel APIs. |
| **Loopback-only port binding** | Remote server binds `127.0.0.1:<remotePort>`; local SSH forward binds `127.0.0.1:<localPort>`. | Never bind `0.0.0.0` or expose ports on LAN/Tailnet. |
| **No leaked VMs or unit burn** | `ColabEphemeralJob` runs `colab stop -s <name>` in a non-cancellable `defer` cleanup block even when execution throws or the Swift `Task` is cancelled. | Unit tests verify `colab stop` executes on `exec` failure and `Task` cancellation. |
| **Explicit opt-in privacy** | Local CPU/Apple Silicon remains the default. Offload runs only when the user passes `--transcribe-colab`, `--colab-tts start`, `--voice-lab`, or toggles opt-in preferences in Atrium/Speaker. | Never auto-provision a Colab VM during normal dictation or spoken notifications. |
| **Least-privilege local state** | Tunnel metadata (`ColabTunnelSessionInfo`) is written atomically with `0600` POSIX permissions inside the app's data folder; OAuth tokens stay inside `colab` CLI's own store (`~/.config/colab-cli/`). | Never log, print, or store OAuth tokens or Hugging Face tokens in git or plaintext logs. |
| **SSH key hygiene** | Detect missing or RSA-only `~/.ssh` keys early and surface actionable guidance to create an `ed25519` key or pass `-i`. | `ColabError` surfaces HTTP 400/401/429 diagnostics clearly. |

---

## Component 1: Shared Swift Package (`packages/colab-gpu`)

Conforms to `docs/superpowers/specs/2026-11-20-shared-packages-convention.md`:

- **Bazel target**: `//packages/colab-gpu:ColabGPU` (`target_compatible_with = APPLE_TOOLCHAIN_ONLY`, `visibility = ["//visibility:public"]`; test target `ColabGPUTests`, all internal helpers private).
- **SwiftPM mirror**: `packages/colab-gpu/Package.swift` (`// swift-tools-version: 5.9`, `.macOS(.v14)`).
- **Catalog & docs**: `packages/colab-gpu/catalog-info.yaml` (`spec.type: library`, `spec.owner: platform-team`, `spec.lifecycle: production`, `vitruvian.dev/bazel-target: //packages/colab-gpu:ColabGPU`), `packages/colab-gpu/README.md`, and regenerated `packages/README.md`.
- **Constraints**: Foundation-only (`Foundation`), Swift 5.9/6 strict-concurrency (`Sendable`), zero external Swift dependencies.

### Public API Surface

```swift
// Hardware selection
public enum ColabAccelerator: String, CaseIterable, Codable, Sendable {
    case cpu, t4, l4, g4, a100, h100, v5e1, v6e1
    public var cliFlags: [String]          // e.g. ["--gpu", "t4"] or ["--tpu", "v5e1"] or []
    public var supportsHighMem: Bool       // true for cpu, t4, a100; false for l4, g4, h100, v5e1, v6e1
    public var displayName: String
}

// Process execution abstraction (injectable for tests)
public struct ColabCommandResult: Equatable, Sendable {
    public let exitCode: Int32
    public let stdout: String
    public let stderr: String
}

public protocol ColabProcessHandle: Sendable {
    var isRunning: Bool { get }
    func terminate()
    func waitForExit() async -> Int32
}

public protocol ColabCommandRunning: Sendable {
    func run(
        executable: URL,
        arguments: [String],
        environment: [String: String],
        timeout: TimeInterval?,
        onOutput: (@Sendable (String) -> Void)?
    ) async throws -> ColabCommandResult

    func spawnLongRunning(
        executable: URL,
        arguments: [String],
        environment: [String: String]
    ) throws -> ColabProcessHandle
}

// Typed errors
public enum ColabError: Error, LocalizedError, Equatable, Sendable {
    case cliNotInstalled(searchedPaths: [String]) // Mentions: bazel run //tools/devtool -- install colab
    case notAuthenticated(detail: String)
    case insufficientComputeUnits(balance: Double)
    case sessionCreationFailed(String)
    case commandFailed(command: String, exitCode: Int32, stderr: String)
    case tunnelFailed(String)
    case timedOut(command: String, seconds: TimeInterval)
    case cancelled
    case invalidOutput(String)
}

// CLI wrapper
public struct ColabUsage: Equatable, Sendable {
    public let balanceUnits: Double
    public let usageRateHourly: Double
    public let activeAssignments: Int
}

public struct ColabCLIStatus: Equatable, Sendable {
    public let executableURL: URL
    public let version: String
    public let usage: ColabUsage?
}

public struct ColabCLI: Sendable {
    public static func locate(environment: [String: String] = ProcessInfo.processInfo.environment) -> URL?
    public func status() async throws -> ColabCLIStatus
    public func usage() async throws -> ColabUsage
    public func newSession(name: String, accelerator: ColabAccelerator, highMem: Bool = false) async throws
    public func sessions() async throws -> String
    public func sessionStatus(name: String) async throws -> String
    public func upload(session: String, localPath: URL, remotePath: String) async throws
    public func download(session: String, remotePath: String, localPath: URL) async throws
    public func exec(session: String, scriptFile: URL, env: [String: String] = [:], onOutput: (@Sendable (String) -> Void)? = nil) async throws -> ColabCommandResult
    public func install(session: String, packages: [String]) async throws
    public func stop(session: String) async throws
}
```

### `ColabEphemeralJob`

Runs a single-shot GPU workload (`Scribe` diarization, `Speaker` `--voice-lab`) with deterministic cleanup:

```swift
public struct ColabEphemeralJobSpec: Sendable {
    public let sessionPrefix: String
    public let accelerator: ColabAccelerator
    public let highMem: Bool
    public let uploads: [(local: URL, remote: String)]
    public let pipPackages: [String]
    public let scriptFile: URL
    public let environment: [String: String]
    public let downloads: [(remote: String, local: URL)]
    public let timeout: TimeInterval
}
```

Execution sequence:
1. Generate unique session name `<sessionPrefix>-<8-hex>`.
2. `cli.newSession(name: session, accelerator: spec.accelerator, highMem: spec.highMem)`.
3. Enter guaranteed teardown block: `do { ... } catch { await cleanup(session); throw error }`, plus `withTaskCancellationHandler` so cancellation kills any active child process and calls `Task.detached { try? await cli.stop(session: session) }` before rethrowing `CancellationError`.
4. Upload all `spec.uploads`.
5. If `!spec.pipPackages.isEmpty`, run `cli.install(session: session, packages: spec.pipPackages)`.
6. Run `cli.exec(session: session, scriptFile: spec.scriptFile, env: spec.environment, onOutput: ...)`.
7. Download all `spec.downloads`.
8. Call `cli.stop(session: session)` on clean completion as well.

### `ColabSSHTunnel`

Manages persistent opt-in work sessions (`Speaker` `--colab-tts`):

- `ColabTunnelSessionInfo: Codable, Equatable, Sendable` stores `sessionName`, `accelerator`, `localPort`, `remotePort`, `sshPID`, `startedAt`, `identityPath`.
- Written atomically to `<dataFolder>/colab-tts-session.json` with `FileManager` POSIX permissions `0o600`.
- Startup sequence:
  1. `cli.newSession(name: sessionName, accelerator: accelerator, highMem: highMem)`.
  2. Upload/exec remote bootstrap script that starts the server bound strictly to `127.0.0.1:<remotePort>`.
  3. Pick an ephemeral or requested local port on `127.0.0.1` and spawn `ssh -N` with `ExitOnForwardFailure=yes`, `ServerAliveInterval=30`, `StrictHostKeyChecking=no`, `UserKnownHostsFile=/dev/null`, `LogLevel=ERROR`, `ProxyCommand="<colab> ssh --proxy-mode -s <name>"`, `-L 127.0.0.1:<localPort>:127.0.0.1:<remotePort>`, `root@colab-runtime`.
  4. Poll `http://127.0.0.1:<localPort>/health` until ready (or fail and roll back by killing SSH + `colab stop`).
  5. Persist `ColabTunnelSessionInfo` (`0600`).
- Teardown (`stop()`): sends `SIGTERM` (then `SIGKILL` if needed) to `sshPID` (or active `ColabProcessHandle`), calls `cli.stop(session: sessionName)`, and removes the session file.

---

## Component 2: `//tools/devtool` `uv-tool` Support & `colab` Registration

`tools/devtool` gains `"method": "uv-tool"` (`Method::UvTool`):

1. **Allowlist (`tools/devtool/tools.json`)**:
   ```json
   "colab": {
     "method": "uv-tool",
     "package": "google-colab-cli",
     "bin": "colab",
     "check": ["version"],
     "note": "Official Google Colab CLI (google-colab-cli on PyPI, Python >= 3.12). Used by Vitruvian Scribe, Vitruvian Speaker, and packages/colab-gpu for ephemeral GPU offload."
   }
   ```
   Using `"check": ["version"]` because `colab version` is the real subcommand (`--version` is unsupported by `google-colab-cli`).
2. **Copy classification**: `Origin::UvTool(PathBuf)` matches binaries whose canonical path lives under `/uv/tools/<package>/` (handling PEP 503 `-`/`_` normalization).
3. **Version discovery**:
   - Installed version from `uv tool list` (`parse_uv_tool_list`, also used as `package_version` when a `uv-tool` binary on `PATH` is broken).
   - Latest PyPI version from `https://pypi.org/pypi/<package>/json` via `curl -fsSL` (`info.version`), skipped when `--version X` is pinned.
4. **Install / Upgrade / Repair**:
   - Child commands run with `HOME` as `current_dir` (consistent with `npm` and `brew`).
   - Never runs `uv tool uninstall`.
   - Fresh install: `uv tool install <package>` (or `<package>==<version>` when pinned; `--force` added if already present in `uv tool list`).
   - Upgrade: `uv tool install --upgrade <package>` (or `--force <package>==<version>` when pinned).
   - Broken copy or `--force`: `uv tool install --force --upgrade <package>` (or `--force <package>==<version>` when pinned).
   - Respects `--dry-run`, printing commands without executing state-changing steps.
   - Post-install verification re-runs `<bin> <check...>` on both the uv-installed binary (if reported by `uv tool list --show-paths`) and the first copy on `PATH`.

---

## Component 3: Vitruvian Scribe Batch Diarization Offload

### Motivation

`apps/extensions/atrium/vitruvian-scribe` uses `transcribe-cpp` for fast, private, local push-to-talk dictation. Long recorded meetings and multi-speaker audio files need speaker diarization (WhisperX alignment + `pyannote/speaker-diarization-3.1`), which exceeds CPU comfort and requires CUDA PyTorch + Hugging Face weights.

### CLI & Atrium Surface

- **CLI flag**: `vitruvian-scribe --transcribe-colab <audio-file> [--gpu t4|l4|a100] [--language <code>] [--min-speakers N] [--max-speakers N] [--out <path>]`
  - Explicit opt-in only; never triggered by normal hotkey dictation.
  - Supports common audio containers (`.wav`, `.m4a`, `.mp3`, `.flac`, `.ogg`) converted/resampled locally or via `ffmpeg` on the Colab runtime.
- **Atrium preferences (`ScribePreferences`)**:
  - `colabOffloadEnabled: Bool = false` (gates UI affordance)
  - `colabAccelerator: ColabAccelerator = .t4`
  - `colabOutputFormat: String = "markdown"` (`markdown` | `json` | `text`)
  - Hugging Face token for gated `pyannote` models stored in macOS Keychain (read at job launch and passed to remote process env, never persisted to `ScribePreferences` JSON or logged).
- **Atrium panel & state (`ScribeTool`, `ScribeState`, `Pages.swift`)**:
  - Add runnable command `transcribe-colab` (shown only when `colabOffloadEnabled == true`).
  - Add `ScribeState.offloadingColab(stage: String, progress: Double)` displaying current lifecycle stage (`Allocating T4 GPU`, `Uploading audio`, `Transcribing & diarizing`, `Downloading transcript`, `Stopping VM`) and a Cancel action that cancels the Swift `Task` (triggering guaranteed `colab stop`).

### Execution & SQLite History Import

1. Validate local audio file exists and `ColabCLI.locate()` finds `colab` (otherwise show actionable `ColabError.cliNotInstalled` notice pointing to `bazel run //tools/devtool -- install colab`).
2. Construct `ColabEphemeralJob` with embedded Python runner (`whisperx_diarize.py`):
   - Installs pinned `whisperx` / `pyannote.audio` packages (or uses pre-installed torch + `whisperx` on Colab runtime).
   - Loads `faster-whisper` (`large-v3` or user-selected tier) + `whisperx.align` + `pyannote` diarization pipeline on `cuda`.
   - Writes structured JSON (`segments: [{start, end, speaker, text}]`, `language`, `duration_ms`, `model`) and formatted Markdown speaker transcript to `/content/out/transcript.json`.
3. Download `/content/out/transcript.json` locally.
4. Import into `SQLiteHistoryStore` (`history.sqlite`, `transcripts` table) with `modelID = "colab-whisperx-<accelerator>"`, `durationMs`, and speaker-attributed text, plus copy/save to `--out` or clipboard per user preference.
5. `ColabEphemeralJob` calls `colab stop` in `defer` regardless of success, failure, or cancellation.

---

## Component 4: Vitruvian Speaker Remote Work-Session TTS & Offline Voice Lab

### 4A. Opt-In Remote Work-Session TTS (`--colab-tts`)

#### Problem Solved

In `apps/desktop/vitruvian-speaker/Sources/VitruvianSpeakerCore/AIVoice.swift`, `AIVoicePlatform.isSupported` checks `hw.optional.arm64` because local `mlx-audio` only runs on Apple Silicon. Intel Macs are permanently locked out of Qwen3-TTS, and Apple Silicon laptops on battery may prefer offloading heavy voice synthesis during active work sessions.

#### CLI Commands

- `VitruvianSpeaker --colab-tts start [--gpu t4|l4|a100] [--port <localPort>]`
- `VitruvianSpeaker --colab-tts status`
- `VitruvianSpeaker --colab-tts stop`

#### Architecture

1. **Remote CUDA TTS server**:
   - Runs inside the Colab VM via `ColabSSHTunnel`, bound strictly to `127.0.0.1:<remotePort>` (default `18765`).
   - Loads Qwen3-TTS (`1.7B-CustomVoice`, `1.7B-Base`, `1.7B-VoiceDesign` in `bfloat16`/`float16` on CUDA) and exposes the exact HTTP/1.1 endpoints expected by `VitruvianSpeakerCore`:
     - `GET /health` -> `200 {"status":"ok","device":"cuda","gpu":"..."}`
     - `POST /tts/stream` -> chunked 24 kHz 16-bit signed little-endian mono PCM (`AIVoiceAudio` format)
     - `POST /voices/design` -> generated reference WAV + metadata
     - `POST /voices/clone` -> cloned voice validation/synthesis
2. **Loopback TCP HTTP/1.1 transport (`LoopbackTCPHTTP`)**:
   - In `AIVoiceTransport.swift`, `UnixSocketHTTP` implements `AIVoiceHTTP` and `AIVoiceStreaming` over `AF_UNIX`, reusing `AIVoiceHTTPParser` and `AIVoiceAudioStream`.
   - Extract the shared HTTP/1.1 read/write loop (or parameterize the socket connector) so `LoopbackTCPHTTP` connects to `127.0.0.1:<localPort>` (`AF_INET`, loopback address strictly enforced, rejecting non-loopback hosts) and implements the exact same `AIVoiceHTTP` and `AIVoiceStreaming` protocols!
   - This lets `AIVoiceSpeaker` stream 24 kHz PCM chunks directly into `EnginePCMPlayer` with identical pacing (`AIVoicePacing`) and `SpokenClipRecorder` capture.
3. **Intel Mac Unlock & Graceful Fallback**:
   - Introduce `AIVoiceExecutionTarget`: `.localMLX` vs `.colabTunnel(ColabTunnelSessionInfo)`.
   - On Intel Macs (`!AIVoicePlatform.isSupported`), if an active, healthy `colab-tts-session.json` tunnel exists, `AIVoiceSpeaker` uses `LoopbackTCPHTTP` instead of failing platform check, unlocking full Qwen3-TTS voices on Intel hardware!
   - If the tunnel is stopped, unreachable, times out (`firstAudioTimeout`), or `colab` session expires, `AIVoiceSpeaker` throws `AIVoiceError`, `Announcer` logs the fallback reason, and speech falls back seamlessly to local MLX (if Apple Silicon + enabled) or Apple system voice (`NSSpeechSynthesizer` / `say`) so no notification is ever dropped.
4. **Session Persistence & Teardown**:
   - `colab-tts-session.json` stored in Speaker's data folder with `0600` permissions.
   - `--colab-tts stop` kills the SSH tunnel process, executes `colab stop -s <name>`, and removes `colab-tts-session.json`.

### 4B. Offline Voice Lab (`--voice-lab`)

#### Motivation

`VitruvianSpeaker` already includes `--sounded-wrong`, which saves problematic announcements into `spoken-clips/flagged` (`SpokenClipStore`). Testing prompt phrasing, speed, model revisions, or voice-design descriptions one-by-one locally is slow and unsystematic.

#### CLI Commands

- `VitruvianSpeaker --voice-lab eval [--flagged-dir <path>] [--out-dir <path>] [--gpu t4|l4] [--variants <json>]`
- `VitruvianSpeaker --voice-lab design "<name>" "<description>" [--gpu t4|l4] [--save]`
- `VitruvianSpeaker --voice-lab clone "<name>" <audio-file> "<transcript>" [--gpu t4|l4] [--save]`

#### Behavior

1. **`eval`**:
   - Reads flagged clips and metadata (text, voice ID, speed, original WAV) from `spoken-clips/flagged` (capped or filtered by optional `--limit`).
   - Runs an ephemeral `ColabEphemeralJob` on T4/L4 GPU that synthesizes candidate variants for each flagged prompt/voice.
   - Computes objective metrics per clip (duration vs expected pacing, silence ratio, peak amplitude / clipping detection, optional Whisper ASR round-trip word-error check against target text).
   - Downloads candidate WAVs to `<out-dir>/clips/` and writes:
     - `<out-dir>/report.json`: machine-readable metrics and artifact paths.
     - `<out-dir>/report.html`: self-contained HTML report with side-by-side `<audio controls>` players (original flagged clip vs candidate variants), transcript text, and metric deltas.
2. **`design` and `clone`**:
   - Validates inputs locally (including `AIVoiceClip.referenceWAV(from:)` 3-20s validation for `clone`).
   - Runs `ColabEphemeralJob` on Colab GPU to synthesize the reference sample (`AIVoiceCommand.referenceSentence` for `design`) or test synthesis (`clone`).
   - When `--save` is passed, stores the resulting voice entry and reference clip in `AIVoiceStore` using the same layout as local `--ai-voice-design` / `--ai-voice-clone`.

---

## Rollout Plan

Work lands as five scoped pull requests so each component satisfies `release-scope` and can be reviewed and tested independently:

| PR | Scope | Key Deliverables |
|---|---|---|
| **PR 1** (this spec + devtool) | `docs/superpowers/specs/2026-12-08-colab-gpu-offload.md`, `tools/devtool/**` | Architecture spec; `uv-tool` method + `colab` registration in `//tools/devtool` with fake `uv`/`colab`/`curl` tests. |
| **PR 2** | `packages/colab-gpu/**`, `packages/README.md` | Shared `ColabGPU` Swift package (`ColabAccelerator`, `ColabCLI`, `ColabCommandRunner`, `ColabError`, `ColabEphemeralJob`, `ColabSSHTunnel`), unit tests, catalog metadata. |
| **PR 3** | `apps/extensions/atrium/vitruvian-scribe/**` | `--transcribe-colab`, WhisperX/pyannote offload script, `SQLiteHistoryStore` import, Atrium preferences/commands/panel state, unit tests. |
| **PR 4** | `apps/desktop/vitruvian-speaker/**` | `--colab-tts start\|stop\|status`, `LoopbackTCPHTTP` transport, CUDA TTS server script, Intel Mac unlock + fallback, unit tests. |
| **PR 5** | `apps/desktop/vitruvian-speaker/**` | `--voice-lab eval\|design\|clone`, flagged-clip regression runner, HTML/JSON side-by-side report generator, unit tests. |

## Verification Strategy

- **PR 1**: `bazel test //tools/devtool/... //tools/conformance/...` with fake `uv`, `curl`, and `colab` binaries on scratch `PATH`/`HOME`.
- **PR 2**: `bazel test --config=macos-app //packages/colab-gpu:ColabGPUTests`, `swift test`, and `bazel test //tools/packages-index/... //tools/conformance/...` using mock `ColabCommandRunning` (verifying `colab stop` on failure and `Task` cancellation, `0600` session file permissions, and SSH `ProxyCommand` args).
- **PR 3**: `bazel test --config=macos-app //apps/extensions/atrium/vitruvian-scribe/...` with mock `ColabCommandRunning` and temporary `SQLiteHistoryStore`.
- **PR 4 & 5**: `bazel test --config=macos-app //apps/desktop/vitruvian-speaker/...` verifying `LoopbackTCPHTTP` loopback enforcement and streaming parser parity, Intel fallback behavior, `--colab-tts` lifecycle, and `--voice-lab` HTML/JSON report generation.
