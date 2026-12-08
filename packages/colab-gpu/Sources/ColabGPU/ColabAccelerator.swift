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

import Foundation

/// Hardware accelerator targets supported by Google Colab CLI (`google-colab-cli`).
public enum ColabAccelerator: String, CaseIterable, Codable, Hashable, Sendable {
    case cpu
    case t4
    case l4
    case g4
    case a100
    case h100
    case v5e1
    case v6e1

    /// Parses a case-insensitive accelerator string (such as `"T4"`, `"none"`, or `"v5e1"`).
    public init?(cliString: String) {
        let normalized = cliString.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        switch normalized {
        case "cpu", "none":
            self = .cpu
        case "t4":
            self = .t4
        case "l4":
            self = .l4
        case "g4":
            self = .g4
        case "a100":
            self = .a100
        case "h100":
            self = .h100
        case "v5e1":
            self = .v5e1
        case "v6e1":
            self = .v6e1
        default:
            return nil
        }
    }

    /// Whether this target is a GPU accelerator (`--gpu`).
    public var isGPU: Bool {
        switch self {
        case .t4, .l4, .g4, .a100, .h100:
            return true
        case .cpu, .v5e1, .v6e1:
            return false
        }
    }

    /// Whether this target is a TPU accelerator (`--tpu`).
    public var isTPU: Bool {
        switch self {
        case .v5e1, .v6e1:
            return true
        case .cpu, .t4, .l4, .g4, .a100, .h100:
            return false
        }
    }

    /// Canonical flag value passed to `--gpu` or `--tpu`, or `nil` for CPU.
    public var cliFlagValue: String? {
        switch self {
        case .cpu:
            return nil
        case .t4:
            return "T4"
        case .l4:
            return "L4"
        case .g4:
            return "G4"
        case .a100:
            return "A100"
        case .h100:
            return "H100"
        case .v5e1:
            return "v5e1"
        case .v6e1:
            return "v6e1"
        }
    }

    /// Whether `google-colab-cli` supports `--high-mem` for this accelerator.
    /// Single-shape runtimes (`G4`, `L4`, `H100`, `v5e1`, `v6e1`) ignore `--high-mem`.
    public var supportsHighMemory: Bool {
        switch self {
        case .cpu, .t4, .a100:
            return true
        case .l4, .g4, .h100, .v5e1, .v6e1:
            return false
        }
    }

    /// Short human-readable label matching `colab status` output (for example `"T4"` or `"CPU"`).
    public var shortLabel: String {
        switch self {
        case .cpu:
            return "CPU"
        case .t4:
            return "T4"
        case .l4:
            return "L4"
        case .g4:
            return "G4"
        case .a100:
            return "A100"
        case .h100:
            return "H100"
        case .v5e1:
            return "v5e1"
        case .v6e1:
            return "v6e1"
        }
    }

    /// Descriptive display label suitable for UI pickers and diagnostics.
    public var displayLabel: String {
        switch self {
        case .cpu:
            return "CPU"
        case .t4:
            return "NVIDIA T4 GPU"
        case .l4:
            return "NVIDIA L4 GPU"
        case .g4:
            return "NVIDIA G4 GPU"
        case .a100:
            return "NVIDIA A100 GPU"
        case .h100:
            return "NVIDIA H100 GPU"
        case .v5e1:
            return "Google TPU v5e1"
        case .v6e1:
            return "Google TPU v6e1"
        }
    }

    /// Returns the CLI flags for `colab new`, `colab run`, or `colab ssh` auto-creation.
    public func cliArguments(highMem: Bool = false) -> [String] {
        var args: [String] = []
        if isGPU, let flag = cliFlagValue {
            args.append(contentsOf: ["--gpu", flag])
        } else if isTPU, let flag = cliFlagValue {
            args.append(contentsOf: ["--tpu", flag])
        }
        if highMem && supportsHighMemory {
            args.append("--high-mem")
        }
        return args
    }
}
