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

use super::*;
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

fn with(names: &[&str]) -> (WithShutdown<Inner>, Arc<Inner>) {
    let inner = Arc::new(Inner {
        names: names.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    });
    (WithShutdown::new(inner.clone()), inner)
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
    let (w, _) = with(&["read_file", TOOL]);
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

/// The two answers: both say access is off and the computer keeps running;
/// only the one with the file saved says it lasts and `vrelay resume` undoes
/// it. One that could not save says it ends when vrelay restarts and how to
/// make it permanent. Neither is an error: access is off.
#[test]
fn the_answer_says_which_kind_of_off_it_is() {
    let ok = answer(Ok(()));
    assert!(!ok.is_error);
    let said = text(&ok);
    assert!(said.contains("now off"), "{said}");
    assert!(said.contains("vrelay resume"), "{said}");
    assert!(said.contains("keeps running"), "{said}");
    assert!(!said.contains("until vrelay restarts"), "{said}");

    let bad = answer(Err("read rules.toml: busy".into()));
    assert!(!bad.is_error);
    let said = text(&bad);
    assert!(said.contains("now off"), "{said}");
    assert!(said.contains("only until vrelay restarts"), "{said}");
    assert!(said.contains("rules.toml could not be updated"), "{said}");
    assert!(said.contains("read rules.toml: busy"), "{said}");
    assert!(said.contains("`vrelay pause`"), "{said}");
    assert!(said.contains("keeps running"), "{said}");
}

/// The link runs `shutdown` (it owns the rules in use); a call that gets as
/// far as this layer is refused, so nothing can pause only the file.
#[test]
fn a_shutdown_that_reaches_the_tool_layer_is_refused() {
    let (w, inner) = with(&["read_file"]);
    let out = call(&w, TOOL).unwrap();
    assert!(out.is_error);
    assert!(inner.calls.lock().unwrap().is_empty());
}

#[test]
fn other_tools_go_through_and_a_call_is_not_changed() {
    let (w, inner) = with(&["read_file"]);
    let out = call(&w, "read_file").unwrap();
    assert!(out.is_error); // the fake's answer
    assert_eq!(*inner.calls.lock().unwrap(), vec!["read_file".to_string()]);
}
