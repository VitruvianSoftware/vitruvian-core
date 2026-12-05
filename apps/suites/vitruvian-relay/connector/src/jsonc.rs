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

//! Removing one member from a JSON-with-comments document (OpenCode's
//! `opencode.jsonc`) and leaving every other byte alone, so the person's
//! comments and layout survive. Ported from the Tesla plugin's installer
//! (`apps/mcp/vitruvian-tesla-mcp/internal/agents/jsonc.go`).
//!
//! All positions are byte offsets, and every one of them is at an ASCII
//! character (a quote, brace, comma, slash or newline) or at the end of the
//! text, so slicing the document there is always on a character boundary.

/// Deletes one object member and reports whether it was there. `path` names
/// it, e.g. `["mcp", "servers", "x"]`. Comment lines directly above the
/// member go with it, and so does a `//` comment on its own last line. It
/// returns the document unchanged, with `false`, when the member is not there,
/// and an error when the document cannot be read, or would not be valid (or
/// would still hold the member) after the edit.
pub fn remove_member(doc: &str, path: &[&str]) -> Result<(String, bool), String> {
    let Some((last, parents)) = path.split_last() else {
        return Err("empty path".into());
    };
    let root = parse(doc)?;
    let mut obj = &root;
    for key in parents {
        match obj.index(key).and_then(|i| obj.members[i].obj.as_ref()) {
            Some(o) => obj = o,
            None => return Ok((doc.to_string(), false)),
        }
    }
    let Some(idx) = obj.index(last) else {
        return Ok((doc.to_string(), false));
    };
    let m = &obj.members[idx];
    // Nothing before this belongs to the member.
    let mut bound = obj.open + 1;
    if idx > 0 {
        let prev = &obj.members[idx - 1];
        bound = prev.value_end;
        if let Some(c) = prev.comma {
            bound = c + 1;
        }
    }
    let (start, line_start) = leading_start(doc, m.key_start, bound);

    let out = match m.comma {
        // "key": value,  -> drop through the comma and the rest of its line.
        Some(comma) => format!("{}{}", &doc[..start], &doc[trailing_end(doc, comma + 1)..]),
        None if idx > 0 => {
            // Last member: drop the comma before it, then the member itself
            // and any comment after it, keeping the line break that closes
            // the object.
            let prev_comma = obj.members[idx - 1]
                .comma
                .ok_or("a member has no comma before the next one")?;
            let mut from = start;
            if line_start && from > prev_comma + 1 {
                from -= 1; // the newline before the member's first line
                if from > prev_comma + 1 && doc.as_bytes()[from - 1] == b'\r' {
                    from -= 1;
                }
            }
            format!(
                "{}{}{}",
                &doc[..prev_comma],
                &doc[prev_comma + 1..from],
                &doc[line_rest_end(doc, m.value_end)..]
            )
        }
        // The only member: its comment lines and the rest of its line go with
        // it; comments elsewhere in the object stay.
        None => format!(
            "{}{}",
            &doc[..start],
            &doc[trailing_end(doc, m.value_end)..]
        ),
    };

    // Never hand back something that no longer reads, or still has the member.
    let check = parse(&out).map_err(|e| format!("the edit would break the file: {e}"))?;
    if check.lookup(path) {
        return Err("the entry is listed more than once".into());
    }
    Ok((out, true))
}

/// Walks back from a key over its indentation and any whole comment lines
/// above it, never past `bound`. Also says whether the result is the start of
/// a line.
fn leading_start(doc: &str, key_start: usize, bound: usize) -> (usize, bool) {
    let mut ls = doc[..key_start].rfind('\n').map_or(0, |i| i + 1);
    if ls < bound || !doc[ls..key_start].trim().is_empty() {
        return (key_start, false);
    }
    while ls > bound {
        let prev = doc[..ls - 1].rfind('\n').map_or(0, |i| i + 1);
        if prev < bound || !doc[prev..ls - 1].trim().starts_with("//") {
            break;
        }
        ls = prev;
    }
    (ls, true)
}

