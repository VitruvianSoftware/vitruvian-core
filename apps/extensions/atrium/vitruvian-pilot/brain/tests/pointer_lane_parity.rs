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

//! The pointer client against the pinned Python (fixtures/record_pointer_lane.py):
//! request pacing, the run summary, the frame Dexter sees (cut out, cursor
//! drawn) pixel for pixel, the lit area, the privacy check, and whole runs
//! against a scripted dexter-server: the Python runs met a Python server,
//! these meet its port below, and must end the same way, send the same
//! lines and tell the server the same things.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use image::RgbImage;
use pilot_brain::point::dexter::{self, DexterPointer, PointFrame, PointResult, Steps};
use pilot_brain::point::wire::{Actions, Rect};
use pilot_brain::privacy;
use pilot_brain::pyjson::py_float;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, oneshot};

fn fixture() -> Value {
    let path = std::env::var("POINTER_LANE").expect("POINTER_LANE points at the fixture");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn b64(v: &Value) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(v.as_str().unwrap())
        .unwrap()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn int(v: &Value) -> i64 {
    v.as_i64().unwrap()
}

/// The recorder's busy picture.
fn pattern(w: u32, h: u32, seed: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([
            ((x * 31 + y * 17 + seed * 7) % 256) as u8,
            ((x * x + y * 3 + seed) % 256) as u8,
            ((x ^ y ^ seed) % 256) as u8,
        ])
    })
}

/// Black, with each [x0, y0, x1, y1, r, g, b] painted (x1, y1 exclusive).
fn painted(w: u32, h: u32, rects: &Value) -> RgbImage {
    let mut img = RgbImage::new(w, h);
    for r in rects.as_array().unwrap() {
        let r: Vec<i64> = r.as_array().unwrap().iter().map(int).collect();
        for y in r[1]..r[3] {
            for x in r[0]..r[2] {
                img.put_pixel(
                    x as u32,
                    y as u32,
                    image::Rgb([r[4] as u8, r[5] as u8, r[6] as u8]),
                );
            }
        }
    }
    img
}

fn row(v: &Value) -> [f64; 5] {
    let a: Vec<f64> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    [a[0], a[1], a[2], a[3], a[4]]
}

#[test]
fn constants_match_python() {
    let c = &fixture()["consts"];
    assert_eq!(c["jpeg_quality"], json!(dexter::JPEG_QUALITY));
    assert_eq!(c["lit"], json!(privacy::LIT));
    assert_eq!(
        c["warmup_timeout_s"].as_f64().unwrap(),
        dexter::WARMUP_TIMEOUT.as_secs_f64()
    );
    assert_eq!(
        c["step_timeout_s"].as_f64().unwrap(),
        dexter::STEP_TIMEOUT.as_secs_f64()
    );
    assert_eq!(
        c["open_timeout_s"].as_f64().unwrap(),
        dexter::OPEN_TIMEOUT.as_secs_f64()
    );
    assert_eq!(c["cursor"], json!(dexter::CURSOR.map(|(x, y)| [x, y])));
    assert_eq!(c["presses"], json!(dexter::PRESSES));
    assert_eq!(
        c["max_lit_outside"].as_f64().unwrap(),
        privacy::MAX_LIT_OUTSIDE
    );
}

