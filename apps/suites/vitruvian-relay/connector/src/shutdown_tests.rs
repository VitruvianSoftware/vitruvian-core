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

use super::*;
use crate::rules::{self, Rules};
use crate::state::test_dir;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Default)]
struct Inner {
    names: Vec<String>,
    calls: Mutex<Vec<String>>,
}

impl Tools for Inner {
    async fn list(&self) -> Vec<ToolDef> {
        self.names
            .iter()
            .map(|n| ToolDef {
                name: n.clone(),
                description: String::new(),
                input_schema: json!({"type": "object"}),
                ..Default::default()
            })
            .collect()
    }
    fn call(
        &self,
        tool: &str,
        _: Value,
        _: Instant,
        _: StillWanted,
    ) -> impl Future<Output = Option<BridgeOutput>> + Send {
        self.calls.lock().unwrap().push(tool.to_string());
        async { Some(BridgeOutput::error("inner")) }
    }
}

fn with(names: &[&str], dir: PathBuf) -> (WithShutdown<Inner>, Arc<Inner>) {
    let inner = Arc::new(Inner {
        names: names.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    });
    (WithShutdown::new(inner.clone(), dir), inner)
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn call(w: &WithShutdown<Inner>, tool: &str) -> Option<BridgeOutput> {
    let soon = Instant::now() + Duration::from_secs(10);
    rt().block_on(w.call(tool, json!({}), soon, Arc::new(|| true)))
}

fn text(out: &BridgeOutput) -> String {
    out.content[0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn shutdown_is_listed_in_vrelays_own_tools_without_arguments() {
    let (w, _) = with(&["read_file", TOOL], PathBuf::from("/nonexistent"));
    let tools = rt().block_on(w.list());
    // One, ours, last: an inner tool of the name is replaced.
    assert_eq!(tools.iter().filter(|t| t.name == TOOL).count(), 1);
    assert_eq!(tools.last().unwrap().name, TOOL);
    let t = tools.last().unwrap();
    assert_eq!(
        t.input_schema,
        json!({"type": "object", "properties": {}, "additionalProperties": false})
    );
    assert!(t.description.contains("vrelay resume"), "{}", t.description);
    assert!(
        t.description.contains("force_terminate"),
        "{}",
        t.description
    );
    assert!(t.description.contains("kill_process"), "{}", t.description);
    // Annotated as the plugin's own `pause` tool is (mcp.rs).
    let a = t.annotations.as_ref().unwrap();
    assert_eq!(a["destructiveHint"], false);
    assert_eq!(a["idempotentHint"], true);
    assert_eq!(a["readOnlyHint"], false);
    assert_eq!(a["openWorldHint"], false);
    let pause = crate::mcp::tools()
        .into_iter()
        .find(|t| t["name"] == "pause")
        .unwrap();
    for k in [
        "destructiveHint",
        "idempotentHint",
        "readOnlyHint",
        "openWorldHint",
    ] {
        assert_eq!(a[k], pause["annotations"][k], "{k}");
    }
}

/// The call writes `paused = true` (what `vrelay pause` does) and says so;
/// the default rules show the tool and never ask for it, and the file, as
/// the running vrelay reloads it, shows no tools.
#[test]
fn shutdown_pauses_the_rules_on_disk_and_says_what_that_means() {
    let dir = test_dir("shutdown-call");
    std::fs::create_dir_all(&dir).unwrap();
    let (w, inner) = with(&["read_file"], dir.clone());
    // Before: the default rules, not paused.
    let r = rules::load(&dir).unwrap();
    assert!(!r.paused);
    assert_eq!(r.decide(TOOL, &json!({})), rules::Decision::Run);
    let out = call(&w, TOOL).unwrap();
    assert!(!out.is_error, "{}", text(&out));
    let said = text(&out);
    assert!(said.contains("now off"), "{said}");
    assert!(said.contains("vrelay resume"), "{said}");
    assert!(said.contains("keeps running"), "{said}");
    // On disk, and only that line changed.
    let after = std::fs::read_to_string(rules::rules_path(&dir)).unwrap();
    assert_eq!(
        after,
        rules::DEFAULT_RULES.replace("paused = false", "paused = true")
    );
    let reloaded: Rules = rules::load(&dir).unwrap();
    assert!(reloaded.paused);
    let tools = rt().block_on(w.list());
    assert!(reloaded.visible(&tools).is_empty());
    assert!(matches!(
        reloaded.decide("read_file", &json!({"path": "/a"})),
        rules::Decision::Refuse(_)
    ));
    assert!(inner.calls.lock().unwrap().is_empty());
}

/// A call that races a pause finds it already paused: the same answer, the
/// file unchanged.
#[test]
fn shutdown_while_already_paused_changes_nothing() {
    let dir = test_dir("shutdown-twice");
    std::fs::create_dir_all(&dir).unwrap();
    let (w, _) = with(&[], dir.clone());
    call(&w, TOOL).unwrap();
    let first = std::fs::read_to_string(rules::rules_path(&dir)).unwrap();
    let again = call(&w, TOOL).unwrap();
    assert!(!again.is_error);
    assert_eq!(
        std::fs::read_to_string(rules::rules_path(&dir)).unwrap(),
        first
    );
}

/// An edited file keeps its edits: only `paused` changes.
#[test]
fn shutdown_keeps_the_persons_edits() {
    let dir = test_dir("shutdown-edited");
    std::fs::create_dir_all(&dir).unwrap();
    let edited = rules::DEFAULT_RULES.replace("prompts = \"on\"", "prompts = \"off\" # mine");
    std::fs::write(rules::rules_path(&dir), &edited).unwrap();
    let (w, _) = with(&[], dir.clone());
    call(&w, TOOL).unwrap();
    assert_eq!(
        std::fs::read_to_string(rules::rules_path(&dir)).unwrap(),
        edited.replace("paused = false", "paused = true")
    );
}

/// A file that does not load is not touched, and the answer says access is
/// still on (never "off" when it is not).
#[test]
fn shutdown_that_cannot_write_says_access_is_still_on() {
    let dir = test_dir("shutdown-broken");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(rules::rules_path(&dir), "paused = [").unwrap();
    let (w, _) = with(&[], dir.clone());
    let out = call(&w, TOOL).unwrap();
    assert!(out.is_error);
    assert!(text(&out).contains("still on"), "{}", text(&out));
    assert!(text(&out).contains("vrelay pause"), "{}", text(&out));
    assert_eq!(
        std::fs::read_to_string(rules::rules_path(&dir)).unwrap(),
        "paused = ["
    );
}

#[test]
fn other_tools_go_through_and_a_call_no_longer_wanted_does_nothing() {
    let dir = test_dir("shutdown-other");
    std::fs::create_dir_all(&dir).unwrap();
    let (w, inner) = with(&["read_file"], dir.clone());
    let out = call(&w, "read_file").unwrap();
    assert!(out.is_error); // the fake's answer
    assert_eq!(*inner.calls.lock().unwrap(), vec!["read_file".to_string()]);
    assert!(!rules::rules_path(&dir).exists());
    let soon = Instant::now() + Duration::from_secs(10);
    let none = rt().block_on(w.call(TOOL, json!({}), soon, Arc::new(|| false)));
    assert!(none.is_none());
    assert!(!rules::rules_path(&dir).exists());
}
