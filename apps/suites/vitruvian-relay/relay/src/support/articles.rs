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

//! The help articles: Markdown files in `articles/` (`*.markdown`), each with a short
//! front matter (`id`, `title`, `summary`, `tags`), compiled into the binary.
//! They are the one source for the public `/help` pages and for the three
//! help tools, so a person and an AI app read the same words.
//!
//! The files sit under `relay/src/` and end in `.markdown`, not `.md`, on
//! purpose: the image build's Docker context only lets `relay/src` through,
//! and the image workflow rebuilds on `relay/src/**` but ignores `*.md`, so an
//! edit to an article here changes the image and reaches the server.

use std::sync::LazyLock;

/// One help article.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Article {
    /// Stable, kebab-case: the address (`/help/{id}`) and what the tools name.
    pub id: String,
    pub title: String,
    /// One or two sentences: what search results and the index show.
    pub summary: String,
    pub tags: Vec<String>,
    /// The Markdown after the front matter.
    pub body: String,
}

/// The article files, by name (the name without `.md` must be the article's
/// `id`; a test holds that). A new article is one more line here.
const FILES: &[(&str, &str)] = &[
    (
        "what-is-vitruvian-desktop-relay",
        include_str!("articles/what-is-vitruvian-desktop-relay.markdown"),
    ),
    (
        "install-vrelay-on-a-mac",
        include_str!("articles/install-vrelay-on-a-mac.markdown"),
    ),
    (
        "sign-in-and-connect-a-computer",
        include_str!("articles/sign-in-and-connect-a-computer.markdown"),
    ),
    (
        "computer-shows-offline",
        include_str!("articles/computer-shows-offline.markdown"),
    ),
    (
        "add-the-relay-to-claude",
        include_str!("articles/add-the-relay-to-claude.markdown"),
    ),
    (
        "add-the-relay-to-gemini",
        include_str!("articles/add-the-relay-to-gemini.markdown"),
    ),
    (
        "approvals-allow-and-deny",
        include_str!("articles/approvals-allow-and-deny.markdown"),
    ),
    (
        "rules-toml-hide-tools-and-ask-less-often",
        include_str!("articles/rules-toml-hide-tools-and-ask-less-often.markdown"),
    ),
    (
        "pause-and-resume-remote-access",
        include_str!("articles/pause-and-resume-remote-access.markdown"),
    ),
    (
        "update-vrelay",
        include_str!("articles/update-vrelay.markdown"),
    ),
    (
        "long-running-commands-and-background-jobs",
        include_str!("articles/long-running-commands-and-background-jobs.markdown"),
    ),
    (
        "using-several-computers",
        include_str!("articles/using-several-computers.markdown"),
    ),
    (
        "privacy-what-the-relay-keeps",
        include_str!("articles/privacy-what-the-relay-keeps.markdown"),
    ),
    (
        "limits-and-rate-limits",
        include_str!("articles/limits-and-rate-limits.markdown"),
    ),
];

static ARTICLES: LazyLock<Vec<Article>> = LazyLock::new(|| {
    FILES
        .iter()
        .map(|(name, raw)| {
            parse(raw).unwrap_or_else(|e| panic!("help article {name} is malformed: {e}"))
        })
        .collect()
});

/// Every article, in the order of [`FILES`].
pub fn all() -> &'static [Article] {
    &ARTICLES
}

/// The article with this id, if there is one.
pub fn find(id: &str) -> Option<&'static Article> {
    all().iter().find(|a| a.id == id)
}

