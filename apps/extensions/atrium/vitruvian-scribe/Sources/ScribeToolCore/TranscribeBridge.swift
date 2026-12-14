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

import CTranscribe
#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif
import Foundation

public enum TranscribeBridgeError: Error, LocalizedError, Equatable, Sendable {
    case dlopenFailed(String)
    case missingSymbol(String)
    case backendInitFailed(Int32, String)
    case modelLoadFailed(Int32, String)
    case sessionInitFailed(Int32, String)
    case transcribeFailed(Int32, String)
    case streamUnsupported
    case vadFailed(Int32, String)
    case invalidWAV(String)

    public var errorDescription: String? {
        switch self {
        case .dlopenFailed(let msg): return "Failed to load libtranscribe.dylib: \(msg)"
        case .missingSymbol(let name): return "libtranscribe.dylib missing symbol \(name)"
        case .backendInitFailed(let code, let msg): return "Backend init failed (\(code)): \(msg)"
        case .modelLoadFailed(let code, let msg): return "Model load failed (\(code)): \(msg)"
        case .sessionInitFailed(let code, let msg): return "Session init failed (\(code)): \(msg)"
        case .transcribeFailed(let code, let msg): return "Transcription failed (\(code)): \(msg)"
        case .streamUnsupported: return "Loaded model does not support streaming"
        case .vadFailed(let code, let msg): return "Silero VAD failed (\(code)): \(msg)"
        case .invalidWAV(let msg): return "Invalid WAV file: \(msg)"
        }
    }
}

public struct LoadedModelInfo: Codable, Equatable, Sendable {
    public let path: String
    public let architecture: String
    public let variant: String
    public let backend: String
    public let supportsStreaming: Bool
    public let supportsLanguageDetect: Bool
    public let languages: [String]

    public init(path: String, architecture: String, variant: String, backend: String,
                supportsStreaming: Bool, supportsLanguageDetect: Bool, languages: [String]) {
        self.path = path
        self.architecture = architecture
        self.variant = variant
        self.backend = backend
        self.supportsStreaming = supportsStreaming
        self.supportsLanguageDetect = supportsLanguageDetect
        self.languages = languages
    }
}

/// Dynamic `dlopen`/`dlsym` loader and C ABI bridge for `libtranscribe.dylib` v0.6.0.
///
/// Only instantiated inside the isolated `--transcribe-worker` process or `--transcribe-wav` CLI
/// so native driver/GGML crashes can never bring down the Atrium Protocol 2 tool process.
public final class TranscribeBridge: @unchecked Sendable {
    // C function pointer types matching third_party/transcribe-cpp/include/transcribe.h & vad.h.
    private typealias FnStatusString = @convention(c) (Int32) -> UnsafePointer<CChar>?
    private typealias FnVersion = @convention(c) () -> UnsafePointer<CChar>?
    private typealias FnInitBackends = @convention(c) (UnsafePointer<CChar>?) -> transcribe_status
    private typealias FnModelLoadParamsInit = @convention(c) (UnsafeMutablePointer<transcribe_model_load_params>?) -> Void
    private typealias FnSessionParamsInit = @convention(c) (UnsafeMutablePointer<transcribe_session_params>?) -> Void
    private typealias FnRunParamsInit = @convention(c) (UnsafeMutablePointer<transcribe_run_params>?) -> Void
    private typealias FnCapabilitiesInit = @convention(c) (UnsafeMutablePointer<transcribe_capabilities>?) -> Void
    private typealias FnStreamParamsInit = @convention(c) (UnsafeMutablePointer<transcribe_stream_params>?) -> Void
    private typealias FnStreamUpdateInit = @convention(c) (UnsafeMutablePointer<transcribe_stream_update>?) -> Void
    private typealias FnStreamTextInit = @convention(c) (UnsafeMutablePointer<transcribe_stream_text>?) -> Void

    private typealias FnModelLoadFile = @convention(c) (
        UnsafePointer<CChar>?,
        UnsafePointer<transcribe_model_load_params>?,
        UnsafeMutablePointer<OpaquePointer?>?
    ) -> transcribe_status
    private typealias FnModelFree = @convention(c) (OpaquePointer?) -> Void
    private typealias FnModelGetCaps = @convention(c) (OpaquePointer?, UnsafeMutablePointer<transcribe_capabilities>?) -> transcribe_status
    private typealias FnModelStr = @convention(c) (OpaquePointer?) -> UnsafePointer<CChar>?