/// Extends past spaces and a trailing `//` comment, stopping before the line
/// break.
fn line_rest_end(doc: &str, i: usize) -> usize {
    let b = doc.as_bytes();
    let mut j = i;
    while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
        j += 1;
    }
    if doc[j..].starts_with("//") {
        while j < b.len() && b[j] != b'\n' && b[j] != b'\r' {
            j += 1;
        }
    }
    j
}

/// Extends past spaces and a trailing `//` comment to the end of the line,
/// newline included, when nothing else follows on that line.
fn trailing_end(doc: &str, i: usize) -> usize {
    let b = doc.as_bytes();
    let mut j = i;
    while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
        j += 1;
    }
    if doc[j..].starts_with("//") {
        j = match doc[j..].find('\n') {
            Some(nl) => j + nl,
            None => b.len(),
        };
    }
    if j == b.len() {
        j
    } else if b[j] == b'\n' {
        j + 1
    } else if doc[j..].starts_with("\r\n") {
        j + 2
    } else {
        j
    }
}

struct Object {
    open: usize,
    /// Where the closing brace is.
    close: usize,
    members: Vec<Member>,
}

struct Member {
    key: String,
    key_start: usize,
    value_start: usize,
    value_end: usize,
    /// Where the comma after the member is, if there is one.
    comma: Option<usize>,
    /// Set when the value is an object.
    obj: Option<Object>,
}

impl Object {
    fn index(&self, key: &str) -> Option<usize> {
        self.members.iter().position(|m| m.key == key)
    }

    fn lookup(&self, path: &[&str]) -> bool {
        let Some((first, rest)) = path.split_first() else {
            return false;
        };
        match self.index(first) {
            None => false,
            Some(_) if rest.is_empty() => true,
            Some(i) => self.members[i].obj.as_ref().is_some_and(|o| o.lookup(rest)),
        }
    }
}

/// Whether `doc` reads as one JSON object (comments and trailing commas
/// allowed, a leading byte order mark too).
pub fn check(doc: &str) -> Result<(), String> {
    parse(doc).map(|_| ())
}

fn parse(doc: &str) -> Result<Object, String> {
    // A UTF-8 byte order mark (an editor on Windows puts one there) is not
    // part of the text: start after it, so every offset still points into the
    // document as it is, and an edit leaves the mark where it was.
    let start = if doc.starts_with('\u{feff}') { 3 } else { 0 };
    let mut p = Parser { s: doc, i: start };
    p.space()?;
    if p.at() != Some(b'{') {
        return Err("the file is not a JSON object".into());
    }
    let obj = p.object()?;
    p.space()?;
    if p.i != doc.len() {
        return Err(format!("unexpected text at byte {}", p.i));
    }
    Ok(obj)
}

struct Parser<'a> {
    s: &'a str,
    i: usize,
}

