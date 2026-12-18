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

//! The deny and agent rules for typed text (gate.py `text_rules`), checked
//! on one `type` line and on the whole line typed before a Return
//! (`safety::line_check`). Since Freefall 0.3.0 the vendored gate crate has
//! every part of them (the continued line, the Freefall agent, the Windows
//! Defender ask and text spelled in escape codes), so this is the crate's.
use freefall_gate::rules::Rules;
use freefall_gate::{Action, Platform};

/// `text_rules`: Deny or Confirm for typed text, with the reason; None when
/// no rule applies.
pub fn text_rules(platform: Platform, text: &str) -> Option<(Action, String)> {
    Rules::new(platform)
        .text_rules(text)
        .map(|v| (v.action, v.reason))
}
