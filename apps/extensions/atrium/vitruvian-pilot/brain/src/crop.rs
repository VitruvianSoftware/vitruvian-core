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

//! Cutting a region out of the screenshot, for `inspect` and `copy`.
//!
//! - `inspect X Y W H` (`Brain._inspect` in loop.py): the region, clipped to
//!   the frame, enlarged up to 4 times (at most 640 px on its long side) and
//!   sent to the model as an extra image on the next turn, as JPEG quality 80.
//! - `copy X Y W H` (`crop_png` in dispatch.py): the region, clipped to the
//!   frame, as a PNG inside the command, for the client's clipboard.
//!
//! Pillow and the `image` crate decode JPEG and scale (bicubic) a little
//! differently, so the pixels match Python's closely, not to the byte; the
//! sizes, bounds and labels match exactly (`tests/turn_parity.rs`).

use std::io::Cursor;

use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{ImageFormat, RgbImage};

use crate::frame::Frame;

fn decode(jpeg: &[u8]) -> Result<RgbImage, String> {
    image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg)
        .map(|i| i.to_rgb8())
        .map_err(|e| e.to_string())
}

/// `copy`'s picture: base64 PNG and its size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Png {
    pub base64: String,
    pub width: u32,
    pub height: u32,
}

/// `crop_png`: None when less than 2 px of the region is inside the frame,
/// or the frame cannot be read.
pub fn crop_png(frame: &Frame, x: i64, y: i64, w: i64, h: i64) -> Option<Png> {
    let img = decode(&frame.jpeg).ok()?;
    let (iw, ih) = (i64::from(img.width()), i64::from(img.height()));
    let (left, top, right, bottom) = (x.max(0), y.max(0), iw.min(x + w), ih.min(y + h));
    if right - left < 2 || bottom - top < 2 {
        return None;
    }
    let crop = imageops::crop_imm(
        &img,
        left as u32,
        top as u32,
        (right - left) as u32,
        (bottom - top) as u32,
    )
    .to_image();
    let mut png = Cursor::new(Vec::new());
    crop.write_to(&mut png, ImageFormat::Png).ok()?;
    Some(Png {
        base64: base64::engine::general_purpose::STANDARD.encode(png.into_inner()),
        width: crop.width(),
        height: crop.height(),
    })
}

/// `stale`'s last test: two pictures of the same size show the same pixels in
/// `[left, top, right, bottom]`. One that cannot be read never does.
pub fn same_pixels(a: &Frame, b: &Frame, [left, top, right, bottom]: [i64; 4]) -> bool {
    let (Ok(a), Ok(b)) = (decode(&a.jpeg), decode(&b.jpeg)) else {
        return false;
    };
    let clamp = |v: i64, max: u32| v.clamp(0, i64::from(max)) as u32;
    let (x, y) = (clamp(left, a.width()), clamp(top, a.height()));
    let (w, h) = (
        clamp(right, a.width()).saturating_sub(x),
        clamp(bottom, a.height()).saturating_sub(y),
    );
    a.dimensions() == b.dimensions()
        && imageops::crop_imm(&a, x, y, w, h).to_image()
            == imageops::crop_imm(&b, x, y, w, h).to_image()
}

/// `_inspect`: the zoom the model gets next turn, or why there is none
/// (the model is told "inspect failed: {why}").
pub fn inspect(frame: &Frame, x: i64, y: i64, w: i64, h: i64) -> Result<Frame, String> {
    let (fw, fh) = (i64::from(frame.width), i64::from(frame.height));
    let (left, top, right, bottom) = (x.max(0), y.max(0), fw.min(x + w), fh.min(y + h));
    if right <= left || bottom <= top {
        return Err("region outside the screenshot".into());
    }
    let img = decode(&frame.jpeg)?;
    let mut crop = imageops::crop_imm(
        &img,
        left as u32,
        top as u32,
        (right - left) as u32,
        (bottom - top) as u32,
    )
    .to_image();
    let longest = crop.width().max(crop.height()).max(1);
    let scale = (640.0 / f64::from(longest)).min(4.0);
    if scale > 1.0 {
        // Python: int(width * scale), a truncation.
        let (nw, nh) = (
            (f64::from(crop.width()) * scale) as u32,
            (f64::from(crop.height()) * scale) as u32,
        );
        crop = imageops::resize(&crop, nw, nh, FilterType::CatmullRom);
    }
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 80)
        .encode_image(&crop)
        .map_err(|e| e.to_string())?;
    Ok(Frame {
        seq: 0,
        t: frame.t,
        width: crop.width(),
        height: crop.height(),
        display: frame.display,
        jpeg,
        label: format!("inspect ({left}, {top}, {right}, {bottom})"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: u32, h: u32) -> Frame {
        let img = RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x * 2) as u8, (y * 2) as u8, (x + y) as u8])
        });
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode_image(&img)
            .unwrap();
        Frame {
            seq: 17,
            t: 0.5,
            width: w,
            height: h,
            display: 1,
            jpeg,
            label: String::new(),
        }
    }

    #[test]
    fn inspect_enlarges_up_to_four_times_and_names_the_bounds() {
        let z = inspect(&frame(128, 96), 10, 20, 30, 15).unwrap();
        assert_eq!((z.width, z.height, z.seq), (120, 60, 0));
        assert_eq!(z.label, "inspect (10, 20, 40, 35)");
        // A big region is enlarged only to 640 px on its long side.
        let big = inspect(&frame(400, 300), 0, 0, 400, 300).unwrap();
        assert_eq!((big.width, big.height), (640, 480));
    }

    #[test]
    fn inspect_clips_to_the_frame_and_refuses_outside() {
        let z = inspect(&frame(128, 96), 120, 90, 50, 50).unwrap();
        assert_eq!(z.label, "inspect (120, 90, 128, 96)");
        assert_eq!(
            inspect(&frame(128, 96), 500, 500, 10, 10).unwrap_err(),
            "region outside the screenshot"
        );
    }

    #[test]
    fn copy_is_a_png_of_the_clipped_region() {
        let p = crop_png(&frame(128, 96), 120, 0, 20, 20).unwrap();
        assert_eq!((p.width, p.height), (8, 20));
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&p.base64)
            .unwrap();
        assert!(bytes.starts_with(b"\x89PNG"));
        // One pixel wide inside the frame: nothing to copy.
        assert!(crop_png(&frame(128, 96), 127, 50, 10, 10).is_none());
    }
}