    private typealias FnSessionInit = @convention(c) (
        OpaquePointer?,
        UnsafePointer<transcribe_session_params>?,
        UnsafeMutablePointer<OpaquePointer?>?
    ) -> transcribe_status
    private typealias FnSessionFree = @convention(c) (OpaquePointer?) -> Void
    private typealias FnRun = @convention(c) (
        OpaquePointer?,
        UnsafePointer<Float>?,
        Int32,
        UnsafePointer<transcribe_run_params>?
    ) -> transcribe_status
    private typealias FnFullText = @convention(c) (OpaquePointer?) -> UnsafePointer<CChar>?

    private typealias FnStreamBegin = @convention(c) (
        OpaquePointer?,
        UnsafePointer<transcribe_run_params>?,
        UnsafePointer<transcribe_stream_params>?
    ) -> transcribe_status
    private typealias FnStreamFeed = @convention(c) (
        OpaquePointer?,
        UnsafePointer<Float>?,
        Int32,
        UnsafeMutablePointer<transcribe_stream_update>?
    ) -> transcribe_status
    private typealias FnStreamFinalize = @convention(c) (
        OpaquePointer?,
        UnsafeMutablePointer<transcribe_stream_update>?
    ) -> transcribe_status
    private typealias FnStreamReset = @convention(c) (OpaquePointer?) -> Void
    private typealias FnStreamGetText = @convention(c) (
        OpaquePointer?,
        UnsafeMutablePointer<transcribe_stream_text>?
    ) -> transcribe_status

    private typealias FnVadParamsInit = @convention(c) (UnsafeMutablePointer<transcribe_vad_params>?) -> Void
    private typealias FnVadResultInit = @convention(c) (UnsafeMutablePointer<transcribe_vad_result>?) -> Void
    private typealias FnVadSegmentInit = @convention(c) (UnsafeMutablePointer<transcribe_vad_segment>?) -> Void
    private typealias FnVadSessionInit = @convention(c) (
        OpaquePointer?,
        UnsafePointer<transcribe_vad_session_params>?,
        UnsafeMutablePointer<OpaquePointer?>?
    ) -> transcribe_status
    private typealias FnVadSessionFree = @convention(c) (OpaquePointer?) -> Void
    private typealias FnVadRun = @convention(c) (
        OpaquePointer?,
        UnsafePointer<Float>?,
        Int32,
        UnsafePointer<transcribe_vad_params>?
    ) -> transcribe_status
    private typealias FnVadGetResult = @convention(c) (
        OpaquePointer?,
        UnsafeMutablePointer<transcribe_vad_result>?
    ) -> transcribe_status
    private typealias FnVadGetSegment = @convention(c) (
        OpaquePointer?,
        Int32,
        UnsafeMutablePointer<transcribe_vad_segment>?
    ) -> transcribe_status

    // Diarization (include/transcribe/diarize.h): who spoke when.
    private typealias FnDiarizeSessionInit = @convention(c) (
        OpaquePointer?,
        UnsafePointer<transcribe_diarize_session_params>?,
        UnsafeMutablePointer<OpaquePointer?>?
    ) -> transcribe_status
    private typealias FnDiarizeSessionFree = @convention(c) (OpaquePointer?) -> Void
    private typealias FnDiarizeRun = @convention(c) (
        OpaquePointer?,
        UnsafePointer<Float>?,
        Int32,
        UnsafePointer<transcribe_diarize_params>?
    ) -> transcribe_status
    private typealias FnDiarizeNSegments = @convention(c) (OpaquePointer?) -> Int32
    private typealias FnDiarizeGetSegment = @convention(c) (
        OpaquePointer?,
        Int32,
        UnsafeMutablePointer<transcribe_speaker_segment>?
    ) -> transcribe_status
    private typealias FnSpeakerSegmentInit = @convention(c) (UnsafeMutablePointer<transcribe_speaker_segment>?) -> Void

    private let handle: UnsafeMutableRawPointer
    private let fnStatusString: FnStatusString
    private let fnVersion: FnVersion
    private let fnInitBackends: FnInitBackends
    private let fnModelLoadParamsInit: FnModelLoadParamsInit
    private let fnSessionParamsInit: FnSessionParamsInit
    private let fnRunParamsInit: FnRunParamsInit
    private let fnCapabilitiesInit: FnCapabilitiesInit
    private let fnStreamParamsInit: FnStreamParamsInit
    private let fnStreamUpdateInit: FnStreamUpdateInit
    private let fnStreamTextInit: FnStreamTextInit
    private let fnModelLoadFile: FnModelLoadFile
    private let fnModelFree: FnModelFree
    private let fnModelGetCaps: FnModelGetCaps
    private let fnModelArch: FnModelStr
    private let fnModelVariant: FnModelStr
    private let fnModelBackend: FnModelStr
    private let fnSessionInit: FnSessionInit
    private let fnSessionFree: FnSessionFree
    private let fnRun: FnRun
    private let fnFullText: FnFullText
    private let fnStreamBegin: FnStreamBegin
    private let fnStreamFeed: FnStreamFeed
    private let fnStreamFinalize: FnStreamFinalize
    private let fnStreamReset: FnStreamReset
    private let fnStreamGetText: FnStreamGetText

