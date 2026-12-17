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

//! catalog/tools.json against its schema and its rules, with no network.
//!
//! Run by `bazel test //catalog:catalog_test`, on every pull request. The check
//! that fetches each changed entry's download is .github/workflows/catalog-check.yaml.

use crate::json::{self, DictExt, Value, ValueExt};
use crate::schema::Validator;
use crate::{bump, here, py, pyre, rules};

const GOOD_JSON: &str = r#"{
    "id": "dev.vitruvian.reference",
    "name": {"en": "Reference tool"},
    "publisher": "VitruvianSoftware",
    "summary": {"en": "Says hello. The smallest tool that speaks protocol 1."},
    "version": "0.1.0",
    "protocol": "1",
    "minimumAppVersion": "3.43.0",
    "source": "https://github.com/VitruvianSoftware/vitruvian-sdk",
    "download": {
        "url": "https://github.com/VitruvianSoftware/vitruvian-sdk/releases/download/v0.9.0/reference-tool-0.1.0.zip",
        "sha256": "0000000000000000000000000000000000000000000000000000000000000000",
        "size": 4096
    },
    "uses": ["notify"],
    "commands": [{"id": "hello", "title": {"en": "Say hello"}}]
}"#;

fn good() -> Value {
    json::loads(GOOD_JSON).unwrap()
}

fn catalog_with(tools: Vec<Value>) -> Value {
    py::obj(vec![
        ("version", json::int(1)),
        ("generated", py::s("2026-10-12T00:00:00Z")),
        ("tools", Value::Arr(tools)),
    ])
}

fn entry(changes: &[(&str, Value)]) -> Value {
    let mut tool = good();
    for (path, value) in changes {
        let keys: Vec<&str> = path.split("__").collect();
        let mut target = &mut tool;
        for key in &keys[..keys.len() - 1] {
            target = match target {
                Value::Obj(d) => d.dict_get_mut(key).unwrap(),
                _ => panic!("expected dict at {}", key),
            };
        }
        match target {
            Value::Obj(d) => d.dict_insert(*keys.last().unwrap(), value.clone()),
            _ => panic!("expected dict"),
        }
    }
    tool
}

fn load_schema() -> Value {
    let path = here::catalog_dir().join("catalog.schema.json");
    let text = std::fs::read_to_string(&path).unwrap();
    json::loads(&text).unwrap()
}

fn refused(schema: &Value, catalog: &Value) -> Vec<String> {
    let found: Vec<String> = Validator::new(schema)
        .iter_errors(catalog)
        .into_iter()
        .map(|e| e.message)
        .collect();
    if !found.is_empty() {
        found
    } else {
        rules::problems(catalog).unwrap()
    }
}

#[test]
fn test_the_catalog_is_well_formed() {
    let schema = load_schema();
    let (_, catalog) = rules::load(&here::catalog_dir().join("tools.json")).unwrap();
    assert_eq!(refused(&schema, &catalog), Vec::<String>::new());
}

#[test]
fn test_the_schema_is_a_schema() {
    let schema = load_schema();
    assert_eq!(
        schema.field("$schema"),
        Some(&py::s("https://json-schema.org/draft/2020-12/schema"))
    );
    assert_eq!(schema.field("type"), Some(&py::s("object")));
    assert!(schema.field("required").is_some());
    assert!(schema.field("properties").is_some());
    assert!(schema.field("$defs").is_some());
}