/// What an id may be: lower-case words joined by single hyphens.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// Reads one article file: `---`, `key: value` lines, `---`, then the body.
/// A value may be wrapped in double quotes (needed when it holds `: `).
pub fn parse(raw: &str) -> Result<Article, String> {
    let rest = raw
        .strip_prefix("---\n")
        .ok_or("the file must start with a --- line")?;
    let (front, body) = rest
        .split_once("\n---\n")
        .ok_or("the front matter must end with a --- line")?;
    let (mut id, mut title, mut summary, mut tags) = (None, None, None, None);
    for line in front.lines().filter(|l| !l.trim().is_empty()) {
        let (key, value) = line
            .split_once(':')
            .ok_or_else(|| format!("not a key: value line: {line}"))?;
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(value)
            .to_string();
        let slot = match key.trim() {
            "id" => &mut id,
            "title" => &mut title,
            "summary" => &mut summary,
            "tags" => &mut tags,
            other => return Err(format!("unknown key: {other}")),
        };
        if slot.replace(value).is_some() {
            return Err(format!("{} is given twice", key.trim()));
        }
    }
    let need = |v: Option<String>, name: &str| {
        v.filter(|s| !s.is_empty())
            .ok_or_else(|| format!("{name} is missing or empty"))
    };
    let id = need(id, "id")?;
    if !valid_id(&id) {
        return Err(format!("id {id:?} is not kebab-case"));
    }
    let tags = need(tags, "tags")?
        .split(',')
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    let body = body.trim().to_string();
    if body.is_empty() {
        return Err("the body is empty".into());
    }
    Ok(Article {
        id,
        title: need(title, "title")?,
        summary: need(summary, "summary")?,
        tags,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "---\nid: a-b\ntitle: \"Hello: world\"\nsummary: Short.\ntags: One, two words\n---\nBody here.\n";

    #[test]
    fn parses_front_matter_quotes_and_tags() {
        let a = parse(GOOD).unwrap();
        assert_eq!(a.id, "a-b");
        assert_eq!(a.title, "Hello: world");
        assert_eq!(a.summary, "Short.");
        assert_eq!(a.tags, ["one", "two words"]);
        assert_eq!(a.body, "Body here.");
    }

    #[test]
    fn refuses_a_file_that_is_not_an_article() {
        for (raw, why) in [
            ("no front matter", "must start"),
            ("---\nid: a\n", "must end"),
            (
                "---\nid: A_B\ntitle: t\nsummary: s\ntags: x\n---\nb\n",
                "kebab",
            ),
            ("---\nid: a\ntitle: t\nsummary: s\n---\nb\n", "tags"),
            (
                "---\nid: a\ntitle: t\nsummary: s\ntags: x\nzip: 1\n---\nb\n",
                "unknown key",
            ),
            (
                "---\nid: a\nid: b\ntitle: t\nsummary: s\ntags: x\n---\nb\n",
                "twice",
            ),
            ("---\nid: a\ntitle: t\nsummary: s\ntags: x\n---\n\n", "body"),
        ] {
            let e = parse(raw).unwrap_err();
            assert!(e.contains(why), "{raw:?} gave {e:?}");
        }
    }

    #[test]
    fn every_shipped_article_parses_and_matches_its_file_name() {
        assert!(all().len() >= 10, "{} articles", all().len());
        assert_eq!(all().len(), FILES.len());
        for ((name, _), a) in FILES.iter().zip(all()) {
            assert_eq!(&a.id, name, "the id must be the file name");
            assert!(!a.title.is_empty() && !a.summary.is_empty() && !a.tags.is_empty());
            assert!(a.summary.len() <= 300, "{}: summary is long", a.id);
            assert!(a.body.len() > 200, "{}: body is thin", a.id);
        }
    }

    #[test]
    fn ids_and_titles_are_unique() {
        let mut ids: Vec<&str> = all().iter().map(|a| a.id.as_str()).collect();
        let mut titles: Vec<&str> = all().iter().map(|a| a.title.as_str()).collect();
        ids.sort_unstable();
        titles.sort_unstable();
        let (n_ids, n_titles) = (ids.len(), titles.len());
        ids.dedup();
        titles.dedup();
        assert_eq!((ids.len(), titles.len()), (n_ids, n_titles));
    }

    #[test]
    fn find_knows_ids_and_nothing_else() {
        assert!(find("computer-shows-offline").is_some());
        assert!(find("nope").is_none());
        assert!(find("").is_none());
    }

    /// A reference to another article is its exact title in quotes, so a
    /// person can find it: a quoted phrase that is the start of a title but
    /// not the whole of it is a reference that has drifted.
    #[test]
    fn references_to_other_articles_use_the_exact_title() {
        for a in all() {
            for quoted in a.body.split('"').skip(1).step_by(2) {
                if quoted.len() < 12 {
                    continue;
                }
                for other in all() {
                    assert!(
                        !(other.title.starts_with(quoted) && other.title != quoted),
                        "{} quotes {quoted:?}, but the title is {:?}",
                        a.id,
                        other.title
                    );
                }
            }
        }
    }

    #[test]
    fn nothing_is_left_to_a_later_tool() {
        // The three tools another change adds are left out until they exist.
        for a in all() {
            for later in ["who_am_i", "get_tool_result", "shutdown"] {
                assert!(!a.body.contains(later), "{} mentions {later}", a.id);
            }
        }
    }
}