    private let fnVadParamsInit: FnVadParamsInit?
    private let fnVadResultInit: FnVadResultInit?
    private let fnVadSegmentInit: FnVadSegmentInit?
    private let fnVadSessionInit: FnVadSessionInit?
    private let fnVadSessionFree: FnVadSessionFree?
    private let fnVadRun: FnVadRun?
    private let fnVadGetResult: FnVadGetResult?
    private let fnVadGetSegment: FnVadGetSegment?

    private let fnDiarizeSessionInit: FnDiarizeSessionInit?
    private let fnDiarizeSessionFree: FnDiarizeSessionFree?
    private let fnDiarizeRun: FnDiarizeRun?
    private let fnDiarizeNSegments: FnDiarizeNSegments?
    private let fnDiarizeGetSegment: FnDiarizeGetSegment?
    private let fnSpeakerSegmentInit: FnSpeakerSegmentInit?

    private var asrModel: OpaquePointer?
    private var asrSession: OpaquePointer?
    private var loadedInfo: LoadedModelInfo?
    private var vadModel: OpaquePointer?
    private var vadSession: OpaquePointer?
    private var vadPath: String?
    private var diarModel: OpaquePointer?
    private var diarSession: OpaquePointer?
    private var diarPath: String?

    public init(libraryURL: URL) throws {
        guard let h = dlopen(libraryURL.path, RTLD_NOW | RTLD_LOCAL) else {
            let err = dlerror().map { String(cString: $0) } ?? "unknown dlopen error"
            throw TranscribeBridgeError.dlopenFailed(err)
        }
        self.handle = h

        func sym<T>(_ name: String, as type: T.Type) throws -> T {
            guard let ptr = dlsym(h, name) else {
                throw TranscribeBridgeError.missingSymbol(name)
            }
            return unsafeBitCast(ptr, to: T.self)
        }
        func optSym<T>(_ name: String, as type: T.Type) -> T? {
            guard let ptr = dlsym(h, name) else { return nil }
            return unsafeBitCast(ptr, to: T.self)
        }

        fnStatusString = try sym("transcribe_status_string", as: FnStatusString.self)
        fnVersion = try sym("transcribe_version", as: FnVersion.self)
        fnInitBackends = try sym("transcribe_init_backends", as: FnInitBackends.self)
        fnModelLoadParamsInit = try sym("transcribe_model_load_params_init", as: FnModelLoadParamsInit.self)
        fnSessionParamsInit = try sym("transcribe_session_params_init", as: FnSessionParamsInit.self)
        fnRunParamsInit = try sym("transcribe_run_params_init", as: FnRunParamsInit.self)
        fnCapabilitiesInit = try sym("transcribe_capabilities_init", as: FnCapabilitiesInit.self)
        fnStreamParamsInit = try sym("transcribe_stream_params_init", as: FnStreamParamsInit.self)
        fnStreamUpdateInit = try sym("transcribe_stream_update_init", as: FnStreamUpdateInit.self)
        fnStreamTextInit = try sym("transcribe_stream_text_init", as: FnStreamTextInit.self)
        fnModelLoadFile = try sym("transcribe_model_load_file", as: FnModelLoadFile.self)
        fnModelFree = try sym("transcribe_model_free", as: FnModelFree.self)
        fnModelGetCaps = try sym("transcribe_model_get_capabilities", as: FnModelGetCaps.self)
        fnModelArch = try sym("transcribe_model_arch_string", as: FnModelStr.self)
        fnModelVariant = try sym("transcribe_model_variant_string", as: FnModelStr.self)
        fnModelBackend = try sym("transcribe_model_backend", as: FnModelStr.self)
        fnSessionInit = try sym("transcribe_session_init", as: FnSessionInit.self)
        fnSessionFree = try sym("transcribe_session_free", as: FnSessionFree.self)
        fnRun = try sym("transcribe_run", as: FnRun.self)
        fnFullText = try sym("transcribe_full_text", as: FnFullText.self)
        fnStreamBegin = try sym("transcribe_stream_begin", as: FnStreamBegin.self)
        fnStreamFeed = try sym("transcribe_stream_feed", as: FnStreamFeed.self)
        fnStreamFinalize = try sym("transcribe_stream_finalize", as: FnStreamFinalize.self)
        fnStreamReset = try sym("transcribe_stream_reset", as: FnStreamReset.self)
        fnStreamGetText = try sym("transcribe_stream_get_text", as: FnStreamGetText.self)

        fnVadParamsInit = optSym("transcribe_vad_params_init", as: FnVadParamsInit.self)
        fnVadResultInit = optSym("transcribe_vad_result_init", as: FnVadResultInit.self)
        fnVadSegmentInit = optSym("transcribe_vad_segment_init", as: FnVadSegmentInit.self)
        fnVadSessionInit = optSym("transcribe_vad_session_init", as: FnVadSessionInit.self)
        fnVadSessionFree = optSym("transcribe_vad_session_free", as: FnVadSessionFree.self)
        fnVadRun = optSym("transcribe_vad_run", as: FnVadRun.self)
        fnVadGetResult = optSym("transcribe_vad_get_result", as: FnVadGetResult.self)
        fnVadGetSegment = optSym("transcribe_vad_get_segment", as: FnVadGetSegment.self)

        fnDiarizeSessionInit = optSym("transcribe_diarize_session_init", as: FnDiarizeSessionInit.self)
        fnDiarizeSessionFree = optSym("transcribe_diarize_session_free", as: FnDiarizeSessionFree.self)
        fnDiarizeRun = optSym("transcribe_diarize_run", as: FnDiarizeRun.self)
        fnDiarizeNSegments = optSym("transcribe_diarize_n_segments", as: FnDiarizeNSegments.self)
        fnDiarizeGetSegment = optSym("transcribe_diarize_get_segment", as: FnDiarizeGetSegment.self)
        fnSpeakerSegmentInit = optSym("transcribe_speaker_segment_init", as: FnSpeakerSegmentInit.self)

        let libDir = libraryURL.deletingLastPathComponent().path
        let initStatus = libDir.withCString { fnInitBackends($0) }
        if initStatus != TRANSCRIBE_OK {
            throw TranscribeBridgeError.backendInitFailed(Int32(initStatus.rawValue), statusText(initStatus))
        }
    }