#[test]
fn test_a_good_entry_passes() {
    let schema = load_schema();
    assert_eq!(
        refused(&schema, &catalog_with(vec![good()])),
        Vec::<String>::new()
    );
    assert_eq!(
        refused(
            &schema,
            &catalog_with(vec![entry(&[(
                "panels",
                json::loads(r#"["island", "settings"]"#).unwrap()
            )])])
        ),
        Vec::<String>::new()
    );
}

#[test]
fn test_each_rule_refuses() {
    let schema = load_schema();
    let good_url =
        "https://github.com/VitruvianSoftware/vitruvian-sdk/releases/download/v0.9.0/reference-tool-0.1.0.zip";
    let cases: Vec<(&str, Value)> = vec![
        ("an id with no dot", entry(&[("id", py::s("reference"))])),
        (
            "a version that is not semver",
            entry(&[("version", py::s("1.0"))]),
        ),
        (
            "an app version that is not semver",
            entry(&[("minimumAppVersion", py::s("3.43"))]),
        ),
        (
            "a protocol the app has not",
            entry(&[("protocol", py::s("3"))]),
        ),
        (
            "a summary with no English",
            entry(&[("summary", json::loads(r#"{"fr": "Bonjour"}"#).unwrap())]),
        ),
        (
            "a download over http",
            entry(&[("download__url", py::s(&good_url.replace("https", "http")))]),
        ),
        (
            "a download from another owner",
            entry(&[(
                "download__url",
                py::s("https://github.com/someone/tool/releases/download/v1/tool.zip"),
            )]),
        ),
        (
            "a download that walks up",
            entry(&[(
                "download__url",
                py::s("https://github.com/VitruvianSoftware/x/releases/download/../../someone/t.zip"),
            )]),
        ),
        (
            "a download that is no zip",
            entry(&[(
                "download__url",
                py::s(&format!("{}.tar.gz", &good_url[..good_url.len() - 4])),
            )]),
        ),
        (
            "a checksum in capitals",
            entry(&[("download__sha256", py::s(&"A".repeat(64)))]),
        ),
        (
            "a checksum too short",
            entry(&[("download__sha256", py::s(&"0".repeat(63)))]),
        ),
        (
            "an empty download",
            entry(&[("download__size", json::int(0))]),
        ),
        (
            "a download over 256 MB",
            entry(&[("download__size", json::int(268_435_457))]),
        ),
        (
            "a service the protocol has not",
            entry(&[("uses", json::loads(r#"["camera"]"#).unwrap())]),
        ),
        (
            "a panel placement the protocol has not",
            entry(&[("panels", json::loads(r#"["menubar"]"#).unwrap())]),
        ),
        (
            "a panel placement listed twice",
            entry(&[("panels", json::loads(r#"["island", "island"]"#).unwrap())]),
        ),
        (
            "a field the schema does not name",
            entry(&[("homepage", py::s("https://example.com"))]),
        ),
        (
            "two commands with one id",
            entry(&[(
                "commands",
                json::loads(
                    r#"[{"id": "hello", "title": {"en": "A"}}, {"id": "hello", "title": {"en": "B"}}]"#,
                )
                .unwrap(),
            )]),
        ),
    ];
    for (reason, tool) in cases {
        assert!(
            !refused(&schema, &catalog_with(vec![tool])).is_empty(),
            "{}",
            reason
        );
    }
    let renamed = entry(&[("replaces", json::loads(r#"["dev.vitruvian.old"]"#).unwrap())]);
    assert_eq!(
        refused(&schema, &catalog_with(vec![renamed.clone()])),
        Vec::<String>::new(),
        "an entry may name the id it was listed under before"
    );
    let own = entry(&[(
        "replaces",
        json::loads(r#"["dev.vitruvian.reference"]"#).unwrap(),
    )]);
    assert!(refused(&schema, &catalog_with(vec![own]))
        .join(" ")
        .contains("replaces its own id"));
    let still = catalog_with(vec![renamed, entry(&[("id", py::s("dev.vitruvian.old"))])]);
    assert!(refused(&schema, &still)
        .join(" ")
        .contains("which the catalog still lists"));
    let malformed = entry(&[("replaces", json::loads(r#"["nodot"]"#).unwrap())]);
    assert!(!refused(&schema, &catalog_with(vec![malformed])).is_empty());
    let twice = catalog_with(vec![good(), good()]);
    assert!(refused(&schema, &twice).join(" ").contains("listed twice"));
    let mut undated = catalog_with(vec![good()]);
    if let Value::Obj(ref mut d) = undated {
        d.dict_insert("generated", py::s("yesterday"));
    }
    assert!(!refused(&schema, &undated).is_empty());
}

#[test]
fn test_downloads_schema_accepts_valid_per_arch_entries() {
    let schema = load_schema();
    let arm_dl = json::loads(
        r#"{
            "url": "https://github.com/VitruvianSoftware/vitruvian-sdk/releases/download/v0.9.0/reference-tool-0.1.0-arm64.zip",
            "sha256": "1111111111111111111111111111111111111111111111111111111111111111",
            "size": 2048
        }"#,
    )
    .unwrap();
    let x86_dl = json::loads(
        r#"{
            "url": "https://github.com/VitruvianSoftware/vitruvian-sdk/releases/download/v0.9.0/reference-tool-0.1.0-x86_64.zip",
            "sha256": "2222222222222222222222222222222222222222222222222222222222222222",
            "size": 2048
        }"#,
    )
    .unwrap();
    for (label, dls) in [
        (
            "both",
            py::obj(vec![("arm64", arm_dl.clone()), ("x86_64", x86_dl.clone())]),
        ),
        ("arm64 only", py::obj(vec![("arm64", arm_dl)])),
        ("x86_64 only", py::obj(vec![("x86_64", x86_dl)])),
    ] {
        let tool = entry(&[("downloads", dls)]);
        assert_eq!(
            refused(&schema, &catalog_with(vec![tool])),
            Vec::<String>::new(),
            "{}",
            label
        );
    }
}

#[test]
fn test_downloads_schema_rejects_invalid_entries() {
    let schema = load_schema();
    let valid_arm = json::loads(
        r#"{
            "url": "https://github.com/VitruvianSoftware/vitruvian-sdk/releases/download/v0.9.0/reference-tool-0.1.0-arm64.zip",
            "sha256": "1111111111111111111111111111111111111111111111111111111111111111",
            "size": 2048
        }"#,
    )
    .unwrap();
    let cases: Vec<(&str, Value)> = vec![
        ("empty downloads", entry(&[("downloads", py::obj(vec![]))])),
        (
            "unknown arch key",
            entry(&[("downloads", py::obj(vec![("universal", valid_arm)]))]),
        ),
        (
            "bad url in downloads.arm64",
            entry(&[(
                "downloads",
                json::loads(
                    r#"{"arm64": {"url": "http://example.com/tool.zip", "sha256": "1111111111111111111111111111111111111111111111111111111111111111", "size": 2048}}"#,
                )
                .unwrap(),
            )]),
        ),
        (
            "bad sha256 in downloads.arm64",
            entry(&[(
                "downloads",
                json::loads(
                    r#"{"arm64": {"url": "https://github.com/VitruvianSoftware/vitruvian-sdk/releases/download/v0.9.0/tool-arm64.zip", "sha256": "XYZ", "size": 2048}}"#,
                )
                .unwrap(),
            )]),
        ),
        (
            "zero size in downloads.arm64",
            entry(&[(
                "downloads",
                json::loads(
                    r#"{"arm64": {"url": "https://github.com/VitruvianSoftware/vitruvian-sdk/releases/download/v0.9.0/tool-arm64.zip", "sha256": "1111111111111111111111111111111111111111111111111111111111111111", "size": 0}}"#,
                )
                .unwrap(),
            )]),
        ),
        (
            "over-cap size in downloads.arm64",
            entry(&[(
                "downloads",
                json::loads(
                    r#"{"arm64": {"url": "https://github.com/VitruvianSoftware/vitruvian-sdk/releases/download/v0.9.0/tool-arm64.zip", "sha256": "1111111111111111111111111111111111111111111111111111111111111111", "size": 268435457}}"#,
                )
                .unwrap(),
            )]),
        ),
    ];
    let validator = Validator::new(&schema);
    for (reason, tool) in cases {
        assert!(
            !validator.iter_errors(&catalog_with(vec![tool])).is_empty(),
            "schema validator should reject: {}",
            reason
        );
    }
}

#[test]
fn test_rules_flag_over_cap_per_arch_size_naming_arch() {
    let over_cap = (rules::FOLDER_BYTES + 1) as i128;
    let tool = entry(&[(
        "downloads",
        py::obj(vec![(
            "arm64",
            py::obj(vec![
                (
                    "url",
                    py::s("https://github.com/VitruvianSoftware/vitruvian-sdk/releases/download/v0.9.0/tool-arm64.zip"),
                ),
                ("sha256", py::s(&"1".repeat(64))),
                ("size", json::int(over_cap)),
            ]),
        )]),
    )]);
    let probs = rules::problems(&catalog_with(vec![tool])).unwrap();
    assert!(
        probs.iter().any(|p| p.contains("downloads.arm64")),
        "expected downloads.arm64 in {:?}",
        probs
    );

    let bad_url_tool = entry(&[(
        "downloads",
        py::obj(vec![(
            "arm64",
            py::obj(vec![
                (
                    "url",
                    py::s("https://github.com/VitruvianSoftware/vitruvian-sdk/releases/download/../tool-arm64.zip"),
                ),
                ("sha256", py::s(&"1".repeat(64))),
                ("size", json::int(1024)),
            ]),
        )]),
    )]);
    let url_probs = rules::problems(&catalog_with(vec![bad_url_tool])).unwrap();
    assert!(
        url_probs.iter().any(|p| p.contains("downloads.arm64")),
        "expected downloads.arm64 in {:?}",
        url_probs
    );
}

#[test]
fn test_the_app_is_built_with_this_key() {
    let here_dir = here::catalog_dir();
    let root = here_dir.parent().unwrap();
    let swift = root.join(
        "apps/desktop/vitruvian-atrium/Sources/VitruvianAtrium/Services/Platform/External/Catalogue/CatalogueSigning.swift",
    );
    let swift_text = std::fs::read_to_string(&swift).unwrap();
    let found = pyre::fixed(r#"package static let publicKey = "([^"]*)""#)
        .search(&swift_text)
        .expect("CatalogueSigning.swift declares publicKey");
    let expected = std::fs::read_to_string(here_dir.join("public-key.txt"))
        .unwrap()
        .trim()
        .to_string();
    assert_eq!(found.group(1).unwrap(), expected);
}

#[test]
fn test_the_app_runs_on_this_oldest_macos() {
    let here_dir = here::catalog_dir();
    let root = here_dir.parent().unwrap();
    let in_the_app = bump::app_oldest_macos(root.to_str().unwrap())
        .expect("the app's Info.plist names its oldest macOS");
    assert_eq!(
        bump::APP_OLDEST_MACOS,
        in_the_app,
        "bump::APP_OLDEST_MACOS (catalog/src/bump.rs) must equal LSMinimumSystemVersion in {}: \
         each extension's :minos_test checks its bin/tool against the constant",
        bump::APP_INFO
    );
}

#[test]
fn test_versions_sort_as_semver() {
    let order = ["0.9.0", "1.0.0-beta", "1.0.0", "1.0.1", "1.10.0", "2.0.0"];
    let mut sorted = order;
    sorted.sort_by_key(|v| rules::semver_str(v).unwrap());
    assert_eq!(sorted, order);
    assert!(rules::semver_str("01.0.0").is_none());
}

#[test]
fn test_only_new_or_changed_entries_are_fetched() {
    let newer = entry(&[("version", py::s("0.2.0"))]);
    let other = entry(&[("id", py::s("dev.vitruvian.other"))]);
    assert_eq!(
        rules::changed(
            &catalog_with(vec![good()]),
            &catalog_with(vec![good(), other.clone()])
        )
        .unwrap(),
        vec![other]
    );
    assert_eq!(
        rules::changed(
            &catalog_with(vec![good()]),
            &catalog_with(vec![newer.clone()])
        )
        .unwrap(),
        vec![newer]
    );
    assert_eq!(
        rules::changed(&catalog_with(vec![good()]), &catalog_with(vec![good()])).unwrap(),
        Vec::<Value>::new()
    );
}

/// Every entry of the catalog is updated by a release (a row of
/// sources.json) or only ever by hand (its `manual` list), and each row and
/// each name in `manual` is an entry. An entry in neither is never updated,
/// and nothing says so: catalog-bump walks the rows, not the entries. That
/// is how HomeSpeaker 1.41.0 stayed listed after the rename gave its row the
/// id dev.vitruvian.speaker.
#[test]
fn test_every_entry_is_updated_by_a_release_or_by_hand() {
    let (_, catalog) = rules::load(&here::catalog_dir().join("tools.json")).unwrap();
    let text = std::fs::read_to_string(here::catalog_dir().join("sources.json")).unwrap();
    let sources = json::loads(&text).unwrap();
    let mut rows: Vec<String> = Vec::new();
    for row in py::iterate(&py::get_or(&sources, "sources", Value::Arr(vec![])).unwrap()).unwrap() {
        rows.push(py::get_null(&row, "id").unwrap().py_str());
    }
    let manual: Vec<String> = match sources.field("manual") {
        Some(Value::Obj(d)) => d.dict_keys().map(|k| k.to_string()).collect(),
        _ => Vec::new(),
    };
    let mut entries: Vec<String> = Vec::new();
    for tool in py::iterate(&py::get_or(&catalog, "tools", Value::Arr(vec![])).unwrap()).unwrap() {
        entries.push(py::get_null(&tool, "id").unwrap().py_str());
    }
    let orphans: Vec<&String> = entries
        .iter()
        .filter(|id| !rows.contains(id) && !manual.contains(id))
        .collect();
    assert!(
        orphans.is_empty(),
        "these catalog entries have no row in catalog/sources.json and are not in its manual list, so no release updates them: {:?}",
        orphans
    );
    let missing: Vec<&String> = rows
        .iter()
        .chain(manual.iter())
        .filter(|id| !entries.contains(id))
        .collect();
    assert!(
        missing.is_empty(),
        "these rows of catalog/sources.json name no catalog entry: {:?}",
        missing
    );
}
