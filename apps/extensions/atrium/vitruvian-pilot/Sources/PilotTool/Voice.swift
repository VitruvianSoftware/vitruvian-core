// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

// Push-to-talk, with Vitruvian Scribe's offline dictation: 16 kHz capture
// through Atrium's microphone grant, Silero VAD, and transcribe.cpp in a
// worker process (`bin/tool --transcribe-worker`), with the speech models
// Scribe uses (Hugging Face's shared cache first). Press Talk to listen,
// press it again to send what was said as the task.

import CoreGraphics
import Foundation
import FreefallClient
import PilotToolCore
import ScribeToolCore

/// `bin/tool --transcribe-worker`: Scribe's worker loop, in this process.
func runTranscribeWorker() -> Int32 {
    TranscribeWorker().run()
}

final class PilotVoice: @unchecked Sendable {
    /// Main thread only.
    private(set) var phase: AgentVoice = .idle
    /// Called on the main thread when the phase changes, with an error to show.
    var changed: (AgentVoice, String?) -> Void = { _, _ in }
    /// Called on the main thread with what was said and the pointer captured when Talk started.
    var heard: (String, CGPoint?) -> Void = { _, _ in }
    /// The language you speak (Pilot's settings; nil: detect it).
    var language: String?
    /// Global cursor position captured the moment Talk began listening (main thread only).
    private var capturedPointer: CGPoint?

    private let capture = AVAudioEngineAudioCapture()
    private let resolver: ModelResolver
    private let catalog: ModelCatalog
    private let engine: WorkerClient
    private let queue = DispatchQueue(label: "vitruvian-pilot.voice")

    /// `dataFolder`: the tool's data folder (runtime, downloaded models);
    /// `bundleRoot`: the folder holding `upstream/` with Scribe's catalog
    /// and VAD weights (`voice/` in Pilot's folder).
    init(dataFolder: URL, bundleRoot: URL) {
        resolver = ModelResolver(dataFolder: dataFolder, bundleRoot: bundleRoot)
        catalog = (try? ModelCatalog.load(from: resolver.catalogURL)) ?? ModelCatalog(models: [])
        engine = WorkerClient(provisioner: RuntimeProvisioner(dataFolder: dataFolder))
    }

    /// The model to transcribe with: Scribe's default when it is on this
    /// Mac, else the first model of the catalog that is.
    func modelPath() -> String? {
        let preferred = catalog.model(id: ModelCatalog.defaultModelID).map { [$0] } ?? []
        for model in preferred + catalog.models {
            if let resolved = resolver.resolve(model) { return resolved.url.path }
        }
        return nil
    }

    /// Talk: listen when idle, send when listening. Main thread.
    func toggle() {
        switch phase {
        case .idle: start()
        case .listening: stop()
        case .transcribing: break
        }
    }

    private func set(_ p: AgentVoice, _ error: String? = nil) {
        phase = p
        changed(p, error)
    }

    private func start() {
        let permission = capture.microphonePermission()
        if permission == .denied || permission == .restricted {
            return set(.idle, "Pilot needs Microphone for Vitruvian Atrium: allow it in System Settings, Privacy & Security, Microphone.")
        }
        guard let model = modelPath() else {
            return set(.idle, "No speech model on this Mac yet: download one in Vitruvian Scribe, and Pilot uses it too.")
        }
        do {
            _ = try capture.startCapture(deviceUID: nil) { _ in }
        } catch {
            return set(.idle, "Pilot could not start the microphone: \(error.localizedDescription)")
        }
        // Snapshot the pointer at the exact moment Talk starts so spoken
        // instant commands ("click", "scroll here") act where you were pointing.
        capturedPointer = Displays.pointer
        set(.listening)
        // Warm the worker while you speak, so the answer comes sooner.
        let eng = engine
        queue.async {
            _ = try? eng.ensureRuntime { _ in }
            _ = try? eng.loadModel(modelPath: model)
        }
    }

    private func stop() {
        let samples = capture.stopCapture()
        guard !samples.isEmpty, let model = modelPath() else {
            return set(.idle, "Pilot heard nothing.")
        }
        set(.transcribing)
        let eng = engine
        let vad = resolver.vadModelURL.path
        let language = self.language
        queue.async { [weak self] in
            let result: Result<String, Error> = Result {
                _ = try eng.ensureRuntime { _ in }
                let raw = try eng.transcribeBatch(modelPath: model, pcm: samples, language: language,
                                                  useVad: true, vadModelPath: vad)
                return TextPostProcessor.clean(raw, removeFillerWords: true)
            }
            DispatchQueue.main.async {
                guard let self else { return }
                let pointer = self.capturedPointer
                self.capturedPointer = nil
                switch result {
                case .success(let text) where !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty:
                    self.set(.idle)
                    self.heard(text, pointer)
                case .success:
                    self.set(.idle, "Pilot heard nothing.")
                case .failure(let error):
                    self.set(.idle, "Pilot could not transcribe: \(error.localizedDescription)")
                }
            }
        }
    }

    /// Ends the worker process.
    func shutdown() {
        capture.cancelCapture()
        engine.shutdown()
    }
}
