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

//! Instant commands: a small English (and some Spanish) grammar matched
//! before any model call, as Freefall's `freefall/instant.py`.
//!
//! ```text
//! open <app or folder>         -> open "<name>"   (a real domain: an https link)
//! scroll up|down [N]           -> scroll X Y 0 DY (N notches of 3 lines, default 3)
//! scroll down a page | page down | scroll up 2 pages | half a page
//! next tab | previous tab      -> press control+tab | control+shift+tab
//! zoom in | zoom out           -> press cmd+= | cmd+-   (control off macOS)
//! find | go back | go forward | reload | new tab | undo (and Spanish)
//!                              -> one shortcut; all but undo only in a known browser
//! press <key chord> | click | double click | right click | type <text>
//! again | a little more        -> within 15 s of a scroll, the same scroll (or half)
//! another page                 -> the same scroll again within 15 s, else one page down
//! ```
//!
//! A match becomes ordinary command lines, which the session runs through
//! the safety gate and the client like a model's lines. Anything else,
//! including a phrase that only looks like one of these ("open the settings
//! and turn on dark mode"), is None and goes to the model.
//!
//! The patterns are Python's, run with Python's `re` semantics
//! (`freefall_pycompat::re`), on Python's string operations.

pub mod i18n;
mod tlds;

use std::path::Path;
use std::sync::OnceLock;

use freefall_lines::commands::{element_name, quote};
use freefall_lines::elements::{ElementTable, SECURE_ROLES};
use freefall_lines::keys::parse_combo;
use freefall_lines::links::link_error;
use freefall_pycompat::pattern::Flags;
use freefall_pycompat::re::{PyRe, group};
use freefall_pycompat::text::{
    int, is_printable, is_space, len, lower, round, rstrip, split, strip,
};
use icu_casemap::CaseMapper;
use icu_normalizer::ComposingNormalizerBorrowed;
use serde_json::Value;

fn casefold(s: &str) -> String {
    CaseMapper::new().fold_string(s).into_owned()
}

use crate::prompt::Platform;

/// "again" repeats a scroll that ran this recently.
pub const REPEAT_WINDOW_S: f64 = 15.0;
/// One scroll notch: 3 lines of 40 px in screenshot space.
const NOTCH_PX: i64 = 120;
const DEFAULT_NOTCHES: i64 = 3;
const MAX_NOTCHES: i64 = 30;
const MAX_OPEN_CHARS: usize = 60;
/// A page: this much of the frame height, so a little context stays.
const PAGE_FRACTION: f64 = 0.85;
const MAX_PAGES: i64 = 10;
/// `commands.MAX_TYPE_CHARS` and `MAX_OPEN_CHARS` (an `open` line's link).
const MAX_TYPE_CHARS: usize = 2_000;
const MAX_LINK_CHARS: usize = 200;

/// What a phrase asks for (`instant.Intent`).
#[derive(Debug, Clone, PartialEq)]
pub struct Intent {
    /// open | scroll | press | click | type | repeat | element
    pub kind: &'static str,
    /// open: the name or link; type: the text; element: the name the user said.
    pub text: String,
    pub keys: Vec<String>,
    pub dx: i64,
    pub dy: i64,
    pub button: &'static str,
    pub count: i64,
    /// repeat: 1 = again, 0.5 = a little more.
    pub scale: f64,
    /// scroll: signed pages (down > 0); `plan` turns it into pixels.
    pub pages: f64,
    /// open: said as "switch to <name>" (a name no app has goes to the planner).
    pub switch: bool,
    /// element: the id of that control in the element table.
    pub element: i64,
}

impl Intent {
    /// An intent of `kind` with nothing else set (Pilot's own kinds).
    pub fn named(kind: &'static str) -> Intent {
        Intent::new(kind)
    }

    fn new(kind: &'static str) -> Intent {
        Intent {
            kind,
            text: String::new(),
            keys: vec![],
            dx: 0,
            dy: 0,
            button: "left",
            count: 1,
            scale: 1.0,
            pages: 0.0,
            switch: false,
            element: 0,
        }
    }

    fn text(kind: &'static str, text: impl Into<String>) -> Intent {
        Intent {
            text: text.into(),
            ..Intent::new(kind)
        }
    }

    fn press<S: Into<String>>(keys: impl IntoIterator<Item = S>) -> Intent {
        Intent {
            keys: keys.into_iter().map(Into::into).collect(),
            ..Intent::new("press")
        }
    }

    fn scroll_px(dy: i64) -> Intent {
        Intent {
            dy,
            ..Intent::new("scroll")
        }
    }

    fn scroll_pages(pages: f64) -> Intent {
        Intent {
            pages,
            ..Intent::new("scroll")
        }
    }

