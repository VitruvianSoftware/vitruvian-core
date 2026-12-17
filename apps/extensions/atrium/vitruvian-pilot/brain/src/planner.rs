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

//! The planner: the model that writes one command per line.
//!
//! Only Freefall's scripted demo model (`fake:demo`) is ported so far. Real
//! model adapters come next; until then this brain plans nothing else.

use crate::frame::Frame;

/// Writes the command lines for a task, given the screen it sees.
pub trait Planner: Send + Sync {
    /// The provider string the session reports in `session.created`.
    fn provider(&self) -> &str;
    /// The planner's whole reply for one turn.
    fn plan(&self, task: &str, frame: &Frame) -> String;
}

/// Freefall's `fake:demo` provider (`freefall/providers/fake.py`): a dry run
/// that says what it is, points, clicks, types and finishes.
pub struct FakeDemo;

impl Planner for FakeDemo {
    fn provider(&self) -> &str {
        "fake:demo"
    }

    fn plan(&self, _task: &str, frame: &Frame) -> String {
        demo_script(Some(frame))
    }
}

/// `_demo_script`: keep the original target (640, 360) when it fits in the
/// frame, otherwise use the frame's centre.
pub fn demo_script(frame: Option<&Frame>) -> String {
    let (mut x, mut y) = (640, 360);
    if let Some(f) = frame
        && (x >= f.width || y >= f.height)
    {
        x = f.width / 2;
        y = f.height / 2;
    }
    format!(
        "say \"This is a dry run. I plan every click and key, and post nothing.\"\n\
         move {x} {y}\n\
         click {x} {y}\n\
         type \"hello from Freefall\"\n\
         done \"dry run finished, nothing was sent to your apps\"\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: u32, height: u32) -> Frame {
        Frame {
            seq: 1,
            t: 0.0,
            width,
            height,
            display: 1,
            jpeg: vec![],
        }
    }

    #[test]
    fn keeps_the_original_point_when_it_fits() {
        assert!(demo_script(Some(&frame(1280, 800))).contains("click 640 360\n"));
    }

    #[test]
    fn uses_the_centre_of_a_small_frame() {
        // Either side too small moves both coordinates to the centre, as in Python.
        assert!(demo_script(Some(&frame(128, 96))).contains("move 64 48\nclick 64 48\n"));
        assert!(demo_script(Some(&frame(2000, 300))).contains("click 1000 150\n"));
    }
}
