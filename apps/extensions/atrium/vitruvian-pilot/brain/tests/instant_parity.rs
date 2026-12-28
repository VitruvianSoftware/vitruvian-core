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

//! The acting lock and the provider allow-list against Freefall's Python
//! The instant commands held to Python's (`fixtures/instant.json`, written
//! by `fixtures/record_instant.py` from the pinned upstream): what each of
//! 1,278 phrase-and-context cases matches, the lines each intent plans on
//! several frames and pointers (or the error), `instant_link`, `is_browser`
//! and `pointer_in_frame`. Recorded on macOS, where a missing platform means
//! macOS.

use std::path::PathBuf;

use pilot_brain::instant::{
    Context, Intent, Placement, instant_link, is_browser, match_intent, plan, pointer_in_frame,
};
use pilot_brain::prompt::Platform;
use serde_json::{Value, json};

#[path = "support/brand.rs"]
mod brand;
use brand::branded_value;

fn fixture() -> Value {
    let path = PathBuf::from(std::env::var("INSTANT").expect("INSTANT points at the fixture"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn platform(v: &Value) -> Platform {
    match v.as_str() {
        Some("windows") => Platform::Windows,
        Some("linux") => Platform::Linux,
        _ => Platform::Macos,
    }
}

/// `dataclasses.asdict(intent)`.
fn as_json(i: &Intent) -> Value {
    json!({
        "kind": i.kind, "text": i.text, "keys": i.keys, "dx": i.dx, "dy": i.dy,
        "button": i.button, "count": i.count, "scale": i.scale, "pages": i.pages,
        "switch": i.switch, "element": i.element,
    })
}

fn from_json(v: &Value) -> Intent {
    let s = |k: &str| v[k].as_str().unwrap().to_string();
    Intent {
        kind: match v["kind"].as_str().unwrap() {
            "open" => "open",
            "scroll" => "scroll",
            "press" => "press",
            "click" => "click",
            "type" => "type",
            "repeat" => "repeat",
            "element" => "element",
            other => panic!("kind {other}"),
        },
        text: s("text"),
        keys: v["keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_str().unwrap().to_string())
            .collect(),
        dx: v["dx"].as_i64().unwrap(),
        dy: v["dy"].as_i64().unwrap(),
        button: if v["button"] == "right" {
            "right"
        } else {
            "left"
        },
        count: v["count"].as_i64().unwrap(),
        scale: v["scale"].as_f64().unwrap(),
        pages: v["pages"].as_f64().unwrap(),
        switch: v["switch"].as_bool().unwrap_or(false),
        element: v["element"].as_i64().unwrap_or(0),
    }
}

/// Two intents as JSON, with floats compared as numbers (1 == 1.0).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

#[test]
fn phrases_match_as_in_python() {
    let f = fixture();
    let cases = f["match"].as_array().unwrap();
    let mut wrong = vec![];
    for c in cases {
        let ls = c["last_scroll"].as_array().map(|a| {
            (
                a[0].as_f64().unwrap(),
                a[1].as_i64().unwrap(),
                a[2].as_i64().unwrap(),
            )
        });
        let cx = Context {
            last_scroll: ls,
            now: c["now"].as_f64(),
            platform: platform(&c["platform"]),
            app: c["app"].as_str(),
        };
        let got = match_intent(c["text"].as_str().unwrap(), &cx)
            .as_ref()
            .map_or(Value::Null, as_json);
        if !same(&got, &c["intent"]) {
            wrong.push(format!(
                "{:?} in {} {}: rust {got} python {}",
                c["text"], c["platform"], c["app"], c["intent"]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} differ:\n{}",
        wrong.len(),
        cases.len(),
        wrong.join("\n")
    );
    assert!(cases.len() > 1000);
}

#[test]
fn intents_plan_as_in_python() {
    let f = fixture();
    let cases = f["plan"].as_array().unwrap();
    let mut wrong = vec![];
    for c in cases {
        let intent = from_json(&c["intent"]);
        let pointer = c["pointer"]
            .as_array()
            .map(|p| (p[0].as_i64().unwrap(), p[1].as_i64().unwrap()));
        let got = match plan(
            &intent,
            c["width"].as_i64().unwrap(),
            c["height"].as_i64().unwrap(),
            pointer,
        ) {
            Ok(lines) => json!({ "lines": lines }),
            Err(e) => json!({ "error": e }),
        };
        let want = if c.get("lines").is_some() {
            json!({ "lines": c["lines"] })
        } else {
            let mut e = json!({ "error": c["error"] });
            branded_value(&mut e);
            e
        };
        if got != want {
            wrong.push(format!(
                "{} {}x{} {:?}: rust {got} python {want}",
                c["intent"], c["width"], c["height"], pointer
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} differ:\n{}",
        wrong.len(),
        cases.len(),
        wrong.join("\n")
    );
    assert!(cases.len() > 400);
}

#[test]
fn links_and_browsers_as_in_python() {
    let f = fixture();
    for c in f["link"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        assert_eq!(
            instant_link(name).map_or(Value::Null, Value::from),
            c["link"],
            "instant_link({name:?})"
        );
    }
    for c in f["browser"].as_array().unwrap() {
        assert_eq!(
            is_browser(c["app"].as_str()),
            c["browser"].as_bool().unwrap(),
            "is_browser({})",
            c["app"]
        );
    }
}

/// A pointer coordinate as recorded: a number, a string (not a number in
/// Python either), or {"float": "nan"|"inf"}.
fn coordinate(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::Object(o) => match o["float"].as_str()? {
            "nan" => Some(f64::NAN),
            "inf" => Some(f64::INFINITY),
            "-inf" => Some(f64::NEG_INFINITY),
            other => panic!("float {other}"),
        },
        _ => None,
    }
}

/// The frame's placement as the session finds it: a region of four
/// numbers, else its display from session.create.
fn placement(frame: &Value, displays: &Value) -> Option<Placement> {
    let meta = &frame["meta"];
    if let Some(r) = meta["region"].as_array()
        && r.len() == 4
        && r.iter().all(Value::is_number)
    {
        let n = |i: usize| r[i].as_f64().unwrap();
        return Some(Placement {
            x: n(0),
            y: n(1),
            width_pt: n(2),
            height_pt: n(3),
        });
    }
    let d = &displays[meta["display"].as_u64()?.to_string()];
    let n = |v: &Value| v.as_f64();
    Some(Placement {
        x: n(&d["origin"][0])?,
        y: n(&d["origin"][1])?,
        width_pt: n(&d["width_pt"])?,
        height_pt: n(&d["height_pt"])?,
    })
}

#[test]
fn pointers_map_into_frames_as_in_python() {
    let f = fixture();
    let cases = f["pointer"].as_array().unwrap();
    for c in cases {
        let frame = &c["frame"];
        let got = match (coordinate(&c["x"]), coordinate(&c["y"])) {
            (Some(x), Some(y)) => pointer_in_frame(
                x,
                y,
                frame["width"].as_i64().unwrap(),
                frame["height"].as_i64().unwrap(),
                placement(frame, &f["displays"]),
            ),
            _ => None,
        };
        let got = got.map_or(Value::Null, |(x, y)| json!([x, y]));
        assert_eq!(got, c["point"], "pointer {} {} on {frame}", c["x"], c["y"]);
    }
    assert!(cases.len() > 70);
}