    fn repeat(dx: i64, dy: i64, scale: f64) -> Intent {
        Intent {
            dx,
            dy,
            scale,
            ..Intent::new("repeat")
        }
    }
}

fn ci(pattern: &str) -> PyRe {
    PyRe::new(
        pattern,
        Flags {
            ignore_case: true,
            ..Flags::default()
        },
    )
}

macro_rules! pattern {
    ($name:ident, $make:expr) => {
        fn $name() -> &'static PyRe {
            static R: OnceLock<PyRe> = OnceLock::new();
            R.get_or_init(|| $make)
        }
    };
}

// Words that make a phrase a task for the model rather than an instant command.
pattern!(
    tasky,
    ci(
        r"\b(and|then|in|into|on|onto|to|with|for|from|at|about|after|before|until|so|that|which|if)\b|[,;:!?]"
    )
);
pattern!(article, ci(r"^(a|an|the|my|some|this|that|new)\b"));
pattern!(open_name, PyRe::plain(r"^[\w .'&+~/-]+$"));
pattern!(
    polite,
    ci(r"^(?:please\s+|hey\s+freefall[,\s]+|freefall[,\s]+|can you\s+|could you\s+)+")
);
pattern!(please_suffix, ci(r"\splease[.!]*$"));
pattern!(open_any, ci(r"open\s+(.+)"));
pattern!(
    verb_rest,
    PyRe::new(
        // Python's `^(\S+)...`; the translator takes `\s` inside a class.
        r"^([^\s]+)(?:\s+(.*))?$",
        Flags {
            dotall: true,
            ..Flags::default()
        }
    )
);
pattern!(
    scroll,
    ci(
        r"^scroll\s+(up|down)(?:\s+(?:by\s+)?(\d{1,3})(?:\s+(?:times|notches|steps|lines))?|\s+(a\s+(?:little\s+)?bit|a\s+little|a\s+lot|more))?$"
    )
);
pattern!(
    page_scroll,
    ci(concat!(
        r"^(?:scroll|go|move)\s+(up|down)\s+(?:by\s+)?",
        r"(?:(half)\s+(?:a\s+|of\s+a\s+)?|(a|one|two|three|four|five|\d{1,2})\s+(?:full\s+|whole\s+|entire\s+)?)",
        r"(?:page|screen)s?$"
    ))
);
pattern!(page_key, ci(r"^page\s+(up|down)$"));
pattern!(
    another_page,
    ci(r"^(?:another|one\s+more|next)\s+(?:full\s+)?(?:page|screen)$|^another(?:\s+one)?$")
);
pattern!(
    tab,
    ci(r"^(?:(?:go|switch)\s+to\s+)?(?:the\s+)?(next|previous|prev)\s+tab$")
);
pattern!(switch_rx, ci(r"^switch\s+to\s+(.+)$"));
pattern!(
    named_rx,
    PyRe::new(
        r"^(press|click)\s+(.+)$",
        Flags {
            ignore_case: true,
            dotall: true,
            ..Flags::default()
        }
    )
);
pattern!(on_the_prefix, ci(r"^(?:on\s+)?(?:the\s+)?"));
pattern!(button_suffix, ci(r"\s+button$"));
pattern!(zoom, ci(r"^zoom\s+(in|out)$"));
pattern!(
    click,
    ci(r"^(?:(double|right)[\s-]+)?click(?:\s+(?:here|there|it|that))?$")
);
pattern!(
    repeat_rx,
    ci(concat!(
        r"^(?:(again|once\s+more|one\s+more\s+time|keep\s+going|keep\s+scrolling|scroll\s+more|more)",
        r"|((?:a\s+)?(?:little|tiny|bit|wee)(?:\s+bit)?\s+more))$"
    ))
);
pattern!(the_my, ci(r"^(the|my)\s+"));
pattern!(app_suffix, ci(r"\s(app|application)$"));
pattern!(folder_suffix, ci(r"\sfolder$"));
pattern!(the_prefix, ci(r"^(the\s+)"));
pattern!(key_suffix, ci(r"\s(key|keys)$"));
pattern!(exe_suffix, PyRe::plain(r"\.exe$"));
pattern!(
    browser_family,
    PyRe::plain(concat!(
        r"^(?:google\s+chrome|chromium|microsoft\s+edge|mozilla\s+firefox|firefox|safari|brave(?:\s+browser)?|opera)",
        r"(?:\s.*)?$"
    ))
);

