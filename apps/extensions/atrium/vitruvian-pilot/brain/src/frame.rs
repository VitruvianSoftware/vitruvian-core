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

//! Screen frames: the binary media header and the JPEG's size.
//!
//! A binary WebSocket frame is a 13-byte header, then the payload. The header
//! is Python's `struct.Struct(">BdI")` (`freefall/server/session.py`): kind
//! (1 = a JPEG screen frame, 2 = PCM16 audio), the client timestamp as a
//! big-endian double, and the frame's sequence number as a big-endian u32.

/// Bytes in the media header.
pub const HEADER_LEN: usize = 13;
/// A screen frame. Audio (kind 2) is not handled by this brain yet.
pub const KIND_FRAME: u8 = 1;
/// Python refuses a frame of more pixels than this as "frame too large".
pub const MAX_PIXELS: u64 = 16_000_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MediaHeader {
    pub kind: u8,
    pub ts: f64,
    pub seq: u32,
}

/// Splits a binary message into its header and payload.
pub fn parse_header(msg: &[u8]) -> Result<(MediaHeader, &[u8]), String> {
    if msg.len() < HEADER_LEN {
        return Err(format!(
            "media message of {} bytes is shorter than its header",
            msg.len()
        ));
    }
    let kind = msg[0];
    let ts = f64::from_be_bytes(msg[1..9].try_into().expect("8 bytes"));
    let seq = u32::from_be_bytes(msg[9..13].try_into().expect("4 bytes"));
    if !ts.is_finite() || ts < 0.0 {
        return Err("invalid timestamp".into());
    }
    Ok((MediaHeader { kind, ts, seq }, &msg[HEADER_LEN..]))
}

/// The width and height a JPEG declares in its first start-of-frame marker.
/// Reads the markers only; it does not decode the image.
pub fn jpeg_size(data: &[u8]) -> Result<(u32, u32), String> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return Err("not a JPEG".into());
    }
    let mut i = 2;
    while i + 4 <= data.len() {
        if data[i] != 0xFF {
            return Err("corrupt JPEG: expected a marker".into());
        }
        let marker = data[i + 1];
        // Fill bytes before a marker.
        if marker == 0xFF {
            i += 1;
            continue;
        }
        // Markers without a length.
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            i += 2;
            continue;
        }
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        if len < 2 || i + 2 + len > data.len() {
            return Err("corrupt JPEG: segment runs past the end".into());
        }
        // SOF0..SOF15, except DHT (C4), JPG (C8) and DAC (CC).
        if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) {
            if len < 7 {
                return Err("corrupt JPEG: short frame header".into());
            }
            let h = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
            let w = u16::from_be_bytes([data[i + 7], data[i + 8]]) as u32;
            if w == 0 || h == 0 {
                return Err("corrupt JPEG: empty image".into());
            }
            if u64::from(w) * u64::from(h) > MAX_PIXELS {
                return Err("frame too large".into());
            }
            return Ok((w, h));
        }
        i += 2 + len;
    }
    Err("corrupt JPEG: no frame header".into())
}

/// One screen frame the brain holds, as Python's ring keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub seq: u64,
    /// When the brain received it, on the session clock (seconds).
    pub t: f64,
    pub width: u32,
    pub height: u32,
    /// The display it shows: the session's display until `media.frame.meta` says otherwise.
    pub display: u32,
    pub jpeg: Vec<u8>,
    /// What the model is told this image is: empty for the screen, the
    /// bounds for an `inspect` zoom ("inspect (10, 20, 40, 35)").
    pub label: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(kind: u8, ts: f64, seq: u32) -> Vec<u8> {
        let mut v = vec![kind];
        v.extend(ts.to_be_bytes());
        v.extend(seq.to_be_bytes());
        v
    }

    #[test]
    fn header_round_trips_python_struct_layout() {
        // Python: struct.Struct(">BdI").pack(1, 0.5, 17)
        let mut msg = header(1, 0.5, 17);
        msg.extend([9, 9]);
        let (h, rest) = parse_header(&msg).unwrap();
        assert_eq!(
            h,
            MediaHeader {
                kind: 1,
                ts: 0.5,
                seq: 17
            }
        );
        assert_eq!(rest, &[9, 9]);
    }

    #[test]
    fn header_rejects_short_and_bad_timestamps() {
        assert!(parse_header(&[1, 2, 3]).is_err());
        assert!(parse_header(&header(1, f64::NAN, 1)).is_err());
        assert!(parse_header(&header(1, -1.0, 1)).is_err());
    }

    /// A minimal JPEG prefix: SOI, an APP0 segment, then SOF0 of w x h.
    fn jpeg(w: u16, h: u16) -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00];
        v.extend([0xFF, 0xC0, 0x00, 0x0B, 0x08]);
        v.extend(h.to_be_bytes());
        v.extend(w.to_be_bytes());
        v.extend([0x01, 0x01, 0x11, 0x00]);
        v.extend([0xFF, 0xD9]);
        v
    }

    #[test]
    fn jpeg_size_reads_the_frame_header() {
        assert_eq!(jpeg_size(&jpeg(128, 96)).unwrap(), (128, 96));
    }

    #[test]
    fn jpeg_size_refuses_non_jpeg_empty_and_huge() {
        assert!(jpeg_size(b"\x89PNG\r\n\x1a\n").is_err());
        assert!(jpeg_size(&jpeg(0, 10)).is_err());
        assert_eq!(jpeg_size(&jpeg(5000, 4000)).unwrap_err(), "frame too large");
    }
}
