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

//! The public help pages: `GET /help` (every article's title and summary) and
//! `GET /help/{id}` (one article). No sign-in: they are the same words the
//! help tools give an AI app, written for anyone. They share the dashboard's
//! page frame, stylesheet, content-security policy and escaping
//! ([`crate::dashboard::pages`]); nothing here sets a cookie or reads one.

use std::time::UNIX_EPOCH;

use http::{header, Method, Response, StatusCode};

use super::articles::{self, Article};
use super::markdown;
use crate::dashboard::pages::{esc, message_page, page_shell, Ctx};
use crate::http::Body;

/// The pages say the same thing to everyone and change only with a release,
/// so a browser or a proxy may keep them for a few minutes.
const CACHE: &str = "public, max-age=300";

/// True for the requests this module answers: GET, and HEAD (the same answer
/// without a body).
pub fn wants(method: &Method, path: &str) -> bool {
    (method == Method::GET || method == Method::HEAD)
        && (path == "/help" || path.starts_with("/help/"))
}

/// The answer for `path` (one `wants` accepted). To a HEAD request it is the
/// same status and headers, with the `Content-Length` a GET would have, and
/// no body.
pub fn handle(method: &Method, path: &str) -> Response<Body> {
    let (status, html) = render(path);
    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(
            header::CACHE_CONTROL,
            if status == StatusCode::OK {
                CACHE
            } else {
                "no-store"
            },
        )
        .header(header::CONTENT_SECURITY_POLICY, crate::dashboard::CSP)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::REFERRER_POLICY, "same-origin");
    let body = if method == Method::HEAD {
        builder = builder.header(header::CONTENT_LENGTH, html.len());
        String::new()
    } else {
        html
    };
    builder
        .body(Body::new(body))
        .expect("static response parts are valid")
}

/// The status and page for `path`.
fn render(path: &str) -> (StatusCode, String) {
    let id = path.strip_prefix("/help").unwrap_or("").trim_matches('/');
    if id.is_empty() {
        return (StatusCode::OK, index_html(articles::all()));
    }
    match articles::find(id) {
        Some(article) => (StatusCode::OK, article_html(article)),
        None => (
            StatusCode::NOT_FOUND,
            message_page(
                Ctx {
                    csrf: None,
                    now: UNIX_EPOCH,
                },
                "We could not find that help article",
                "The link may be wrong. All the help articles are listed on the help page.",
                ("/help", "All help articles"),
            ),
        ),
    }
}

/// The index: one card per article.
pub fn index_html(list: &[Article]) -> String {
    let cards: String = list
        .iter()
        .map(|a| {
            format!(
                "<li class=\"card\"><a class=\"name\" href=\"/help/{}\">{}</a>\
                 <p class=\"meta\">{}</p></li>",
                esc(&a.id),
                esc(&a.title),
                esc(&a.summary)
            )
        })
        .collect();
    page_shell(
        "Help",
        &format!(
            "<h1>Help</h1>\
             <p class=\"lead\">Short answers about Vitruvian Desktop Relay: connecting a computer, \
             adding it to Claude or Gemini, approvals, and what to do when something does not work.</p>\
             <ul class=\"cards\">{cards}</ul>\
             <p class=\"meta\">Your AI app can search these articles itself with the \
             <code>search_remote_support</code> tool.</p>"
        ),
    )
}

/// One article, with the way back to the index.
pub fn article_html(a: &Article) -> String {
    page_shell(
        &a.title,
        &format!(
            "<p class=\"crumb\"><a href=\"/help\">All help articles</a></p>\
             <article class=\"help\"><h1>{}</h1><p class=\"lead\">{}</p>{}</article>",
            esc(&a.title),
            esc(&a.summary),
            markdown::to_html(&a.body)
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn article(title: &str, summary: &str, body: &str) -> Article {
        Article {
            id: "x-y".into(),
            title: title.into(),
            summary: summary.into(),
            tags: vec!["t".into()],
            body: body.into(),
        }
    }

    #[test]
    fn only_get_help_paths_are_ours() {
        assert!(wants(&Method::GET, "/help"));
        assert!(wants(&Method::HEAD, "/help/update-vrelay"));
        assert!(wants(&Method::GET, "/help/computer-shows-offline"));
        assert!(!wants(&Method::POST, "/help"));
        assert!(!wants(&Method::GET, "/helpful"));
        assert!(!wants(&Method::GET, "/"));
    }

    #[test]
    fn text_from_an_article_is_escaped_in_the_pages() {
        let evil = article(
            "<script>alert(1)</script>",
            "\"><img src=x onerror=alert(2)>",
            "<iframe src=//evil.example></iframe>\n\n[x](javascript:alert(3))",
        );
        for html in [article_html(&evil), index_html(std::slice::from_ref(&evil))] {
            for raw in ["<script>alert", "<img src=x", "<iframe", "javascript:"] {
                assert!(!html.contains(raw), "{raw} in {html}");
            }
            assert!(
                html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
                "{html}"
            );
        }
    }

    #[test]
    fn the_index_lists_every_article_with_a_link() {
        let html = index_html(articles::all());
        for a in articles::all() {
            assert!(
                html.contains(&format!("href=\"/help/{}\"", a.id)),
                "{}",
                a.id
            );
            assert!(html.contains(&esc(&a.title)), "{}", a.id);
            assert!(html.contains(&esc(&a.summary)), "{}", a.id);
        }
    }

    #[test]
    fn a_trailing_slash_is_the_index_and_junk_is_a_404() {
        assert_eq!(handle(&Method::GET, "/help/").status(), StatusCode::OK);
        for junk in ["/help/nope", "/help/../x", "/help/A_B", "/help/a/b"] {
            let r = handle(&Method::GET, junk);
            assert_eq!(r.status(), StatusCode::NOT_FOUND, "{junk}");
            assert_eq!(r.headers()[header::CACHE_CONTROL], "no-store", "{junk}");
        }
    }
}