/// Common app shortcuts, English and Spanish, by exact phrasing only
/// (`_SHORTCUT_PHRASES`): anything longer goes to the model.
const SHORTCUTS: &[(&str, &str)] = &[
    (
        "find",
        concat!(
            r"find|find\s+(?:on|in)\s+(?:this\s+|the\s+)?page|(?:open|show)\s+(?:the\s+)?find(?:\s+bar)?",
            r"|search\s+(?:on\s+)?(?:this|the)\s+page",
            r"|abr[ea]\s+(?:la\s+)?barra\s+de\s+b[uú]squeda|buscar\s+en\s+(?:la|esta)\s+p[aá]gina"
        ),
    ),
    (
        "back",
        r"(?:go\s+)?back|go\s+back\s+a\s+page|(?:ir\s+)?atr[aá]s|vuelve\s+atr[aá]s|volver(?:\s+atr[aá]s)?|regresar",
    ),
    // A bare "forward" could mean an email.
    ("forward", r"go\s+forward|(?:ir\s+)?adelante|avanzar"),
    (
        "reload",
        concat!(
            r"(?:reload|refresh)(?:\s+(?:the|this)\s+page)?",
            r"|(?:recarga|recargar|actualiza|actualizar)(?:\s+(?:la|esta)\s+p[aá]gina)?"
        ),
    ),
    (
        "new_tab",
        r"(?:open\s+)?(?:a\s+)?new\s+tab|(?:abr[ea]\s+)?(?:una\s+)?nueva\s+pesta[nñ]a",
    ),
    (
        "undo",
        r"undo(?:\s+(?:that|it|this))?|deshac(?:er|e)(?:\s+eso)?",
    ),
];

// Python names each group (`(?P<find>...)`, read back by `lastgroup`); the
// translator takes numbered groups, so group n + 1 is SHORTCUTS[n] (the
// phrases hold no capturing group of their own).
pattern!(shortcut, {
    let alts: Vec<String> = SHORTCUTS.iter().map(|(_, rx)| format!("({rx})")).collect();
    ci(&format!("^(?:{})$", alts.join("|")))
});

/// These keys mean something else outside a browser (cmd+r is Run in
/// Xcode, cmd+[ outdents in an editor): they run only when input goes to a
/// known browser. Undo is global.
const BROWSER_ONLY: &[&str] = &["find", "back", "forward", "reload", "new_tab"];

/// Browser names as clients report them, lowercased, without ".exe".
const BROWSER_NAMES: &[&str] = &[
    "chrome",
    "msedge",
    "edge",
    "arc",
    "orion",
    "zen",
    "zen browser",
    "duckduckgo",
    "librewolf",
    "waterfox",
    "floorp",
    "vivaldi",
    "sigmaos",
    "dia",
    "comet",
    "thorium",
    "yandex",
    "whale",
    "naver whale",
    "epiphany",
    "gnome web",
    "konqueror",
];

/// `is_browser`: `app` (a reported or target app name) is a known browser.
pub fn is_browser(app: Option<&str>) -> bool {
    let Some(app) = app else {
        return false;
    };
    let lowered = lower(strip(app));
    let replaced = exe_suffix().sub(&lowered, 0, |_| String::new());
    let name = strip(&replaced);
    BROWSER_NAMES.contains(&name) || browser_family().match_(name).is_some()
}

fn shortcut_keys(name: &str, platform: Platform) -> Vec<&'static str> {
    let mac = platform == Platform::Macos;
    match name {
        "back" if mac => vec!["cmd", "["],
        "back" => vec!["alt", "left"],
        "forward" if mac => vec!["cmd", "]"],
        "forward" => vec!["alt", "right"],
        _ => {
            let key = match name {
                "find" => "f",
                "reload" => "r",
                "new_tab" => "t",
                _ => "z",
            };
            vec![if mac { "cmd" } else { "control" }, key]
        }
    }
}

/// `_quoted`: the text inside matching quotes, or None.
fn quoted(s: &str) -> Option<&str> {
    let s = strip(s);
    let chars: Vec<char> = s.chars().collect();
    if chars.len() < 2 {
        return None;
    }
    let (first, last) = (chars[0], chars[chars.len() - 1]);
    let inner = || {
        let start = first.len_utf8();
        &s[start..s.len() - last.len_utf8()]
    };
    if first == last && matches!(first, '"' | '\'' | '“') {
        return Some(inner());
    }
    if first == '“' && last == '”' {
        return Some(inner());
    }
    None
}

/// `SCHEME`: `^[a-zA-Z][a-zA-Z0-9+.-]*:`.
fn has_scheme(name: &str) -> bool {
    let mut chars = name.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    for c in chars {
        if c == ':' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')) {
            return false;
        }
    }
    false
}

