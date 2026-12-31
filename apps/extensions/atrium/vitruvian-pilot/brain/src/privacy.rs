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

//! The frame privacy check (Freefall's `privacy.py`, the part the pointer
//! lane uses): how much of a frame is lit outside a box around the target
//! app. With `pointer_guard_box` set, a frame more than 2% lit outside the
//! box never leaves the brain. A heuristic on each frame, not proof; the
//! enforcement is the client's per-frame window mask.
//!
//! Gray levels are Pillow's (`convert("L")`, ITU-R 601-2 in fixed point), so
//! on a lossless frame the share matches Python's exactly. On a JPEG, the
//! two decoders differ by a level or two at sharp edges.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use image::RgbImage;
use serde_json::Value;

/// Gray level above which a pixel counts as content.
pub const LIT: u8 = 24;
/// The share of lit pixels outside the box a frame may have.
pub const MAX_LIT_OUTSIDE: f64 = 0.02;

/// Pillow's RGB to L: `(R*19595 + G*38470 + B*7471 + 0x8000) >> 16`.
pub fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((r as u32 * 19595 + g as u32 * 38470 + b as u32 * 7471 + 0x8000) >> 16) as u8
}

/// Whether a pixel counts as content.
pub fn lit(p: &image::Rgb<u8>) -> bool {
    luma(p[0], p[1], p[2]) > LIT
}

/// Any image format Pillow would open, as RGB.
pub fn decode(data: &[u8]) -> Result<RgbImage, String> {
    image::load_from_memory(data)
        .map(|i| i.to_rgb8())
        .map_err(|e| format!("cannot identify image file ({e})"))
}

/// `lit_outside` on decoded pixels: the share of lit pixels outside `box`
/// (x0, y0, x1, y1, inclusive, clipped to the frame). An inverted box is
/// refused by name.
pub fn lit_outside_image(img: &RgbImage, b: (i64, i64, i64, i64)) -> Result<f64, String> {
    let (x0, y0, x1, y1) = b;
    if x1 < x0 || y1 < y0 {
        return Err(format!(
            "box needs x0 <= x1 and y0 <= y1 (got ({x0}, {y0}, {x1}, {y1}))"
        ));
    }
    let (w, h) = (img.width() as i64, img.height() as i64);
    let inside_box = |x: i64, y: i64| x >= x0 && x <= x1 && y >= y0 && y <= y1;
    let mut outside_lit = 0u64;
    for (x, y, p) in img.enumerate_pixels() {
        if lit(p) && !inside_box(x as i64, y as i64) {
            outside_lit += 1;
        }
    }
    let inside = 0.max(x1.min(w - 1) - x0.max(0) + 1) * 0.max(y1.min(h - 1) - y0.max(0) + 1);
    Ok(outside_lit as f64 / 1.max(w * h - inside) as f64)
}

/// `lit_outside`: the same, from an encoded frame.
pub fn lit_outside(data: &[u8], b: (i64, i64, i64, i64)) -> Result<f64, String> {
    lit_outside_image(&decode(data)?, b)
}

/// `box_around`: box around element rects `(x, y, w, h)` plus margins for window chrome.
pub fn box_around(
    points: &[(i64, i64, i64, i64)],
    margin_x: i64,
    margin_y: i64,
) -> Result<(i64, i64, i64, i64), String> {
    if points.is_empty() {
        return Err("box_around needs at least one rect".into());
    }
    let x0 = points.iter().map(|p| p.0).min().unwrap() - margin_x;
    let y0 = points.iter().map(|p| p.1).min().unwrap() - margin_y;
    let x1 = points.iter().map(|p| p.0 + p.2).max().unwrap() + margin_x;
    let y1 = points.iter().map(|p| p.1 + p.3).max().unwrap() + margin_y;
    Ok((x0, y0, x1, y1))
}

