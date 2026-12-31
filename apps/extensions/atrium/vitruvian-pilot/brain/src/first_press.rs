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

//! First-press guesser, ported from Freefall's `brain/first_press.py`.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use fancy_regex::{Regex, RegexBuilder};
use freefall_lines::commands::element_name;
use freefall_lines::elements::ElementTable;
use freefall_pycompat::pattern::{Flags, translate};
use freefall_pycompat::re::BACKTRACK_LIMIT;
use freefall_pycompat::text::lower;
use serde_json::Value;

use crate::element_gate::Element;

pub const MAX_CANDIDATES: usize = 24;

pub const PRESSABLE: &[&str] = &[
    "AXButton",
    "AXCheckBox",
    "AXRadioButton",
    "AXMenuItem",
    "AXMenuButton",
    "AXPopUpButton",
    "AXLink",
    "AXDisclosureTriangle",
    "AXTab",
    "AXCell",
    "AXRow",
    "button",
    "link",
    "tab",
    "menuitem",
    "cell",
    "row",
    "checkbox",
    "radio",
];

const STOP: &[&str] = &[
    "a", "an", "the", "to", "of", "in", "on", "for", "and", "or", "my", "this", "that", "it", "is",
    "be",
];

fn word_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        let p = translate(r"\w+", Flags::default());
        RegexBuilder::new(&p)
            .backtrack_limit(BACKTRACK_LIMIT)
            .build()
            .expect("valid word pattern")
    })
}

/// Pressable, enabled, named elements in table order, capped at `MAX_CANDIDATES`.
pub fn candidates(table: &ElementTable) -> Vec<(i64, Element)> {
    let mut out = Vec::new();
    for (n, el) in &table.elements {
        let pressable = el
            .get("role")
            .and_then(Value::as_str)
            .is_some_and(|r| PRESSABLE.contains(&r));
        let enabled = el.get("enabled") != Some(&Value::Bool(false));
        if pressable && enabled && !element_name(&Value::Object(el.clone())).is_empty() {
            out.push((*n, el.clone()));
            if out.len() == MAX_CANDIDATES {
                break;
            }
        }
    }
    out
}

/// Python `words(text)`: `\w+` tokens on `text.lower()`, excluding `STOP`.
pub fn words(text: &str) -> BTreeSet<String> {
    let lowered = lower(text);
    word_re()
        .find_iter(&lowered)
        .filter_map(|m| m.ok().map(|m| m.as_str().to_string()))
        .filter(|w| !STOP.contains(&w.as_str()))
        .collect()
}

/// The one candidate whose name shares the most words with `task`, or `None`
/// on zero overlap or a tie.
pub fn guess(task: &str, cands: &[(i64, Element)]) -> Option<i64> {
    let said = words(task);
    let mut scored: Vec<(usize, i64)> = cands
        .iter()
        .map(|(n, el)| {
            let name_words = words(&element_name(&Value::Object(el.clone())));
            (said.intersection(&name_words).count(), *n)
        })
        .collect();
    scored.sort_by(|a, b| b.cmp(a));
    let first = scored.first()?;
    if first.0 == 0 || scored.get(1).is_some_and(|second| second.0 == first.0) {
        return None;
    }
    Some(first.1)
}
