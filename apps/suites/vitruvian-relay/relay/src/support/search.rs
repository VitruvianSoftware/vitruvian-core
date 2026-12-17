// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! Ranking the help articles for a few words. Plain keyword matching, no
//! model: lower-case word tokens, a light stem so `pausing` finds `pause`,
//! and a heavier weight for a hit in the title or the tags than in the
//! summary or the body.

use std::collections::HashSet;

use super::articles::{all, Article};

/// The most results one search returns.
pub const MAX_RESULTS: usize = 4;
/// The longest query looked at; the rest is ignored.
const MAX_QUERY_CHARS: usize = 300;
/// The most distinct words looked at.
const MAX_WORDS: usize = 12;

const TITLE_WEIGHT: u32 = 8;
const TAG_WEIGHT: u32 = 6;
const SUMMARY_WEIGHT: u32 = 3;
const BODY_WEIGHT: u32 = 1;
/// A body mentions a common word often; past this it adds nothing.
const BODY_HITS_CAP: u32 = 3;
/// For a problem, an article tagged as troubleshooting gets a nudge up.
const TROUBLESHOOTING_BONUS: u32 = 3;

/// Words that say nothing about which article is meant.
const STOP_WORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "can", "do", "does", "for", "from", "get", "how",
    "i", "if", "in", "is", "it", "my", "of", "on", "or", "so", "the", "to", "what", "when", "why",
    "with", "you", "your", "me", "not", "that", "this", "have", "has", "will", "cant", "wont",
    // What is left of a contraction once the apostrophe splits it: can't, isn't, it's.
    "t", "s", "isn", "aren", "don", "doesn", "didn", "wasn", "won", "couldn", "wouldn",
];

/// The product's own name is in nearly every article, so it ranks none of
/// them; it counts only when nothing more specific was asked.
const PRODUCT_WORDS: &[&str] = &["relay", "vitruvian", "desktop"];

/// What kind of help is wanted. A problem leans toward troubleshooting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Question,
    Problem,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "question" => Some(Kind::Question),
            "problem" => Some(Kind::Problem),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Hit {
    pub article: &'static Article,
    pub score: u32,
}

/// Lower-case word tokens: letters, digits and `_` (so `check_request` is one
/// word).
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

/// A crude stem, applied to the query and the articles alike so they meet:
/// `pausing`, `paused` and `pause` all become `paus`.
fn stem(word: &str) -> String {
    let mut w = word.to_string();
    for (suffix, min) in [("ing", 5), ("ed", 4), ("es", 4), ("s", 4)] {
        if w.len() > min && w.ends_with(suffix) && !w.ends_with("ss") {
            w.truncate(w.len() - suffix.len());
            break;
        }
    }
    if w.len() > 3 && w.ends_with('e') {
        w.pop();
    }
    w
}

fn stems(text: &str) -> HashSet<String> {
    words(text).map(|w| stem(&w)).collect()
}

/// The distinct stems of a query, without filler words and, when something
/// more specific is left, without the product's name. If only filler is left,
/// the filler counts (a query of "how to" still means something).
fn query_stems(query: &str) -> Vec<String> {
    let query: String = query.chars().take(MAX_QUERY_CHARS).collect();
    let all: Vec<String> = words(&query).collect();
    let meaningful: Vec<&String> = all
        .iter()
        .filter(|w| !STOP_WORDS.contains(&w.as_str()))
        .collect();
    let keep: Vec<&String> = meaningful
        .iter()
        .copied()
        .filter(|w| !PRODUCT_WORDS.contains(&w.as_str()))
        .collect();
    let keep = if keep.is_empty() { meaningful } else { keep };
    let chosen: Vec<&String> = if keep.is_empty() {
        all.iter().collect()
    } else {
        keep
    };
    let mut seen = HashSet::new();
    chosen
        .into_iter()
        .map(|w| stem(w))
        .filter(|s| seen.insert(s.clone()))
        .take(MAX_WORDS)
        .collect()
}

fn score(article: &Article, wanted: &[String]) -> u32 {
    let title = stems(&article.title);
    let tags = stems(&article.tags.join(" "));
    let summary = stems(&article.summary);
    let body: Vec<String> = words(&article.body).map(|w| stem(&w)).collect();
    wanted
        .iter()
        .map(|w| {
            let mut s = 0;
            if title.contains(w) {
                s += TITLE_WEIGHT;
            }
            if tags.contains(w) {
                s += TAG_WEIGHT;
            }
            if summary.contains(w) {
                s += SUMMARY_WEIGHT;
            }
            let in_body = body.iter().filter(|b| *b == w).count() as u32;
            s + in_body.min(BODY_HITS_CAP) * BODY_WEIGHT
        })
        .sum()
}

