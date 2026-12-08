# ColabGPU

## What it gives you

A Foundation-only Swift library (`ColabGPU`) for macOS apps and CLIs that offload compute workloads to Google Colab runtimes via Google's official `google-colab-cli` (`colab`). It provides typed accelerator selection (`ColabAccelerator`), executable discovery and typed CLI wrappers (`ColabCLI`), guaranteed-teardown batch job execution (`ColabEphemeralJob`), and opt-in loopback-only `ssh -N` tunnel management over `colab ssh --proxy-mode` (`ColabSSHTunnel`) with `0600` session metadata persistence.

## When to use it

- Offloading batch ML/GPU tasks (such as audio transcription/diarization in Vitruvian Scribe or offline model evaluation) to an ephemeral Colab VM that is guaranteed to stop on completion, error, or Swift `Task` cancellation.
- Establishing an explicit, opt-in `127.0.0.1` loopback port forward to a Colab runtime (such as remote neural TTS in Vitruvian Speaker) using OpenSSH and Google's official `colab ssh --proxy-mode` WebSocket bridge.

## When not to use it

- Never use this package with unofficial tunneling tools (`ngrok`, `colab-ssh`, `localtunnel`, or custom WebSocket proxies). It intentionally delegates all authentication and runtime allocation to the official `colab` CLI.
- Do not use it on Linux or iOS: it uses `Foundation.Process` and `APPLE_TOOLCHAIN_ONLY` for macOS 14+.
- Do not silently send user audio, text, or files to Colab without explicit user opt-in.

## Example

```swift
import ColabGPU

let cli = ColabCLI()
let status = try await cli.status()
print("Colab CLI \(status.version), balance: \(status.usage?.currentBalance ?? 0)")

let job = ColabEphemeralJob(cli: cli)
let result = try await job.run(
    ColabEphemeralJobConfig(
        sessionNamePrefix: "scribe-batch",
        accelerator: .t4,
        uploads: [ColabFileTransfer(localPath: "/tmp/audio.wav", remotePath: "audio.wav")],
        scriptPath: "/path/to/transcribe.py",
        downloads: [ColabFileTransfer(localPath: "/tmp/transcript.json", remotePath: "transcript.json")]
    )
)
print(result.stdout)
```

## Depend on it

`//packages/colab-gpu:ColabGPU`

Both `BUILD` (Bazel) and `Package.swift` (SwiftPM, `swift-tools-version: 5.9`) define identical `ColabGPU` and `ColabGPUTests` targets.

## Constraints

- Apple/macOS toolchain only (`APPLE_TOOLCHAIN_ONLY`, macOS 14+); build with `--config=macos-app`.
- `Foundation`-only with zero third-party dependencies.
- Swift 5.9+ and Swift 6 strict concurrency (`Sendable`) clean.
- Loopback-only SSH forwarding (`127.0.0.1`) via `colab ssh -s <name> --proxy-mode`; session state files are written with owner-only `0600` permissions.