/// `_rects`: keep only 4-element arrays of non-bool numbers with positive size.
pub fn filter_rects(rects: &[Value]) -> Vec<[i64; 4]> {
    let mut out = Vec::new();
    for r in rects {
        let Some(arr) = r.as_array() else { continue };
        if arr.len() != 4 {
            continue;
        }
        let mut vals = [0.0f64; 4];
        let mut ok = true;
        for (slot, v) in vals.iter_mut().zip(arr) {
            match v.as_f64() {
                Some(n) => *slot = n,
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok || vals[2] <= 0.0 || vals[3] <= 0.0 {
            continue;
        }
        out.push([
            vals[0] as i64,
            vals[1] as i64,
            vals[2] as i64,
            vals[3] as i64,
        ]);
    }
    out
}

fn lit_outside_rects_image(img: &RgbImage, rects: &[[i64; 4]], pad: i64) -> f64 {
    let mut outside = 0u64;
    let mut outside_lit = 0u64;
    for (x, y, p) in img.enumerate_pixels() {
        let (x, y) = (x as i64, y as i64);
        let kept = rects.iter().any(|&[rx, ry, rw, rh]| {
            x >= rx - pad && x <= rx + rw + pad && y >= ry - pad && y <= ry + rh + pad
        });
        if !kept {
            outside += 1;
            if lit(p) {
                outside_lit += 1;
            }
        }
    }
    outside_lit as f64 / outside.max(1) as f64
}

/// `lit_outside_rects`: share of lit pixels outside the union of window rects
/// `[x, y, w, h]`, each grown by `pad` px for JPEG bleed at the mask edge.
pub fn lit_outside_rects(data: &[u8], rects: &[Value], pad: i64) -> Result<f64, String> {
    let img = decode(data)?;
    Ok(lit_outside_rects_image(&img, &filter_rects(rects), pad))
}

/// `FrameGuard`: per-frame check that refuses frames lit outside the target's
/// known window rects. Fails closed when no rects are known for a frame size.
pub struct FrameGuard {
    pub by_size: HashMap<(u32, u32), Vec<[i64; 4]>>,
    pub unknown: Option<(u32, u32)>,
    pub any_size: Vec<[i64; 4]>,
    pub limit: f64,
    pub passed: u64,
    pub blocked: u64,
    pub held: u64,
    pub held_since: Option<Instant>,
    pub max_held: Duration,
    pub tripped: Option<String>,
    pub worst: f64,
    pub log: Vec<(u32, u32, f64, bool)>,
}

impl FrameGuard {
    pub fn new(rects: Option<&[Value]>, size: Option<(u32, u32)>, limit: f64) -> FrameGuard {
        let mut g = FrameGuard {
            by_size: HashMap::new(),
            unknown: None,
            any_size: if size.is_none() {
                rects.map(filter_rects).unwrap_or_default()
            } else {
                Vec::new()
            },
            limit,
            passed: 0,
            blocked: 0,
            held: 0,
            held_since: None,
            max_held: Duration::from_secs(2),
            tripped: None,
            worst: 0.0,
            log: Vec::new(),
        };
        if let Some(sz) = size {
            g.learn(sz, rects.unwrap_or(&[]));
        }
        g
    }

    pub fn held_too_long(&mut self) -> bool {
        if self.tripped.is_none()
            && let Some(since) = self.held_since
            && since.elapsed() > self.max_held
        {
            self.tripped = Some(format!(
                "frames held (unknown size) for over {} s",
                self.max_held.as_secs_f64()
            ));
        }
        self.tripped.is_some()
    }

    /// Replace the target's window rects for `size`. An empty answer clears
    /// stale rects so that frame size is held again.
    pub fn learn(&mut self, size: (u32, u32), rects: &[Value]) {
        let filtered = filter_rects(rects);
        let has_rects = !filtered.is_empty();
        self.by_size.insert(size, filtered);
        if has_rects && self.unknown == Some(size) {
            self.unknown = None;
        }
    }

    pub fn check_frame(&mut self, data: &[u8]) -> Result<bool, String> {
        if self.tripped.is_some() {
            self.blocked += 1;
            return Ok(false);
        }
        let img = decode(data)?;
        let size = (img.width(), img.height());
        let rects = match self.by_size.get(&size) {
            Some(r) => r.as_slice(),
            None => self.any_size.as_slice(),
        };
        let frac = if rects.is_empty() {
            1.0
        } else {
            lit_outside_rects_image(&img, rects, 6)
        };
        let ok = !rects.is_empty() && frac <= self.limit;
        if self.log.len() < 64 {
            let rounded = (frac * 10_000.0).round() / 10_000.0;
            self.log.push((size.0, size.1, rounded, ok));
        }
        let now = Instant::now();
        if rects.is_empty() {
            self.unknown = Some(size);
            self.held += 1;
            match self.held_since {
                None => self.held_since = Some(now),
                Some(since) if now.duration_since(since) > self.max_held => {
                    self.tripped = Some(format!(
                        "frames held (unknown size {}x{}) for over {} s",
                        size.0,
                        size.1,
                        self.max_held.as_secs_f64()
                    ));
                }
                Some(_) => {}
            }
            return Ok(false);
        }
        self.held_since = None;
        if frac > self.worst {
            self.worst = frac;
        }
        if ok {
            self.passed += 1;
        } else {
            self.blocked += 1;
            self.tripped = Some(format!(
                "{}x{} frame {:.2}% lit outside the target's windows",
                size.0,
                size.1,
                frac * 100.0
            ));
        }
        Ok(ok)
    }
}

/// `check`: refuse a frame lit outside the box by more than `limit`.
pub fn check(data: &[u8], b: (i64, i64, i64, i64), limit: f64) -> Result<(), String> {
    let frac = lit_outside(data, b)?;
    if frac > limit {
        return Err(format!(
            "frame shows content outside the target app ({:.1}% lit); refusing to continue",
            frac * 100.0
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luma_is_pillows_fixed_point() {
        assert_eq!(luma(255, 255, 255), 255);
        assert_eq!(luma(0, 0, 0), 0);
        assert_eq!(luma(81, 0, 0), 24);
        assert_eq!(luma(82, 0, 0), 25);
        assert_eq!(luma(0, 41, 0), 24);
        assert_eq!(luma(0, 42, 0), 25);
        assert_eq!(luma(0, 0, 214), 24);
        assert_eq!(luma(0, 0, 215), 25);
    }

    #[test]
    fn an_inverted_box_is_refused_by_name() {
        let img = RgbImage::new(4, 4);
        assert_eq!(
            lit_outside_image(&img, (3, 0, 2, 3)).unwrap_err(),
            "box needs x0 <= x1 and y0 <= y1 (got (3, 0, 2, 3))"
        );
        assert_eq!(
            lit_outside_image(&img, (0, 3, 2, 2)).unwrap_err(),
            "box needs x0 <= x1 and y0 <= y1 (got (0, 3, 2, 2))"
        );
    }
}
