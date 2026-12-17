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

//! A small Markdown-to-HTML renderer for the help articles. It reads only
//! what the articles use: `##` and `###` headings, paragraphs, bullet and
//! numbered lists, tables, fenced code, and inline code, **bold**, links and
//! bare `https://` addresses. Every piece of text is escaped
//! ([`crate::dashboard::pages::esc`]), raw HTML is never passed through, and
//! a link is made only for an `https://`, `http://` or `/` address.

use crate::dashboard::pages::esc;

/// The article body as HTML.
pub fn to_html(md: &str) -> String {
    let mut out = String::new();
    let mut para: Vec<&str> = Vec::new();
    let mut list: Option<List> = None;
    let mut table: Vec<&str> = Vec::new();
    let mut code: Option<Vec<&str>> = None;

    for line in md.lines() {
        if let Some(lines) = code.as_mut() {
            if line.trim_start().starts_with("```") {
                out.push_str(&format!(
                    "<pre><code>{}</code></pre>\n",
                    esc(&lines.join("\n"))
                ));
                code = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        let trimmed = line.trim();
        if trimmed.starts_with('|') {
            flush_para(&mut out, &mut para);
            flush_list(&mut out, &mut list);
            table.push(trimmed);
            continue;
        }
        flush_table(&mut out, &mut table);
        if trimmed.starts_with("```") {
            flush_para(&mut out, &mut para);
            flush_list(&mut out, &mut list);
            code = Some(Vec::new());
        } else if trimmed.is_empty() {
            flush_para(&mut out, &mut para);
            flush_list(&mut out, &mut list);
        } else if let Some(h) = trimmed.strip_prefix("### ") {
            flush_para(&mut out, &mut para);
            flush_list(&mut out, &mut list);
            out.push_str(&format!("<h3>{}</h3>\n", inline(h)));
        } else if let Some(h) = trimmed
            .strip_prefix("## ")
            .or_else(|| trimmed.strip_prefix("# "))
        {
            flush_para(&mut out, &mut para);
            flush_list(&mut out, &mut list);
            out.push_str(&format!("<h2>{}</h2>\n", inline(h)));
        } else if let Some((ordered, item)) = list_item(trimmed) {
            flush_para(&mut out, &mut para);
            match list.as_mut() {
                Some(l) if l.ordered == ordered => l.items.push(item.to_string()),
                _ => {
                    flush_list(&mut out, &mut list);
                    list = Some(List {
                        ordered,
                        items: vec![item.to_string()],
                    });
                }
            }
        } else if line.starts_with("  ") && list.is_some() {
            // A continuation of the list item above.
            if let Some(last) = list.as_mut().and_then(|l| l.items.last_mut()) {
                last.push(' ');
                last.push_str(trimmed);
            }
        } else {
            flush_list(&mut out, &mut list);
            para.push(trimmed);
        }
    }
    if let Some(lines) = code {
        // A fence that never closes still shows what it held.
        out.push_str(&format!(
            "<pre><code>{}</code></pre>\n",
            esc(&lines.join("\n"))
        ));
    }
    flush_para(&mut out, &mut para);
    flush_list(&mut out, &mut list);
    flush_table(&mut out, &mut table);
    out
}

struct List {
    ordered: bool,
    items: Vec<String>,
}

/// `- item`, `* item` or `12. item`: whether it is numbered, and the text.
fn list_item(line: &str) -> Option<(bool, &str)> {
    if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
        return Some((false, rest));
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && digits <= 3 {
        if let Some(rest) = line[digits..].strip_prefix(". ") {
            return Some((true, rest));
        }
    }
    None
}

fn flush_para(out: &mut String, para: &mut Vec<&str>) {
    if !para.is_empty() {
        out.push_str(&format!("<p>{}</p>\n", inline(&para.join(" "))));
        para.clear();
    }
}

fn flush_list(out: &mut String, list: &mut Option<List>) {
    if let Some(l) = list.take() {
        let (open, close) = if l.ordered {
            ("<ol class=\"steps\">", "</ol>")
        } else {
            ("<ul>", "</ul>")
        };
        out.push_str(open);
        for item in &l.items {
            out.push_str(&format!("<li>{}</li>", inline(item)));
        }
        out.push_str(close);
        out.push('\n');
    }
}

fn cells(row: &str) -> Vec<&str> {
    row.trim_matches('|').split('|').map(str::trim).collect()
}

fn flush_table(out: &mut String, table: &mut Vec<&str>) {
    if table.is_empty() {
        return;
    }
    let is_rule = |row: &str| row.bytes().all(|b| matches!(b, b'|' | b'-' | b':' | b' '));
    let mut html = String::from("<table>");
    let mut header = true;
    for (n, row) in table.iter().enumerate() {
        if n == 1 && is_rule(row) {
            continue;
        }
        let tag = if header && table.get(1).is_some_and(|r| is_rule(r)) {
            "th"
        } else {
            "td"
        };
        header = false;
        html.push_str("<tr>");
        for cell in cells(row) {
            html.push_str(&format!("<{tag}>{}</{tag}>", inline(cell)));
        }
        html.push_str("</tr>");
    }
    html.push_str("</table>\n");
    out.push_str(&html);
    table.clear();
}

/// Whether a link may point here: a web address or a path on this site.
fn safe_href(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://") || url.starts_with('/'))
        && !url.starts_with("//")
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn link(href: &str, text_html: &str) -> String {
    format!(
        "<a href=\"{}\" rel=\"noopener noreferrer\">{text_html}</a>",
        esc(href)
    )
}

/// Inline Markdown as escaped HTML.
fn inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                out.push_str(&format!("<code>{}</code>", esc(&after[..end])));
                i += end + 2;
                continue;
            }
        } else if let Some(after) = rest.strip_prefix("**") {
            if let Some(end) = after.find("**").filter(|&e| e > 0) {
                out.push_str(&format!("<strong>{}</strong>", inline(&after[..end])));
                i += end + 4;
                continue;
            }
        } else if let Some(after) = rest.strip_prefix('[') {
            if let Some((label, tail)) = after.split_once("](") {
                if let Some((url, _)) = tail.split_once(')') {
                    if !label.contains('[') {
                        let label_html = inline(label);
                        out.push_str(&if safe_href(url) {
                            link(url, &label_html)
                        } else {
                            label_html
                        });
                        i += 1 + label.len() + 2 + url.len() + 1;
                        continue;
                    }
                }
            }
        } else if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '<' || c == '"')
                .unwrap_or(rest.len());
            let url = rest[..end].trim_end_matches(['.', ',', ';', ':', ')', '!', '?']);
            if safe_href(url) && url.len() > "https://".len() {
                out.push_str(&link(url, &esc(url)));
                i += url.len();
                continue;
            }
        }
        let c = rest.chars().next().expect("i is inside the text");
        out.push_str(&esc(c.encode_utf8(&mut [0; 4])));
        i += c.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_paragraphs_and_lists() {
        let html = to_html(
            "Intro line one\nline two.\n\n## Steps\n\n1. First\n2. Second\n\n- a\n- b\n\n### Sub\n\nEnd.",
        );
        assert_eq!(
            html,
            "<p>Intro line one line two.</p>\n<h2>Steps</h2>\n\
             <ol class=\"steps\"><li>First</li><li>Second</li></ol>\n\
             <ul><li>a</li><li>b</li></ul>\n<h3>Sub</h3>\n<p>End.</p>\n"
        );
    }

    #[test]
    fn inline_code_bold_and_links() {
        let html =
            to_html("Run `vrelay login` **now**, see [the page](https://example.com/a?b=1&c=2).");
        assert_eq!(
            html,
            "<p>Run <code>vrelay login</code> <strong>now</strong>, see \
             <a href=\"https://example.com/a?b=1&amp;c=2\" rel=\"noopener noreferrer\">the page</a>.</p>\n"
        );
    }

    #[test]
    fn a_bare_address_becomes_a_link_without_its_closing_punctuation() {
        let html = to_html("Open https://relay.vitruviansoftware.dev/help.");
        assert!(
            html.contains("<a href=\"https://relay.vitruviansoftware.dev/help\" rel=\"noopener noreferrer\">https://relay.vitruviansoftware.dev/help</a>.</p>"),
            "{html}"
        );
    }

    #[test]
    fn code_blocks_keep_their_text_and_escape_it() {
        let html = to_html("```\nv=<version>; echo \"$v\" && ls\n  indented\n```\nAfter.");
        assert_eq!(
            html,
            "<pre><code>v=&lt;version&gt;; echo &quot;$v&quot; &amp;&amp; ls\n  indented</code></pre>\n<p>After.</p>\n"
        );
    }

    #[test]
    fn tables_have_a_header_row() {
        let html = to_html("| Setting | What |\n|---|---|\n| `a` | b < c |\n");
        assert_eq!(
            html,
            "<table><tr><th>Setting</th><th>What</th></tr>\
             <tr><td><code>a</code></td><td>b &lt; c</td></tr></table>\n"
        );
    }

    #[test]
    fn nothing_from_the_text_becomes_markup() {
        let html = to_html(
            "<script>alert(1)</script> <img src=x onerror=y>\n\n\
             [bad](javascript:alert(1)) [worse](//evil.example/x) [ok](/help)\n\n\
             - <b>item</b>\n\n```\n</pre><script>\n```\n",
        );
        assert!(!html.contains("<script"), "{html}");
        assert!(!html.contains("<img"), "{html}");
        assert!(!html.contains("<b>"), "{html}");
        assert!(!html.contains("javascript:"), "{html}");
        assert!(!html.contains("evil.example"), "{html}");
        assert!(
            html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
            "{html}"
        );
        assert!(html.contains("<a href=\"/help\""), "{html}");
        assert!(html.contains("&lt;/pre&gt;&lt;script&gt;"), "{html}");
    }

    #[test]
    fn an_attribute_breaking_address_cannot_escape_its_quotes() {
        let html = to_html("[x](https://a.example/\"onmouseover=\"alert(1))");
        assert!(!html.contains("onmouseover=\"alert"), "{html}");
        let bare = to_html("https://a.example/x\"onmouseover=\"y");
        assert!(!bare.contains("\"onmouseover"), "{bare}");
    }

    #[test]
    fn unclosed_marks_are_just_text_and_multibyte_text_survives() {
        assert_eq!(to_html("a `b and **c [d"), "<p>a `b and **c [d</p>\n");
        assert_eq!(to_html("café – ok"), "<p>café – ok</p>\n");
        assert_eq!(
            to_html("```\nnever closed"),
            "<pre><code>never closed</code></pre>\n"
        );
    }

    #[test]
    fn every_shipped_article_renders_with_no_raw_markup_left() {
        for a in crate::support::articles::all() {
            let html = to_html(&a.body);
            assert!(html.len() > a.body.len() / 2, "{}", a.id);
            for left in ["**", "```", "\n## ", "](", "<script"] {
                assert!(!html.contains(left), "{} still has {left:?}", a.id);
            }
        }
    }
}
