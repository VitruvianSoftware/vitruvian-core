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

//! Choose a control by number (Pilot's own, from OpenSky): "show numbers"
//! puts a numbered badge on each control in the app's accessibility table
//! (`step K #K`, Freefall's own drawing), "click 2" presses control #2
//! (`click #2`, Freefall's element press) and "hide numbers" clears them.
//! The lines go through the same parser, safety gate and mode as any
//! instant command; no model is called. Off unless the brain is started with
//! it (`Options::numbers`), so Freefall's own sessions are unchanged.

use freefall_lines::elements::ElementTable;

/// The most badges one "show numbers" draws (`step` numbers go to 99).
pub const MAX_BADGES: usize = 60;

/// What a request asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    Show,
    Hide,
    /// Press control `n`.
    Press(i64),
}

/// The request, when it is one of these; anything else goes on as before.
pub fn match_ask(text: &str) -> Option<Ask> {
    let t: String = text
        .trim()
        .trim_end_matches(['.', '!'])
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let t = t.strip_prefix("please ").unwrap_or(&t);
    match t {
        "show numbers" | "show the numbers" | "number the controls" | "label the controls" => {
            return Some(Ask::Show);
        }
        "hide numbers" | "hide the numbers" | "clear the numbers" | "clear numbers" => {
            return Some(Ask::Hide);
        }
        _ => {}
    }
    let rest = ["click ", "press ", "tap ", "choose ", "pick "]
        .iter()
        .find_map(|v| t.strip_prefix(v))?;
    let rest = rest.strip_prefix("number ").unwrap_or(rest);
    let rest = rest.strip_prefix('#').unwrap_or(rest);
    (!rest.is_empty() && rest.len() <= 3 && rest.chars().all(|c| c.is_ascii_digit()))
        .then(|| rest.parse().ok())
        .flatten()
        .filter(|n| (1..=99).contains(n))
        .map(Ask::Press)
}

/// How long badges drawn on their own layer stay (`ink.draw` shape
/// `numbers`, a client with `numbers.badges`).
pub const BADGE_TTL_MS: i64 = 60_000;

/// The controls a client with `numbers.badges` numbers all at once: every
/// one in the table a step badge can name (1 to 99), or what to tell the
/// person.
pub fn badge_numbers(table: Option<&ElementTable>) -> Result<Vec<i64>, String> {
    let table = table
        .filter(|t| !t.elements.is_empty())
        .ok_or("Pick an app under App first: the numbers label that app's controls.")?;
    Ok(table
        .elements
        .iter()
        .map(|(n, _)| *n)
        .filter(|n| (1..=99).contains(n))
        .collect())
}

/// The lines for `ask` on `table` (the frame's accessibility elements) in a
/// frame `width` x `height`, or what to tell the person.
pub fn lines(
    ask: &Ask,
    table: Option<&ElementTable>,
    width: i64,
    height: i64,
) -> Result<Vec<String>, String> {
    let need = "Pick an app under App first: the numbers label that app's controls.";
    match ask {
        Ask::Hide => Ok(vec![format!("erase 0 0 {width} {height}")]),
        Ask::Show => {
            let table = table.filter(|t| !t.elements.is_empty()).ok_or(need)?;
            Ok(table
                .elements
                .iter()
                .map(|(n, _)| *n)
                .filter(|n| (1..=99).contains(n))
                .take(MAX_BADGES)
                .map(|n| format!("step {n} #{n}"))
                .collect())
        }
        Ask::Press(n) => {
            let table = table.filter(|t| !t.elements.is_empty()).ok_or(need)?;
            if !table.elements.iter().any(|(id, _)| id == n) {
                return Err(format!(
                    "There is no control {n} now. Say “show numbers” to see them again."
                ));
            }
            Ok(vec![format!("click #{n}")])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_read_plainly() {
        assert_eq!(match_ask("Show numbers"), Some(Ask::Show));
        assert_eq!(match_ask("please show the numbers."), Some(Ask::Show));
        assert_eq!(match_ask("hide numbers"), Some(Ask::Hide));
        assert_eq!(match_ask("click 2"), Some(Ask::Press(2)));
        assert_eq!(match_ask("Click #12"), Some(Ask::Press(12)));
        assert_eq!(match_ask("press number 7"), Some(Ask::Press(7)));
        for not in [
            "click",
            "click 0",
            "click 100",
            "click 2 then 3",
            "click the 2nd one",
            "show me numbers on the page",
            "click 1200 300",
            "scroll down",
        ] {
            assert_eq!(match_ask(not), None, "{not}");
        }
    }

    fn table(ids: &[i64]) -> ElementTable {
        ElementTable {
            table: "t1".into(),
            frame_seq: 1,
            width: 800,
            height: 600,
            elements: ids.iter().map(|&n| (n, serde_json::Map::new())).collect(),
            truncated: false,
        }
    }

    #[test]
    fn badges_and_presses_name_the_tables_elements() {
        assert_eq!(
            lines(&Ask::Show, Some(&table(&[1, 2, 140])), 800, 600).unwrap(),
            ["step 1 #1", "step 2 #2"],
            "a badge goes to 99"
        );
        let many: Vec<i64> = (1..=99).collect();
        assert_eq!(
            lines(&Ask::Show, Some(&table(&many)), 800, 600)
                .unwrap()
                .len(),
            MAX_BADGES
        );
        assert_eq!(
            lines(&Ask::Press(2), Some(&table(&[1, 2])), 800, 600).unwrap(),
            ["click #2"]
        );
        assert!(
            lines(&Ask::Press(3), Some(&table(&[1, 2])), 800, 600)
                .unwrap_err()
                .contains("no control 3")
        );
        assert!(
            lines(&Ask::Show, None, 800, 600)
                .unwrap_err()
                .contains("Pick an app")
        );
        assert!(
            lines(&Ask::Press(1), Some(&table(&[])), 800, 600)
                .unwrap_err()
                .contains("Pick an app")
        );
        assert_eq!(
            lines(&Ask::Hide, None, 800, 600).unwrap(),
            ["erase 0 0 800 600"]
        );
    }
}