#[test]
fn request_pacing_matches_python() {
    let f = fixture();
    let mut n = 0;
    for case in f["steps"].as_array().unwrap() {
        let mut s = Steps::new(int(&case["stride"]));
        for op in case["ops"].as_array().unwrap() {
            let frame = int(&op["frame"]);
            match op["op"].as_str().unwrap() {
                "due" => assert_eq!(json!(s.due(frame)), op["out"], "due {op}"),
                "requested" => s.requested(frame),
                _ => {
                    let rows = op["rows"].as_array().unwrap().iter().map(row).collect();
                    let a = Actions {
                        session_id: "s1".into(),
                        rows,
                        first_frame_id: int(&op["first"]),
                        read_frame_id: int(&op["read"]),
                        inference_ms: 1.0,
                        step_status: None,
                    };
                    s.take(&a, frame);
                }
            }
            let st = &op["state"];
            assert_eq!(json!(s.last_request), st["last_request"], "{op}");
            assert_eq!(json!(s.awaiting), st["awaiting"], "{op}");
            assert_eq!(json!(s.request_after), st["request_after"], "{op}");
            assert_eq!(json!(s.steps_end), st["steps_end"], "{op}");
            assert_eq!(json!(s.rows.len()), st["rows"], "{op}");
            let dumped = format!(
                "[{}]",
                s.rows
                    .iter()
                    .map(|(f, r)| format!(
                        "[{f}, [{}]]",
                        r.iter()
                            .map(|v| py_float(*v))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            assert_eq!(
                json!(&hex(&Sha256::digest(dumped.as_bytes()))[..16]),
                st["rows_digest"],
                "{op}"
            );
            n += 1;
        }
    }
    assert!(n >= 600, "{n} pacing steps");
}

#[test]
fn summaries_match_python() {
    for case in fixture()["summaries"].as_array().unwrap() {
        let i = &case["in"];
        let fl = |k: &str| -> Vec<f64> {
            i.get(k)
                .map(|v| {
                    v.as_array()
                        .unwrap()
                        .iter()
                        .map(|x| x.as_f64().unwrap())
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut r = PointResult::new(
            i["status"].as_str().unwrap(),
            i["detail"].as_str().unwrap_or(""),
        );
        r.steps = i["steps"].as_u64().unwrap_or(0) as usize;
        r.step_ms = fl("step_ms");
        r.inference_ms = fl("inference_ms");
        r.setup_ms = i["setup_ms"].as_f64().unwrap_or(0.0);
        r.first_press_ms = i["first_press_ms"].as_f64();
        assert_eq!(r.summary(), case["out"].as_str().unwrap(), "{i}");
    }
}

#[test]
fn the_frame_dexter_sees_matches_python_pixel_for_pixel() {
    let f = fixture();
    let cases = f["encode"].as_array().unwrap();
    for c in cases {
        let img = pattern(
            int(&c["w"]) as u32,
            int(&c["h"]) as u32,
            int(&c["seed"]) as u32,
        );
        let cap: Vec<i64> = c["capture"].as_array().unwrap().iter().map(int).collect();
        let capture = Rect {
            x: cap[0],
            y: cap[1],
            w: cap[2],
            h: cap[3],
        };
        let cursor = c["cursor"].as_array().map(|a| (int(&a[0]), int(&a[1])));
        let draw = c["draw"] == true;
        let px = dexter::frame_pixels(&img, capture, cursor, draw);
        assert_eq!(json!([px.width(), px.height()]), c["size"], "{c}");
        assert_eq!(
            hex(&Sha256::digest(px.as_raw())),
            c["raw"].as_str().unwrap(),
            "{c}"
        );
        let jpeg = dexter::encode(&img, capture, cursor, draw).unwrap();
        let back = image::load_from_memory_with_format(&jpeg, image::ImageFormat::Jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (px.width(), px.height()));
    }
    assert!(cases.len() >= 80, "{} frames", cases.len());
}

#[test]
fn the_lit_area_matches_python() {
    for c in fixture()["lit"].as_array().unwrap() {
        let img = painted(int(&c["w"]) as u32, int(&c["h"]) as u32, &c["rects"]);
        let got = dexter::lit_bbox(&img).map(|(a, b, x, y)| json!([a, b, x, y]));
        assert_eq!(got.unwrap_or(Value::Null), c["bbox"], "{c}");
    }
}

#[test]
fn the_privacy_check_matches_python() {
    for c in fixture()["privacy"].as_array().unwrap() {
        let img = painted(int(&c["w"]) as u32, int(&c["h"]) as u32, &c["rects"]);
        let mut png = vec![];
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let b: Vec<i64> = c["box"].as_array().unwrap().iter().map(int).collect();
        let b = (b[0], b[1], b[2], b[3]);
        match privacy::lit_outside(&png, b) {
            Ok(frac) => assert_eq!(json!(frac), c["frac"], "{c}"),
            Err(_) => assert!(c["frac"].is_null(), "{c}"),
        }
        let got = privacy::check(&png, b, privacy::MAX_LIT_OUTSIDE).err();
        let want = c["error"]
            .as_str()
            .map(|e| e.split_once(": ").unwrap().1.to_string());
        assert_eq!(got, want, "{c}");
    }
}

#[test]
fn privacy_inputs_match_python() {
    let f = fixture();
    let Some(pi) = f.get("privacy_inputs") else {
        return;
    };
    for c in pi["box_around"].as_array().unwrap() {
        let pts: Vec<(i64, i64, i64, i64)> = c["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (int(&p[0]), int(&p[1]), int(&p[2]), int(&p[3])))
            .collect();
        match privacy::box_around(&pts, 60, 80) {
            Ok((a, b, x, y)) => assert_eq!(json!([a, b, x, y]), c["ok"], "{c}"),
            Err(e) => assert_eq!(e, c["error"].as_str().unwrap(), "{c}"),
        }
    }
    for c in pi["filter_rects"].as_array().unwrap() {
        let got = privacy::filter_rects(c["rects"].as_array().unwrap());
        assert_eq!(json!(got), c["filtered"], "{c}");
    }
    let mut in_png = vec![];
    painted(40, 30, &json!([[10, 10, 30, 30, 255, 255, 255]]))
        .write_to(
            &mut std::io::Cursor::new(&mut in_png),
            image::ImageFormat::Png,
        )
        .unwrap();
    let mut all_png = vec![];
    painted(40, 30, &json!([[0, 0, 40, 30, 255, 255, 255]]))
        .write_to(
            &mut std::io::Cursor::new(&mut all_png),
            image::ImageFormat::Png,
        )
        .unwrap();
    let cases = pi["lit_outside_rects"].as_array().unwrap();
    assert_eq!(
        privacy::lit_outside_rects(&all_png, cases[0]["rects"].as_array().unwrap(), 6).unwrap(),
        cases[0]["frac"].as_f64().unwrap()
    );
    assert_eq!(
        privacy::lit_outside_rects(&in_png, cases[1]["rects"].as_array().unwrap(), 6).unwrap(),
        cases[1]["frac"].as_f64().unwrap()
    );
    // FrameGuard: empty learn replaces previous rects and holds frames again.
    let mut g = privacy::FrameGuard::new(Some(&[json!([10, 10, 20, 20])]), Some((40, 30)), 0.005);
    assert!(g.check_frame(&in_png).unwrap());
    g.learn((40, 30), &[]);
    assert!(!g.check_frame(&in_png).unwrap());
    assert_eq!(g.unknown, Some((40, 30)));
}

/// Mean and largest difference of two RGB buffers.
fn diff(a: &[u8], b: &[u8]) -> (f64, u8) {
    assert_eq!(a.len(), b.len());
    let d: Vec<u8> = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).collect();
    (
        d.iter().map(|&x| x as f64).sum::<f64>() / d.len() as f64,
        *d.iter().max().unwrap(),
    )
}

#[test]
fn jpeg_is_close_to_pillows() {
    // Not to the byte: libjpeg and this crate's codec differ a little.
    let j = &fixture()["jpeg"];
    let python = b64(&j["decoded"]);
    let ours = image::load_from_memory_with_format(&b64(&j["jpeg"]), image::ImageFormat::Jpeg)
        .unwrap()
        .to_rgb8();
    let (mean, max) = diff(ours.as_raw(), &python);
    assert!(
        mean < 1.5 && max <= 24,
        "decoding Pillow's JPEG: mean {mean}, max {max}"
    );
    // Encoding: the picture is busy on purpose, so quality 50 loses a lot of
    // it either way; this crate's encoder must lose no more than Pillow's.
    let img = pattern(
        int(&j["w"]) as u32,
        int(&j["h"]) as u32,
        int(&j["seed"]) as u32,
    );
    let full = Rect {
        x: 0,
        y: 0,
        w: img.width() as i64,
        h: img.height() as i64,
    };
    let mine = dexter::encode(&img, full, None, false).unwrap();
    let back = image::load_from_memory(&mine).unwrap().to_rgb8();
    let (pillow_loss, _) = diff(&python, img.as_raw());
    let (our_loss, _) = diff(back.as_raw(), img.as_raw());
    assert!(
        our_loss <= pillow_loss * 1.25,
        "quality 50: ours drifts {our_loss} from the picture, Pillow's {pillow_loss}"
    );
}

// ------------------------------------------------------------------ runs

/// The recorder's `collapse`, with runs of obs shown, not counted (how many
/// frames go out depends on the machine's timing).
fn collapse(seen: &pilot_fake_dexter::Seen, kinds: &[String]) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let mut msgs = seen.messages.iter();
    for k in kinds {
        if k == "obs" {
            if out.last() != Some(&json!("obs*")) {
                out.push(json!("obs*"));
            }
            continue;
        }
        let (kind, d) = msgs.next().unwrap();
        let mut d = d.clone();
        if let Some(sid) = d.get("session_id").and_then(Value::as_str) {
            let short = if sid.starts_with("ff_") && sid.len() == 23 {
                "<sid>"
            } else {
                sid
            };
            d["session_id"] = json!(short);
        }
        out.push(json!([kind, d]));
    }
    out
}

fn python_collapsed(seen: &Value) -> Vec<Value> {
    seen.as_array()
        .unwrap()
        .iter()
        .map(|e| {
            if e[0] == "obs*" {
                json!("obs*")
            } else {
                e.clone()
            }
        })
        .collect()
}

#[derive(Clone)]
struct Ring(Arc<Mutex<Vec<PointFrame>>>);

impl Ring {
    fn push(&self, jpeg: Vec<u8>, w: u32, h: u32, seq: u64) {
        self.0.lock().unwrap().push(PointFrame {
            seq,
            width: w,
            height: h,
            jpeg: jpeg.into(),
        });
    }
}

async fn one_run(
    script: &Value,
    frames: &Value,
) -> (
    PointResult,
    Vec<String>,
    pilot_fake_dexter::Seen,
    Vec<String>,
) {
    let steps: Vec<(Value, Value)> = script["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s[0].clone(), s[1].clone()))
        .collect();
    let server = script.get("server").cloned().unwrap_or(json!({}));
    let (port, seen) = pilot_fake_dexter::serve(steps, server).await;
    let ring = Ring(Arc::new(Mutex::new(vec![])));
    let (w, h) = (400, 300);
    if script.get("no_frame") != Some(&json!(true)) {
        let which = if script.get("outside") == Some(&json!(true)) {
            "outside"
        } else {
            "inside"
        };
        ring.push(b64(&frames[which]), w, h, 1);
    }
    let url = if script.get("unreachable") == Some(&json!(true)) {
        "ws://127.0.0.1:9/ws".to_string()
    } else {
        format!("ws://127.0.0.1:{port}/ws")
    };
    let mut p = DexterPointer::new(&url).unwrap();
    p.key = script.get("key").and_then(Value::as_str).map(String::from);
    p.max_seconds = script
        .get("max_seconds")
        .and_then(Value::as_f64)
        .unwrap_or(3.0);
    p.max_presses = script
        .get("max_presses")
        .and_then(Value::as_u64)
        .unwrap_or(2) as usize;
    p.max_scrolls = script
        .get("max_scrolls")
        .and_then(Value::as_u64)
        .unwrap_or(10) as usize;
    p.package_version = "freefall-test".into();
    if let Some(g) = script.get("guard").and_then(Value::as_array) {
        let g: Vec<i64> = g.iter().map(int).collect();
        p.guard = Some(dexter::guard_for((g[0], g[1], g[2], g[3])));
    }
    let hang = script.get("hang") == Some(&json!(true));
    if hang {
        p.step_timeout = Duration::from_millis(50);
    }
    // The session's side: run each line, answer whether it ran.
    let (tx, mut rx) = mpsc::channel::<(String, oneshot::Sender<bool>)>(1);
    let dispatched = Arc::new(Mutex::new(vec![]));
    let d = dispatched.clone();
    let r2 = ring.clone();
    let sc = script.clone();
    let fr = frames.clone();
    let dispatcher = tokio::spawn(async move {
        let mut held = vec![];
        while let Some((line, reply)) = rx.recv().await {
            let n = {
                let mut d = d.lock().unwrap();
                d.push(line);
                d.len()
            };
            if hang {
                held.push(reply);
                continue;
            }
            for (key, frame, width) in [
                ("resize_after_first", "wide", w + 20),
                ("outside_after_first", "outside", w),
            ] {
                if n == 1 && sc.get(key) == Some(&json!(true)) {
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    r2.push(b64(&fr[frame]), width, h, 2);
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
            let _ = reply.send(
                sc.get("dispatch_ok")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
            );
        }
    });
    let stop_at = script
        .get("stop_after_s")
        .and_then(Value::as_f64)
        .map(|s| Instant::now() + Duration::from_secs_f64(s));
    let frames_fn: dexter::Frames = {
        let ring = ring.clone();
        Arc::new(move || ring.0.lock().unwrap().last().cloned())
    };
    let stop: dexter::ShouldStop = Arc::new(move || stop_at.is_some_and(|t| Instant::now() >= t));
    let instruction = script
        .get("instruction")
        .and_then(Value::as_str)
        .unwrap_or("Click the \"Search\" button")
        .to_string();
    let stop_after_press = script.get("stop_after_press") == Some(&json!(true));
    let result = p
        .point(&instruction, frames_fn, tx, stop, stop_after_press)
        .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    dispatcher.abort();
    let lines = dispatched.lock().unwrap().clone();
    let s = std::mem::take(&mut *seen.lock().unwrap());
    // The order of every message the server saw, obs included.
    let kinds = order(&s);
    (result, lines, s, kinds)
}

/// The messages in order, obs among them where they came.
fn order(s: &pilot_fake_dexter::Seen) -> Vec<String> {
    // Every obs comes after the instruction and before session_end.
    let mut out = vec![];
    for (k, _) in &s.messages {
        if k == "session_end" && !s.obs.is_empty() {
            out.push("obs".to_string());
        }
        out.push(k.clone());
    }
    if !s.obs.is_empty() && !out.iter().any(|k| k == "obs") {
        out.push("obs".into());
    }
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn runs_against_a_scripted_server_match_python() {
    let f = fixture();
    let runs = f["runs"].as_object().unwrap();
    assert!(runs.len() >= 30);
    let mut failures = vec![];
    for (name, run) in runs {
        let expect = &run["expect"];
        let (r, lines, seen, kinds) = one_run(&run["script"], &f["frames"]).await;
        let mut got = serde_json::Map::new();
        got.insert("status".into(), json!(r.status));
        got.insert("detail".into(), json!(r.detail));
        got.insert("steps".into(), json!(r.steps));
        got.insert("inference_ms".into(), json!(r.inference_ms));
        got.insert("step_ms_count".into(), json!(r.step_ms.len()));
        got.insert("lines".into(), json!(r.lines));
        got.insert("dispatched".into(), json!(lines));
        got.insert("first_press".into(), json!(r.first_press_ms.is_some()));
        got.insert(
            "capture".into(),
            r.capture
                .map(|c| json!({"x": c.x, "y": c.y, "w": c.w, "h": c.h}))
                .unwrap_or(Value::Null),
        );
        got.insert("seen".into(), json!(collapse(&seen, &kinds)));
        got.insert(
            "obs_sizes".into(),
            json!(seen.sizes.iter().map(|(w, h)| [w, h]).collect::<Vec<_>>()),
        );
        let lens: BTreeSet<usize> = seen
            .obs
            .iter()
            .map(|o| o["state"].as_array().unwrap().len())
            .collect();
        got.insert("obs_state_len".into(), json!(lens));
        let fids: Vec<i64> = seen.obs.iter().map(|o| int(&o["frame_id"])).collect();
        let mut sorted = fids.clone();
        sorted.sort();
        sorted.dedup();
        got.insert("obs_frame_ids_increase".into(), json!(fids == sorted));
        got.insert(
            "obs_requests_some".into(),
            if seen.obs.is_empty() {
                Value::Null
            } else {
                json!(seen.obs.iter().any(|o| o["request"] == true))
            },
        );
        got.insert("authorization".into(), json!(seen.authorization));
        got.insert(
            "first_state".into(),
            seen.obs
                .first()
                .map(|o| o["state"].clone())
                .unwrap_or(Value::Null),
        );
        let mut states: Vec<Value> = seen.obs.iter().map(|o| o["state"].clone()).collect();
        states.sort_by_key(|v| v.to_string());
        states.dedup();
        got.insert("states".into(), json!(states));
        for (k, want) in expect.as_object().unwrap() {
            let want = match k.as_str() {
                "seen" => json!(python_collapsed(want)),
                "states" => {
                    // Python's states, every one, and maybe more: how many of
                    // the scripted rows play before the server's last answer
                    // arrives is timing (a busy machine plays more). Any
                    // extra must be one Python could reach from the script.
                    let have = got["states"].as_array().unwrap();
                    let possible = run["possible_states"].as_array().unwrap();
                    for w in want.as_array().unwrap() {
                        if !have.contains(w) {
                            failures.push(format!("{name}.states: rust lacks python's {w}"));
                        }
                    }
                    for h in have {
                        if !possible.contains(h) {
                            failures.push(format!(
                                "{name}.states: rust {h} is not a state of the script"
                            ));
                        }
                    }
                    continue;
                }
                "seen_head" | "seen_last" => continue,
                _ => want.clone(),
            };
            let have = got.get(k).cloned().unwrap_or(Value::Null);
            if have != want {
                failures.push(format!("{name}.{k}: rust {have} python {want}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