impl Parser<'_> {
    fn at(&self) -> Option<u8> {
        self.s.as_bytes().get(self.i).copied()
    }

    fn space(&mut self) -> Result<(), String> {
        while let Some(c) = self.at() {
            let rest = &self.s[self.i..];
            if matches!(c, b' ' | b'\t' | b'\n' | b'\r') {
                self.i += 1;
            } else if rest.starts_with("//") {
                self.i = match rest.find('\n') {
                    Some(nl) => self.i + nl + 1,
                    None => self.s.len(),
                };
            } else if let Some(after) = rest.strip_prefix("/*") {
                match after.find("*/") {
                    Some(end) => self.i += end + 4,
                    None => return Err("unterminated comment".into()),
                }
            } else {
                break;
            }
        }
        Ok(())
    }

    /// A value; an object comes back parsed, anything else as `None`.
    fn value(&mut self) -> Result<Option<Object>, String> {
        self.space()?;
        match self.at() {
            None => Err("unexpected end of file".into()),
            Some(b'{') => self.object().map(Some),
            Some(b'[') => self.array().map(|()| None),
            Some(b'"') => self.string().map(|_| None),
            Some(c) => {
                let start = self.i;
                while let Some(d) = self.at() {
                    if b",]}/ \t\r\n".contains(&d) {
                        break;
                    }
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("unexpected {:?} at byte {}", c as char, self.i));
                }
                Ok(None)
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        let start = self.i;
        self.i += 1;
        while let Some(c) = self.at() {
            match c {
                b'\\' => self.i += 2,
                b'"' => {
                    self.i += 1;
                    return serde_json::from_str(&self.s[start..self.i])
                        .map_err(|e| format!("bad string at byte {start}: {e}"));
                }
                _ => self.i += 1,
            }
        }
        Err("unterminated string".into())
    }

    fn expect(&mut self, c: u8) -> Result<(), String> {
        self.space()?;
        if self.at() != Some(c) {
            return Err(format!("expected {:?} at byte {}", c as char, self.i));
        }
        self.i += 1;
        Ok(())
    }

    fn object(&mut self) -> Result<Object, String> {
        let mut o = Object {
            open: self.i,
            close: 0,
            members: Vec::new(),
        };
        self.i += 1;
        loop {
            self.space()?;
            if self.at() == Some(b'}') {
                o.close = self.i;
                self.i += 1;
                return Ok(o);
            }
            if self.at() != Some(b'"') {
                return Err(format!("expected a key at byte {}", self.i));
            }
            let key_start = self.i;
            let key = self.string()?;
            self.expect(b':')?;
            self.space()?;
            let value_start = self.i;
            let obj = self.value()?;
            let value_end = self.i;
            self.space()?;
            let comma = if self.at() == Some(b',') {
                let c = self.i;
                self.i += 1;
                Some(c)
            } else {
                None
            };
            o.members.push(Member {
                key,
                key_start,
                value_start,
                value_end,
                comma,
                obj,
            });
            if comma.is_none() {
                self.expect(b'}')?;
                o.close = self.i - 1;
                return Ok(o);
            }
        }
    }

    fn array(&mut self) -> Result<(), String> {
        self.i += 1;
        loop {
            self.space()?;
            if self.at() == Some(b']') {
                self.i += 1;
                return Ok(());
            }
            self.value()?;
            self.space()?;
            if self.at() == Some(b',') {
                self.i += 1;
                continue;
            }
            return self.expect(b']');
        }
    }
}

/// What [`put_member`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Put {
    /// The member was not there and is now.
    Added,
    /// It was there with another value, which is replaced.
    Replaced,
    /// It was there with this value: nothing changed.
    Unchanged,
}

/// Whether the object member at `path` is there.
pub fn has_member(doc: &str, path: &[&str]) -> Result<bool, String> {
    Ok(parse(doc)?.lookup(path))
}

/// What `doc` holds at `path`: the member's value as written, if it is an
/// object member that is there.
pub fn member_value(doc: &str, path: &[&str]) -> Result<Option<serde_json::Value>, String> {
    let root = parse(doc)?;
    let Some((last, parents)) = path.split_last() else {
        return Err("empty path".into());
    };
    let mut obj = &root;
    for key in parents {
        match obj.index(key).and_then(|i| obj.members[i].obj.as_ref()) {
            Some(o) => obj = o,
            None => return Ok(None),
        }
    }
    let Some(i) = obj.index(last) else {
        return Ok(None);
    };
    let m = &obj.members[i];
    // The value as written may hold comments and trailing commas, which
    // JSONC allows and JSON does not: they are read past. `None` is for a
    // value that is still not JSON (and so not something we wrote); the
    // member is there all the same ([`has_member`]).
    Ok(serde_json::from_str(&strip_jsonc(&doc[m.value_start..m.value_end])).ok())
}