/// `_DOMAIN.fullmatch(domain)` (`re.ASCII | re.I`): dot-separated labels
/// of ASCII letters, digits and inner hyphens (1-63 long), ending in 2-63
/// ASCII letters.
fn is_domain(domain: &str) -> bool {
    let parts: Vec<&str> = domain.split('.').collect();
    let Some((last, labels)) = parts.split_last() else {
        return false;
    };
    let label_ok = |l: &str| {
        let b = l.as_bytes();
        !b.is_empty()
            && b.len() <= 63
            && b[0].is_ascii_alphanumeric()
            && b[b.len() - 1].is_ascii_alphanumeric()
            && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
    };
    !labels.is_empty()
        && labels.iter().all(|l| label_ok(l))
        && (2..=63).contains(&last.len())
        && last.bytes().all(|c| c.is_ascii_alphabetic())
}

/// `str.isdecimal()`: every character a decimal digit of some script.
fn is_decimal(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| freefall_pycompat::text::digit_value(c).is_some())
}

/// `instant_link`: an explicit scheme as written (even an invalid one, so
/// the planner never retries it), or a bare name as an https link when it
/// is a host whose top-level domain is real. "budget.csv" or "Notes" stay
/// names for the client to resolve as an app or folder.
pub fn instant_link(name: &str) -> Option<String> {
    let host = name.split(['/', '#', '?']).next().unwrap_or("");
    let (domain, port) = host.split_once(':').unwrap_or((host, ""));
    let low = lower(domain);
    let mut local = ["com.", "org.", "net.", "io."]
        .iter()
        .any(|p| low.starts_with(p))
        && domain.matches('.').count() >= 2;
    local |= [".app", ".exe", ".txt", ".md", ".pdf", ".docx", ".xlsx"]
        .iter()
        .any(|s| low.ends_with(s));
    // Apps whose own name is a host (`APP_NAMES_LIKE_HOSTS`): zoom.us.app is
    // the Zoom app.
    local |= ["zoom.us", "draw.io", "battle.net"].contains(&low.as_str());
    let tld = lower(domain.rsplit('.').next().unwrap_or(""));
    let real = tlds::TLDS.binary_search(&tld.as_str()).is_ok();
    if !local && real && is_domain(domain) && (port.is_empty() || is_decimal(port)) {
        return Some(format!("https://{name}"));
    }
    has_scheme(name).then(|| name.to_string())
}

/// What a phrase may refer to besides itself.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    /// (time, dx, dy) of the last scroll that ran in this session.
    pub last_scroll: Option<(f64, i64, i64)>,
    pub now: Option<f64>,
    pub platform: Platform,
    /// The app input goes to (the target app, else the frontmost one the
    /// client reports; None: unknown).
    pub app: Option<&'a str>,
}

impl Context<'_> {
    /// The last scroll, when it ran within the last 15 s and moved.
    fn recent_scroll(&self) -> Option<(i64, i64)> {
        let (t, dx, dy) = self.last_scroll?;
        let now = self.now?;
        (0.0 <= now - t && now - t <= REPEAT_WINDOW_S && (dx != 0 || dy != 0)).then_some((dx, dy))
    }
}

/// Characters that make the text something to act on, never a shortcut.
const QUOTES: &[char] = &['"', '\'', '“', '”', '‘', '«', '»'];

/// Folder names the client resolves itself (`OpenTarget.folders`).
const CLIENT_FOLDERS: &[&str] = &[
    "home",
    "home folder",
    "desktop",
    "documents",
    "downloads",
    "pictures",
    "music",
    "movies",
    "public",
    "applications",
];

/// "switch to <these>" is not an app: it stays with the model.
const NOT_AN_APP: &[&str] = &[
    "tab",
    "tabs",
    "window",
    "windows",
    "mode",
    "theme",
    "view",
    "account",
    "profile",
    "desktop",
    "space",
    "screen",
    "page",
    "list",
    "grid",
    "column",
    "columns",
    "one",
    "other",
    "next",
    "previous",
    "last",
    "first",
    "incognito",
    "fullscreen",
    "full",
    "split",
    "dark",
    "light",
    "english",
    "language",
    "keyboard",
    "layout",
    "drive",
    "background",
    "guide",
    "private",
    "dry-run",
    "it",
    "this",
    "that",
    "them",
    "him",
    "her",
];

fn open_name_part(rest: &str) -> Option<String> {
    let name = the_my().sub(rest, 0, |_| String::new());
    let name = app_suffix().sub(strip(&name), 0, |_| String::new());
    let name = folder_suffix().sub(strip(&name), 0, |_| String::new());
    let name = strip(&name);
    let refused = [
        "tab",
        "window",
        "it",
        "this",
        "that",
        "up",
        "a new tab",
        "new tab",
    ];
    if name.is_empty()
        || len(name) > MAX_OPEN_CHARS
        || split(name).len() > 4
        || open_name().match_(name).is_none()
        || article().match_(name).is_some()
        || tasky().is_search(name)
        || refused.contains(&lower(name).as_str())
    {
        return None;
    }
    Some(name.to_string())
}

