# Vitruvianspeakercore

## Overview
Component package providing implementation for `apps/desktop/vitruvian-speaker/Sources/VitruvianSpeakerCore`.

## Interface
- `[AgentHooks.swift:AntigravityHook]`
- `[AgentHooks.swift:OpenCodeHook]`
- `[CodexHook.swift:CodexHook]`
- `[CodexHooksFile.swift:CodexHooksFile]`
- `[AgentIntegration.swift:CodingAgent]`
- `[AgentIntegration.swift:AgentIntegration]`
- `[AgentIntegration.swift:LoginItem]`
- `[AgentPlugins.swift:AgentPlugins]`
- `[AnnouncementStylist.swift:AnnouncementStyling]`
- `[AnnouncementStylist.swift:StyleRewriting]`
- `[AnnouncementStylist.swift:StyleRewriteError]`
- `[AnnouncementStylist.swift:AnnouncementStylist]`
- `[AnnouncementStylist.swift:GeminiStyleRewriter]`
- `[AnnouncementStylist.swift:GeminiAPI]`
- `[AnnouncementStylist.swift:GeminiAPIError]`
- `[AnnouncementStylist.swift:AppleStyleRewriter]`
- `[AnnouncementStylist.swift:OMLXStyleRewriter]`
- `[AnnouncementStylist.swift:OMLXAPIError]`
- `[ListeningFidelity.swift:ListeningFidelity]`
- `[AIVoice.swift:AIVoicePlatform]` — which Macs run the AI voice (Apple silicon)
- `[AIVoice.swift:AIVoiceModel]`, `[AIVoice.swift:AIVoiceStock]`, `[AIVoice.swift:AIVoiceRequest]` — the models, stock voices and server requests
- `[AIVoiceStore.swift:AIVoiceStore]` — saved AI voices, `ai-voices/<id>/`
- `[AIVoiceClip.swift:AIVoiceClip]` — reference clips: 24 kHz mono, 3 to 20 seconds
- `[AIVoiceRuntime.swift:AIVoiceRuntime]`, `[AIVoiceRuntime.swift:AIVoiceInstaller]`, `[AIVoiceRuntime.swift:AIVoiceUV]` — the private Python environment and its server, as any process sees them
- `[AIVoiceSupervisor.swift:AIVoiceSupervisor]` — the process that owns the server and stops it when idle
- `[AIVoiceSpeaker.swift:AIVoiceSpeaker]` — speaking in the AI voice, streamed as it is made
- `[AIVoiceCommands.swift:AIVoiceCommand]` — the `--ai-voice-*` flags
- `[AIVoiceTransport.swift:UnixSocketHTTP]` — HTTP over the server's Unix socket
- `[AIVoiceLauncher.swift:AIVoiceLauncher]` — the Python program that serves mlx-audio on that socket
- `[AIVoiceLock.swift:AIVoiceLock]` — the hashed package lock, a copy of `Resources/ai-voice/requirements.lock`
- `[Announcer.swift:OutputStatus]`
- `[Announcer.swift:AnnounceOutcome]`
- `[Announcer.swift:HomeBroadcasting]`
- `[Announcer.swift:LocalSpeaking]`
- `[Announcer.swift:MediaPausing]`
- `[Announcer.swift:SharedMediaPause]`

## Invariants
- [MainThreadLoop.swift:36]: `precondition(Thread.isMainThread, "MainThreadLoop.run() must be called on the...`

## Side Effects
- [AgentPlugins.swift:102]: `import { spawn } from "node:child_process"`
- [AgentPlugins.swift:123]: `const child = spawn(PROGRAM, ["\(OpenCodeHook.argument)"], {`
- [AnnouncementStylist.swift:216]: `public init(send: @escaping Send = { try await URLSession.shared.data(for: $0...`
- [AnnouncementStylist.swift:265]: `guard let http = response as? HTTPURLResponse else { return }`
- [AnnouncementStylist.swift:266]: `guard (200..<300).contains(http.statusCode) else {`
- [Announcer.swift:143]: `session === URLSession.shared ? AnnouncementTiming.seconds(for: text, extra: ...`
- [AIVoiceRuntime.swift]: installs Python packages with uv into `<data>/ai-voice-runtime`, and may download uv from GitHub (checked against a pinned SHA-256 first)
- [AIVoiceSupervisor.swift]: runs mlx-audio's server on a Unix socket in a 0700 folder (no TCP port), one model loaded at a time; the first use of each model downloads about 3.5 GB into the Hugging Face cache, at a pinned revision
- [AIVoiceSpeaker.swift]: plays audio on this Mac through `AVAudioEngine`
- [CastSpeaker.swift:34]: `//   3. serve the WAV from memory on a one-off HTTP URL on this Mac, at the`
- [CastSpeaker.swift:454]: `/// A one-off HTTP server for one WAV, at one unguessable path, on every`
- [CastSpeaker.swift:459]: `private let queue = DispatchQueue(label: "com.vitruviansoftware.speaker.c...`
- [ChatApp.swift:48]: `/// App Transport Security refuses plain HTTP to an address written as`

## Verification
- Run: `bazel test //apps/desktop/vitruvian-speaker/Sources/VitruvianSpeakerCore/...`