/// The articles that best match `query`, best first, at most
/// [`MAX_RESULTS`]. Articles that match far less than the best are left out,
/// and an empty list means nothing matched.
pub fn search(query: &str, kind: Option<Kind>) -> Vec<Hit> {
    let wanted = query_stems(query);
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<Hit> = all()
        .iter()
        .map(|article| Hit {
            article,
            score: score(article, &wanted),
        })
        .filter(|h| h.score > 0)
        .map(|mut h| {
            if kind == Some(Kind::Problem) && h.article.tags.iter().any(|t| t == "troubleshooting")
            {
                h.score += TROUBLESHOOTING_BONUS;
            }
            h
        })
        .collect();
    // Best first; a tie keeps the articles' own order.
    hits.sort_by_key(|h| std::cmp::Reverse(h.score));
    let best = hits.first().map_or(0, |h| h.score);
    hits.retain(|h| h.score * 4 >= best);
    hits.truncate(MAX_RESULTS);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top(query: &str) -> &'static str {
        search(query, None)
            .first()
            .unwrap_or_else(|| panic!("no hit for {query:?}"))
            .article
            .id
            .as_str()
    }

    #[test]
    fn stems_meet_in_the_middle() {
        assert_eq!(stem("pausing"), stem("pause"));
        assert_eq!(stem("paused"), stem("pause"));
        assert_eq!(stem("computers"), stem("computer"));
        assert_eq!(stem("devices"), stem("device"));
        assert_eq!(stem("limits"), stem("limit"));
        assert_ne!(stem("class"), stem("clas"));
    }

    #[test]
    fn obvious_questions_find_the_obvious_article() {
        for (query, id) in [
            ("computer offline", "computer-shows-offline"),
            ("my mac says it is offline", "computer-shows-offline"),
            ("gemini connector", "add-the-relay-to-gemini"),
            ("how do I add it to claude", "add-the-relay-to-claude"),
            ("pause", "pause-and-resume-remote-access"),
            (
                "how do I stop remote access",
                "pause-and-resume-remote-access",
            ),
            ("pausing the relay", "pause-and-resume-remote-access"),
            ("what is the relay", "what-is-vitruvian-desktop-relay"),
            ("update vrelay", "update-vrelay"),
            (
                "rules.toml hidden tools",
                "rules-toml-hide-tools-and-ask-less-often",
            ),
            (
                "what does the relay keep, privacy",
                "privacy-what-the-relay-keeps",
            ),
            ("too many requests rate limit", "limits-and-rate-limits"),
            (
                "check_request waiting for approval",
                "approvals-allow-and-deny",
            ),
            ("install vrelay", "install-vrelay-on-a-mac"),
            (
                "command took too long 90 seconds",
                "long-running-commands-and-background-jobs",
            ),
            ("the device argument", "using-several-computers"),
            (
                "vrelay login limit of 5 computers",
                "sign-in-and-connect-a-computer",
            ),
        ] {
            assert_eq!(top(query), id, "{query:?}");
        }
    }

    #[test]
    fn the_ends_of_contractions_are_not_search_words() {
        assert_eq!(
            query_stems("my computer isn't connecting, it's offline"),
            ["computer", "connect", "offlin"]
        );
        assert_eq!(query_stems("can't connect"), ["connect"]);
        assert_eq!(
            top("my computer isn't connecting, it's offline"),
            "computer-shows-offline"
        );
    }

    #[test]
    fn a_query_that_matches_nothing_finds_nothing() {
        assert!(search("zzzzqqqq", None).is_empty());
        assert!(search("", None).is_empty());
        assert!(search("   !!! ", None).is_empty());
    }

    #[test]
    fn results_are_few_and_best_first() {
        let hits = search("computer", None);
        assert!(!hits.is_empty() && hits.len() <= MAX_RESULTS);
        assert!(hits.windows(2).all(|w| w[0].score >= w[1].score));
    }

    #[test]
    fn a_problem_leans_toward_troubleshooting_and_a_question_does_not() {
        let q = search("computer", Some(Kind::Question));
        let p = search("computer", Some(Kind::Problem));
        let score_of =
            |hits: &[Hit], id: &str| hits.iter().find(|h| h.article.id == id).map(|h| h.score);
        let (plain, nudged) = (
            score_of(&q, "computer-shows-offline"),
            score_of(&p, "computer-shows-offline"),
        );
        assert_eq!(nudged.unwrap(), plain.unwrap() + TROUBLESHOOTING_BONUS);
        // An article that is not troubleshooting is not nudged.
        assert_eq!(
            score_of(&q, "using-several-computers"),
            score_of(&p, "using-several-computers")
        );
    }

    #[test]
    fn a_title_word_outweighs_a_body_word() {
        // `jobs` is in the title and tags of one article and only the body of others.
        assert_eq!(top("jobs"), "long-running-commands-and-background-jobs");
    }

    #[test]
    fn a_very_long_query_is_cut_not_refused() {
        let long = "offline ".repeat(1000);
        assert_eq!(top(&long), "computer-shows-offline");
    }
}