fn home_folder(home: &Path, name: &str) -> Option<String> {
    if name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.starts_with(['.', '~'])
    {
        return None;
    }
    let want = casefold(name);
    if CLIENT_FOLDERS.contains(&want.as_str()) {
        return None;
    }
    let root = home.canonicalize().ok()?;
    let mut entries: Vec<_> = std::fs::read_dir(home)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|e| {
            let file_name = e.file_name().to_string_lossy().into_owned();
            Some((file_name, e.path()))
        })
        .collect();
    entries.sort_by(|(a, _), (b, _)| (a != name, a).cmp(&(b != name, b)));
    for (entry_name, path) in entries {
        if casefold(&entry_name) == want
            && path.is_dir()
            && path
                .canonicalize()
                .ok()
                .is_some_and(|p| p.starts_with(&root))
        {
            return Some(entry_name);
        }
    }
    None
}

/// `instant.match`: the instant command `text` asks for, or None (send it
/// to the model).
pub fn match_intent(text: &str, cx: &Context) -> Option<Intent> {
    match_intent_with_home(text, cx, None)
}

/// `instant.match(..., home=...)`: also resolves `"open my <folder> folder"` under `home`.
pub fn match_intent_with_home(text: &str, cx: &Context, home: Option<&Path>) -> Option<Intent> {
    if strip(text).contains('\n') || len(text) > MAX_TYPE_CHARS + 16 {
        return None;
    }
    // Before stripping sentence punctuation: a final dot may belong to the
    // address. Multi-part requests stay on the planner path.
    let mut request = polite().sub(strip(text), 0, |_| String::new());
    if let Some(m) = please_suffix().search(&request) {
        let start = m.get(0).unwrap().start();
        let cut = rstrip(&request[..start]);
        request = cut.strip_suffix(',').unwrap_or(cut).to_string();
    }
    if let Some(m) = open_any().fullmatch(&request) {
        let rest = group(&m, 1);
        let q = quoted(rest);
        if q.is_some() || !rest.chars().any(is_space) {
            let candidate = match q {
                Some(q) if !q.is_empty() => q,
                _ => rest,
            };
            let mut link = instant_link(candidate);
            // A dictated sentence ends in a full stop: "Open Amazon.com."
            if q.is_none()
                && rest.ends_with('.')
                && !rest.contains(['/', '#', '?'])
                && link.as_ref().is_none_or(|l| !l.starts_with("https://"))
                && let Some(retry) = instant_link(&rest[..rest.len() - 1])
                && retry.starts_with("https://")
            {
                link = Some(retry);
            }
            if let Some(link) = link.filter(|l| !l.is_empty()) {
                return Some(Intent::text("open", link));
            }
        }
    }
    let replaced = request.replace('’', "'");
    let s = strip(replaced.trim_end_matches([' ', '.', '!']));
    if s.is_empty() {
        return None;
    }
    let low = lower(s);
    let m = verb_rest().match_(s)?;
    let verb = lower(group(&m, 1));
    let rest = strip(group(&m, 2));

    // Quoted words are text to act on, never a shortcut ("search 'undo'").
    if !s.contains(QUOTES) {
        // Dictation can send decomposed accents: normalise this copy only.
        let nfc = ComposingNormalizerBorrowed::new_nfc().normalize(&low);
        let phrase = strip(nfc.trim_start_matches(['¡', '¿']));
        if let Some(m) = shortcut().match_(phrase)
            && let Some(name) = (1..=SHORTCUTS.len())
                .find(|&i| m.get(i).is_some())
                .map(|i| SHORTCUTS[i - 1].0)
        {
            if BROWSER_ONLY.contains(&name) && !is_browser(cx.app) {
                // Not here, and not as anything else either: "open the find
                // bar" must not become `open "find bar"`.
                return None;
            }
            return Some(Intent::press(shortcut_keys(name, cx.platform)));
        }
    }

    if verb == "type" && !rest.is_empty() {
        let body = match quoted(rest) {
            Some(q) => q,
            None => {
                // Unquoted: literal text only when it does not read like a task.
                if article().match_(rest).is_some() || tasky().is_search(rest) {
                    return None;
                }
                rest
            }
        };
        if body.is_empty()
            || len(body) > MAX_TYPE_CHARS
            || body.contains('\n')
            || !is_printable(body)
        {
            return None;
        }
        return Some(Intent::text("type", body));
    }

    if verb == "open" && !rest.is_empty() {
        let name = open_name_part(rest)?;
        let said = the_my().sub(rest, 0, |_| String::new());
        let said = app_suffix().sub(strip(&said), 0, |_| String::new());
        let folder = folder_suffix().search(strip(&said)).is_some();
        if folder
            && let Some(home) = home
            && let Some(found) = home_folder(home, &name)
        {
            return Some(Intent::text("open", format!("~/{found}")));
        }
        return Some(Intent::text("open", name));
    }

    if let Some(m) = switch_rx().match_(s)
        && tab().match_(&low).is_none()
    {
        if let Some(name) = open_name_part(group(&m, 1))
            && !name.contains('.')
            && !name.contains('/')
            && !lower(&name)
                .split_whitespace()
                .any(|w| NOT_AN_APP.contains(&w))
        {
            return Some(Intent {
                switch: true,
                ..Intent::text("open", name)
            });
        }
        return None;
    }

    if let Some(m) = scroll().match_(&low) {
        let sign = if group(&m, 1) == "down" { 1 } else { -1 };
        let mut notches = DEFAULT_NOTCHES;
        if m.get(2).is_some() {
            notches = int(group(&m, 2))?;
            if !(1..=MAX_NOTCHES).contains(&notches) {
                return None;
            }
        } else if m.get(3).is_some() {
            let word = group(&m, 3);
            notches = if word.contains("lot") {
                8
            } else if word == "more" {
                DEFAULT_NOTCHES
            } else {
                1
            };
        }
        return Some(Intent::scroll_px(sign * notches * NOTCH_PX));
    }

    if let Some(m) = page_scroll().match_(&low) {
        let sign = if group(&m, 1) == "down" { 1.0 } else { -1.0 };
        if m.get(2).is_some() {
            return Some(Intent::scroll_pages(sign * 0.5));
        }
        let word = group(&m, 3);
        let n = match word {
            "a" | "one" => 1,
            "two" => 2,
            "three" => 3,
            "four" => 4,
            "five" => 5,
            _ => int(word)?,
        };
        // `_NUM.get(...) or int(...)`: "1" is in _NUM too.
        if !(1..=MAX_PAGES).contains(&n) {
            return None;
        }
        return Some(Intent::scroll_pages(sign * n as f64));
    }

    if let Some(m) = page_key().match_(&low) {
        return Some(Intent::scroll_pages(if group(&m, 1) == "down" {
            1.0
        } else {
            -1.0
        }));
    }

    if another_page().match_(&low).is_some() {
        if let Some((dx, dy)) = cx.recent_scroll() {
            return Some(Intent::repeat(dx, dy, 1.0));
        }
        if low.starts_with("another") && !low.contains("page") && !low.contains("screen") {
            return None; // a bare "another" means nothing without a scroll just before
        }
        return Some(Intent::scroll_pages(1.0));
    }

    if let Some(m) = tab().match_(&low) {
        return Some(if group(&m, 1) == "next" {
            Intent::press(["control", "tab"])
        } else {
            Intent::press(["control", "shift", "tab"])
        });
    }

    if let Some(m) = zoom().match_(&low) {
        let modifier = if cx.platform == Platform::Macos {
            "cmd"
        } else {
            "control"
        };
        let key = if group(&m, 1) == "in" { "=" } else { "-" };
        return Some(Intent::press([modifier, key]));
    }

    if verb == "press" && !rest.is_empty() {
        let chord = the_prefix().sub(rest, 0, |_| String::new());
        let chord = key_suffix().sub(&chord, 0, |_| String::new());
        let replaced = strip(&chord).replace('+', " ");
        let words = split(&replaced);
        if words.is_empty() || words.len() > 5 {
            return None;
        }
        let keys = parse_combo(&words.join("+"), false)?;
        return Some(Intent::press(keys));
    }

    if let Some(m) = click().match_(&low) {
        return Some(match m.get(1).map(|g| g.as_str()) {
            Some("double") => Intent {
                count: 2,
                ..Intent::new("click")
            },
            Some("right") => Intent {
                button: "right",
                ..Intent::new("click")
            },
            _ => Intent::new("click"),
        });
    }

    if let Some(m) = repeat_rx().match_(&low)
        && let Some((dx, dy)) = cx.recent_scroll()
    {
        let scale = if m.get(2).is_some() { 0.5 } else { 1.0 };
        return Some(Intent::repeat(dx, dy, scale));
    }
    None
}