/// `text` with its `//` and `/* */` comments and the commas before a `}` or a
/// `]` taken out (strings are left as they are).
pub fn strip_jsonc(text: &str) -> String {
    #[derive(Clone, Copy, PartialEq)]
    enum In {
        Code,
        Str,
        Line,
        Block,
    }
    let chars: Vec<char> = text.chars().collect();
    let mut no_comments = String::with_capacity(text.len());
    let (mut state, mut i) = (In::Code, 0);
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match state {
            In::Code => match (c, next) {
                ('"', _) => {
                    state = In::Str;
                    no_comments.push(c);
                }
                ('/', Some('/')) => {
                    state = In::Line;
                    i += 1;
                }
                ('/', Some('*')) => {
                    state = In::Block;
                    no_comments.push(' ');
                    i += 1;
                }
                _ => no_comments.push(c),
            },
            In::Str => {
                no_comments.push(c);
                if c == '\\' {
                    if let Some(n) = next {
                        no_comments.push(n);
                        i += 1;
                    }
                } else if c == '"' {
                    state = In::Code;
                }
            }
            In::Line => {
                if c == '\n' {
                    state = In::Code;
                    no_comments.push(c);
                }
            }
            In::Block => {
                if c == '*' && next == Some('/') {
                    state = In::Code;
                    i += 1;
                }
            }
        }
        i += 1;
    }
    // Commas that only precede a closing bracket.
    let chars: Vec<char> = no_comments.chars().collect();
    let mut out = String::with_capacity(chars.len());
    let (mut in_string, mut i) = (false, 0);
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(n) = chars.get(i + 1) {
                    out.push(*n);
                    i += 1;
                }
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if c == ',' {
            let rest = chars[i + 1..].iter().find(|x| !x.is_whitespace());
            if !matches!(rest, Some('}') | Some(']')) {
                out.push(c);
            }
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// Sets the member `key` of the object at `parents` (made, with any objects on
/// the way, if they are not there) to `value`, and leaves every other byte
/// alone: the new member is added after the last one, in the document's own
/// indentation and line endings, and a member that is already there has only
/// its value replaced. The result is checked to read and to hold the member.
/// An empty document becomes an object holding just this.
pub fn put_member(
    doc: &str,
    parents: &[&str],
    key: &str,
    value: &serde_json::Value,
) -> Result<(String, Put), String> {
    if doc.trim().is_empty() {
        let mut inner = serde_json::json!({ key: value });
        for p in parents.iter().rev() {
            inner = serde_json::json!({ *p: inner });
        }
        return Ok((format!("{}\n", pretty(&inner, "  ", 0, "\n")?), Put::Added));
    }
    let root = parse(doc)?;
    // The deepest object that is already there.
    let mut obj = &root;
    let mut depth = 0;
    let mut missing: &[&str] = &[];
    for (i, p) in parents.iter().enumerate() {
        match obj.index(p) {
            Some(j) => match &obj.members[j].obj {
                Some(o) => {
                    obj = o;
                    depth += 1;
                }
                None => return Err(format!("{p:?} is not an object")),
            },
            None => {
                missing = &parents[i..];
                break;
            }
        }
    }
    let unit = indent_unit(doc, &root);
    let nl = if doc.contains("\r\n") { "\r\n" } else { "\n" };
    let (out, put) = if missing.is_empty() {
        match obj.index(key) {
            Some(i) => {
                let m = &obj.members[i];
                let text = pretty(value, &unit, depth + 1, nl)?;
                if serde_json::from_str::<serde_json::Value>(&doc[m.value_start..m.value_end])
                    .ok()
                    .as_ref()
                    == Some(value)
                {
                    return Ok((doc.to_string(), Put::Unchanged));
                }
                (
                    format!("{}{text}{}", &doc[..m.value_start], &doc[m.value_end..]),
                    Put::Replaced,
                )
            }
            None => (
                add_member(doc, obj, key, value, &unit, depth, nl)?,
                Put::Added,
            ),
        }
    } else {
        // The first missing object holds the rest, down to `key`.
        let mut inner = serde_json::json!({ key: value });
        for p in missing[1..].iter().rev() {
            inner = serde_json::json!({ *p: inner });
        }
        (
            add_member(doc, obj, missing[0], &inner, &unit, depth, nl)?,
            Put::Added,
        )
    };
    let check = parse(&out).map_err(|e| format!("the edit would break the file: {e}"))?;
    let mut full: Vec<&str> = parents.to_vec();
    full.push(key);
    if !check.lookup(&full) {
        return Err("the edit did not leave the entry in the file".into());
    }
    Ok((out, put))
}

/// The document's indentation step: the first member's, when it is the first
/// thing on its line; two spaces otherwise.
fn indent_unit(doc: &str, root: &Object) -> String {
    root.members
        .first()
        .and_then(|m| {
            let ls = doc[..m.key_start].rfind('\n').map_or(0, |i| i + 1);
            let lead = &doc[ls..m.key_start];
            (!lead.is_empty() && lead.trim().is_empty()).then(|| lead.to_string())
        })
        .unwrap_or_else(|| "  ".to_string())
}

/// `value` as JSON text, indented by `unit`, with every line after the first
/// pushed in `depth` more steps (it is going inside that many objects), and
/// the lines joined with `nl`.
fn pretty(value: &serde_json::Value, unit: &str, depth: usize, nl: &str) -> Result<String, String> {
    use serde::Serialize;
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(unit.as_bytes());
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    value.serialize(&mut ser).map_err(|e| e.to_string())?;
    let text = String::from_utf8(buf).map_err(|e| e.to_string())?;
    let pad = unit.repeat(depth);
    Ok(text.replace('\n', &format!("{nl}{pad}")))
}

/// `doc` with `"key": value` added as the last member of `obj`.
fn add_member(
    doc: &str,
    obj: &Object,
    key: &str,
    value: &serde_json::Value,
    unit: &str,
    depth: usize,
    nl: &str,
) -> Result<String, String> {
    let key_json = serde_json::to_string(key).map_err(|e| e.to_string())?;
    let inner_pad = unit.repeat(depth + 1);
    let outer_pad = unit.repeat(depth);
    let member = format!("{key_json}: {}", pretty(value, unit, depth + 1, nl)?);
    let one_line = !doc[obj.open..obj.close].contains('\n');
    match obj.members.last() {
        None => {
            // Empty (maybe with comments inside): the member goes first, the
            // closing brace keeps its own place on its own line.
            let between = &doc[obj.open + 1..obj.close];
            if between.trim().is_empty() {
                Ok(format!(
                    "{}{nl}{inner_pad}{member}{nl}{outer_pad}{}",
                    &doc[..obj.open + 1],
                    &doc[obj.close..]
                ))
            } else {
                Ok(format!(
                    "{}{nl}{inner_pad}{member}{}",
                    &doc[..obj.open + 1],
                    &doc[obj.open + 1..]
                ))
            }
        }
        Some(last) if one_line => {
            // Members on one line: the new one joins them there.
            let compact = format!("{key_json}: {}", value);
            let at = last.comma.map_or(last.value_end, |c| c + 1);
            let sep = if last.comma.is_some() { " " } else { ", " };
            Ok(format!("{}{sep}{compact}{}", &doc[..at], &doc[at..]))
        }
        Some(last) => {
            // After the last member and whatever comment ends its line. A
            // trailing comma that is already there stays the style.
            match last.comma {
                Some(c) => {
                    let at = line_rest_end(doc, c + 1);
                    Ok(format!(
                        "{}{nl}{inner_pad}{member},{}",
                        &doc[..at],
                        &doc[at..]
                    ))
                }
                None => {
                    let at = line_rest_end(doc, last.value_end);
                    Ok(format!(
                        "{},{}{nl}{inner_pad}{member}{}",
                        &doc[..last.value_end],
                        &doc[last.value_end..at],
                        &doc[at..]
                    ))
                }
            }
        }
    }
}
