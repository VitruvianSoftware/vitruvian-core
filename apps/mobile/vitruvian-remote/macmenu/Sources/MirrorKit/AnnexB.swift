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

/// Android's encoder writes H.264 as an Annex B byte stream (each unit after a
/// 00 00 01 or 00 00 00 01 start code); VideoToolbox takes AVCC (each unit
/// after its 4-byte big-endian length) plus the parameter sets on their own.
public enum AnnexB {
    /// The NAL units in `data`, without start codes.
    public static func units(_ data: Data) -> [Data] {
        let b = [UInt8](data)
        var starts: [(code: Int, payload: Int)] = []
        var i = 0
        while i + 2 < b.count {
            if b[i] == 0, b[i + 1] == 0, b[i + 2] == 1 {
                let fourByte = i > 0 && b[i - 1] == 0
                let code = fourByte ? i - 1 : i
                starts.append((code, i + 3))
                i += 3
            } else {
                i += 1
            }
        }
        var units: [Data] = []
        for (n, start) in starts.enumerated() {
            let end = n + 1 < starts.count ? starts[n + 1].code : b.count
            if end > start.payload { units.append(Data(b[start.payload..<end])) }
        }
        return units
    }

    /// The H.264 unit type (5 bits).
    public static func type(_ unit: Data) -> UInt8 {
        (unit.first ?? 0) & 0x1F
    }

    /// The sequence and picture parameter sets in a config packet.
    public static func parameterSets(_ data: Data) -> (sps: [Data], pps: [Data]) {
        let all = units(data)
        return (all.filter { type($0) == 7 }, all.filter { type($0) == 8 })
    }

    /// The units of `data` in AVCC form, parameter sets left out (they travel
    /// in the format description).
    public static func avcc(_ data: Data) -> Data {
        var out = Data()
        for unit in units(data) where type(unit) != 7 && type(unit) != 8 {
            let n = UInt32(unit.count)
            out.append(UInt8(truncatingIfNeeded: n >> 24))
            out.append(UInt8(truncatingIfNeeded: n >> 16))
            out.append(UInt8(truncatingIfNeeded: n >> 8))
            out.append(UInt8(truncatingIfNeeded: n))
            out.append(unit)
        }
        return out
    }
}