const MAX_NAME_CHARS: usize = 60;
const MAX_NAME_WORDS: usize = 6;
const NOT_A_NAME: &[&str] = &[
    "here", "there", "it", "that", "this", "them", "on", "me", "again", "twice",
];
pub const PRESSABLE_ROLES: &[&str] = &[
    "AXButton",
    "AXCheckBox",
    "AXRadioButton",
    "AXMenuItem",
    "AXMenuButton",
    "AXPopUpButton",
    "AXLink",
    "AXTab",
    "AXDisclosureTriangle",
    "button",
    "link",
    "tab",
    "menuitem",
    "checkbox",
    "radio",
];
const CHROME_NAMES: &[&str] = &["WindowSharingSessionButton"];

pub fn is_chrome(el: &serde_json::Map<String, Value>) -> bool {
    ["title", "label", "id"].iter().any(|k| {
        el.get(*k)
            .and_then(Value::as_str)
            .is_some_and(|v| CHROME_NAMES.contains(&v))
    })
}

fn inside_rect(el: &serde_json::Map<String, Value>, rect: &[i64; 4]) -> bool {
    let cx = el.get("x").and_then(Value::as_i64).unwrap_or(0) as f64
        + el.get("w").and_then(Value::as_i64).unwrap_or(0) as f64 / 2.0;
    let cy = el.get("y").and_then(Value::as_i64).unwrap_or(0) as f64
        + el.get("h").and_then(Value::as_i64).unwrap_or(0) as f64 / 2.0;
    let [x, y, w, h] = *rect;
    (x as f64) <= cx && cx < (x + w) as f64 && (y as f64) <= cy && cy < (y + h) as f64
}