    deinit {
        unloadASR()
        unloadVAD()
        unloadDiarizer()
        dlclose(handle)
    }

    public var libraryVersion: String {
        fnVersion().map { String(cString: $0) } ?? "unknown"
    }

    public var currentModelInfo: LoadedModelInfo? { loadedInfo }

    private func statusText(_ status: transcribe_status) -> String {
        fnStatusString(Int32(status.rawValue)).map { String(cString: $0) } ?? "status \(status.rawValue)"
    }

    public func unloadASR() {
        if let session = asrSession {
            fnSessionFree(session)
            asrSession = nil
        }
        if let model = asrModel {
            fnModelFree(model)
            asrModel = nil
        }
        loadedInfo = nil
    }

    public func unloadVAD() {
        if let session = vadSession {
            fnVadSessionFree?(session)
            vadSession = nil
        }
        if let model = vadModel {
            fnModelFree(model)
            vadModel = nil
        }
        vadPath = nil
    }

    public func unloadDiarizer() {
        if let session = diarSession {
            fnDiarizeSessionFree?(session)
            diarSession = nil
        }
        if let model = diarModel {
            fnModelFree(model)
            diarModel = nil
        }
        diarPath = nil
    }

    /// Whether this runtime exports the diarization role (transcribe.cpp 0.6.0 does).
    public var supportsDiarization: Bool {
        fnDiarizeSessionInit != nil && fnDiarizeRun != nil && fnDiarizeNSegments != nil
            && fnDiarizeGetSegment != nil && fnSpeakerSegmentInit != nil
    }

