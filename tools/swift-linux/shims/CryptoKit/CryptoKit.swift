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

// A stand-in for CryptoKit's SHA-256, for compiling Swift on Linux only
// (//tools/swift-linux). CryptoKit is Apple-only; this declares the part of
// its API the portable code calls, so that code compiles. It is never linked
// into anything and never runs: it computes nothing.

public struct SHA256Digest: Sequence {
    let bytes: [UInt8]

    public func makeIterator() -> IndexingIterator<[UInt8]> {
        bytes.makeIterator()
    }
}

public struct SHA256 {
    public init() {}

    public mutating func update<D: Sequence>(data: D) where D.Element == UInt8 {}

    public func finalize() -> SHA256Digest {
        SHA256Digest(bytes: [])
    }

    public static func hash<D: Sequence>(data: D) -> SHA256Digest where D.Element == UInt8 {
        SHA256Digest(bytes: [])
    }
}
