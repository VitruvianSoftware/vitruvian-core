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

/// Errors returned by `ColabGPU` when discovering, invoking, or tunneling to `colab`.
public enum ColabError: Error, LocalizedError, Equatable, Sendable {
    case cliNotInstalled(searchedPaths: [String])
    case notAuthenticated(detail: String)
    case insufficientComputeUnits(detail: String)
    case sessionCreationFailed(detail: String)
    case commandFailed(command: String, exitCode: Int32, stderr: String)
    case tunnelFailed(detail: String)
    case timedOut(operation: String, seconds: TimeInterval)
    case cancelled
    case invalidOutput(command: String, detail: String)

    public var errorDescription: String? {
        switch self {
        case .cliNotInstalled(let searchedPaths):
            let checked = searchedPaths.isEmpty ? "standard PATH locations" : searchedPaths.joined(separator: ", ")
            return "Google Colab CLI ('colab') was not found (checked: \(checked)). Install it with: bazel run //tools/devtool -- install colab"
        case .notAuthenticated(let detail):
            return "Google Colab CLI is not authenticated: \(detail)"
        case .insufficientComputeUnits(let detail):
            return "Insufficient Google Colab compute units or quota: \(detail)"
        case .sessionCreationFailed(let detail):
            return "Failed to allocate Google Colab runtime: \(detail)"
        case .commandFailed(let command, let exitCode, let stderr):
            let trimmed = stderr.trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmed.isEmpty {
                return "Colab CLI command '\(command)' failed with exit code \(exitCode)."
            }
            return "Colab CLI command '\(command)' failed (exit \(exitCode)): \(trimmed)"
        case .tunnelFailed(let detail):
            return "Colab SSH tunnel failed: \(detail)"
        case .timedOut(let operation, let seconds):
            return "Colab operation '\(operation)' timed out after \(Int(seconds.rounded()))s."
        case .cancelled:
            return "Colab operation was cancelled."
        case .invalidOutput(let command, let detail):
            return "Unexpected output from '\(command)': \(detail)"
        }
    }
}