    /// Speaker turns for 16 kHz mono PCM with a diarization model (Nemotron-3-Diarization or
    /// Streaming Sortformer), sorted by start time. The model's own default operating point is
    /// its offline one, which is what a finished recording wants.
    public func diarize(pcm: [Float], modelPath: String, forceCPU: Bool = false) throws -> [WorkerSpeakerSegment] {
        guard let fnDiarizeSessionInit, let fnDiarizeRun, let fnDiarizeNSegments,
              let fnDiarizeGetSegment, let fnSpeakerSegmentInit else {
            throw TranscribeBridgeError.missingSymbol("transcribe_diarize_run")
        }
        let sanitized = sanitizePCM(pcm)
        // transcribe_diarize_run rejects clips this short, and there is nobody to tell apart.
        guard sanitized.count >= 8_000 else { return [] }

        if diarPath != modelPath || diarSession == nil || forceCPU {
            unloadDiarizer()
            #if arch(arm64)
            let preferred: transcribe_backend_request = forceCPU ? TRANSCRIBE_BACKEND_CPU : TRANSCRIBE_BACKEND_METAL
            #else
            let preferred: transcribe_backend_request = TRANSCRIBE_BACKEND_CPU
            #endif
            var loadParams = transcribe_model_load_params()
            fnModelLoadParamsInit(&loadParams)
            loadParams.backend = preferred
            var modelPtr: OpaquePointer?
            var status = modelPath.withCString { fnModelLoadFile($0, &loadParams, &modelPtr) }
            if status == TRANSCRIBE_ERR_BACKEND && preferred != TRANSCRIBE_BACKEND_CPU {
                loadParams.backend = TRANSCRIBE_BACKEND_CPU
                status = modelPath.withCString { fnModelLoadFile($0, &loadParams, &modelPtr) }
            }
            guard status == TRANSCRIBE_OK, let model = modelPtr else {
                throw TranscribeBridgeError.modelLoadFailed(Int32(status.rawValue), statusText(status))
            }
            var sessionPtr: OpaquePointer?
            let sessionStatus = fnDiarizeSessionInit(model, nil, &sessionPtr)
            guard sessionStatus == TRANSCRIBE_OK, let session = sessionPtr else {
                fnModelFree(model)
                throw TranscribeBridgeError.sessionInitFailed(Int32(sessionStatus.rawValue), statusText(sessionStatus))
            }
            diarModel = model
            diarSession = session
            diarPath = modelPath
        }
        guard let session = diarSession else { return [] }

        let runStatus = sanitized.withUnsafeBufferPointer { buf -> transcribe_status in
            fnDiarizeRun(session, buf.baseAddress, Int32(buf.count), nil)
        }
        if runStatus == TRANSCRIBE_ERR_BACKEND && !forceCPU {
            return try diarize(pcm: sanitized, modelPath: modelPath, forceCPU: true)
        }
        guard runStatus == TRANSCRIBE_OK else {
            throw TranscribeBridgeError.transcribeFailed(Int32(runStatus.rawValue), statusText(runStatus))
        }

        var turns: [WorkerSpeakerSegment] = []
        let count = fnDiarizeNSegments(session)
        if count > 0 {
            turns.reserveCapacity(Int(count))
            for i in 0..<count {
                var seg = transcribe_speaker_segment()
                fnSpeakerSegmentInit(&seg)
                guard fnDiarizeGetSegment(session, i, &seg) == TRANSCRIBE_OK, seg.speaker_id > 0,
                      seg.t1_ms > seg.t0_ms else { continue }
                turns.append(WorkerSpeakerSegment(startMs: seg.t0_ms, endMs: seg.t1_ms,
                                                  speaker: Int(seg.speaker_id)))
            }
        }
        return turns.sorted { ($0.startMs, $0.speaker) < ($1.startMs, $1.speaker) }
    }