pub fn app_windows(rects: &[Value], table: &ElementTable) -> Option<usize> {
    let mut count = 0usize;
    for rect in rects {
        let arr = rect.as_array()?;
        if arr.len() != 4 {
            return None;
        }
        let mut r = [0i64; 4];
        for (i, v) in arr.iter().enumerate() {
            if v.is_boolean() {
                return None;
            }
            r[i] = v.as_i64()?;
        }
        let held: Vec<_> = table
            .elements
            .iter()
            .map(|(_, el)| el)
            .filter(|el| inside_rect(el, &r))
            .collect();
        if !held.is_empty() && held.iter().all(|el| is_chrome(el)) {
            continue;
        }
        count += 1;
    }
    Some(count)
}

fn is_key(words: &str) -> bool {
    let chord = the_prefix().sub(strip(words), 0, |_| String::new());
    let chord = key_suffix().sub(&chord, 0, |_| String::new());
    let replaced = strip(&chord).replace('+', " ");
    let parts = split(&replaced);
    !parts.is_empty() && parts.len() <= 5 && parse_combo(&parts.join("+"), false).is_some()
}

pub fn button_name(text: &str) -> Option<String> {
    let trimmed = strip(text);
    if trimmed.contains('\n') || len(text) > 4 * MAX_NAME_CHARS {
        return None;
    }
    let mut request = polite().sub(trimmed, 0, |_| String::new());
    if let Some(m) = please_suffix().search(&request) {
        let start = m.get(0).unwrap().start();
        let cut = rstrip(&request[..start]);
        request = cut.strip_suffix(',').unwrap_or(cut).to_string();
    }
    let replaced = request.replace('’', "'");
    let s = strip(replaced.trim_end_matches([' ', '.', '!']));
    let m = named_rx().match_(s)?;
    let rest = strip(group(&m, 2));
    let name_raw = match quoted(rest) {
        Some(q) => q.to_string(),
        None => {
            let n = on_the_prefix().sub(rest, 0, |_| String::new());
            button_suffix().sub(&n, 0, |_| String::new())
        }
    };
    let name = split(&name_raw).join(" ");
    if name.is_empty()
        || len(&name) > MAX_NAME_CHARS
        || split(&name).len() > MAX_NAME_WORDS
        || !is_printable(&name)
        || name
            .chars()
            .any(|c| matches!(c, '"' | '“' | '”' | '«' | '»'))
        || NOT_A_NAME.contains(&casefold(&name).as_str())
        || is_key(rest)
        || is_key(&name)
    {
        return None;
    }
    Some(name)
}

fn same_name(name: &str) -> String {
    let nfc = ComposingNormalizerBorrowed::new_nfc().normalize(name);
    let folded = casefold(&nfc);
    let squashed = split(&folded).join(" ");
    let stripped = squashed.strip_suffix('…').unwrap_or(&squashed);
    let stripped = stripped.strip_suffix("...").unwrap_or(stripped);
    rstrip(stripped).to_string()
}

