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

//! The site a planner's `open "name"` means: `planner_link` in upstream's
//! open_links.py. The link rules themselves are the vendored line parser's.

use freefall_lines::Command;
use freefall_lines::commands::quote;
use freefall_lines::links::link_error;
use freefall_pycompat::text::{lower, strip};

use crate::instant::instant_link;

/// Top-level domains that are also file extensions: "main.tf" is a file
/// (`FILE_LIKE_TLDS`).
const FILE_LIKE_TLDS: [&str; 18] = [
    "am", "bz", "cc", "java", "mk", "ml", "mm", "mov", "pl", "pm", "ps", "py", "rs", "sc", "sh",
    "so", "tf", "zip",
];
/// Apps in which a one-dot name is a file (`FILE_APPS`).
const FILE_APPS: [&str; 16] = [
    "finder",
    "xcode",
    "visual studio code",
    "code",
    "cursor",
    "windsurf",
    "zed",
    "nova",
    "bbedit",
    "sublime text",
    "textedit",
    "file explorer",
    "explorer",
    "files",
    "nautilus",
    "dolphin",
];
/// The Mac app's limit for a link (`MAX_LINK_CHARS`).
const MAX_LINK_CHARS: usize = 200;

/// `planner_link`: the https link a planner's `open "name"` means, else None.
/// A name of one dot is a file, not a site, when its ending is a file
/// extension or a file app is in front.
pub fn planner_link(name: &str, front: Option<&str>) -> Option<String> {
    let name = strip(name);
    let link = instant_link(name)?;
    if !link.starts_with("https://") || link == name {
        return None;
    }
    let host = name.split(['/', '#', '?']).next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("");
    if host.matches('.').count() == 1 {
        let ending = lower(host.rsplit('.').next().unwrap_or(""));
        let front = front.map(|f| lower(strip(f))).unwrap_or_default();
        if FILE_LIKE_TLDS.contains(&ending.as_str()) || FILE_APPS.contains(&front.as_str()) {
            return None;
        }
    }
    (link.chars().count() <= MAX_LINK_CHARS && link_error(&link).is_none()).then_some(link)
}

/// `_host`: https://www.claude.ai/new -> claude.ai.
pub fn host(link: &str) -> String {
    let rest = link.split_once("://").map_or(link, |(_, r)| r);
    let host = rest.split(['/', '#', '?']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or("");
    let host = lower(host.split(':').next().unwrap_or(""));
    host.strip_prefix("www.").unwrap_or(&host).to_string()
}

/// `as_sent`: a planner's `open "youtube.com"` as the https link it means,
/// None when the line runs as written. The repeat guards keep the planner's
/// own line (`source`).
pub fn as_sent(cmd: &Command, front: Option<&str>) -> Option<Command> {
    if cmd.verb != "open" {
        return None;
    }
    let link = planner_link(cmd.args.get("text")?.as_str()?, front)?;
    let mut args = cmd.args.clone();
    args.insert("text".into(), link.as_str().into());
    let mut sent = Command::new(
        &cmd.verb,
        args,
        &format!("open {}", quote(&link)),
        cmd.index,
    );
    sent.source = Some(cmd.as_written().to_string());
    Some(sent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_site_is_a_link_and_a_file_is_not() {
        let link = |name: &str, front| planner_link(name, front);
        assert_eq!(
            link("youtube.com", None).as_deref(),
            Some("https://youtube.com")
        );
        assert_eq!(
            link(" docs.rs/tokio ", Some("Google Chrome")),
            None,
            "one dot and a file ending"
        );
        assert_eq!(link("logo.ai", Some(" Finder ")), None);
        assert_eq!(
            link("logo.ai", Some("Safari")).as_deref(),
            Some("https://logo.ai")
        );
        assert_eq!(
            link("www.logo.ai", Some("Finder")).as_deref(),
            Some("https://www.logo.ai")
        );
        for name in [
            "invoice.zip",
            "Notes",
            "zoom.us",
            "https://a.dev",
            "~/a.com",
        ] {
            assert_eq!(link(name, None), None, "{name}");
        }
        assert_eq!(link(&format!("a.com/{}", "x".repeat(200)), None), None);
    }

    #[test]
    fn hosts_compare_without_www_or_port() {
        assert_eq!(host("https://www.Claude.ai:443/new?x#y"), "claude.ai");
        assert_eq!(host("https://claude.ai"), "claude.ai");
        assert_ne!(host("https://claude.ai.evil.com/"), "claude.ai");
        assert_eq!(host("https://claude.ai@evil.com/"), "evil.com");
    }

    #[test]
    fn the_sent_line_keeps_what_the_planner_wrote() {
        let mut args = serde_json::Map::new();
        args.insert("text".into(), "youtube.com".into());
        let cmd = Command::new("open", args, "open \"youtube.com\"", 3);
        let sent = as_sent(&cmd, None).unwrap();
        assert_eq!(sent.raw, "open \"https://youtube.com\"");
        assert_eq!(sent.as_written(), "open \"youtube.com\"");
        assert_eq!(as_sent(&sent, None), None, "already a link");
    }

    #[test]
    fn curated_sites_only() {
        assert_eq!(site_for("YouTube"), Some("https://youtube.com"));
        assert_eq!(site_for("the GitHub website"), Some("https://github.com"));
        assert_eq!(
            site_for("\"Google   Drive\""),
            Some("https://drive.google.com")
        );
        assert_eq!(
            site_for("Google   Drive site"),
            Some("https://drive.google.com")
        );
        assert_eq!(site_for("Unknown App"), None);
    }
}

/// Well-known sites an instant `open <name>` may mean when no app has that
/// name (`open_sites.py`).
const SITES: &[(&str, &str)] = &[
    ("youtube", "https://youtube.com"),
    ("github", "https://github.com"),
    ("gmail", "https://mail.google.com"),
    ("google drive", "https://drive.google.com"),
    ("google docs", "https://docs.google.com"),
    ("google maps", "https://maps.google.com"),
    ("wikipedia", "https://wikipedia.org"),
    ("reddit", "https://reddit.com"),
    ("linkedin", "https://linkedin.com"),
];

pub fn site_for(name: &str) -> Option<&'static str> {
    let trimmed = name
        .trim()
        .trim_matches(|c| {
            matches!(
                c,
                '"' | '\'' | '\u{201c}' | '\u{201d}' | '\u{2018}' | '\u{2019}'
            )
        })
        .to_lowercase();
    let joined = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    let key = joined.strip_prefix("the ").unwrap_or(&joined);
    let key = key
        .strip_suffix(" website")
        .or_else(|| key.strip_suffix(" web site"))
        .or_else(|| key.strip_suffix(" site"))
        .unwrap_or(key);
    SITES.iter().find(|(k, _)| *k == key).map(|(_, u)| *u)
}