    /// Loads an ASR model (reusing it if the same path is already loaded).
    /// Prefers Metal on Apple Silicon and CPU on Intel, with automatic CPU fallback on backend errors.
    @discardableResult
    public func loadModel(at path: String, forceCPU: Bool = false) throws -> LoadedModelInfo {
        if let info = loadedInfo, info.path == path, asrModel != nil, asrSession != nil, !forceCPU {
            return info
        }
        unloadASR()

        #if arch(arm64)
        let preferredBackend: transcribe_backend_request = forceCPU ? TRANSCRIBE_BACKEND_CPU : TRANSCRIBE_BACKEND_METAL
        #else
        let preferredBackend: transcribe_backend_request = TRANSCRIBE_BACKEND_CPU
        #endif

        var loadParams = transcribe_model_load_params()
        fnModelLoadParamsInit(&loadParams)
        loadParams.backend = preferredBackend

        var modelPtr: OpaquePointer?
        var loadStatus = path.withCString { fnModelLoadFile($0, &loadParams, &modelPtr) }
        if loadStatus == TRANSCRIBE_ERR_BACKEND && preferredBackend != TRANSCRIBE_BACKEND_CPU {
            loadParams.backend = TRANSCRIBE_BACKEND_CPU
            loadStatus = path.withCString { fnModelLoadFile($0, &loadParams, &modelPtr) }
        }
        guard loadStatus == TRANSCRIBE_OK, let model = modelPtr else {
            throw TranscribeBridgeError.modelLoadFailed(Int32(loadStatus.rawValue), statusText(loadStatus))
        }

        var sessionParams = transcribe_session_params()
        fnSessionParamsInit(&sessionParams)
        var sessionPtr: OpaquePointer?
        let sessStatus = fnSessionInit(model, &sessionParams, &sessionPtr)
        guard sessStatus == TRANSCRIBE_OK, let session = sessionPtr else {
            fnModelFree(model)
            throw TranscribeBridgeError.sessionInitFailed(Int32(sessStatus.rawValue), statusText(sessStatus))
        }

        var caps = transcribe_capabilities()
        fnCapabilitiesInit(&caps)
        _ = fnModelGetCaps(model, &caps)

        var langs: [String] = []
        if caps.n_languages > 0, let ptr = caps.languages {
            for i in 0..<Int(caps.n_languages) {
                if let cstr = ptr[i] {
                    langs.append(String(cString: cstr))
                }
            }
        }

        let info = LoadedModelInfo(
            path: path,
            architecture: fnModelArch(model).map { String(cString: $0) } ?? "unknown",
            variant: fnModelVariant(model).map { String(cString: $0) } ?? "unknown",
            backend: fnModelBackend(model).map { String(cString: $0) } ?? "unknown",
            supportsStreaming: caps.supports_streaming,
            supportsLanguageDetect: caps.supports_language_detect,
            languages: langs
        )
        self.asrModel = model
        self.asrSession = session
        self.loadedInfo = info
        return info
    }

    /// Trims leading/trailing/interior silence using Silero VAD v6.2 if available.
    /// Returns the speech-only concatenated PCM (or original PCM if VAD finds no segments or is unavailable).
    public func filterWithVAD(pcm: [Float], vadModelPath: String) -> [Float] {
        guard !pcm.isEmpty,
              FileManager.default.fileExists(atPath: vadModelPath),
              let fnVadParamsInit, let fnVadResultInit, let fnVadSegmentInit,
              let fnVadSessionInit, let fnVadRun, let fnVadGetResult, let fnVadGetSegment else {
            return pcm
        }

        if vadPath != vadModelPath || vadSession == nil {
            unloadVAD()
            var loadParams = transcribe_model_load_params()
            fnModelLoadParamsInit(&loadParams)
            loadParams.backend = TRANSCRIBE_BACKEND_CPU
            var mPtr: OpaquePointer?
            let st = vadModelPath.withCString { fnModelLoadFile($0, &loadParams, &mPtr) }
            guard st == TRANSCRIBE_OK, let m = mPtr else { return pcm }
            var sPtr: OpaquePointer?
            let sst = fnVadSessionInit(m, nil, &sPtr)
            guard sst == TRANSCRIBE_OK, let s = sPtr else {
                fnModelFree(m)
                return pcm
            }
            vadModel = m
            vadSession = s
            vadPath = vadModelPath
        }

        guard let vadSession else { return pcm }
        var params = transcribe_vad_params()
        fnVadParamsInit(&params)
        params.threshold = 0.45
        params.min_speech_ms = 120
        params.min_silence_ms = 250
        params.speech_pad_ms = 80

        let runStatus = pcm.withUnsafeBufferPointer { buf -> transcribe_status in
            guard let base = buf.baseAddress else { return TRANSCRIBE_OK }
            return fnVadRun(vadSession, base, Int32(buf.count), &params)
        }
        guard runStatus == TRANSCRIBE_OK else { return pcm }

        var result = transcribe_vad_result()
        fnVadResultInit(&result)
        guard fnVadGetResult(vadSession, &result) == TRANSCRIBE_OK, result.n_segments > 0 else {
            // If VAD found zero speech segments, return empty so pure silence isn't hallucinated.
            return []
        }

        var filtered: [Float] = []
        filtered.reserveCapacity(pcm.count)
        for i in 0..<result.n_segments {
            var seg = transcribe_vad_segment()
            fnVadSegmentInit(&seg)
            if fnVadGetSegment(vadSession, i, &seg) == TRANSCRIBE_OK {
                let start = max(0, min(pcm.count, Int(seg.start_sample)))
                let end = max(start, min(pcm.count, Int(seg.end_sample)))
                if end > start {
                    filtered.append(contentsOf: pcm[start..<end])
                }
            }
        }
        return filtered
    }