pub fn named_control(
    table: Option<&ElementTable>,
    offscreen: &[serde_json::Map<String, Value>],
    name: &str,
) -> Option<i64> {
    let table = table?;
    if table.truncated || name.is_empty() {
        return None;
    }
    let want = same_name(name);
    if want.is_empty() {
        return None;
    }
    let elements: Vec<(i64, &serde_json::Map<String, Value>)> = table
        .elements
        .iter()
        .filter(|(_, el)| !is_chrome(el))
        .map(|(n, el)| (*n, el))
        .collect();
    let hits: Vec<(i64, &serde_json::Map<String, Value>)> = elements
        .iter()
        .copied()
        .filter(|(_, el)| {
            el.get("role")
                .and_then(Value::as_str)
                .is_some_and(|r| PRESSABLE_ROLES.contains(&r))
                && same_name(&element_name(&Value::Object((*el).clone()))) == want
        })
        .collect();
    let hidden = offscreen
        .iter()
        .any(|el| same_name(&element_name(&Value::Object(el.clone()))) == want);
    if hits.len() != 1 || hidden {
        return None;
    }
    let (n, el) = hits[0];
    if el
        .get("role")
        .and_then(Value::as_str)
        .is_some_and(|r| SECURE_ROLES.contains(&r))
        || el.get("enabled") == Some(&Value::Bool(false))
    {
        return None;
    }
    let has_layer = elements.iter().any(|(_, e)| {
        e.get("layer")
            .and_then(Value::as_str)
            .is_some_and(|l| !l.is_empty())
    });
    let el_layer = el
        .get("layer")
        .and_then(Value::as_str)
        .is_some_and(|l| !l.is_empty());
    if has_layer && !el_layer {
        return None;
    }
    Some(n)
}

/// `_scaled`: `v` times `k`, at least one 40 px line, same direction.
fn scaled(v: i64, k: f64) -> i64 {
    if v == 0 {
        return 0;
    }
    round(v.unsigned_abs() as f64 * k).max(40) * v.signum()
}

/// `instant.plan`: the command lines for `intent` on a frame of `width` x
/// `height` pixels. `pointer` is the user's pointer in those pixels (None:
/// unknown): scrolls land there, else at the frame centre; a click needs
/// it. Err: the user's message (`InstantError`).
pub fn plan(
    intent: &Intent,
    width: i64,
    height: i64,
    pointer: Option<(i64, i64)>,
) -> Result<Vec<String>, String> {
    if width <= 0 || height <= 0 {
        return Err("no screen frame yet".into());
    }
    let pointer = pointer.filter(|&(x, y)| (0..width).contains(&x) && (0..height).contains(&y));
    let (x, y) = pointer.unwrap_or((width / 2, height / 2));
    match intent.kind {
        "scroll" => {
            let mut dy = intent.dy;
            if intent.pages != 0.0 {
                let px = round(intent.pages.abs() * height as f64 * PAGE_FRACTION).max(NOTCH_PX);
                dy = if intent.pages < 0.0 { -px } else { px };
            }
            Ok(vec![format!("scroll {x} {y} {} {dy}", intent.dx)])
        }
        "repeat" => Ok(vec![format!(
            "scroll {x} {y} {} {}",
            scaled(intent.dx, intent.scale),
            scaled(intent.dy, intent.scale)
        )]),
        "press" => Ok(vec![format!("press {}", intent.keys.join("+"))]),
        "element" => {
            if intent.element < 1 {
                return Err("no control by that name".into());
            }
            Ok(vec![format!("press #{}", intent.element)])
        }
        "type" => Ok(vec![format!("type {}", quote(&intent.text))]),
        "open" => {
            if let Some(error) = link_error(&intent.text) {
                return Err(error.into());
            }
            if len(&intent.text) > MAX_LINK_CHARS {
                return Err(format!("open address exceeds {MAX_LINK_CHARS} characters"));
            }
            Ok(vec![format!("open {}", quote(&intent.text))])
        }
        "click" => {
            if pointer.is_none() {
                return Err(
                    "Point at what to click, then hold the talk keys and say “click”: the pointer is not over the screen Vitruvian Pilot sees."
                        .into(),
                );
            }
            Ok(vec![if intent.count == 2 {
                format!("double {x} {y}")
            } else if intent.button == "right" {
                format!("click {x} {y} right")
            } else {
                format!("click {x} {y}")
            }])
        }
        other => Err(format!("unknown instant command '{other}'")),
    }
}

/// Where a frame sits in global points: a cropped frame's `region`, else
/// its display's origin and size from session.create.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub x: f64,
    pub y: f64,
    pub width_pt: f64,
    pub height_pt: f64,
}

/// `pointer_in_frame`: a global point in pixels of a `width` x `height`
/// frame placed at `at`, or None when it is outside the frame (or the
/// frame's placement is unknown or empty).
pub fn pointer_in_frame(
    gx: f64,
    gy: f64,
    width: i64,
    height: i64,
    at: Option<Placement>,
) -> Option<(i64, i64)> {
    if !gx.is_finite() || !gy.is_finite() {
        return None;
    }
    let at = at?;
    if !(at.width_pt > 0.0 && at.height_pt > 0.0) {
        return None;
    }
    let (lx, ly) = (gx - at.x, gy - at.y);
    if !(0.0 <= lx && lx < at.width_pt && 0.0 <= ly && ly < at.height_pt) {
        return None;
    }
    Some((
        (lx * width as f64 / at.width_pt) as i64,
        (ly * height as f64 / at.height_pt) as i64,
    ))
}