    /// Runs offline batch transcription on 16 kHz mono Float32 PCM.
    public func transcribeBatch(pcm: [Float], language: String?) throws -> String {
        guard let session = asrSession, let info = loadedInfo else {
            throw TranscribeBridgeError.transcribeFailed(-1, "No model loaded")
        }
        let sanitized = sanitizePCM(pcm)
        guard !sanitized.isEmpty else { return "" }

        let effectiveLang = resolveLanguage(language, for: info)
        let status = withRunParams(language: effectiveLang) { runParams in
            sanitized.withUnsafeBufferPointer { buf -> transcribe_status in
                fnRun(session, buf.baseAddress, Int32(buf.count), &runParams)
            }
        }

        if status == TRANSCRIBE_ERR_BACKEND, info.backend.lowercased() != "cpu" {
            _ = try loadModel(at: info.path, forceCPU: true)
            return try transcribeBatch(pcm: sanitized, language: language)
        }

        guard status == TRANSCRIBE_OK else {
            throw TranscribeBridgeError.transcribeFailed(Int32(status.rawValue), statusText(status))
        }
        return fnFullText(session).map { String(cString: $0) } ?? ""
    }

    public func streamBegin(language: String?) throws {
        guard let session = asrSession, let info = loadedInfo else {
            throw TranscribeBridgeError.transcribeFailed(-1, "No model loaded")
        }
        guard info.supportsStreaming else {
            throw TranscribeBridgeError.streamUnsupported
        }
        var streamParams = transcribe_stream_params()
        fnStreamParamsInit(&streamParams)
        let effectiveLang = resolveLanguage(language, for: info)
        let status = withRunParams(language: effectiveLang) { runParams in
            fnStreamBegin(session, &runParams, &streamParams)
        }
        guard status == TRANSCRIBE_OK else {
            throw TranscribeBridgeError.transcribeFailed(Int32(status.rawValue), statusText(status))
        }
    }

    public func streamFeed(pcm: [Float]) throws -> String {
        guard let session = asrSession else {
            throw TranscribeBridgeError.transcribeFailed(-1, "No model loaded")
        }
        let sanitized = sanitizePCM(pcm)
        guard !sanitized.isEmpty else { return currentStreamText(session) }
        var update = transcribe_stream_update()
        fnStreamUpdateInit(&update)
        let status = sanitized.withUnsafeBufferPointer { buf -> transcribe_status in
            fnStreamFeed(session, buf.baseAddress, Int32(buf.count), &update)
        }
        guard status == TRANSCRIBE_OK else {
            throw TranscribeBridgeError.transcribeFailed(Int32(status.rawValue), statusText(status))
        }
        return currentStreamText(session)
    }

    public func streamFinalize() throws -> String {
        guard let session = asrSession else {
            throw TranscribeBridgeError.transcribeFailed(-1, "No model loaded")
        }
        var update = transcribe_stream_update()
        fnStreamUpdateInit(&update)
        let status = fnStreamFinalize(session, &update)
        guard status == TRANSCRIBE_OK else {
            throw TranscribeBridgeError.transcribeFailed(Int32(status.rawValue), statusText(status))
        }
        return fnFullText(session).map { String(cString: $0) } ?? currentStreamText(session)
    }

    public func streamReset() {
        if let session = asrSession {
            fnStreamReset(session)
        }
    }

    private func currentStreamText(_ session: OpaquePointer) -> String {
        var text = transcribe_stream_text()
        fnStreamTextInit(&text)
        if fnStreamGetText(session, &text) == TRANSCRIBE_OK, let full = text.full_text {
            return String(cString: full)
        }
        return fnFullText(session).map { String(cString: $0) } ?? ""
    }

    private func resolveLanguage(_ requested: String?, for info: LoadedModelInfo) -> String? {
        guard let requested, !requested.isEmpty, requested != "auto" else { return nil }
        if info.languages.isEmpty || info.languages.contains(requested) {
            return requested
        }
        return nil
    }

    private func withRunParams<R>(language: String?, _ body: (inout transcribe_run_params) -> R) -> R {
        var runParams = transcribe_run_params()
        fnRunParamsInit(&runParams)
        if let language {
            return language.withCString { cLang in
                runParams.language = cLang
                return body(&runParams)
            }
        }
        return body(&runParams)
    }

    private func sanitizePCM(_ pcm: [Float]) -> [Float] {
        var out = pcm
        for i in out.indices where !out[i].isFinite {
            out[i] = 0
        }
        return out
    }
}

/// Minimal RIFF WAV reader supporting 16-bit signed PCM and 32-bit float PCM mono/stereo files,
/// resampling linearly to 16 kHz mono Float32 if needed for `--transcribe-wav`.
public enum WAVAudioLoader {
    public static func load16kMonoFloat32(from url: URL) throws -> [Float] {
        let data = try Data(contentsOf: url)
        guard data.count >= 44,
              String(data: data[0..<4], encoding: .ascii) == "RIFF",
              String(data: data[8..<12], encoding: .ascii) == "WAVE" else {
            throw TranscribeBridgeError.invalidWAV("Not a RIFF WAVE file")
        }

        var audioFormat: UInt16 = 0
        var channels: UInt16 = 0
        var sampleRate: UInt32 = 0
        var bitsPerSample: UInt16 = 0
        var pcmData: Data?

        var offset = 12
        while offset + 8 <= data.count {
            let chunkID = String(data: data[offset..<(offset + 4)], encoding: .ascii) ?? ""
            let chunkSize = Int(readUInt32LE(data, offset: offset + 4))
            let bodyStart = offset + 8
            let bodyEnd = min(data.count, bodyStart + chunkSize)
            if chunkID == "fmt " && bodyEnd - bodyStart >= 16 {
                audioFormat = readUInt16LE(data, offset: bodyStart)
                channels = readUInt16LE(data, offset: bodyStart + 2)
                sampleRate = readUInt32LE(data, offset: bodyStart + 4)
                bitsPerSample = readUInt16LE(data, offset: bodyStart + 14)
            } else if chunkID == "data" {
                // A recording that stopped before its header was rewritten says 0 (or too
                // much): the data runs to the end of the file.
                let end = chunkSize == 0 || bodyStart + chunkSize > data.count ? data.count : bodyEnd
                pcmData = data[bodyStart..<end]
                break
            }
            offset = bodyStart + chunkSize + (chunkSize % 2)
        }

        guard let raw = pcmData, channels >= 1, sampleRate > 0 else {
            throw TranscribeBridgeError.invalidWAV("Missing fmt or data chunk")
        }

        var mono: [Float] = []
        let ch = Int(channels)
        if audioFormat == 1 && bitsPerSample == 16 {
            let frameBytes = 2 * ch
            let frames = raw.count / frameBytes
            mono.reserveCapacity(frames)
            raw.withUnsafeBytes { ptr in
                let base = ptr.baseAddress!.assumingMemoryBound(to: Int16.self)
                for f in 0..<frames {
                    var sum: Float = 0
                    for c in 0..<ch {
                        sum += Float(Int16(littleEndian: base[f * ch + c])) / 32768.0
                    }
                    mono.append(sum / Float(ch))
                }
            }
        } else if audioFormat == 3 && bitsPerSample == 32 {
            let frameBytes = 4 * ch
            let frames = raw.count / frameBytes
            mono.reserveCapacity(frames)
            raw.withUnsafeBytes { ptr in
                let base = ptr.baseAddress!.assumingMemoryBound(to: UInt32.self)
                for f in 0..<frames {
                    var sum: Float = 0
                    for c in 0..<ch {
                        sum += Float(bitPattern: UInt32(littleEndian: base[f * ch + c]))
                    }
                    mono.append(sum / Float(ch))
                }
            }
        } else {
            throw TranscribeBridgeError.invalidWAV(
                "Unsupported WAV encoding (format=\(audioFormat), bits=\(bitsPerSample)); expected 16-bit PCM or 32-bit float"
            )
        }

        if sampleRate == 16_000 {
            return mono
        }

        // Linear resample to 16 kHz for convenience in CLI smoke tests.
        let ratio = Double(sampleRate) / 16_000.0
        let outCount = max(1, Int(Double(mono.count) / ratio))
        var resampled = [Float](repeating: 0, count: outCount)
        for i in 0..<outCount {
            let srcPos = Double(i) * ratio
            let lo = min(mono.count - 1, Int(srcPos))
            let hi = min(mono.count - 1, lo + 1)
            let frac = Float(srcPos - Double(lo))
            resampled[i] = mono[lo] * (1 - frac) + mono[hi] * frac
        }
        return resampled
    }

    private static func readUInt16LE(_ data: Data, offset: Int) -> UInt16 {
        UInt16(data[offset]) | (UInt16(data[offset + 1]) << 8)
    }

    private static func readUInt32LE(_ data: Data, offset: Int) -> UInt32 {
        UInt32(data[offset])
            | (UInt32(data[offset + 1]) << 8)
            | (UInt32(data[offset + 2]) << 16)
            | (UInt32(data[offset + 3]) << 24)
    }
}
