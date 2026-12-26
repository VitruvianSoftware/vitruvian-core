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

//! The cases of plan_test.go, rdepsmap_test.go and units_test.go.

use super::*;
use crate::query::{
    go_deps_reach, go_deps_repo_names, has_local_replace, main_repo_refs, query_error_line,
};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

mod scope_qa;

struct Mock {
    rdeps: HashMap<String, Vec<String>>,
    should_err: bool,
    /// For query_reaching: (from package, to package) pairs where a target
    /// of the first depends on one of the second. None cannot tell.
    reaching: Option<Vec<(String, String)>>,
    /// For query_reaching: what the query printed, read the way
    /// BazelQueryRunner reads it. Takes precedence over `reaching`.
    printed: Option<String>,
}

impl Mock {
    fn new(pairs: &[(&str, &[&str])]) -> Mock {
        Mock {
            rdeps: pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect()))
                .collect(),
            should_err: false,
            reaching: None,
            printed: None,
        }
    }
    fn failing() -> Mock {
        Mock {
            rdeps: HashMap::new(),
            should_err: true,
            reaching: None,
            printed: None,
        }
    }
    /// A runner whose graph at the head has these reaching edges.
    fn reaching(pairs: &[(&str, &str)]) -> Mock {
        Mock {
            rdeps: HashMap::new(),
            should_err: false,
            reaching: Some(
                pairs
                    .iter()
                    .map(|(a, b)| (a.to_string(), b.to_string()))
                    .collect(),
            ),
            printed: None,
        }
    }
    /// A runner whose reaching query prints `stdout`.
    fn printing(stdout: &str) -> Mock {
        Mock {
            rdeps: HashMap::new(),
            should_err: false,
            reaching: None,
            printed: Some(stdout.to_string()),
        }
    }
}

impl QueryRunner for Mock {
    fn query_test_rdeps(&self, _: &str, packages: &[String]) -> Result<Vec<String>, String> {
        if self.should_err {
            return Err("simulated query error".into());
        }
        Ok(packages
            .iter()
            .filter_map(|p| self.rdeps.get(p))
            .flatten()
            .cloned()
            .collect())
    }

    fn query_reaching(
        &self,
        _: &str,
        from: &[String],
        to: &[String],
    ) -> Result<Vec<String>, String> {
        if self.should_err {
            return Err("simulated query error".into());
        }
        if let Some(stdout) = &self.printed {
            return crate::query::reaching_packages(stdout);
        }
        let Some(pairs) = &self.reaching else {
            return Err("simulated: cannot tell".into());
        };
        let mut out: Vec<String> = from
            .iter()
            .filter(|f| to.contains(f) || pairs.iter().any(|(a, b)| a == *f && to.contains(b)))
            .cloned()
            .collect();
        out.sort();
        Ok(out)
    }
}

fn v(s: &[&str]) -> Vec<String> {
    s.iter().map(|x| x.to_string()).collect()
}

fn tmp(tag: &str) -> PathBuf {
    let base = std::env::var("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let d = base.join(format!("plan-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn write(root: &Path, rel: &str, content: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, content).unwrap();
}

#[test]
fn docs_only_fast_gate() {
    let cases: &[(&[&str], bool)] = &[
        (&["docs/index.md", "README.md", "devx/docs/guide.md"], true),
        (&["gitops/argocd/app.yaml", ".agents/task.md"], true),
        (&[".agents/hooks.json"], false),
        (
            &[".agents/agents/wren.md", ".agents/skills/x/SKILL.yaml"],
            true,
        ),
        (&["docs/arch.png", "docs/diagram.svg"], true),
        (
            &[
                "catalog-info.yaml",
                "apps/mobile/vitruvian-remote/catalog-info.yaml",
            ],
            true,
        ),
        (
            &[
                "OWNERS",
                "apps/cli/vitruvian-devx/OWNERS",
                ".github/CODEOWNERS",
            ],
            true,
        ),
        (
            &["docs/index.md", "apps/suites/vitruvian-tabs/api/src/app.ts"],
            false,
        ),
        (
            &[
                "apps/mobile/vitruvian-remote/catalog-info.yaml",
                "apps/mobile/vitruvian-remote/src/main/kotlin/dev/vitruvian/remote/MainActivity.kt",
            ],
            false,
        ),
        (&[], false),
        (&["xcatalog-info.yaml"], false),
        (&["notes.txt.bak"], false),
    ];
    for (files, want) in cases {
        assert_eq!(is_docs_only(&v(files)), *want, "{files:?}");
    }
}

#[test]
fn global_impact_check() {
    let cases: &[(&str, bool, &str)] = &[
        (
            "MODULE.bazel",
            true,
            "root build/toolchain config changed: MODULE.bazel",
        ),
        (
            ".bazelrc",
            true,
            "root build/toolchain config changed: .bazelrc",
        ),
        ("BUILD", true, "root build/toolchain config changed: BUILD"),
        ("tools/ci/affected-targets.sh", false, ""),
        ("tools/pipeline/defs.bzl", false, ""),
        ("tools/pulumi/defs.bzl", false, ""),
        ("tools/agent-roster/src/lib.rs", false, ""),
        ("tools/agent-app/src/main.rs", false, ""),
        ("tools/watch-pr/src/main.rs", false, ""),
        ("tools/owners/main.go", false, ""),
        ("tools/adb-connect/adb_connect.py", false, ""),
        ("tools/repin", false, ""),
        (
            "tools/repin2",
            true,
            "core toolchain directory changed: tools/repin2",
        ),
        (
            "tools/remote.bazelrc",
            true,
            "core toolchain directory changed: tools/remote.bazelrc",
        ),
        ("apps/suites/vitruvian-tabs/web/src/index.tsx", false, ""),
        ("apps/x/BUILD", false, ""),
    ];
    for (f, global, reason) in cases {
        assert_eq!(
            check_global_impact(&v(&[f])),
            (*global, reason.to_string()),
            "{f}"
        );
    }
    for dir in INERT_TOOLS {
        let sample = format!("tools/{dir}file.rs");
        assert_eq!(
            check_global_impact(&v(&[&sample])),
            (false, String::new()),
            "{sample}"
        );
    }
    for toolchain_dir in [
        "android_ndk/",
        "apple-signing/",
        "crates/",
        "go-sdk/",
        "go_deps/",
        "gomod/",
        "maven/",
        "node_modules/",
        "oci/",
        "platforms/",
        "pytest/",
        "remote/",
        "src/",
        "swift-test-preferences/",
        "testinfra/",
        "toolchains/",
    ] {
        let sample = format!("tools/{toolchain_dir}file.bzl");
        let want = format!("core toolchain directory changed: {sample}");
        assert_eq!(
            check_global_impact(&v(&[&sample])),
            (true, want),
            "{sample}"
        );
    }
}

#[test]
fn resolve_diff_base_prefers_head1_for_pr_merge_commit() {
    use crate::git::{resolve_diff_base, rev_parse, DiffOptions};
    use unitfile::gocompat::exec::{self, Cmd, Ctx};

    let d = tmp("pr-merge-base");
    let root = d.to_str().unwrap();
    let ctx = Ctx::background();
    let run_git = |args: &[&str]| {
        let mut c = Cmd::new("git", args);
        c.dir = root.to_string();
        let (r, out) = exec::run(&c, &ctx);
        assert!(
            r.is_ok(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };

    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.email", "test@example.com"]);
    run_git(&["config", "user.name", "Test"]);
    write(&d, "file.txt", "base\n");
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "initial"]);
    let stale_base = rev_parse(&ctx, root, "HEAD");

    // Advance main by one commit (HEAD^1 of the synthetic merge).
    write(&d, "main_only.txt", "main advance\n");
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "main advance"]);
    let main_tip = rev_parse(&ctx, root, "HEAD");

    // Create PR branch off stale_base.
    run_git(&["checkout", "-b", "pr", &stale_base]);
    write(&d, "pr_only.txt", "pr change\n");
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "pr change"]);
    let pr_tip = rev_parse(&ctx, root, "HEAD");

    // Create synthetic merge commit (refs/pull/<N>/merge shape: parent1 = main_tip, parent2 = pr_tip).
    run_git(&["checkout", "--detach", &main_tip]);
    run_git(&["merge", "--no-ff", "-m", "Merge PR into main", &pr_tip]);

    // On a pull_request event with HEAD at the synthetic merge commit, resolve_diff_base
    // must return main_tip (HEAD^1) rather than the stale base.sha.
    let got = resolve_diff_base(
        &ctx,
        &DiffOptions {
            repo_root: root.to_string(),
            base: stale_base.clone(),
            head: "HEAD".to_string(),
            event: "pull_request".to_string(),
            ..Default::default()
        },
    );
    assert_eq!(got, main_tip);

    // On a merge_group event (non-PR), explicit base is preserved as-is.
    let got_mg = resolve_diff_base(
        &ctx,
        &DiffOptions {
            repo_root: root.to_string(),
            base: stale_base.clone(),
            head: "HEAD".to_string(),
            event: "merge_group".to_string(),
            ..Default::default()
        },
    );
    assert_eq!(got_mg, stale_base);
}

#[test]
fn classify_persona_and_operation_cases() {
    let cases: &[(&[&str], bool, bool, Persona, Operation)] = &[
        (
            &["docs/index.md"],
            true,
            false,
            Persona::DocsAuthor,
            Operation::DocsOnly,
        ),
        (
            &["MODULE.bazel"],
            false,
            true,
            Persona::PlatformAdmin,
            Operation::GlobalConfig,
        ),
        (
            &[
                "apps/suites/vitruvian-tabs/web/app/page.tsx",
                "packages/design-system/web/src/Button.tsx",
            ],
            false,
            false,
            Persona::FrontendDev,
            Operation::UiFeature,
        ),
        (
            &[
                "apps/suites/vitruvian-tabs/api/src/server.ts",
                "apps/suites/vitruvian-tabs/api/src/routes/auth.ts",
            ],
            false,
            false,
            Persona::BackendDev,
            Operation::BackendApi,
        ),
        (
            &["apps/suites/vitruvian-tabs/api/prisma/migrations/20260101_init/migration.sql"],
            false,
            false,
            Persona::BackendDev,
            Operation::DatabaseMigration,
        ),
        (
            &["pnpm-lock.yaml"],
            false,
            false,
            Persona::BackendDev,
            Operation::DepUpdate,
        ),
        (
            &["infrastructure/pulumi/platform/repo-config/main.go"],
            false,
            false,
            Persona::InfraEng,
            Operation::InfraProvision,
        ),
        (
            &[
                "apps/suites/vitruvian-tabs/web/app/page.tsx",
                "apps/suites/vitruvian-tabs/api/src/server.ts",
            ],
            false,
            false,
            Persona::FullStackDev,
            Operation::MultiDiscipline,
        ),
        (
            &["tools/ci/x.sh"],
            false,
            false,
            Persona::PlatformAdmin,
            Operation::BackendApi,
        ),
    ];
    for (files, docs, global, p, o) in cases {
        assert_eq!(
            classify_persona_and_operation(&v(files), *docs, *global),
            (*p, *o),
            "{files:?}"
        );
    }
}

#[test]
fn design_system_move_preserves_gate_classification() {
    let web_tsx = "packages/design-system/web/src/Button.tsx";
    let web_build = "packages/design-system/web/BUILD";
    let android_new = "packages/design-system/android/src/main/kotlin/dev/vitruvian/design/Foo.kt";
    let android_old = "packages/design-system-android/src/main/kotlin/dev/vitruvian/design/Foo.kt";

    for f in [web_tsx, web_build] {
        assert!(!is_docs_only(&v(&[f])), "{f}");
        assert_eq!(check_global_impact(&v(&[f])), (false, String::new()), "{f}");
        assert_eq!(
            classify_persona_and_operation(&v(&[f]), false, false),
            (Persona::FrontendDev, Operation::UiFeature),
            "{f}"
        );
    }

    for f in [android_new, android_old] {
        assert!(!is_docs_only(&v(&[f])), "{f}");
        assert_eq!(check_global_impact(&v(&[f])), (false, String::new()), "{f}");
        assert_eq!(
            classify_persona_and_operation(&v(&[f]), false, false),
            (Persona::BackendDev, Operation::BackendApi),
            "{f}"
        );
    }

    let pairings: &[(&str, Persona, Operation)] = &[
        (
            "infrastructure/pulumi/platform/repo-config/main.go",
            Persona::InfraEng,
            Operation::InfraProvision,
        ),
        (
            "apps/suites/vitruvian-tabs/api/src/server.ts",
            Persona::BackendDev,
            Operation::BackendApi,
        ),
        (web_tsx, Persona::FrontendDev, Operation::UiFeature),
        (
            "tools/ci/x.sh",
            Persona::PlatformAdmin,
            Operation::BackendApi,
        ),
    ];

    for (peer, want_p, want_o) in pairings {
        let got_new = classify_persona_and_operation(&v(&[android_new, peer]), false, false);
        let got_old = classify_persona_and_operation(&v(&[android_old, peer]), false, false);
        assert_eq!(got_new, (*want_p, *want_o), "new paired with {peer}");
        assert_eq!(got_old, (*want_p, *want_o), "old paired with {peer}");
        assert_eq!(got_new, got_old, "mismatch on {peer}");
    }
}

#[test]
fn resolve_packages_finds_enclosing_packages() {
    let d = tmp("resolve");
    write(&d, "app/ui/BUILD", "");
    write(&d, "app/server/BUILD.bazel", "");
    fs::create_dir_all(d.join("app/server/nested")).unwrap();
    let got = resolve_packages(
        d.to_str().unwrap(),
        &v(&[
            "app/ui/src/App.tsx",
            "app/ui/src/components/Header.tsx",
            "app/server/nested/handler.go",
            "./README.md",
            "",
        ]),
    );
    assert_eq!(got, v(&["//app/server:all", "//app/ui:all"]));
}

const VITRUVIAN_TABS_BUILD: &str = r#"
pipeline_unit(
    name = "vitruvian-tabs-web",
    tier = "L1",
    persona = "frontend",
    runner = "ubuntu-26.04",
    test_targets = [":unit_tests"],
)
"#;

#[test]
fn compute_plan_hermetic() {
    let d = tmp("hermetic");
    write(
        &d,
        "apps/suites/vitruvian-tabs/web/BUILD",
        VITRUVIAN_TABS_BUILD,
    );
    let root = d.to_str().unwrap();
    let runner = Mock::new(&[(
        "//apps/suites/vitruvian-tabs/web:all",
        &["//apps/suites/vitruvian-tabs/web:unit_tests"],
    )]);
    let e = Engine::new(root, &runner);

    let p = e
        .compute_plan(
            v(&["apps/suites/vitruvian-tabs/web/src/App.tsx"]),
            "main",
            "HEAD",
        )
        .unwrap();
    assert_eq!(p.persona, Some(Persona::FrontendDev));
    assert_eq!(p.operation, Some(Operation::UiFeature));
    assert_eq!(
        p.targets,
        Some(v(&["//apps/suites/vitruvian-tabs/web:unit_tests"]))
    );
    assert_eq!(p.matrix.len(), 1);
    assert_eq!(p.matrix[0].name, "vitruvian-tabs-web");
    assert_eq!(p.plan_source, PLAN_SOURCE_LIVE);

    let docs = e
        .compute_plan(v(&["docs/index.md"]), "main", "HEAD")
        .unwrap();
    assert!(docs.is_docs_only);
    assert_eq!(docs.targets, Some(vec![]));

    let failing = Mock::failing();
    let e = Engine::new(root, &failing);
    let p = e
        .compute_plan(
            v(&["apps/suites/vitruvian-tabs/web/src/App.tsx"]),
            "main",
            "HEAD",
        )
        .unwrap();
    assert!(p.is_global_impact);
    assert_eq!(p.targets, Some(v(&["//..."])));
}

#[test]
fn unit_prefix_does_not_match_a_sibling_package_with_a_longer_name() {
    // `//packages/lib` must not claim `//packages/lib-android:test`: a unit is
    // affected by targets in its own package or below it, not by a sibling
    // whose name merely starts with the same characters.
    let d = tmp("sibling-prefix");
    write(
        &d,
        "packages/lib/BUILD",
        "pipeline_unit(\n    name = \"lib\",\n    test_targets = [\":test\"],\n)\n",
    );
    write(
        &d,
        "packages/lib-android/BUILD",
        "pipeline_unit(\n    name = \"lib-android\",\n    test_targets = [\":test\"],\n)\n",
    );
    let root = d.to_str().unwrap();
    let runner = Mock::new(&[(
        "//packages/lib-android:all",
        &["//packages/lib-android:test"],
    )]);
    let e = Engine::new(root, &runner);
    let p = e
        .compute_plan(v(&["packages/lib-android/src/Foo.kt"]), "main", "HEAD")
        .unwrap();
    let names: Vec<&str> = p.matrix.iter().map(|u| u.name.as_str()).collect();
    assert_eq!(names, vec!["lib-android"]);
}

#[test]
fn a_batched_unit_wakes_on_a_change_in_any_package_its_targets_name() {
    // mac-tools is declared in packages/sdk but also lists packages/tool's
    // tests. Those are Mac tests tagged manual, so the live query returns none
    // of them: before batching, packages/tool's own unit woke only because the
    // change was in its own package. The batched unit must wake the same way,
    // and must not wake for a sibling whose name merely starts the same, or for
    // a root-package target it happens to list.
    let d = tmp("batched-homes");
    write(
        &d,
        "packages/sdk/BUILD",
        "pipeline_unit(\n    name = \"mac-tools\",\n    runner = \"xcode-27\",\n    test_targets = [\n        \":SdkTests\",\n        \"//packages/tool:ToolTests\",\n        \"//:root_test\",\n    ],\n)\n",
    );
    write(&d, "packages/tool/BUILD", "");
    write(&d, "packages/tool-extra/BUILD", "");
    let root = d.to_str().unwrap();
    let runner = Mock::new(&[]);
    let e = Engine::new(root, &runner);
    let names = |files: &[&str]| -> Vec<String> {
        e.compute_plan(v(files), "main", "HEAD")
            .unwrap()
            .matrix
            .iter()
            .map(|u| u.name.clone())
            .collect()
    };
    assert_eq!(
        names(&["packages/tool/Sources/Tool.swift"]),
        v(&["mac-tools"])
    );
    assert_eq!(
        names(&["packages/sdk/Sources/Sdk.swift"]),
        v(&["mac-tools"])
    );
    assert!(names(&["packages/tool-extra/x.swift"]).is_empty());
    assert!(names(&["packages/unrelated/x.swift"]).is_empty());

    // An affected test elsewhere in a listed package wakes it too, as it woke
    // that package's own unit.
    let runner = Mock::new(&[("//packages/tool-extra:all", &["//packages/tool:lint_test"])]);
    let e = Engine::new(root, &runner);
    let p = e
        .compute_plan(v(&["packages/tool-extra/x.swift"]), "main", "HEAD")
        .unwrap();
    assert_eq!(p.matrix.len(), 1);
    assert_eq!(p.matrix[0].name, "mac-tools");
}

#[test]
fn degraded_query_is_distinguishable_from_real_global_impact() {
    let d = tmp("degraded");
    write(
        &d,
        "apps/suites/vitruvian-tabs/web/BUILD",
        VITRUVIAN_TABS_BUILD,
    );
    let root = d.to_str().unwrap();

    let failing = Mock::failing();
    let p = Engine::new(root, &failing)
        .compute_plan(
            v(&["apps/suites/vitruvian-tabs/web/src/App.tsx"]),
            "main",
            "HEAD",
        )
        .unwrap();
    assert!(p.is_global_impact && p.is_degraded);
    assert_eq!(
        p.sweep_reason,
        "query degraded: fallback to full sweep (simulated query error)"
    );

    let ok = Mock::new(&[(
        "//apps/suites/vitruvian-tabs/web:all",
        &["//apps/suites/vitruvian-tabs/web:unit_tests"],
    )]);
    let p = Engine::new(root, &ok)
        .compute_plan(v(&["MODULE.bazel"]), "main", "HEAD")
        .unwrap();
    assert!(p.is_global_impact && !p.is_degraded);

    let p = Engine::new(root, &ok)
        .compute_plan(
            v(&["apps/suites/vitruvian-tabs/web/src/App.tsx"]),
            "main",
            "HEAD",
        )
        .unwrap();
    assert!(!p.is_global_impact && !p.is_degraded);
}

#[test]
fn test_rdeps_query_shape() {
    let q = build_test_rdeps_query(&v(&["//apps/mobile/vitruvian-remote:all"]));
    assert!(q.contains(r#"except attr(tags, "manual", //...)"#));
    assert!(q.find("except").unwrap() > q.find("rdeps(").unwrap());
    assert!(q.contains("rdeps(//...") && q.contains("_test"));
    let q = build_test_rdeps_query(&v(&["//apps/embedded/vitruvian-deck:all"]));
    assert!(q.contains("set(//apps/embedded/vitruvian-deck:*)") && !q.contains(":all"));
}

#[test]
fn last_lines_keeps_the_end() {
    let mut b = String::new();
    for i in 0..500 {
        b.push_str(&format!("Loading: {i} packages loaded\n"));
    }
    b.push_str("ERROR: the real reason\n");
    assert_eq!(
        last_lines(&b, 3),
        "Loading: 498 packages loaded\nLoading: 499 packages loaded\nERROR: the real reason"
    );
    assert_eq!(last_lines("one\ntwo", 15), "one\ntwo");
}

const SAMPLE_DOT: &str = r#"digraph mygraph {
  node [shape=box];
  "//app:test"
  "//app:test" -> "//app:lib"
  "//app:lib" -> "@rules_x//:wrapper"
  "@rules_x//:wrapper" -> "//shared:lib"
  "//other:test"
  "//other:test" -> "//other:lib"
  "//shared:lib"
  "//other:lib"
}
"#;

#[test]
fn parse_graph_edges_reads_the_graph() {
    let edges = parse_graph_edges(SAMPLE_DOT).unwrap();
    assert_eq!(edges["@rules_x//:wrapper"], v(&["//shared:lib"]));
    assert!(edges.contains_key("//shared:lib"));
    let err = parse_graph_edges(r#""//a:x\n//a:y" -> "//b:z""#).unwrap_err();
    assert_eq!(
        err,
        r#"factored graph node "//a:x\\n//a:y"; query must use --graph:factored=false"#
    );
}

fn sample_map() -> RdepsMap {
    let edges = parse_graph_edges(SAMPLE_DOT).unwrap();
    compute_rdeps_map(
        "abc",
        &v(&["//app:test", "//other:test"]),
        &edges,
        &v(&["app", "other", "shared", "unused"]),
    )
}

#[test]
fn compute_rdeps_map_follows_external_repos() {
    let m = sample_map();
    let tests = m.tests.unwrap();
    assert_eq!(tests.len(), 3);
    assert_eq!(tests["app"], v(&["//app:test"]));
    assert_eq!(tests["shared"], v(&["//app:test"]));
    assert_eq!(tests["other"], v(&["//other:test"]));
}

#[test]
fn lookup() {
    let m = sample_map();
    assert_eq!(
        m.lookup(&v(&["//shared:all", "//other:all"])),
        Some(v(&["//app:test", "//other:test"]))
    );
    assert_eq!(m.lookup(&v(&["//unused:all"])), Some(vec![]));
    assert_eq!(m.lookup(&v(&["//shared:all", "//brand/new:all"])), None);
}

#[test]
fn load_rdeps_map_checks() {
    let d = tmp("loadmap");
    let p = d.join("map.json");
    let ps = p.to_str().unwrap();
    assert_eq!(load_rdeps_map(ps, "abc"), Ok(None));

    let good = RdepsMap {
        schema: 1,
        commit: "abc".into(),
        packages: Some(v(&["app"])),
        tests: None,
        unit_packages: None,
        files: None,
        unit_files: None,
        go_deps_reach: None,
    };
    fs::write(&p, unitfile::gocompat::json::marshal(&good)).unwrap();
    assert!(load_rdeps_map(ps, "abc").unwrap().is_some());
    assert_eq!(
        load_rdeps_map(ps, "def").unwrap_err(),
        r#"map is for commit "abc", diff base is "def""#
    );
    assert!(load_rdeps_map(ps, "").is_err());

    let stale = RdepsMap {
        schema: 2,
        ..good.clone()
    };
    fs::write(&p, unitfile::gocompat::json::marshal(&stale)).unwrap();
    assert_eq!(
        load_rdeps_map(ps, "abc").unwrap_err(),
        "map schema 2, want 1"
    );

    fs::write(&p, "not json").unwrap();
    assert_eq!(
        load_rdeps_map(ps, "abc").unwrap_err(),
        format!("parse {ps}: invalid character 'o' in literal null (expecting 'u')")
    );
    fs::write(&p, r#"{"schema":1,"commit":"abc","packages":[]}"#).unwrap();
    assert_eq!(
        load_rdeps_map(ps, "abc").unwrap_err(),
        "map lists no packages"
    );
    fs::write(&p, r#"{"Schema":"1"}"#).unwrap();
    assert_eq!(
        load_rdeps_map(ps, "abc").unwrap_err(),
        format!("parse {ps}: json: cannot unmarshal string into Go struct field RdepsMap.schema of type int")
    );
}

#[test]
fn internal_query_errors_tell_ours_from_external() {
    let root = "/home/runner/work/repo/repo";
    let stderr = [
        "Loading: 5322 packages loaded",
        "ERROR: /home/runner/.bazel/external/rules_android+/tools/jdk/BUILD:86:27: no such target '@@rules_android++android_sdk_repository_extension+androidsdk//:core-for-system-modules-jar'",
        "ERROR: no such package '@@some_repo//': fetch failed",
        r#"ERROR: Evaluation of query "rdeps(//..., set(//a:all))" failed: errors were encountered while computing transitive closure"#,
    ]
    .join("\n");
    assert!(internal_query_errors(&stderr, root).is_empty());
    for line in [
        format!("ERROR: {root}/apps/x/BUILD:3:1: no such target '//apps/y:z'"),
        "ERROR: Skipping '//apps/x': no such package".to_string(),
        "ERROR: something bazel has never printed before".to_string(),
    ] {
        assert_eq!(internal_query_errors(&line, root).len(), 1, "{line}");
    }
}

#[test]
fn compute_plan_uses_map() {
    let d = tmp("usesmap");
    write(&d, "shared/BUILD", "");
    write(
        &d,
        "app/BUILD",
        "pipeline_unit(\n    name = \"app\",\n    test_targets = [\":test\"],\n)\n",
    );
    write(&d, "app/sub/BUILD", "");
    let edges = parse_graph_edges(SAMPLE_DOT).unwrap();
    let m = compute_rdeps_map(
        "abc",
        &v(&["//app:test"]),
        &edges,
        &v(&["app", "app/sub", "shared"]),
    );
    let failing = Mock::failing();
    let mut e = Engine::new(d.to_str().unwrap(), &failing);
    e.rdeps_map = Some(m);

    let p = e
        .compute_plan(v(&["shared/lib.go"]), "abc", "HEAD")
        .unwrap();
    assert!(!p.is_degraded && p.plan_source == PLAN_SOURCE_MAP);
    assert_eq!(
        p.matrix.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
        ["app"]
    );

    let p = e
        .compute_plan(v(&["app/sub/new_test.go"]), "abc", "HEAD")
        .unwrap();
    assert_eq!(
        p.matrix.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
        ["app"]
    );

    write(&d, "brandnew/BUILD", "");
    let p = e
        .compute_plan(v(&["brandnew/x.go"]), "abc", "HEAD")
        .unwrap();
    assert!(p.plan_source == PLAN_SOURCE_LIVE && p.is_degraded);
    assert_eq!(
        p.plan_source_note,
        "dependency map does not know every changed package (new package?); used the live query"
    );
}

struct FakeGraph {
    commits: Vec<&'static str>,
    files: HashMap<&'static str, Vec<String>>,
}

impl FakeGraph {
    fn index(&self, c: &str) -> i64 {
        self.commits
            .iter()
            .position(|x| *x == c)
            .map(|i| i as i64)
            .unwrap_or(-1)
    }
}

impl RevGraph for FakeGraph {
    fn is_ancestor(&self, older: &str, newer: &str) -> bool {
        let (o, n) = (self.index(older), self.index(newer));
        o >= 0 && n >= 0 && o <= n
    }
    fn commits_between(&self, older: &str, newer: &str) -> Result<i64, String> {
        Ok(self.index(newer) - self.index(older))
    }
    fn changed_files(&self, older: &str, newer: &str) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        for i in (self.index(older) + 1)..=self.index(newer) {
            out.extend(
                self.files
                    .get(self.commits[i as usize])
                    .cloned()
                    .unwrap_or_default(),
            );
        }
        Ok(out)
    }
}

#[test]
fn earlier_map_base_rules() {
    let g = FakeGraph {
        commits: vec!["a", "b", "c", "d"],
        files: [
            ("b", v(&["MODULE.bazel"])),
            ("c", v(&["apps/x/main.go"])),
            ("d", v(&["apps/y/main.go"])),
        ]
        .into_iter()
        .collect(),
    };
    let cases: &[(&str, &str, i64, bool, &str)] = &[
        ("c", "d", 9, true, "1 commit(s) back"),
        ("b", "d", 9, true, "2 commit(s) back"),
        ("b", "d", 1, false, "2 commits behind"),
        ("a", "d", 9, false, "MODULE.bazel"),
        ("d", "c", 9, false, "not an ancestor"),
        ("zzz", "d", 9, false, "not an ancestor"),
    ];
    for (m, base, max, ok, why) in cases {
        let (got_ok, got_why, _) = earlier_map_base(&g, m, base, *max);
        assert!(
            got_ok == *ok && got_why.contains(why),
            "{m}..{base}: ({got_ok}, {got_why})"
        );
    }
    assert_eq!(
        earlier_map_base(&g, "c", "d", 9).1,
        "note: dependency map is from 1 commit(s) back (c)"
    );
    assert_eq!(earlier_map_base(&g, "c", "d", 9).2, v(&["apps/y/main.go"]));
}

fn tree(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

#[test]
fn a_changed_macro_a_root_config_file_loads_keeps_the_older_map_out() {
    // QA on the #5743 fix: lockfile users that did not change skip the
    // global gate, but a root BUILD (or non-inert tools/ package) that loads
    // a changed macro had its rules rewritten. That is a root config change.
    let t = tree(&[
        (
            "MODULE.bazel",
            "module(name = \"vitruvian_core\")\next = use_extension(\"//apps/ext:ext.bzl\", \"ext\")\n",
        ),
        ("apps/ext/ext.bzl", ""),
        ("BUILD", "load(\"//apps/m:defs.bzl\", \"m\")\n"),
        ("apps/m/defs.bzl", ""),
        ("tools/gen/BUILD", "load(\"//apps/g:gen.bzl\", \"g\")\n"),
        ("apps/g/gen.bzl", ""),
        ("tools/doctor/BUILD", "load(\"//apps/d:d.bzl\", \"d\")\n"),
        ("apps/d/d.bzl", ""),
        (
            "tools/toolchains/kotlin/BUILD",
            "load(\"//apps/k:k.bzl\", \"k\")\n",
        ),
        ("apps/k/k.bzl", ""),
    ]);
    let trees = vec![t];
    assert_eq!(
        widening_for(&v(&["apps/m/defs.bzl"]), &trees),
        Widening::RootRewritten("BUILD loads apps/m/defs.bzl, which changed since then".into())
    );
    assert_eq!(
        widening_for(&v(&["apps/g/gen.bzl"]), &trees),
        Widening::RootRewritten(
            "tools/gen/BUILD loads apps/g/gen.bzl, which changed since then".into()
        )
    );
    // It wins over a Full widening, which plans only the files that changed
    // and so would never plan the rewritten root BUILD: a .bzl MODULE.bazel
    // reads, or a graph-wide file, changed alongside.
    for other in ["apps/ext/ext.bzl", "WORKSPACE", "apps/a/REPO.bazel"] {
        assert_eq!(
            widening_for(&v(&[other, "apps/m/defs.bzl"]), &trees),
            Widening::RootRewritten("BUILD loads apps/m/defs.bzl, which changed since then".into()),
            "{other}"
        );
        assert!(
            matches!(widening_for(&v(&[other]), &trees), Widening::Full(_)),
            "{other} alone still widens to everything since the map"
        );
    }
    // A .bzl MODULE.bazel reads that the root BUILD also loads.
    let mut t2 = tree(&[
        (
            "MODULE.bazel",
            "module(name = \"vitruvian_core\")\next = use_extension(\"//apps/ext:ext.bzl\", \"ext\")\n",
        ),
        ("apps/ext/ext.bzl", ""),
        ("BUILD", "load(\"//apps/ext:ext.bzl\", \"m\")\n"),
    ]);
    t2.sort();
    assert_eq!(
        widening_for(&v(&["apps/ext/ext.bzl"]), &[t2]),
        Widening::RootRewritten("BUILD loads apps/ext/ext.bzl, which changed since then".into())
    );
    // An inert tools/ package, or a scoped toolchain (whose users step 3b
    // finds), is planned like any other loader.
    assert_eq!(
        widening_for(&v(&["apps/d/d.bzl"]), &trees),
        Widening::BuildFiles(v(&["apps/d/d.bzl", "tools/doctor/BUILD"]))
    );
    assert_eq!(
        widening_for(&v(&["apps/k/k.bzl"]), &trees),
        Widening::BuildFiles(v(&["apps/k/k.bzl", "tools/toolchains/kotlin/BUILD"]))
    );
    assert!(
        widening_note(&Widening::RootRewritten("BUILD loads x.bzl".into()))
            .contains("a root config change, so the map is not used")
    );
}

#[test]
fn a_root_config_toolchain_that_uses_a_changed_lockfile_keeps_the_older_map_out() {
    // QA on the #5743 fix: an unchanged lockfile user skips the global gate,
    // but a toolchain is reached by toolchain resolution, which the map does
    // not record. A non-inert tools/ package that declares one is refused.
    let module = "module(name = \"vitruvian_core\")\n\
        go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n\
        go_deps.from_file(go_mod = \"//:go.mod\")\n\
        use_repo(go_deps, \"in_gopkg_yaml_v3\")\n";
    let tc = tree(&[
        ("MODULE.bazel", module),
        (
            "tools/gotc/BUILD",
            "go_toolchain(deps = [\"@in_gopkg_yaml_v3//:yaml_v3\"])\n",
        ),
    ]);
    assert_eq!(
        widening_for(&v(&["go.mod"]), &[tc]),
        Widening::RootRewritten(
            "tools/gotc/BUILD declares a toolchain and uses go.mod, which changed since then"
                .into()
        )
    );
    // A toolchain a main-repository macro declares, loaded through another
    // .bzl, counts too.
    let via_macro = tree(&[
        ("MODULE.bazel", module),
        (
            "tools/gotc/BUILD",
            "load(\"//tools/gotc:defs.bzl\", \"my_tc\")\nmy_tc(deps = [\"@in_gopkg_yaml_v3//:yaml_v3\"])\n",
        ),
        ("tools/gotc/defs.bzl", "load(\":impl.bzl\", \"impl\")\nmy_tc = impl\n"),
        ("tools/gotc/impl.bzl", "def impl(**kw):\n    native.toolchain(**kw)\n"),
    ]);
    assert_eq!(
        widening_for(&v(&["go.mod"]), &[via_macro]),
        Widening::RootRewritten(
            "tools/gotc/BUILD declares a toolchain and uses go.mod, which changed since then"
                .into()
        )
    );
    // A plain tools/ user is planned. So is a toolchain outside root config:
    // no plan covers toolchain resolution there, a fresh map's included, and
    // before #5743 nothing swept for it either.
    let plain = tree(&[
        ("MODULE.bazel", module),
        (
            "tools/gotool/BUILD",
            "go_library(deps = [\"@in_gopkg_yaml_v3//:yaml_v3\"])\n",
        ),
        (
            "apps/tc/BUILD",
            "go_toolchain(deps = [\"@in_gopkg_yaml_v3//:yaml_v3\"])\n",
        ),
    ]);
    assert_eq!(
        widening_for(&v(&["go.mod"]), &[plain]),
        Widening::BuildFiles(v(&["apps/tc/BUILD", "go.mod", "tools/gotool/BUILD"]))
    );
}

#[test]
fn the_map_records_what_go_dependencies_reach_in_this_repository() {
    let module = "module(name = \"vitruvian_core\")\n\
        go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n\
        go_deps.from_file(go_work = \"//:go.work\")\n\
        use_repo(go_deps, \"fi_x\", sig = \"fi_signal\")\n\
        npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n\
        use_repo(npm, \"npm\")\n";
    let names = go_deps_repo_names(module).unwrap();
    assert_eq!(
        names,
        ["fi_x", "sig"].iter().map(|s| s.to_string()).collect()
    );
    let edges = parse_graph_edges(
        r#"digraph mygraph {
  "@fi_x//p:lib" -> "@@gazelle++go_deps+fi_y//q:q"
  "@@gazelle++go_deps+fi_y//q:q"
  "@sig//pkg/libsignalgo:libsignalgo" -> "//apps/ffi:ffi"
  "//apps/ffi:ffi" -> "//apps/ffi:util"
  "//apps/ffi:ffi" -> "@@rules_rs++crate+crates//:ring"
  "@@rules_rs++crate+crates//:ring" -> "@@//packages/ring:ring"
  "@@gazelle++go_deps+other//x:x" -> "//tools/lint:nogo"
  "@npm//:react" -> "//apps/web:web"
  "//apps/a:a_test" -> "//apps/a:a"
  "//apps/ffi:util"
  "@@//packages/ring:ring"
  "//tools/lint:nogo"
  "//apps/web:web"
  "//apps/a:a"
}"#,
    )
    .unwrap();
    // Through a patch's back edge, another hub and rules_go's nogo; not
    // what only npm or the main repository reaches.
    assert_eq!(
        go_deps_reach(&edges, &names),
        v(&[
            "//apps/ffi:ffi",
            "//apps/ffi:util",
            "//packages/ring:ring",
            "//tools/lint:nogo"
        ])
    );
    // A go_deps repository MODULE.bazel names is printed by that name, so
    // without the names it would be missed: never guess them.
    assert_eq!(
        go_deps_repo_names("go_deps = use_extension(\"@gazelle//:extensions.bzl\", GO)\n"),
        None
    );
    assert_eq!(
        go_deps_repo_names("use_repo(go_deps, NAMES)\nuse_repo()\n"),
        None
    );
    // The field survives a write and a read; an older map has none.
    let mut m = compute_rdeps_map("c", &[], &edges, &v(&["apps/a"]));
    m.go_deps_reach = Some(v(&["//apps/ffi:ffi"]));
    let d = tmp("go-reach-map");
    let p = d.join("m.json");
    fs::write(&p, unitfile::gocompat::json::marshal(&m)).unwrap();
    let got = load_rdeps_map(p.to_str().unwrap(), "c").unwrap().unwrap();
    assert_eq!(got.go_deps_reach, Some(v(&["//apps/ffi:ffi"])));
    fs::write(&p, r#"{"schema":1,"commit":"c","packages":["apps/a"]}"#).unwrap();
    let got = load_rdeps_map(p.to_str().unwrap(), "c").unwrap().unwrap();
    assert_eq!(got.go_deps_reach, None);
}

const GO_NARROW_MODULE: &str = "module(name = \"vitruvian_core\")\n\
    go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n\
    go_deps.from_file(go_mod = \"//:go.mod\")\n\
    go_deps.module_override(path = \"m\", patches = [\"//tools/go_deps:m.patch\"])\n\
    use_repo(go_deps, \"in_gopkg_yaml_v3\")\n\
    npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n\
    npm.npm_translate_lock(name = \"npm\", pnpm_lock = \"//:pnpm-lock.yaml\")\n\
    use_repo(npm, \"npm\")\n";

fn go_narrow_tree() -> Vec<(String, String)> {
    tree(&[
        ("MODULE.bazel", GO_NARROW_MODULE),
        (
            "BUILD",
            "load(\"@npm//:defs.bzl\", \"npm_link_all_packages\")\n",
        ),
        (
            "tools/go_deps/m.patch",
            "+go_library(\n+    cdeps = [\"@@//apps/ffi:ffi\"],\n+)\n",
        ),
        ("tools/go_deps/BUILD", ""),
        (
            "tools/gotool/BUILD",
            "go_library(deps = [\"@in_gopkg_yaml_v3//:yaml_v3\"])\n",
        ),
        (
            "apps/cli/BUILD",
            "go_library(deps = [\"@in_gopkg_yaml_v3//:yaml_v3\"])\n",
        ),
        ("apps/ffi/BUILD", "cc_library(name = \"ffi\")\n"),
        ("apps/courier/BUILD", ""),
    ])
}

#[test]
fn go_lockfile_users_are_left_out_when_no_go_dependency_reaches_the_plan() {
    let trees = vec![go_narrow_tree()];
    let own = v(&["apps/courier/Inbox.swift"]);
    let reach = v(&["//apps/ffi:ffi", "//apps/ffi:util"]);
    let go = |reach: &[String], own: &[String]| {
        widening_for_go(&v(&["go.mod"]), &trees, Some(GoReach { reach, own }))
    };
    let users = Widening::BuildFiles(v(&["apps/cli/BUILD", "go.mod", "tools/gotool/BUILD"]));
    // Nothing planned is in what Go dependencies reach: only go.mod.
    assert_eq!(
        go(&reach, &own),
        (Widening::BuildFiles(v(&["go.mod"])), true)
    );
    // The change itself is: a test may newly reach it through Go.
    assert_eq!(go(&reach, &v(&["apps/ffi/ffi.c"])), (users.clone(), false));
    // A patch's back edge the map never saw (the patched module was in no
    // test's graph): unknown reach, so the broad way.
    assert_eq!(go(&v(&["//apps/ffi:util"]), &own), (users.clone(), false));
    // An older map says nothing.
    assert_eq!(
        widening_for_go(&v(&["go.mod"]), &trees, None),
        (users.clone(), false)
    );
    // A BUILD file changed in between that Go dependencies reach: the broad
    // way. One they do not reach is planned, and the users left out.
    assert_eq!(
        widening_for_go(
            &v(&["go.mod", "apps/ffi/BUILD"]),
            &trees,
            Some(GoReach {
                reach: &reach,
                own: &own
            })
        ),
        (
            Widening::BuildFiles(v(&[
                "apps/cli/BUILD",
                "apps/ffi/BUILD",
                "go.mod",
                "tools/gotool/BUILD"
            ])),
            false
        )
    );
    assert_eq!(
        widening_for_go(
            &v(&["go.mod", "apps/courier/BUILD"]),
            &trees,
            Some(GoReach {
                reach: &reach,
                own: &own
            })
        ),
        (
            Widening::BuildFiles(v(&["apps/courier/BUILD", "go.mod"])),
            true
        )
    );
    // Another lockfile changed too: the broad way.
    assert_eq!(
        widening_for_go(
            &v(&["go.mod", "pnpm-lock.yaml"]),
            &trees,
            Some(GoReach {
                reach: &reach,
                own: &own
            })
        ),
        (
            Widening::BuildFiles(v(&[
                "BUILD",
                "apps/cli/BUILD",
                "go.mod",
                "pnpm-lock.yaml",
                "tools/gotool/BUILD"
            ])),
            false
        )
    );
    // A patch that cannot be read: the broad way.
    let mut no_patch = go_narrow_tree();
    no_patch.retain(|(p, _)| p != "tools/go_deps/m.patch");
    assert_eq!(
        widening_for_go(
            &v(&["go.mod"]),
            &[no_patch],
            Some(GoReach {
                reach: &reach,
                own: &own
            })
        ),
        (users.clone(), false)
    );
    // A root config toolchain that uses Go is still refused.
    let mut tc = go_narrow_tree();
    tc.push((
        "tools/gotc/BUILD".into(),
        "go_toolchain(deps = [\"@in_gopkg_yaml_v3//:yaml_v3\"])\n".into(),
    ));
    tc.sort();
    assert!(matches!(
        widening_for_go(
            &v(&["go.mod"]),
            &[tc],
            Some(GoReach {
                reach: &reach,
                own: &own
            })
        )
        .0,
        Widening::RootRewritten(_)
    ));
}

#[test]
fn a_local_replace_is_spotted_in_every_form() {
    for f in [
        "replace x => ../apps/y\n",
        "replace x v1.0.0 => ./y\n",
        "replace (\n\tx => /abs/y\n)\n",
        "replace x => .\n",
        "replace x => \"../apps/y\"\n",
        "replace x => `./y`\n",
    ] {
        assert!(has_local_replace(f), "{f}");
    }
    for f in [
        "module t\n\nrequire x v1.0.0\n",
        "replace x => y.example.com/x v1.2.0\n",
        "// replace x => ../y\n",
    ] {
        assert!(!has_local_replace(f), "{f}");
    }
}

#[test]
fn a_changed_macro_a_go_user_loads_is_planned_with_go_users_left_out() {
    // Mixed: a Go lockfile and a macro a Go user loads changed in between.
    // The loader is planned (its rules were rewritten); the other Go users
    // are left out when Go dependencies reach neither it nor the change.
    let mut t = go_narrow_tree();
    t.retain(|(p, _)| p != "apps/cli/BUILD");
    t.push((
        "apps/cli/BUILD".into(),
        "load(\":defs.bzl\", \"m\")\ngo_library(deps = [\"@in_gopkg_yaml_v3//:yaml_v3\"])\n".into(),
    ));
    t.push(("apps/cli/defs.bzl".into(), "M = 1\n".into()));
    t.sort();
    let trees = vec![t];
    let own = v(&["apps/courier/Inbox.swift"]);
    let between = v(&["go.mod", "apps/cli/defs.bzl"]);
    let reach = v(&["//apps/ffi:ffi"]);
    assert_eq!(
        widening_for_go(
            &between,
            &trees,
            Some(GoReach {
                reach: &reach,
                own: &own
            })
        ),
        (
            Widening::BuildFiles(v(&["apps/cli/BUILD", "apps/cli/defs.bzl", "go.mod"])),
            true
        )
    );
    // Go dependencies reach the rewritten package: the broad way.
    let reach = v(&["//apps/ffi:ffi", "//apps/cli:lib"]);
    assert_eq!(
        widening_for_go(
            &between,
            &trees,
            Some(GoReach {
                reach: &reach,
                own: &own
            })
        ),
        (
            Widening::BuildFiles(v(&[
                "apps/cli/BUILD",
                "apps/cli/defs.bzl",
                "go.mod",
                "tools/gotool/BUILD"
            ])),
            false
        )
    );
}

#[test]
fn main_repo_labels_are_read_in_every_spelling() {
    let text = "cdeps = [\"@@//apps/a:x\", \"@//apps/b\"]\n\
        env = {\"CC\": \"$(execpath @@//apps/c:cc)\"}\n\
        d = \"@vitruvian_core//apps/d:d\", e = \"@other//apps/e:e\", f = \"//apps/f:f\"\n";
    let mut got = main_repo_refs(text, "vitruvian_core");
    got.sort();
    assert_eq!(
        got,
        v(&["//apps/a:x", "//apps/b:b", "//apps/c:cc", "//apps/d:d"])
    );
}

#[test]
fn widening_for_files_that_shape_the_build_graph() {
    let t = tree(&[
        ("MODULE.bazel", "module(name = \"vitruvian_core\")\n"),
        ("apps/a/BUILD", "load(\":defs.bzl\", \"m\")\n"),
        ("apps/a/defs.bzl", ""),
        ("apps/b/BUILD", ""),
        ("apps/b/unused.bzl", ""),
    ]);
    let trees = vec![t];
    let cases: &[(&[&str], Widening)] = &[
        (&[], Widening::None),
        (
            &["apps/a/x.swift", "apps/a/README.md", "apps/a/BUILD.txt"],
            Widening::None,
        ),
        (
            &["apps/a/BUILD", "apps/a/x.swift", "apps/b/BUILD.bazel"],
            Widening::BuildFiles(v(&["apps/a/BUILD", "apps/b/BUILD.bazel"])),
        ),
        // A macro: the packages that load it, not everything since the map.
        (
            &["apps/a/defs.bzl", "apps/b/x.go"],
            Widening::BuildFiles(v(&["apps/a/BUILD", "apps/a/defs.bzl"])),
        ),
        // Loaded by nothing, but a target may still use it as a file.
        (
            &["apps/b/unused.bzl"],
            Widening::BuildFiles(v(&["apps/b/unused.bzl"])),
        ),
        // A lockfile no extension here reads: who uses it is unknown.
        (
            &["apps/web/pnpm-lock.yaml"],
            Widening::Full(format!("apps/web/pnpm-lock.yaml changed since then and no module extension MODULE.bazel names is known to read it")),
        ),
        (
            &["apps/cli/go.mod"],
            Widening::Full(format!("apps/cli/go.mod changed since then and no module extension MODULE.bazel names is known to read it")),
        ),
        (
            &["apps/r/Cargo.lock"],
            Widening::Full(format!("apps/r/Cargo.lock changed since then and no module extension MODULE.bazel names is known to read it")),
        ),
        (
            &["apps/a/REPO.bazel"],
            Widening::Full("apps/a/REPO.bazel changed since then".into()),
        ),
        (
            &[".bazelignore"],
            Widening::Full(".bazelignore changed since then".into()),
        ),
    ];
    for (files, want) in cases {
        assert_eq!(&widening_for(&v(files), &trees), want, "{files:?}");
    }
    // Who loads a macro, or uses a lockfile, cannot be told without the
    // trees.
    assert_eq!(
        widening_for(&v(&["apps/a/defs.bzl"]), &[]),
        Widening::Full("apps/a/defs.bzl changed since then and who loads it was not read".into())
    );
    assert_eq!(
        widening_for(&v(&["apps/r/Cargo.lock"]), &[]),
        Widening::Full("apps/r/Cargo.lock changed since then and who uses it was not read".into())
    );
}

/// A MODULE.bazel with a hub of each kind: two crate hubs (one at the root,
/// one renamed by use_repo), go_deps, and two pnpm locks.
const HUBS_MODULE: &str = r#"module(name = "vitruvian_core")

crate = use_extension("@rules_rs//rs:extensions.bzl", "crate")
crate.from_cargo(
    # Wand's own workspace.
    name = "wand_crates",
    cargo_lock = "//apps/wand:Cargo.lock",
    cargo_toml = "//apps/wand:Cargo.toml",
)
crate.from_cargo(name = "crates", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
use_repo(crate, "crates", wc = "wand_crates")

go_deps = use_extension("@gazelle//:extensions.bzl", "go_deps")
go_deps.from_file(go_work = "//:go.work")
use_repo(
    go_deps,
    "org_golang_x_net",
    "com_github_spf13_cobra",
)

npm = use_extension("@aspect_rules_js//npm:extensions.bzl", "npm")
npm.npm_translate_lock(name = "npm", pnpm_lock = "//:pnpm-lock.yaml")
use_repo(npm, "npm")
npm.npm_translate_lock(
    name = "web_npm",
    pnpm_lock = "//apps/web:pnpm-lock.yaml",
)
use_repo(npm, "web_npm")

maven = use_extension("@rules_jvm_external//:extensions.bzl", "maven")
maven.install(
    artifacts = ["androidx.core:core:1.0"],
    lock_file = "//:maven_install.json",
)
maven.install(name = "tools_maven", lock_file = "//tools:tools_maven_install.json")
use_repo(maven, "maven", "unpinned_maven", "tools_maven")
"#;

fn hubs_tree(extra: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut t = tree(&[
        ("MODULE.bazel", HUBS_MODULE),
        (
            "BUILD",
            "load(\"@npm//:defs.bzl\", \"npm_link_all_packages\")\n",
        ),
        // Wand's crates, each way a file can name them: a macro from the
        // hub, a label by the name use_repo gives it, a canonical label in a
        // .bzl a package loads.
        (
            "apps/wand/BUILD",
            "load(\"@wc//:defs.bzl\", \"all_crate_deps\")\n",
        ),
        (
            "apps/wand/core/BUILD",
            "rust_library(deps = [\"@wc//:serde\"])\n",
        ),
        (
            "apps/wand/rules.bzl",
            "DEPS = [\"@@rules_rs++crate+wand_crates//:tokio\"]\n",
        ),
        (
            "apps/wand/ui/BUILD",
            "load(\"//apps/wand:rules.bzl\", \"DEPS\")\n",
        ),
        // The root crates, and names that only start like Wand's.
        (
            "apps/other/BUILD",
            "deps = [\"@crates//:serde\", \"@wcx//:y\", \"@wand_crates_extra//:z\"]\n",
        ),
        (
            "apps/cli/BUILD",
            "go_library(deps = [\"@org_golang_x_net//html\"])\n",
        ),
        (
            "apps/web/BUILD",
            "load(\"@web_npm//:defs.bzl\", \"npm_link_all_packages\")\n",
        ),
        ("apps/quiet/BUILD", "# uses nothing\n"),
        // Maven: the default hub, and the unpinned one, which no lock feeds.
        (
            "apps/droid/BUILD",
            "deps = [\"@maven//:androidx_core_core\"]\n",
        ),
        (
            "apps/pin/BUILD",
            "alias(actual = \"@unpinned_maven//:pin\")\n",
        ),
        ("tools/BUILD", "deps = [\"@tools_maven//:x\"]\n"),
    ]);
    t.extend(tree(extra));
    t
}

#[test]
fn a_changed_lockfile_reaches_the_packages_that_use_its_hub() {
    let trees = vec![hubs_tree(&[])];
    let wand_users = [
        "apps/wand/BUILD",
        "apps/wand/core/BUILD",
        "apps/wand/ui/BUILD",
    ];
    let with = |users: &[&str], f: &str| {
        let mut b: Vec<&str> = users.to_vec();
        b.push(f);
        b.sort();
        Widening::BuildFiles(v(&b))
    };
    let cases: Vec<(&str, Widening)> = vec![
        ("apps/wand/Cargo.lock", with(&wand_users, "apps/wand/Cargo.lock")),
        // A manifest belongs to the nearest workspace above it, as Cargo
        // finds it: Wand's, not the root's.
        (
            "apps/wand/sub/Cargo.toml",
            with(&wand_users, "apps/wand/sub/Cargo.toml"),
        ),
        ("apps/wand/Cargo.toml", with(&wand_users, "apps/wand/Cargo.toml")),
        ("apps/cli/Cargo.toml", with(&["apps/other/BUILD"], "apps/cli/Cargo.toml")),
        ("Cargo.lock", with(&["apps/other/BUILD"], "Cargo.lock")),
        // go_deps reads every module go.work lists.
        ("apps/cli/go.mod", with(&["apps/cli/BUILD"], "apps/cli/go.mod")),
        ("go.work.sum", with(&["apps/cli/BUILD"], "go.work.sum")),
        ("pnpm-lock.yaml", with(&["BUILD"], "pnpm-lock.yaml")),
        ("apps/web/pnpm-lock.yaml", with(&["apps/web/BUILD"], "apps/web/pnpm-lock.yaml")),
        (
            "apps/web/pnpm-workspace.yaml",
            with(&["apps/web/BUILD"], "apps/web/pnpm-workspace.yaml"),
        ),
        // An install with no name makes the hub "maven".
        ("maven_install.json", with(&["apps/droid/BUILD"], "maven_install.json")),
        (
            "tools/tools_maven_install.json",
            with(&["tools/BUILD"], "tools/tools_maven_install.json"),
        ),
        // A Maven lock no install names.
        (
            "apps/x/other_install.json",
            Widening::Full(
                "apps/x/other_install.json changed since then and no module extension MODULE.bazel names is known to read it".into(),
            ),
        ),
        // A lock no crate hub names, not even the root one.
        (
            "apps/zzz/Cargo.lock",
            Widening::Full(
                "apps/zzz/Cargo.lock changed since then and no module extension MODULE.bazel names is known to read it".into(),
            ),
        ),
    ];
    for (f, want) in cases {
        assert_eq!(widening_for(&v(&[f]), &trees), want, "{f}");
    }
    // With a BUILD change and a macro change at once.
    assert_eq!(
        widening_for(&v(&["apps/cli/go.sum", "apps/quiet/BUILD"]), &trees),
        Widening::BuildFiles(v(&[
            "apps/cli/BUILD",
            "apps/cli/go.sum",
            "apps/quiet/BUILD"
        ]))
    );
}

#[test]
fn a_package_that_uses_the_hub_at_either_end_counts() {
    let base = hubs_tree(&[("apps/new/BUILD", "")]);
    let head = hubs_tree(&[(
        "apps/new/BUILD",
        "deps = [\"@com_github_spf13_cobra//:cobra\"]\n",
    )]);
    assert_eq!(
        widening_for(&v(&["go.mod"]), &[base, head]),
        Widening::BuildFiles(v(&["apps/cli/BUILD", "apps/new/BUILD", "go.mod"]))
    );
}

#[test]
fn a_manifest_feeds_every_hub_whose_workspace_reaches_it_by_path() {
    // packages/mcp-auth's case: one hub's crates depend on a crate that
    // sits in another hub's workspace, by path, and on through it.
    let trees = vec![hubs_tree(&[
        (
            "apps/wand/Cargo.toml",
            // A manifest MODULE.bazel reads that mentions the hub is not
            // a file through which another repository depends on it.
            "[package]\ndescription = \"built as @wc//:wand\"\n[workspace]\nmembers = [\"core\", \"../../packages/ext\"]\n[dependencies]\nshared = { path = \"../../packages/shared\" }\nserde = \"1.0\"\n",
        ),
        ("apps/wand/core/Cargo.toml", "[package]\nname = \"core\"\n"),
        (
            "packages/shared/Cargo.toml",
            // A path that climbs above the repository leads nowhere: not
            // to packages/lone.
            "[dependencies]\nbase = { path = '../base' }  # on through it\nescape = { path = \"../../../packages/lone\" }\n",
        ),
        (
            "packages/base/Cargo.toml",
            "[package]\nname = \"base\"\n[dependencies]\nspaced = { path = \"../with space\" }\n",
        ),
        ("packages/with space/Cargo.toml", "[package]\nname = \"spaced\"\n"),
        // A workspace member outside the workspace's directory.
        ("packages/ext/Cargo.toml", "[package]\nname = \"ext\"\n"),
        ("packages/lone/Cargo.toml", "[package]\nname = \"lone\"\n"),
        // A sibling whose name only starts like Wand's workspace.
        ("apps/wand2/Cargo.toml", "[package]\nname = \"wand2\"\n"),
    ])];
    let wand_and_root = v(&[
        "apps/other/BUILD",
        "apps/wand/BUILD",
        "apps/wand/core/BUILD",
        "apps/wand/ui/BUILD",
    ]);
    for f in [
        "packages/shared/Cargo.toml",
        "packages/base/Cargo.toml",
        "packages/with space/Cargo.toml",
        "packages/ext/Cargo.toml",
    ] {
        let mut want = wand_and_root.clone();
        want.push(f.to_string());
        want.sort();
        assert_eq!(
            widening_for(&v(&[f]), &trees),
            Widening::BuildFiles(want),
            "{f}"
        );
    }
    // Reached by no other workspace: the root's alone.
    assert_eq!(
        widening_for(&v(&["packages/lone/Cargo.toml"]), &trees),
        Widening::BuildFiles(v(&["apps/other/BUILD", "packages/lone/Cargo.toml"]))
    );
    assert_eq!(
        widening_for(&v(&["apps/wand2/Cargo.toml"]), &trees),
        Widening::BuildFiles(v(&["apps/other/BUILD", "apps/wand2/Cargo.toml"]))
    );
}

#[test]
fn what_module_bazel_does_not_say_in_plain_strings_plans_everything() {
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "use_repo(\n    go_deps,\n    \"org_golang_x_net\",\n    \"com_github_spf13_cobra\",\n)",
            "use_repo(go_deps, *GO_REPOS)",
            "go.mod",
            "the use_repo of go_deps in MODULE.bazel is not one string",
        ),
        (
            "cargo_lock = \"//apps/wand:Cargo.lock\",",
            "cargo_lock = WAND_LOCK,",
            "apps/wand/Cargo.lock",
            "the cargo_lock of a crate.from_cargo in MODULE.bazel is not one string",
        ),
        (
            "pnpm_lock = \"//apps/web:pnpm-lock.yaml\",",
            "pnpm_lock = \"//apps/web:\" + \"pnpm-lock.yaml\",",
            "apps/web/pnpm-lock.yaml",
            "MODULE.bazel builds strings in a statement that spells out \"//apps/web:\"",
        ),
        (
            "maven.install(\n    artifacts",
            "maven.install(\n    name = MAVEN,\n    artifacts",
            "maven_install.json",
            "the name of a maven.install in MODULE.bazel is not one string",
        ),
        (
            "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")",
            "go_deps = use_extension(GAZELLE, \"go_deps\")",
            "go.sum",
            "the use_extension for go_deps in MODULE.bazel is not one string",
        ),
        (
            "module(name = \"vitruvian_core\")",
            "module(name = \"vitruvian_core\")\ninclude(\"//tools:deps.MODULE.bazel\")",
            "go.mod",
            "MODULE.bazel includes \"//tools:deps.MODULE.bazel\", whose extension tags are not read",
        ),
        // The manifest that places a hub's workspace, named by a variable.
        (
            "cargo_toml = \"//apps/wand:Cargo.toml\",",
            "cargo_toml = WAND_TOML,",
            "apps/wand/Cargo.lock",
            "the cargo_toml of a crate.from_cargo in MODULE.bazel is not one string",
        ),
        // Plain, but not one string.
        (
            "cargo_lock = \"//apps/wand:Cargo.lock\",",
            "cargo_lock = [\"//apps/wand:Cargo.lock\"],",
            "apps/wand/Cargo.lock",
            "the cargo_lock of a crate.from_cargo in MODULE.bazel is not one string",
        ),
        (
            "use_repo(npm, \"web_npm\")",
            "use_repo(npm, [\"web_npm\"])",
            "apps/web/pnpm-lock.yaml",
            "the use_repo of npm in MODULE.bazel is not one string",
        ),
        // Outside the tags that read a lockfile, and with no lockfile
        // changed: a label built from pieces could name any file.
        (
            "go_deps.from_file(go_work = \"//:go.work\")",
            "go_deps.from_file(go_work = \"//:go.work\")\nregister_toolchains(\"//tools:\" + TC)",
            "apps/quiet/main.go",
            "MODULE.bazel builds strings in a statement that spells out \"//tools:\"",
        ),
        (
            "go_deps.from_file(go_work = \"//:go.work\")",
            "go_deps.from_file(go_work = \"//:go.work\")\nsingle_version_override(\n    module_name = \"x\",\n    patches = [\"@@//patches:{}.patch\".format(V)],\n)",
            "apps/quiet/main.go",
            "spells out \"@@//patches:{}.patch\"",
        ),
        (
            "go_deps.from_file(go_work = \"//:go.work\")",
            "go_deps.from_file(go_work = \"//:go.work\")\n_P = \"@vitruvian_core//patches:\"\nsingle_version_override(module_name = \"x\", patches = [_P + \"x.patch\"])",
            "apps/quiet/main.go",
            "MODULE.bazel builds strings from _P, which spells out a label",
        ),
        // Through another name that holds it, before or after.
        (
            "go_deps.from_file(go_work = \"//:go.work\")",
            "go_deps.from_file(go_work = \"//:go.work\")\nsingle_version_override(module_name = \"x\", patches = [_R + \"x.patch\"])\n_R = _Q\n_Q = _P\n_P = \"//patches:\"",
            "apps/quiet/main.go",
            "MODULE.bazel builds strings from _R, which spells out a label",
        ),
        // A function builds out of sight of the label it is called with.
        (
            "go_deps.from_file(go_work = \"//:go.work\")",
            "go_deps.from_file(go_work = \"//:go.work\")\ndef p(n):\n    return n + \".patch\"\n\nsingle_version_override(module_name = \"x\", patches = [p(\"//patches:x\")])",
            "apps/quiet/main.go",
            "MODULE.bazel defines a function (def p(n):)",
        ),
        (
            "go_deps.from_file(go_work = \"//:go.work\")",
            "go_deps.from_file(go_work = \"//:go.work\")\np = lambda n: n + \".patch\"\nsingle_version_override(module_name = \"x\", patches = [p(\"//patches:x\")])",
            "apps/quiet/main.go",
            "MODULE.bazel defines a function (p = lambda n: n + \".patch\")",
        ),
        (
            "go_deps.from_file(go_work = \"//:go.work\")",
            "go_deps.from_file(go_work = \"//:go.work\")\nsingle_version_override(module_name = \"x\", patches = [\"//patches:%s.patch\" % V])",
            "apps/quiet/main.go",
            "spells out \"//patches:%s.patch\"",
        ),
        (
            "go_deps.from_file(go_work = \"//:go.work\")",
            "go_deps.from_file(go_work = \"//:go.work\")\nsingle_version_override(module_name = \"x\", patches = [\"\".join([\"//patches:\", V])])",
            "apps/quiet/main.go",
            "spells out \"//patches:\"",
        ),
    ];
    for (from, to, lock, why) in cases {
        assert_eq!(HUBS_MODULE.matches(from).count(), 1, "{from}");
        let module = HUBS_MODULE.replace(from, to);
        let mut t = hubs_tree(&[]);
        t.retain(|(p, _)| p != "MODULE.bazel");
        t.push(("MODULE.bazel".to_string(), module));
        match widening_for(&v(&[lock]), &[t]) {
            Widening::Full(got) => assert!(got.contains(why), "{lock}: {got}"),
            w => panic!("{lock}: {w:?}"),
        }
    }
}

#[test]
fn what_module_bazel_spells_out_is_read_wherever_it_sits() {
    // A label in a constant a tag uses is read like one in the tag, and
    // strings built with no label in sight (a URL from a version) are fine.
    let module = HUBS_MODULE.to_string()
        + "_V = \"1.2\"\n_PATCH = \"//patches:x.patch\"\n_SDK = {\"darwin\": (\"@//tools:sdk\", 3)}\nsingle_version_override(\n    module_name = \"x\",\n    version = _V,\n    patches = [_PATCH],  # a comment\n)\nhttp_archive(\n    name = \"pg\",\n    strip_prefix = \"pg-\" + _V,\n    url = \"https://e.com/{v}/pg-{v}.tgz\".format(v = _V),\n)\nllvm.sysroot(path = _SDK)\n";
    let mut t = hubs_tree(&[("patches/BUILD", ""), ("tools/BUILD", "")]);
    t.retain(|(p, _)| p != "MODULE.bazel");
    t.push(("MODULE.bazel".to_string(), module));
    let trees = vec![t];
    assert_eq!(
        widening_for(&v(&["apps/quiet/main.go"]), &trees),
        Widening::None
    );
    for f in ["patches/x.patch", "tools/sdk"] {
        assert_eq!(
            widening_for(&v(&[f]), &trees),
            Widening::Full(format!("{f}, which MODULE.bazel reads, changed since then")),
        );
    }
}

#[test]
fn module_bazel_is_read_past_escapes_and_comments() {
    // An escaped quote in an earlier tag must not end its string early,
    // and a commented-out module() or one ending another name is not the
    // module's own.
    let module = HUBS_MODULE.replace(
        "module(name = \"vitruvian_core\")",
        "# module(name = \"old\")\nmy_module(name = \"z\")\nmodule(name = \"vitruvian_core\")\n\
             crate.annotation(crate = \"q\\\"uote\", repositories = [\"crates\"])",
    );
    let t = tree(&[
        ("MODULE.bazel", &module),
        ("apps/wand/BUILD", "load(\"@wc//:defs.bzl\", \"x\")\n"),
        ("apps/m/BUILD", ""),
        ("apps/m/defs.bzl", ""),
        (
            "apps/u/BUILD",
            "load(\"@vitruvian_core//apps/m:defs.bzl\", \"x\")\n",
        ),
    ]);
    let trees = vec![t];
    assert_eq!(
        widening_for(&v(&["apps/wand/Cargo.lock"]), &trees),
        Widening::BuildFiles(v(&["apps/wand/BUILD", "apps/wand/Cargo.lock"]))
    );
    assert_eq!(
        widening_for(&v(&["apps/m/defs.bzl"]), &trees),
        Widening::BuildFiles(v(&["apps/m/defs.bzl", "apps/u/BUILD"]))
    );
}

#[test]
fn a_hub_named_where_module_bazel_reads_plans_everything() {
    // Another repository may depend on the hub without any BUILD file
    // saying so: through MODULE.bazel itself, a patch it applies, or a .bzl
    // its extensions load.
    let named = HUBS_MODULE.to_string()
        + "crate.annotation(crate = \"x\", deps = [\"@wc//:serde\"], repositories = [\"crates\"])\n";
    let t = tree(&[("MODULE.bazel", &named), ("apps/wand/BUILD", "")]);
    assert_eq!(
        widening_for(&v(&["apps/wand/Cargo.lock"]), &[t]),
        Widening::Full(
            "apps/wand/Cargo.lock changed since then and MODULE.bazel names @wc, which it feeds, so another repository may depend on it".into()
        )
    );
    let patched = HUBS_MODULE.to_string()
        + "go_deps.module_override(path = \"x\", patches = [\"//tools/go_deps:fix.patch\"])\n";
    let t = tree(&[
        ("MODULE.bazel", &patched),
        ("tools/go_deps/BUILD", ""),
        (
            "tools/go_deps/fix.patch",
            "+    deps = [\"@web_npm//:x\"],\n",
        ),
        ("apps/web/BUILD", ""),
    ]);
    assert_eq!(
        widening_for(&v(&["apps/web/pnpm-lock.yaml"]), &[t]),
        Widening::Full(
            "apps/web/pnpm-lock.yaml changed since then and tools/go_deps/fix.patch, which MODULE.bazel reads, names @web_npm, which it feeds".into()
        )
    );
    let ext = HUBS_MODULE.to_string() + "e = use_extension(\"//tools/ext:ext.bzl\", \"e\")\n";
    let t = tree(&[
        ("MODULE.bazel", &ext),
        ("tools/ext/BUILD", ""),
        ("tools/ext/ext.bzl", "load(\":names.bzl\", \"N\")\n"),
        ("tools/ext/names.bzl", "N = \"@org_golang_x_net//:net\"\n"),
    ]);
    assert_eq!(
        widening_for(&v(&["go.mod"]), &[t]),
        Widening::Full(
            "go.mod changed since then and tools/ext/ext.bzl, which MODULE.bazel reads, loads a file that names a repository it feeds".into()
        )
    );
}

#[test]
fn a_changed_macro_reaches_every_package_that_loads_it() {
    let t = tree(&[
        (
            "MODULE.bazel",
            "module(\n    name = \"vitruvian_core\",\n    version = \"0\",\n)\n\
             ext = use_extension(\"//apps/ext:extension.bzl\", \"ext\")\n\
             npm.translate(requirements = \"//apps/py:requirements.txt\")\n",
        ),
        ("apps/lib/BUILD", ""),
        ("apps/lib/core.bzl", "def f(): pass\n"),
        // Through another .bzl, written each way a label can be.
        (
            "apps/lib/macros/wrap.bzl",
            "load(\"//apps/lib:core.bzl\", \"f\")\n",
        ),
        (
            "apps/one/BUILD",
            "load(\n    # the wrapper\n    \"//apps/lib:macros/wrap.bzl\",\n    \"g\",\n)\n",
        ),
        (
            "apps/two/BUILD.bazel",
            "load('@//apps/lib:core.bzl', 'f')\n",
        ),
        (
            "apps/three/BUILD",
            "load(\"@vitruvian_core//apps/lib:core.bzl\", \"f\")\n",
        ),
        (
            "apps/four/BUILD",
            "load(\"@@//apps/lib:core.bzl\", \"f\")\n",
        ),
        // A line continuation before the label.
        (
            "apps/seven/BUILD",
            "load( \\\n    \"//apps/lib:core.bzl\", \"f\")\n",
        ),
        // Not loaders: another repository's file of the same path, a
        // function whose name ends in "load", and a file nobody loads.
        (
            "apps/five/BUILD",
            "load(\"@other//apps/lib:core.bzl\", \"f\")\ndownload(\"//apps/lib:core.bzl\")\n",
        ),
        // A subdirectory with no BUILD file is in its parent's package.
        (
            "apps/six/BUILD",
            "load(\"//apps/six:sub/local.bzl\", \"h\")\n",
        ),
        ("apps/six/sub/local.bzl", "load(\":lib.bzl\", \"x\")\n"),
        ("apps/six/lib.bzl", ""),
        // The extension MODULE.bazel loads, and a helper it loads.
        ("apps/ext/BUILD", ""),
        ("apps/ext/extension.bzl", "load(\":helper.bzl\", \"h\")\n"),
        ("apps/ext/helper.bzl", ""),
    ]);
    let trees = vec![t];
    assert_eq!(
        widening_for(&v(&["apps/lib/core.bzl"]), &trees),
        Widening::BuildFiles(v(&[
            "apps/four/BUILD",
            "apps/lib/core.bzl",
            "apps/one/BUILD",
            "apps/seven/BUILD",
            "apps/three/BUILD",
            "apps/two/BUILD.bazel",
        ]))
    );
    assert_eq!(
        widening_for(&v(&["apps/six/lib.bzl"]), &trees),
        Widening::BuildFiles(v(&["apps/six/BUILD", "apps/six/lib.bzl"]))
    );
    // What MODULE.bazel reads, directly or through a .bzl, has no list of
    // users: everything since the map counts.
    assert_eq!(
        widening_for(&v(&["apps/py/requirements.txt"]), &trees),
        Widening::Full(
            "apps/py/requirements.txt, which MODULE.bazel reads, changed since then".into()
        )
    );
    assert_eq!(
        widening_for(&v(&["apps/ext/helper.bzl"]), &trees),
        Widening::Full(
            "apps/ext/helper.bzl changed since then and apps/ext/extension.bzl, which MODULE.bazel reads, loads it".into()
        )
    );
}

#[test]
fn the_module_name_is_name_not_repo_name() {
    let t = tree(&[
        (
            "MODULE.bazel",
            "module(\n    repo_name = \"vr\",\n    name = \"vitruvian_core\",\n)\n",
        ),
        ("apps/m/BUILD", ""),
        ("apps/m/defs.bzl", ""),
        (
            "apps/u/BUILD",
            "load(\"@vitruvian_core//apps/m:defs.bzl\", \"x\")\n",
        ),
    ]);
    assert_eq!(
        widening_for(&v(&["apps/m/defs.bzl"]), &[t]),
        Widening::BuildFiles(v(&["apps/m/defs.bzl", "apps/u/BUILD"]))
    );
}

#[test]
fn a_package_that_loads_the_macro_at_either_end_counts() {
    // At the base apps/old loads it; by the head it has stopped and
    // apps/new has started. Both packages' rules may differ from the map's.
    let base = tree(&[
        ("apps/m/BUILD", ""),
        ("apps/m/defs.bzl", ""),
        ("apps/old/BUILD", "load(\"//apps/m:defs.bzl\", \"x\")\n"),
        ("apps/new/BUILD", ""),
    ]);
    let head = tree(&[
        ("apps/m/BUILD", ""),
        ("apps/m/defs.bzl", ""),
        ("apps/old/BUILD", ""),
        ("apps/new/BUILD", "load(\"//apps/m:defs.bzl\", \"x\")\n"),
    ]);
    assert_eq!(
        widening_for(&v(&["apps/m/defs.bzl"]), &[base, head]),
        Widening::BuildFiles(v(&["apps/m/defs.bzl", "apps/new/BUILD", "apps/old/BUILD"]))
    );
}

#[test]
fn widening_notes_for_the_log() {
    assert!(widening_note(&Widening::None).contains("nothing since then changed the build graph"));
    let many: Vec<String> = (1..=7).map(|i| format!("apps/p{i}/BUILD")).collect();
    let note = widening_note(&Widening::BuildFiles(many));
    assert!(note.contains("apps/p5/BUILD and 2 more"), "{note}");
    assert!(!note.contains("apps/p6/BUILD"), "{note}");
    assert_eq!(
        widening_note(&Widening::Full("x changed since then".into())),
        "x changed since then, so everything changed since that commit counts as changed"
    );
}

#[test]
fn peek_rdeps_map_commit_reads_only_the_commit() {
    let d = tmp("peek");
    let good = d.join("good.json");
    fs::write(&good, r#"{"schema":1,"commit":"abc"}"#).unwrap();
    let bad = d.join("bad.json");
    fs::write(&bad, "not json").unwrap();
    let typed = d.join("typed.json");
    fs::write(&typed, r#"{"commit":5}"#).unwrap();
    assert_eq!(peek_rdeps_map_commit(good.to_str().unwrap()), "abc");
    for p in [bad, typed, d.join("missing.json")] {
        assert_eq!(peek_rdeps_map_commit(p.to_str().unwrap()), "");
    }
}

// ---- units_test.go ----------------------------------------------------------

fn must_read(build: &str, pkg: &str) -> Vec<UnitDef> {
    parse_pipeline_units_from_build(build, pkg).unwrap_or_else(|e| panic!("reading units: {e}"))
}

fn targets(u: &UnitDef) -> Vec<&str> {
    u.test_targets.iter().map(|s| s.as_str()).collect()
}

#[test]
fn unit_with_bracket_in_comment() {
    let u = must_read("\npipeline_unit(\n    name = \"u\",\n    # Built with strict checking (see REFACTOR.md 6zu), so the log is long.\n    runner = \"xcode-27\",\n    test_targets = [\n        \":a\",\n        \":b\",\n    ],\n    timeout_minutes = 60,\n)\n", "pkg");
    assert_eq!(u.len(), 1);
    assert_eq!(targets(&u[0]), ["//pkg:a", "//pkg:b"]);
    assert_eq!(
        (u[0].runner.as_str(), u[0].timeout_minutes),
        ("xcode-27", 60)
    );
}

#[test]
fn unit_with_bracket_in_string() {
    let u = must_read("\npipeline_unit(\n    name = \"u\",\n    build_flags = [\"--test_arg=f(1)]\"],\n    env = {\"NOTE\": 'say \"hi\") }'},\n    runner = \"xcode-27\",\n    test_targets = [\":a\"],\n)\n", "pkg");
    assert_eq!(targets(&u[0]), ["//pkg:a"]);
    assert_eq!(u[0].runner, "xcode-27");
}

#[test]
fn unit_with_triple_quoted_string() {
    let u = must_read("\npipeline_unit(\n    name = \"u\",\n    env = {\"NOTE\": \"\"\"two lines )\nand a \"quote\" ] and an escaped \\\"\"\" inside\"\"\"},\n    test_targets = [\":a\"],\n    tier = \"L2\",\n)\n", "pkg");
    assert_eq!(targets(&u[0]), ["//pkg:a"]);
    assert_eq!(u[0].tier, "L2");
}

#[test]
fn unit_with_nested_calls() {
    let u = must_read("\npipeline_unit(\n    name = \"u\",\n    tags = glob([\"*.tag\"]) + select({\n        \"//conditions:default\": [\"x\"],\n    }),\n    runner = \"xcode-27\",\n    test_targets = [\":a\", \"//other:b\"],\n    depends_on = [\"first\"],\n)\n", "pkg");
    assert_eq!(targets(&u[0]), ["//pkg:a", "//other:b"]);
    assert_eq!(u[0].runner, "xcode-27");
    assert_eq!(u[0].depends_on, v(&["first"]));
}

#[test]
fn target_list_with_bracket_in_comment() {
    let u = must_read("\npipeline_unit(\n    name = \"u\",\n    test_targets = [\n        \":a\",  # flaky on arm64 [#1234]\n        # the list below is sorted (mostly]\n        \":b\",\n    ],\n    runner = \"xcode-27\",\n)\n", "pkg");
    assert_eq!(targets(&u[0]), ["//pkg:a", "//pkg:b"]);
    assert_eq!(u[0].runner, "xcode-27");
}

#[test]
fn commented_out_target_is_not_a_target() {
    let u = must_read("\npipeline_unit(\n    name = \"u\",\n    test_targets = [\n        \":a\",  # replaces \":old\"\n        # \":disabled_test\",  # see [1] (flaky)\n        \":b\",\n    ],\n)\n", "pkg");
    assert_eq!(targets(&u[0]), ["//pkg:a", "//pkg:b"]);
}

#[test]
fn two_units_in_one_file() {
    let u = must_read("\nload(\"//tools/pipeline:defs.bzl\", \"pipeline_unit\")\n\npipeline_unit(\n    name = \"first\",\n    # one (bracketed) comment\n    test_targets = [\":a\"],\n)\n\nfilegroup(name = \"between\", srcs = glob([\"*.txt\"]))\n\npipeline_unit(\n    name = \"second\",\n    runner = \"xcode-27\",\n    test_targets = [\":b\", \":c\"],\n    depends_on = [\"first\"],\n)\n", "pkg");
    assert_eq!(u.len(), 2);
    assert_eq!(targets(&u[0]), ["//pkg:a"]);
    assert_eq!(targets(&u[1]), ["//pkg:b", "//pkg:c"]);
    assert_eq!(
        (u[0].name.as_str(), u[1].name.as_str()),
        ("first", "second")
    );
    assert_eq!(
        (u[0].runner.as_str(), u[1].runner.as_str()),
        ("ubuntu-26.04", "xcode-27")
    );
    assert_eq!(u[1].concurrency_group, "pipeline-second");
}

#[test]
fn unit_as_last_statement_without_newline() {
    let u = must_read(
        "pipeline_unit(name = \"u\", test_targets = [\":a\"],  # (last)\n)",
        "",
    );
    assert_eq!(targets(&u[0]), ["//:a"]);
}

#[test]
fn only_calls_are_units() {
    let u = must_read("\nload(\"//tools/pipeline:defs.bzl\", \"pipeline_unit\")\n\n# pipeline_unit(name = \"commented-out\", test_targets = [\":x\"])\ngenrule(name = \"g\", cmd = \"echo 'pipeline_unit(name = \\\"in-a-string\\\")'\")\n\ndef pipeline_unit(name, test_targets):\n    pass\n\npipeline_unit(name = \"real\", test_targets = [\":a\"])\n", "pkg");
    assert_eq!(u.len(), 1);
    assert_eq!(u[0].name, "real");
}

const DESKTOP_BUILD: &str = r#"load("//tools/delivery:defs.bzl", "delivery")
load("//tools/pipeline:defs.bzl", "pipeline_unit")

# gazelle:ignore

MACOS_ONLY = ["@platforms//os:macos"]

py_test(
    name = "upstream_test",
    size = "small",
    srcs = [
        "upstream/upstream.py",
        "upstream/upstream_test.py",
    ],
    data = ["upstream/ledger.tsv"],
    env = {"UPSTREAM_LEDGER": "$(rootpath upstream/ledger.tsv)"},
    main = "upstream/upstream_test.py",
)

# --- Pipeline -----------------------------------------------------------------

pipeline_unit(
    name = "vitruvian-desktop-macos",
    # Services builds with complete concurrency checking (REFACTOR.md 6zu),
    # and each of its compile actions writes more than Bazel's default 1 MB of
    # warnings, which Bazel then skips printing. Show all of it, so the log
    # lists what still stands between Services and Swift 6 mode.
    build_flags = ["--experimental_ui_max_stdouterr_bytes=-1"],
    persona = "frontend",
    runner = "xcode-27",
    test_targets = [
        ":Vitruvian",
        ":VitruvianLibWithSampleTool",
        ":app_holds_mermaid_test",
        ":fan_helper_selftest",
        ":selftest",
        ":source_lints_test",
        ":sources_in_sync_test",
        ":tool_protocol_pin_test",
        ":unit_tests",
        ":vitruvian_code_shared_pin_test",
    ],
    tier = "L1",
    timeout_minutes = 60,
)

# Build + package + upload. The generated delivery workflow runs the script
# directly (bash apps/desktop/vitruvian-atrium/publish.sh).
exports_files([
    "Tools/ci-setup-signing.sh",
    "publish.sh",
])
"#;

#[test]
fn desktop_unit_as_it_was_before_the_workaround() {
    let u = must_read(DESKTOP_BUILD, "apps/desktop/vitruvian-atrium");
    assert_eq!(u.len(), 1);
    let u = &u[0];
    assert_eq!(u.name, "vitruvian-desktop-macos");
    assert_eq!(u.test_targets.len(), 10);
    assert_eq!(
        (u.runner.as_str(), u.timeout_minutes, u.persona.as_str()),
        ("xcode-27", 60, "frontend")
    );
    assert!(u
        .test_targets
        .contains(&"//apps/desktop/vitruvian-atrium:tool_protocol_pin_test".to_string()));
}

#[test]
fn unreadable_unit_is_an_error() {
    let cases = [
        "\npipeline_unit(\n    name = \"broken\",\n    test_targets = [\":a\"],\n",
        "\npipeline_unit(\n    name = \"broken\",\n    test_targets = [\":a\"),\n)\n",
        "\npipeline_unit(\n    name = \"broken\",\n    runner = \"xcode-27,\n    test_targets = [\":a\"],\n)\n",
        "\npipeline_unit(\n    name = \"broken\",\n    test_targets = glob([\"*_test.go\"]),\n)\n",
        "\npipeline_unit(\n    name = \"broken\",\n    test_targets = [\":a\", SOME_CONSTANT],\n)\n",
        "\npipeline_unit(\n    name = \"broken\",\n    test_targets = [\n        # \":a\",\n    ],\n)\n",
        "\npipeline_unit(\n    name = \"broken\",\n    runner = \"xcode-27\",\n)\n",
        "\npipeline_unit(\n    name = \"broken\",\n    runner = MAC_RUNNER,\n    test_targets = [\":a\"],\n)\n",
    ];
    for build in cases {
        let err = parse_pipeline_units_from_build(build, "pkg")
            .err()
            .unwrap_or_else(|| panic!("no error: {build}"));
        assert!(err.contains("broken"), "{err}");
    }
    let err = parse_pipeline_units_from_build(
        "\npipeline_unit(\n    name = PREFIX + \"-unit\",\n    test_targets = [\":a\"],\n)\n",
        "pkg",
    )
    .unwrap_err();
    assert!(err.contains("line 2"), "{err}");
}

#[test]
fn compute_plan_fails_on_an_unreadable_unit() {
    let d = tmp("unreadable");
    write(&d, "apps/broken/BUILD", "\npipeline_unit(\n    name = \"broken-unit\",\n    test_targets = glob([\"*_test.go\"]),\n)\n");
    let runner = Mock::new(&[]);
    let err = Engine::new(d.to_str().unwrap(), &runner)
        .compute_plan(v(&["apps/broken/main.go"]), "main", "HEAD")
        .unwrap_err();
    assert!(err.starts_with("discover pipeline units: cannot read every pipeline unit:\napps/broken/BUILD: line 2: pipeline_unit(name = \"broken-unit\")"), "{err}");
}

#[test]
fn unit_is_selected_through_a_dependency() {
    let d = tmp("throughdep");
    write(&d, "apps/desktop/vitruvian-atrium/BUILD", DESKTOP_BUILD);
    write(&d, "packages/tool-protocol/BUILD", "# a package\n");
    let runner = Mock::new(&[(
        "//packages/tool-protocol:all",
        &["//apps/desktop/vitruvian-atrium:tool_protocol_pin_test"],
    )]);
    let p = Engine::new(d.to_str().unwrap(), &runner)
        .compute_plan(
            v(&["packages/tool-protocol/Sources/Protocol.swift"]),
            "main",
            "HEAD",
        )
        .unwrap();
    assert_eq!(p.matrix.len(), 1);
    assert_eq!(p.matrix[0].name, "vitruvian-desktop-macos");
    assert_eq!(
        (p.matrix[0].runner.as_str(), p.matrix[0].target_count),
        ("xcode-27", 10)
    );
}

#[test]
fn plan_json_matches_go_shape() {
    let d = tmp("json");
    write(
        &d,
        "apps/suites/vitruvian-tabs/web/BUILD",
        VITRUVIAN_TABS_BUILD,
    );
    let runner = Mock::new(&[]);
    let mut p = Engine::new(d.to_str().unwrap(), &runner)
        .compute_plan(v(&["apps/suites/vitruvian-tabs/web/x.ts"]), "base<&>", "")
        .unwrap();
    p.duration_ms = 0;
    let got = unitfile::gocompat::json::marshal(&p);
    assert_eq!(
        got,
        r#"{"schema_version":1,"base_rev":"base\u003c\u0026\u003e","head_rev":"","duration_ms":0,"changed_files":["apps/suites/vitruvian-tabs/web/x.ts"],"affected_packages":["//apps/suites/vitruvian-tabs/web:all"],"persona":"frontend-dev","operation":"ui-feature","is_docs_only":false,"is_global_impact":false,"is_degraded":false,"plan_source":"live-query","targets":null,"target_count":0,"matrix":[{"name":"vitruvian-tabs-web","package":"apps/suites/vitruvian-tabs/web","runner":"ubuntu-26.04","tier":"L1","persona":"frontend","targets":["//apps/suites/vitruvian-tabs/web:unit_tests"],"test_targets":"//apps/suites/vitruvian-tabs/web:unit_tests","target_count":1,"timeout_minutes":20,"concurrency_group":"pipeline-vitruvian-tabs-web","is_required":true}]}"#
    );
}

fn edges(pairs: &[(&str, &[&str])]) -> HashMap<String, Vec<String>> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect()))
        .collect()
}

#[test]
fn compute_unit_packages_walks_each_units_own_targets() {
    let e = edges(&[
        (
            "//suite/desktop:app",
            &["//suite/core:core", "@crates//:objc2"],
        ),
        ("@crates//:objc2", &["//third_party/shim:shim"]),
        ("//suite/core:core", &[]),
        ("//third_party/shim:shim", &[]),
        ("//suite/android:apk", &["//suite/core:core"]),
    ]);
    let mut roots = BTreeMap::new();
    roots.insert("suite-macos".to_string(), v(&["//suite/desktop:app"]));
    // A root the graph does not know: leave the unit out, never under-report.
    roots.insert(
        "ghost-macos".to_string(),
        v(&["//suite/desktop:app", "//gone:x"]),
    );
    roots.insert("empty-macos".to_string(), vec![]);
    let up = compute_unit_packages(&roots, &e);
    assert_eq!(
        up.get("suite-macos"),
        Some(&v(&["suite/core", "suite/desktop", "third_party/shim"]))
    );
    assert!(!up.contains_key("ghost-macos"));
    assert!(!up.contains_key("empty-macos"));
}

const SUITE_BUILD: &str = r#"
pipeline_unit(
    name = "suite-macos",
    runner = "xcode-27",
    test_targets = ["//suite/desktop:desktop_test"],
)

pipeline_unit(
    name = "suite-android",
    test_targets = ["//suite/android:android_test"],
)
"#;

fn suite_map(with_unit_packages: bool) -> RdepsMap {
    let mut tests = BTreeMap::new();
    tests.insert(
        "suite/android".to_string(),
        v(&["//suite/android:android_test"]),
    );
    tests.insert(
        "suite/core".to_string(),
        v(&[
            "//suite/android:android_test",
            "//suite/desktop:desktop_test",
        ]),
    );
    tests.insert(
        "suite/desktop".to_string(),
        v(&["//suite/desktop:desktop_test"]),
    );
    let mut up = BTreeMap::new();
    up.insert(
        "suite-macos".to_string(),
        v(&["suite/core", "suite/desktop"]),
    );
    RdepsMap {
        schema: RDEPS_MAP_SCHEMA,
        commit: "abc".into(),
        packages: Some(v(&[
            "suite",
            "suite/android",
            "suite/core",
            "suite/desktop",
        ])),
        tests: Some(tests),
        unit_packages: if with_unit_packages { Some(up) } else { None },
        files: None,
        unit_files: None,
        go_deps_reach: None,
    }
}

fn suite_plan(m: RdepsMap, file: &str) -> Vec<String> {
    let d = tmp(&format!("suite-{}", file.replace('/', "_")));
    write(&d, "suite/BUILD", SUITE_BUILD);
    for pkg in ["suite/android", "suite/core", "suite/desktop", "shared/kit"] {
        write(&d, &format!("{pkg}/BUILD"), "");
    }
    let failing = Mock::failing();
    let mut e = Engine::new(d.to_str().unwrap(), &failing);
    e.rdeps_map = Some(m);
    let p = e.compute_plan(v(&[file]), "abc", "HEAD").unwrap();
    assert_eq!(p.plan_source, PLAN_SOURCE_MAP);
    let mut names: Vec<String> = p.matrix.into_iter().map(|m| m.name).collect();
    names.sort();
    names
}

#[test]
fn android_change_does_not_wake_the_mac_unit() {
    // The old rule: an affected test anywhere under suite/ wakes the Mac unit.
    assert_eq!(
        suite_plan(suite_map(false), "suite/android/Main.kt"),
        v(&["suite-android", "suite-macos"])
    );
    // With what the Mac unit's own targets reach, it stays asleep.
    assert_eq!(
        suite_plan(suite_map(true), "suite/android/Main.kt"),
        v(&["suite-android"])
    );
    // Code both apps use still wakes both.
    assert_eq!(
        suite_plan(suite_map(true), "suite/core/lib.rs"),
        v(&["suite-android", "suite-macos"])
    );
    // Linux units keep the broad rule: suite-android wakes here too, because
    // an affected test under suite/ is enough for it. Only Mac units changed.
    assert_eq!(
        suite_plan(suite_map(true), "suite/desktop/main.rs"),
        v(&["suite-android", "suite-macos"])
    );
    // Its own BUILD file (where the unit is declared) always wakes it.
    assert_eq!(
        suite_plan(suite_map(true), "suite/BUILD"),
        v(&["suite-android", "suite-macos"])
    );
}

/// [`suite_map`] plus a library outside suite/ that the Mac app links. Its
/// only test the map lists is its own: the Mac tests that use it are manual.
fn suite_map_with_kit(with_unit_packages: bool) -> RdepsMap {
    let mut m = suite_map(with_unit_packages);
    m.packages.as_mut().unwrap().push("shared/kit".to_string());
    m.tests
        .as_mut()
        .unwrap()
        .insert("shared/kit".to_string(), v(&["//shared/kit:kit_test"]));
    if let Some(up) = m.unit_packages.as_mut() {
        up.get_mut("suite-macos")
            .unwrap()
            .push("shared/kit".to_string());
    }
    m
}

#[test]
fn a_package_the_mac_units_targets_reach_outside_its_own_wakes_it() {
    // The rule that goes by the unit's packages sleeps through this: no
    // affected test is under suite/, and the Mac tests that would be are
    // manual, so no map lists them.
    assert!(suite_plan(suite_map_with_kit(false), "shared/kit/Kit.swift").is_empty());
    // What the unit's own targets reach wakes it. So this rule is not the
    // other one made narrower: each wakes the Mac unit where the other does
    // not (the Android change above, this one here).
    assert_eq!(
        suite_plan(suite_map_with_kit(true), "shared/kit/Kit.swift"),
        v(&["suite-macos"])
    );
}

#[test]
fn unit_packages_survive_a_round_trip() {
    let d = tmp("unitpkgs");
    let p = d.join("map.json");
    fs::write(&p, unitfile::gocompat::json::marshal(&suite_map(true))).unwrap();
    let m = load_rdeps_map(p.to_str().unwrap(), "abc").unwrap().unwrap();
    assert_eq!(m.unit_packages, suite_map(true).unit_packages);
    // A map written before the field existed still loads, without it.
    fs::write(
        &p,
        r#"{"schema":1,"commit":"abc","packages":["a"],"tests":{}}"#,
    )
    .unwrap();
    let m = load_rdeps_map(p.to_str().unwrap(), "abc").unwrap().unwrap();
    assert_eq!(m.unit_packages, None);
}

#[test]
fn mac_runner_names() {
    assert!(is_mac_runner("xcode-27") && is_mac_runner("macos-15"));
    assert!(!is_mac_runner("ubuntu-26.04") && !is_mac_runner("vitruvian-queue"));
}

// The root npm files sit in the root package, which no file under a
// subdirectory resolves to, so a change to one of them used to select no
// units at all.
const NPM_MODULE: &str = r#"
npm.npm_translate_lock(
    name = "npm",
    npmrc = "//:.npmrc",
    pnpm_lock = "//:pnpm-lock.yaml",
)
use_repo(npm, "npm")

npm.npm_translate_lock(
    name = "dc_npm",
    npmrc = "//:.npmrc",
    pnpm_lock = "//relay/dc:pnpm-lock.yaml",
    run_lifecycle_hooks = False,
)

npm.npm_translate_lock(
    name = "own_npm",
    npmrc = "//other:.npmrc",
    pnpm_lock = "//other:pnpm-lock.yaml",
)
"#;

fn npm_repo(tag: &str) -> PathBuf {
    let d = tmp(tag);
    write(&d, "BUILD", "");
    write(&d, "MODULE.bazel", NPM_MODULE);
    write(
        &d,
        "apps/web/BUILD",
        r#"pipeline_unit(name = "web", tier = "L1", persona = "frontend", runner = "ubuntu-26.04", test_targets = [":unit_tests"])"#,
    );
    write(
        &d,
        "apps/go/BUILD",
        r#"pipeline_unit(name = "go", tier = "L1", persona = "backend", runner = "ubuntu-26.04", test_targets = [":go_test"])"#,
    );
    write(
        &d,
        "relay/dc/BUILD",
        r#"pipeline_unit(name = "dc", tier = "L1", persona = "backend", runner = "ubuntu-26.04", test_targets = [":dc_test"])"#,
    );
    write(&d, "other/BUILD", "");
    d
}

#[test]
fn root_npm_files_resolve_to_the_packages_that_hold_npm_stores() {
    let d = npm_repo("npm-resolve");
    let root = d.to_str().unwrap();
    for f in ["package.json", "pnpm-lock.yaml", "pnpm-workspace.yaml"] {
        assert_eq!(resolve_packages(root, &v(&[f])), v(&["//:all"]), "{f}");
    }
    // .npmrc is read by every lock translated with it, and each lock's
    // store lives in that lock's own package. A lock with its own .npmrc
    // is not one of them.
    assert_eq!(
        resolve_packages(root, &v(&[".npmrc"])),
        v(&["//:all", "//relay/dc:all"])
    );
    // A root file that is not an npm input still selects nothing.
    assert_eq!(
        resolve_packages(root, &v(&["eslint.config.mjs"])),
        Vec::<String>::new()
    );
}

#[test]
fn the_root_build_file_resolves_to_the_root_package() {
    // A changed root BUILD file is global and never resolved; an unchanged
    // one a widening pulled in (it names a lockfile's hub) must name the
    // root package, or the tests that reach it through the map are lost.
    let d = npm_repo("root-build-resolve");
    let root = d.to_str().unwrap();
    for f in ["BUILD", "BUILD.bazel", "./BUILD"] {
        assert_eq!(resolve_packages(root, &v(&[f])), v(&["//:all"]), "{f}");
    }
}

#[test]
fn root_npm_files_run_the_npm_units_and_only_those() {
    let d = npm_repo("npm-plan");
    let root = d.to_str().unwrap();
    let runner = Mock::new(&[
        ("//:all", &["//apps/web:unit_tests"]),
        ("//relay/dc:all", &["//relay/dc:dc_test"]),
    ]);
    let e = Engine::new(root, &runner);
    let names = |f: &str| -> Vec<String> {
        let p = e.compute_plan(v(&[f]), "main", "HEAD").unwrap();
        assert!(!p.is_global_impact, "{f} must not sweep everything");
        let mut n: Vec<String> = p.matrix.iter().map(|m| m.name.clone()).collect();
        n.sort();
        n
    };
    for f in ["package.json", "pnpm-lock.yaml", "pnpm-workspace.yaml"] {
        assert_eq!(names(f), v(&["web"]), "{f}");
    }
    assert_eq!(names(".npmrc"), v(&["dc", "web"]));
}

#[test]
fn dependency_map_knows_the_root_package() {
    let d = npm_repo("npm-map");
    let root = d.to_str().unwrap();
    // `bazel query --output=package` prints the root package as an empty
    // line, which non_empty_lines drops; without it the map would not know
    // "//:all" and every root npm change would fall back to the live query.
    let pkgs = map_packages(root, "\napps/web\napps/go\n");
    assert_eq!(pkgs, v(&["", "apps/web", "apps/go"]));
    let edges = parse_graph_edges(
        r#"digraph mygraph {
  "//apps/web:unit_tests"
  "//apps/web:unit_tests" -> "//apps/web:node_modules/react"
  "//apps/web:node_modules/react" -> "//:.aspect_rules_js/node_modules/react@19"
  "//:.aspect_rules_js/node_modules/react@19"
  "//apps/go:go_test"
}"#,
    )
    .unwrap();
    let m = compute_rdeps_map(
        "abc",
        &v(&["//apps/web:unit_tests", "//apps/go:go_test"]),
        &edges,
        &pkgs,
    );
    assert_eq!(
        m.lookup(&v(&["//:all"])),
        Some(v(&["//apps/web:unit_tests"]))
    );
    // A repository without a root BUILD file has no root package.
    let bare = tmp("npm-map-bare");
    assert_eq!(map_packages(bare.to_str().unwrap(), "\na\n"), v(&["a"]));
}

/// A repository with a dedicated Kotlin toolchain package, two Kotlin
/// packages (one an Android library the other depends on), a Mac unit and a
/// Linux unit that compile no Kotlin.
fn kotlin_repo(tag: &str) -> PathBuf {
    let d = tmp(tag);
    write(&d, "BUILD", "");
    write(&d, "tools/toolchains/BUILD", "\"Shared toolchains\"\n");
    write(
        &d,
        "tools/toolchains/kotlin/BUILD",
        "load(\"@rules_kotlin//kotlin:core.bzl\", \"define_kt_toolchain\")\n\ndefine_kt_toolchain(name = \"kotlin_toolchain\", jvm_target = \"11\")\n",
    );
    write(
        &d,
        "packages/design-system/android/BUILD",
        r#"load("@rules_kotlin//kotlin:android.bzl", "kt_android_library")
pipeline_unit(name = "design-system-android", tier = "L1", persona = "frontend", runner = "ubuntu-26.04", test_targets = [":unit_tests"])"#,
    );
    write(
        &d,
        "apps/mobile/remote/BUILD",
        r#"load("@rules_kotlin//kotlin:jvm.bzl", "kt_jvm_test")
pipeline_unit(name = "remote", tier = "L1", persona = "frontend", runner = "ubuntu-26.04", test_targets = [":remote_test"])"#,
    );
    write(
        &d,
        "apps/desktop/code/macos/BUILD",
        r#"pipeline_unit(name = "code-macos", tier = "L1", persona = "frontend", runner = "xcode-27", test_targets = [":mac_test"])"#,
    );
    write(
        &d,
        "packages/sdk/BUILD",
        r#"pipeline_unit(name = "sdk", tier = "L1", persona = "backend", runner = "ubuntu-26.04", test_targets = [":sdk_test"])"#,
    );
    // Not ours: a vendored tree is never a Kotlin package of this repo.
    write(
        &d,
        "node_modules/dep/BUILD",
        "load(\"@rules_kotlin//kotlin:jvm.bzl\", \"kt_jvm_library\")\n",
    );
    d
}

fn kotlin_runner() -> Mock {
    Mock::new(&[
        (
            "//packages/design-system/android:all",
            &[
                "//packages/design-system/android:unit_tests",
                "//apps/mobile/remote:remote_test",
            ],
        ),
        (
            "//apps/mobile/remote:all",
            &["//apps/mobile/remote:remote_test"],
        ),
    ])
}

#[test]
fn kotlin_toolchain_package_is_not_a_global_change() {
    assert_eq!(
        check_global_impact(&v(&["tools/toolchains/kotlin/BUILD"])),
        (false, String::new())
    );
    // The shared toolchains package is still the safe default: a toolchain
    // without a package of its own may reach anything.
    assert_eq!(
        check_global_impact(&v(&["tools/toolchains/BUILD"])),
        (
            true,
            "core toolchain directory changed: tools/toolchains/BUILD".to_string()
        )
    );
}

#[test]
fn kotlin_toolchain_change_runs_only_the_kotlin_units() {
    let d = kotlin_repo("kotlin-plan");
    let root = d.to_str().unwrap();
    let runner = kotlin_runner();
    let p = Engine::new(root, &runner)
        .compute_plan(v(&["tools/toolchains/kotlin/BUILD"]), "main", "HEAD")
        .unwrap();
    assert!(!p.is_global_impact, "{}", p.sweep_reason);
    assert_eq!(
        p.affected_packages,
        Some(v(&[
            "//apps/mobile/remote:all",
            "//packages/design-system/android:all",
        ]))
    );
    let mut names: Vec<&str> = p.matrix.iter().map(|m| m.name.as_str()).collect();
    names.sort();
    assert_eq!(names, vec!["design-system-android", "remote"]);
}

#[test]
fn kotlin_toolchain_change_runs_everything_when_it_cannot_tell_who_compiles_kotlin() {
    // No package loads rules_kotlin: the scan must not conclude "nothing".
    let d = tmp("kotlin-none");
    write(&d, "BUILD", "");
    write(
        &d,
        "tools/toolchains/kotlin/BUILD",
        "load(\"@rules_kotlin//kotlin:core.bzl\", \"define_kt_toolchain\")\n",
    );
    write(
        &d,
        "packages/sdk/BUILD",
        r#"pipeline_unit(name = "sdk", tier = "L1", persona = "backend", runner = "ubuntu-26.04", test_targets = [":sdk_test"])"#,
    );
    let runner = Mock::new(&[]);
    let p = Engine::new(d.to_str().unwrap(), &runner)
        .compute_plan(v(&["tools/toolchains/kotlin/BUILD"]), "main", "HEAD")
        .unwrap();
    assert!(p.is_global_impact && !p.is_degraded);
    assert_eq!(
        p.sweep_reason,
        "Kotlin toolchain changed (tools/toolchains/kotlin/BUILD) and no package loads rules_kotlin"
    );
    assert_eq!(p.matrix.len(), 1);

    // A macro file that wraps Kotlin rules hides which packages use them.
    let d = kotlin_repo("kotlin-macro");
    write(
        &d,
        "tools/android/defs.bzl",
        "load(\"@rules_kotlin//kotlin:android.bzl\", \"kt_android_library\")\n",
    );
    let runner = kotlin_runner();
    let p = Engine::new(d.to_str().unwrap(), &runner)
        .compute_plan(v(&["tools/toolchains/kotlin/BUILD"]), "main", "HEAD")
        .unwrap();
    assert!(p.is_global_impact);
    assert_eq!(
        p.sweep_reason,
        "Kotlin toolchain changed (tools/toolchains/kotlin/BUILD) and tools/android/defs.bzl wraps rules_kotlin, so its users cannot be told apart"
    );
    assert_eq!(p.matrix.len(), 4);
}

#[test]
fn kotlin_toolchain_change_stays_on_the_dependency_map() {
    // The map knows the Kotlin packages but not the toolchain's own package
    // (a package with no targets at the diff base is not in it). Planning
    // must stay on the map, where a Mac unit wakes only for packages its own
    // targets reach. On the live query a Mac unit declared above an Android
    // package (as vitruvian-wand's is) wakes for any test below it; here the
    // live query fails, so falling off the map would sweep everything.
    let d = kotlin_repo("kotlin-map");
    write(
        &d,
        "packages/design-system/BUILD",
        r#"pipeline_unit(name = "design-system-macos", tier = "L1", persona = "frontend", runner = "xcode-27", test_targets = ["//packages/design-system/macos:mac_test"])"#,
    );
    let root = d.to_str().unwrap();
    let runner = Mock::failing();
    let mut e = Engine::new(root, &runner);
    let mut tests = BTreeMap::new();
    tests.insert(
        "packages/design-system/android".to_string(),
        v(&[
            "//packages/design-system/android:unit_tests",
            "//apps/mobile/remote:remote_test",
        ]),
    );
    tests.insert(
        "apps/mobile/remote".to_string(),
        v(&["//apps/mobile/remote:remote_test"]),
    );
    let mut up = BTreeMap::new();
    up.insert(
        "design-system-macos".to_string(),
        v(&["packages/design-system/macos"]),
    );
    // A Mac unit whose own targets reach a Kotlin package does wake.
    up.insert(
        "code-macos".to_string(),
        v(&["apps/desktop/code/macos", "packages/design-system/android"]),
    );
    e.rdeps_map = Some(RdepsMap {
        schema: RDEPS_MAP_SCHEMA,
        commit: "abc".into(),
        packages: Some(v(&[
            "",
            "apps/desktop/code/macos",
            "apps/mobile/remote",
            "packages/design-system",
            "packages/design-system/android",
            "packages/design-system/macos",
            "packages/sdk",
            "tools/toolchains",
        ])),
        tests: Some(tests),
        unit_packages: Some(up),
        files: None,
        unit_files: None,
        go_deps_reach: None,
    });
    let p = e
        .compute_plan(v(&["tools/toolchains/kotlin/BUILD"]), "main", "HEAD")
        .unwrap();
    assert!(!p.is_global_impact, "{}", p.sweep_reason);
    assert_eq!(p.plan_source, PLAN_SOURCE_MAP, "{}", p.plan_source_note);
    let mut names: Vec<&str> = p.matrix.iter().map(|m| m.name.as_str()).collect();
    names.sort();
    assert_eq!(names, vec!["code-macos", "design-system-android", "remote"]);
}

#[test]
fn kotlin_consumers_are_found_however_the_load_is_spelled() {
    // The canonical spellings Bazel prints (`@@rules_kotlin+//`) and the
    // old WORKSPACE name load the same rules.
    let d = kotlin_repo("kotlin-spelling");
    write(
        &d,
        "apps/canonical/BUILD",
        "load(\"@@rules_kotlin+//kotlin:jvm.bzl\", \"kt_jvm_test\")\n",
    );
    write(
        &d,
        "apps/legacy/BUILD.bazel",
        "load(\"@io_bazel_rules_kotlin//kotlin:jvm.bzl\", \"kt_jvm_test\")\n",
    );
    let got =
        scoped_toolchain_packages(d.to_str().unwrap(), &v(&["tools/toolchains/kotlin/BUILD"]))
            .unwrap();
    assert_eq!(
        got,
        v(&[
            "//apps/canonical:all",
            "//apps/legacy:all",
            "//apps/mobile/remote:all",
            "//packages/design-system/android:all",
        ])
    );
}

#[test]
fn a_macro_beside_the_kotlin_toolchain_runs_everything() {
    // The toolchain's own BUILD file is not a consumer, but a .bzl file in
    // its package that wraps the rules hides its users like any other.
    let d = kotlin_repo("kotlin-macro-beside");
    write(
        &d,
        "tools/toolchains/kotlin/defs.bzl",
        "load(\"@rules_kotlin//kotlin:jvm.bzl\", \"kt_jvm_library\")\n",
    );
    let runner = kotlin_runner();
    let p = Engine::new(d.to_str().unwrap(), &runner)
        .compute_plan(v(&["tools/toolchains/kotlin/BUILD"]), "main", "HEAD")
        .unwrap();
    assert!(p.is_global_impact);
    assert_eq!(
        p.sweep_reason,
        "Kotlin toolchain changed (tools/toolchains/kotlin/BUILD) and tools/toolchains/kotlin/defs.bzl wraps rules_kotlin, so its users cannot be told apart"
    );
}

#[test]
fn a_dot_slash_path_is_read_like_the_plain_one() {
    for (f, want) in [
        (
            "./MODULE.bazel",
            "root build/toolchain config changed: MODULE.bazel",
        ),
        (
            "./tools/toolchains/BUILD",
            "core toolchain directory changed: tools/toolchains/BUILD",
        ),
    ] {
        assert_eq!(
            check_global_impact(&v(&[f])),
            (true, want.to_string()),
            "{f}"
        );
    }
    let d = kotlin_repo("kotlin-dot-slash");
    let runner = kotlin_runner();
    let p = Engine::new(d.to_str().unwrap(), &runner)
        .compute_plan(v(&["./tools/toolchains/kotlin/BUILD"]), "main", "HEAD")
        .unwrap();
    assert!(!p.is_global_impact, "{}", p.sweep_reason);
    let mut names: Vec<&str> = p.matrix.iter().map(|m| m.name.as_str()).collect();
    names.sort();
    assert_eq!(names, vec!["design-system-android", "remote"]);
}

// #5664: a Courier-only queue entry ran the Wand and Code Mac units. The map
// was three commits old, so the diff was widened back to its commit (taking in
// a Wand fix and a Go bump that had already landed). The map then could not
// answer and the live query ran on the widened files. The live query reads the
// graph at HEAD, so it must plan the change's own files.
fn unit_build(name: &str, target: &str) -> String {
    format!("pipeline_unit(\n    name = \"{name}\",\n    runner = \"xcode-27\",\n    test_targets = [\"{target}\"],\n)\n")
}

fn queue_repo(tag: &str) -> PathBuf {
    let d = tmp(tag);
    write(
        &d,
        "apps/courier/BUILD",
        &unit_build("courier-macos", "//apps/courier:courier_test"),
    );
    write(
        &d,
        "apps/wand/BUILD",
        &unit_build("wand-macos", "//apps/wand:wand_test"),
    );
    write(&d, "apps/newpkg/BUILD", "");
    d
}

fn queue_mock() -> Mock {
    Mock::new(&[
        ("apps/courier", &["//apps/courier:courier_test"]),
        ("apps/wand", &["//apps/wand:wand_test"]),
    ])
}

fn old_map(packages: &[&str]) -> RdepsMap {
    let mut tests = BTreeMap::new();
    tests.insert(
        "apps/courier".to_string(),
        v(&["//apps/courier:courier_test"]),
    );
    tests.insert("apps/wand".to_string(), v(&["//apps/wand:wand_test"]));
    RdepsMap {
        schema: RDEPS_MAP_SCHEMA,
        commit: "old".into(),
        packages: Some(v(packages)),
        tests: Some(tests),
        unit_packages: None,
        files: None,
        unit_files: None,
        go_deps_reach: None,
    }
}

fn names(p: &Plan) -> Vec<&str> {
    let mut n: Vec<&str> = p.matrix.iter().map(|m| m.name.as_str()).collect();
    n.sort();
    n
}

#[test]
fn live_query_plans_the_change_not_the_commits_since_the_map() {
    let d = queue_repo("queue-live");
    let mock = queue_mock();
    let mut e = Engine::new(d.to_str().unwrap(), &mock);
    // The map predates apps/newpkg, so it cannot answer for the widened diff.
    e.rdeps_map = Some(old_map(&["", "apps/courier", "apps/wand"]));
    e.own_change = Some((v(&["apps/courier/Inbox.swift"]), "base".into()));
    let widened = v(&[
        "apps/courier/Inbox.swift",
        "apps/wand/Chip.swift",
        "apps/newpkg/go.sum",
    ]);
    let p = e.compute_plan(widened, "old", "HEAD").unwrap();
    assert_eq!(p.plan_source, PLAN_SOURCE_LIVE);
    assert_eq!(names(&p), vec!["courier-macos"], "{}", p.plan_source_note);
    assert_eq!(p.base_rev, "base");
    assert_eq!(p.changed_files, Some(v(&["apps/courier/Inbox.swift"])));
    assert!(
        p.plan_source_note.contains("own files"),
        "{}",
        p.plan_source_note
    );
}

#[test]
fn a_map_that_answers_still_plans_the_widened_diff() {
    // The engine plans the files it is given. When the commits since an
    // older map changed what the diff cannot bound (a .bzl macro, a
    // lockfile), the cli widens to them, and a map that answers plans them.
    let d = queue_repo("queue-map");
    let failing = Mock::failing();
    let mut e = Engine::new(d.to_str().unwrap(), &failing);
    e.rdeps_map = Some(old_map(&["", "apps/courier", "apps/wand", "apps/newpkg"]));
    e.own_change = Some((v(&["apps/courier/Inbox.swift"]), "base".into()));
    let widened = v(&["apps/courier/Inbox.swift", "apps/wand/Chip.swift"]);
    let p = e.compute_plan(widened, "old", "HEAD").unwrap();
    assert_eq!(p.plan_source, PLAN_SOURCE_MAP, "{}", p.plan_source_note);
    assert_eq!(names(&p), vec!["courier-macos", "wand-macos"]);
    assert_eq!(p.base_rev, "old");
}

#[test]
fn without_a_widened_diff_a_map_miss_plans_what_it_was_given() {
    let d = queue_repo("queue-nowiden");
    let mock = queue_mock();
    let mut e = Engine::new(d.to_str().unwrap(), &mock);
    e.rdeps_map = Some(old_map(&["", "apps/courier"]));
    let p = e
        .compute_plan(
            v(&["apps/courier/Inbox.swift", "apps/wand/Chip.swift"]),
            "base",
            "HEAD",
        )
        .unwrap();
    assert_eq!(p.plan_source, PLAN_SOURCE_LIVE);
    assert_eq!(names(&p), vec!["courier-macos", "wand-macos"]);
}

#[test]
fn a_failed_live_query_on_the_own_change_says_so() {
    let d = queue_repo("queue-degraded");
    let failing = Mock::failing();
    let mut e = Engine::new(d.to_str().unwrap(), &failing);
    e.rdeps_map = Some(old_map(&["", "apps/courier", "apps/wand"]));
    e.own_change = Some((v(&["apps/courier/Inbox.swift"]), "base".into()));
    let widened = v(&["apps/courier/Inbox.swift", "apps/newpkg/go.sum"]);
    let p = e.compute_plan(widened, "old", "HEAD").unwrap();
    assert!(p.is_degraded);
    assert!(p.is_global_impact);
    assert!(
        p.plan_source_note.contains("failed, so every unit runs"),
        "{}",
        p.plan_source_note
    );
    assert!(
        !p.plan_source_note.contains("used the live query"),
        "{}",
        p.plan_source_note
    );
}

#[test]
fn widening_is_kept_only_for_a_map_that_loaded() {
    use crate::cli::settle_widening;
    let widened = (v(&["a/x", "b/y"]), "old".to_string());
    let own = (v(&["a/x"]), "base".to_string());
    // Map loaded: plan the widened diff, fall back to the own change.
    assert_eq!(
        settle_widening(widened.clone(), Some(own.clone()), true),
        (widened.clone(), Some(own.clone()))
    );
    // Map did not load: the live query plans the own change.
    assert_eq!(
        settle_widening(widened.clone(), Some(own.clone()), false),
        (own.clone(), None)
    );
    // Nothing was widened: plan what was given either way.
    assert_eq!(
        settle_widening(own.clone(), None, true),
        (own.clone(), None)
    );
    assert_eq!(settle_widening(own.clone(), None, false), (own, None));
}

use crate::git::{rev_parse, DiffOptions};
use unitfile::gocompat::exec::{self, Cmd, Ctx};

/// A repository whose main has an older map's commit, the commits a queue
/// entry sits on, and the entry itself: (root, map commit, entry base, head).
fn queue_git_repo(
    tag: &str,
    at_map: &[(&str, &str)],
    between: &[(&str, &str)],
) -> (PathBuf, String, String, String) {
    let d = queue_repo(tag);
    for (path, content) in at_map {
        write(&d, path, content);
    }
    let root = d.to_str().unwrap().to_string();
    let ctx = Ctx::background();
    let run_git = |args: &[&str]| {
        let mut c = Cmd::new("git", args);
        c.dir = root.clone();
        let (r, out) = exec::run(&c, &ctx);
        assert!(
            r.is_ok(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.email", "test@example.com"]);
    run_git(&["config", "user.name", "Test"]);
    write(&d, "apps/courier/Inbox.swift", "v1\n");
    write(&d, "apps/wand/Chip.swift", "v1\n");
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "map commit"]);
    let map_commit = rev_parse(&ctx, &root, "HEAD");
    // The entries ahead in the queue, or commits that landed since the map.
    for (path, content) in between {
        write(&d, path, content);
        run_git(&["add", "."]);
        run_git(&["commit", "-m", &format!("ahead: {path}")]);
    }
    let base = rev_parse(&ctx, &root, "HEAD");
    // The entry: a Courier-only change.
    write(&d, "apps/courier/Inbox.swift", "v2\n");
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "the entry"]);
    let head = rev_parse(&ctx, &root, "HEAD");
    (d, map_commit, base, head)
}

/// Plans a queue entry the way the cli does against an older map, and
/// returns the files planned, the base, the units woken and the log line.
fn plan_queue_entry(
    tag: &str,
    at_map: &[(&str, &str)],
    between: &[(&str, &str)],
) -> (Vec<String>, String, Vec<String>, String, String) {
    let (files, rev, units, why, map_commit, _) =
        plan_queue_entry_with(tag, at_map, between, &[], None);
    (files, rev, units, why, map_commit)
}

/// plan_queue_entry with more packages in the map (each with the tests that
/// reach it), returning the plan too.
fn plan_queue_entry_with(
    tag: &str,
    at_map: &[(&str, &str)],
    between: &[(&str, &str)],
    map_extra: &[(&str, &[&str])],
    go_deps_reach: Option<&[&str]>,
) -> (Vec<String>, String, Vec<String>, String, String, Plan) {
    plan_queue_entry_reaching(
        tag,
        at_map,
        between,
        map_extra,
        go_deps_reach,
        &Mock::failing(),
    )
}

/// plan_queue_entry_with, where `reach` answers scope_widening's query.
fn plan_queue_entry_reaching(
    tag: &str,
    at_map: &[(&str, &str)],
    between: &[(&str, &str)],
    map_extra: &[(&str, &[&str])],
    go_deps_reach: Option<&[&str]>,
    reach: &Mock,
) -> (Vec<String>, String, Vec<String>, String, String, Plan) {
    let (d, map_commit, base, head) = queue_git_repo(tag, at_map, between);
    let root = d.to_str().unwrap().to_string();
    let map_path = d.join("rdeps-map.json");
    fs::write(
        &map_path,
        match go_deps_reach {
            None => format!(r#"{{"schema":1,"commit":"{map_commit}"}}"#),
            // A map this planner cannot read.
            Some(["<unreadable>"]) => {
                format!(
                    r#"{{"schema":1,"commit":"{map_commit}","packages":[""],"go_deps_reach":5}}"#
                )
            }
            Some(r) => format!(
                r#"{{"schema":1,"commit":"{map_commit}","packages":[""],"go_deps_reach":{}}}"#,
                unitfile::gocompat::json::marshal(&v(r))
            ),
        },
    )
    .unwrap();
    let ctx = Ctx::background();
    let diff = DiffOptions {
        repo_root: root.clone(),
        base: base.clone(),
        head: head.clone(),
        event: "merge_group".to_string(),
        ..Default::default()
    };
    let (own, own_base) = match git::extract_changed_files(&ctx, &diff) {
        (Ok(f), rev) => (f, rev),
        (Err(e), _) => panic!("diff: {e}"),
    };
    assert_eq!(own, v(&["apps/courier/Inbox.swift"]));
    let (files, rev, own_change, why) = crate::cli::plan_against_older_map(
        &ctx,
        reach,
        &diff,
        map_path.to_str().unwrap(),
        9,
        own.clone(),
        own_base.clone(),
    );
    assert_eq!(own_change, Some((own, own_base)), "{why}");
    let failing = Mock::failing();
    let mut e = Engine::new(&root, &failing);
    let mut known = vec!["", "apps/courier", "apps/wand", "apps/newpkg"];
    known.extend(map_extra.iter().map(|(pkg, _)| *pkg));
    let mut m = old_map(&known);
    m.commit = map_commit.clone();
    for (pkg, tests) in map_extra {
        m.tests
            .get_or_insert_with(BTreeMap::new)
            .insert(pkg.to_string(), v(tests));
    }
    e.rdeps_map = Some(m);
    e.own_change = own_change;
    let p = e.compute_plan(files.clone(), &rev, &head).unwrap();
    assert_eq!(p.plan_source, PLAN_SOURCE_MAP, "{}", p.plan_source_note);
    let units = names(&p).into_iter().map(String::from).collect();
    (files, rev, units, why, map_commit, p)
}

#[test]
fn a_queue_entry_plans_only_its_own_change_when_nothing_ahead_touched_the_graph() {
    // #5664: a Courier entry behind a Wand fix ran the Wand Mac job too.
    let (files, rev, units, why, map_commit) =
        plan_queue_entry("fresh-none", &[], &[("apps/wand/Chip.swift", "v2\n")]);
    assert_eq!(files, v(&["apps/courier/Inbox.swift"]), "{why}");
    assert_eq!(rev, map_commit, "the map is loaded for its own commit");
    assert_eq!(units, vec!["courier-macos"], "{why}");
    assert!(
        why.contains("nothing since then changed the build graph"),
        "{why}"
    );
}

#[test]
fn a_build_file_changed_ahead_is_planned_with_the_entry() {
    let (files, rev, units, why, map_commit) = plan_queue_entry(
        "fresh-build",
        &[],
        &[
            ("apps/wand/Chip.swift", "v2\n"),
            (
                "apps/wand/BUILD",
                &(unit_build("wand-macos", "//apps/wand:wand_test") + "# a new dep\n"),
            ),
        ],
    );
    assert_eq!(
        files,
        v(&["apps/courier/Inbox.swift", "apps/wand/BUILD"]),
        "{why}"
    );
    assert_eq!(rev, map_commit);
    assert_eq!(units, vec!["courier-macos", "wand-macos"], "{why}");
}

fn wand_loads_its_macro() -> String {
    format!(
        "load(\":defs.bzl\", \"m\")\n{}",
        unit_build("wand-macos", "//apps/wand:wand_test")
    )
}

#[test]
fn a_macro_changed_ahead_is_planned_through_the_packages_that_load_it() {
    let wand_build = wand_loads_its_macro();
    let (files, rev, units, why, map_commit) = plan_queue_entry(
        "fresh-bzl",
        &[
            ("apps/wand/BUILD", &wand_build),
            ("apps/wand/defs.bzl", "M = 1\n"),
        ],
        &[
            ("apps/newpkg/notes.txt", "x\n"),
            ("apps/wand/defs.bzl", "M = 2\n"),
        ],
    );
    assert_eq!(
        files,
        v(&[
            "apps/courier/Inbox.swift",
            "apps/wand/BUILD",
            "apps/wand/defs.bzl"
        ]),
        "{why}"
    );
    assert_eq!(rev, map_commit, "the map is loaded for its own commit");
    assert_eq!(units, vec!["courier-macos", "wand-macos"], "{why}");
    assert!(
        why.contains("only in the packages of apps/wand/BUILD"),
        "{why}"
    );
}

#[test]
fn a_macro_module_bazel_loads_widens_to_everything_since_the_map() {
    let (files, _, units, why, _) = plan_queue_entry(
        "fresh-ext",
        &[
            (
                "MODULE.bazel",
                "module(name = \"t\")\next = use_extension(\"//apps/newpkg:ext.bzl\", \"ext\")\n",
            ),
            ("apps/newpkg/ext.bzl", "E = 1\n"),
        ],
        &[
            ("apps/wand/Chip.swift", "v2\n"),
            ("apps/newpkg/ext.bzl", "E = 2\n"),
        ],
    );
    assert_eq!(
        files,
        v(&[
            "apps/courier/Inbox.swift",
            "apps/newpkg/ext.bzl",
            "apps/wand/Chip.swift"
        ]),
        "{why}"
    );
    assert_eq!(units, vec!["courier-macos", "wand-macos"], "{why}");
    assert!(
        why.contains("apps/newpkg/ext.bzl, which MODULE.bazel reads"),
        "{why}"
    );
}

const WAND_HUB_MODULE: &str = "module(name = \"t\")\n\
    crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\n\
    crate.from_cargo(name = \"wand_crates\", cargo_lock = \"//apps/wand:Cargo.lock\")\n\
    use_repo(crate, \"wand_crates\")\n";

#[test]
fn a_lockfile_changed_ahead_is_planned_through_the_packages_that_use_it() {
    let wand_build = format!(
        "load(\"@wand_crates//:defs.bzl\", \"all_crate_deps\")\n{}",
        unit_build("wand-macos", "//apps/wand:wand_test")
    );
    let (files, rev, units, why, map_commit) = plan_queue_entry(
        "fresh-lock",
        &[
            ("MODULE.bazel", WAND_HUB_MODULE),
            ("apps/wand/BUILD", &wand_build),
            ("apps/wand/Cargo.lock", "version = 3\n"),
        ],
        &[
            ("apps/newpkg/notes.txt", "x\n"),
            ("apps/wand/Cargo.lock", "version = 4\n"),
        ],
    );
    assert_eq!(
        files,
        v(&[
            "apps/courier/Inbox.swift",
            "apps/wand/BUILD",
            "apps/wand/Cargo.lock"
        ]),
        "{why}"
    );
    assert_eq!(rev, map_commit, "the map is loaded for its own commit");
    assert_eq!(units, vec!["courier-macos", "wand-macos"], "{why}");
    assert!(
        why.contains("only in the packages of apps/wand/BUILD, apps/wand/Cargo.lock"),
        "{why}"
    );
}

#[test]
fn a_lockfile_whose_hub_nobody_uses_adds_only_itself() {
    // #5664 again: a Wand lockfile bump ahead of a Courier entry. Here no
    // package uses the hub, so only the lockfile's own package is added.
    let (files, _, units, why, _) = plan_queue_entry(
        "fresh-lock-unused",
        &[
            ("MODULE.bazel", WAND_HUB_MODULE),
            ("apps/wand/Cargo.lock", "version = 3\n"),
        ],
        &[("apps/wand/Cargo.lock", "version = 4\n")],
    );
    assert_eq!(
        files,
        v(&["apps/courier/Inbox.swift", "apps/wand/Cargo.lock"]),
        "{why}"
    );
    assert!(units.contains(&"courier-macos".to_string()), "{why}");
}

// #5743 regression: a lockfile whose hub the root BUILD (pnpm) or a tools/
// package (Go) names pulled that unchanged BUILD file into the plan, and the
// global gate read it as a root config change: every unit ran (50 instead of
// 9 to 19). The gate must judge only what changed; the unchanged BUILD file is
// planned through its package's dependents like any other.
const PNPM_HUB_MODULE: &str = "module(name = \"t\")\n\
    npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n\
    npm.npm_translate_lock(name = \"npm\", pnpm_lock = \"//:pnpm-lock.yaml\")\n\
    use_repo(npm, \"npm\")\n";

#[test]
fn a_pnpm_lock_changed_ahead_plans_the_root_package_without_a_sweep() {
    let (files, rev, units, why, map_commit, p) = plan_queue_entry_with(
        "fresh-pnpm-root",
        &[
            ("MODULE.bazel", PNPM_HUB_MODULE),
            (
                "BUILD",
                "load(\"@npm//:defs.bzl\", \"npm_link_all_packages\")\nnpm_link_all_packages()\n",
            ),
            ("pnpm-lock.yaml", "lockfileVersion: '9.0'\n"),
        ],
        &[("pnpm-lock.yaml", "lockfileVersion: '9.1'\n")],
        // Wand's tests reach the root package's node_modules.
        &[("", &["//apps/wand:wand_test"])],
        None,
    );
    assert_eq!(
        files,
        v(&["BUILD", "apps/courier/Inbox.swift", "pnpm-lock.yaml"]),
        "{why}"
    );
    assert_eq!(rev, map_commit, "the map is loaded for its own commit");
    assert!(
        !p.is_global_impact,
        "an unchanged root BUILD is no root config change: {}",
        p.sweep_reason
    );
    assert_eq!(
        p.affected_packages,
        Some(v(&["//:all", "//apps/courier:all"])),
        "{why}"
    );
    // pnpm-lock.yaml names the root package too, so this unit list does not
    // tell the root BUILD's resolution apart; the Go test below does.
    assert_eq!(units, vec!["courier-macos", "wand-macos"], "{why}");
}

const GO_HUB_MODULE: &str = "module(name = \"t\")\n\
    go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n\
    go_deps.from_file(go_mod = \"//:go.mod\")\n\
    use_repo(go_deps, \"in_gopkg_yaml_v3\")\n";

#[test]
fn a_go_mod_changed_ahead_plans_root_and_tools_users_without_a_sweep() {
    let (files, _, units, why, _, p) = plan_queue_entry_with(
        "fresh-go-tools",
        &[
            ("MODULE.bazel", GO_HUB_MODULE),
            (
                "BUILD",
                "alias(name = \"yaml\", actual = \"@in_gopkg_yaml_v3//:yaml_v3\")\n",
            ),
            (
                "tools/gotool/BUILD",
                "go_library(deps = [\"@in_gopkg_yaml_v3//:yaml_v3\"])\n",
            ),
            ("go.mod", "module t\n\ngo 1.25\n"),
        ],
        &[("go.mod", "module t\n\ngo 1.26\n")],
        &[
            ("", &["//apps/wand:wand_test"]),
            ("tools/gotool", &["//tools/gotool:gotool_test"]),
        ],
        None,
    );
    assert_eq!(
        files,
        v(&[
            "BUILD",
            "apps/courier/Inbox.swift",
            "go.mod",
            "tools/gotool/BUILD"
        ]),
        "{why}"
    );
    assert!(
        !p.is_global_impact,
        "unchanged BUILD files at the root and under tools/ are no global change: {}",
        p.sweep_reason
    );
    // Every unit would be ["courier-macos", "wand-macos"] either way in this
    // tiny repo, so check what was planned: the root package's dependents
    // (Wand's test) and the tools/ package's, through the map.
    assert_eq!(
        p.targets,
        Some(v(&[
            "//apps/courier:courier_test",
            "//apps/wand:wand_test",
            "//tools/gotool:gotool_test"
        ])),
        "{why}"
    );
    assert_eq!(units, vec!["courier-macos", "wand-macos"], "{why}");
}

#[test]
fn the_entrys_own_root_build_change_is_still_global_when_widened() {
    // The gate reads the change's own files when the files were widened, so
    // an entry that changes the root BUILD still runs everything.
    let d = queue_repo("own-root-build");
    write(&d, "BUILD", "# root\n");
    let mock = queue_mock();
    let mut e = Engine::new(d.to_str().unwrap(), &mock);
    e.rdeps_map = Some(old_map(&["", "apps/courier", "apps/wand"]));
    e.own_change = Some((v(&["BUILD", "apps/courier/Inbox.swift"]), "base".into()));
    let p = e
        .compute_plan(v(&["BUILD", "apps/courier/Inbox.swift"]), "old", "HEAD")
        .unwrap();
    assert!(p.is_global_impact);
    assert_eq!(p.sweep_reason, "root build/toolchain config changed: BUILD");
    // And without a widening, as before.
    let mut e = Engine::new(d.to_str().unwrap(), &mock);
    e.rdeps_map = Some(old_map(&["", "apps/courier", "apps/wand"]));
    let p = e
        .compute_plan(v(&["tools/gotool/BUILD"]), "old", "HEAD")
        .unwrap();
    assert!(p.is_global_impact, "{}", p.sweep_reason);
}

#[test]
fn a_macro_the_root_build_loads_changed_ahead_keeps_the_older_map_out() {
    let (d, map_commit, base, head) = queue_git_repo(
        "fresh-root-loader",
        &[
            ("BUILD", "load(\"//apps/newpkg:defs.bzl\", \"m\")\n"),
            ("apps/newpkg/defs.bzl", "M = 1\n"),
        ],
        &[("apps/newpkg/defs.bzl", "M = 2\n")],
    );
    let root = d.to_str().unwrap().to_string();
    let map_path = d.join("map.json");
    fs::write(
        &map_path,
        format!(r#"{{"schema":1,"commit":"{map_commit}"}}"#),
    )
    .unwrap();
    let ctx = Ctx::background();
    let diff = DiffOptions {
        repo_root: root,
        base: base.clone(),
        head,
        event: "merge_group".to_string(),
        ..Default::default()
    };
    let own = v(&["apps/courier/Inbox.swift"]);
    let (files, rev, own_change, why) = crate::cli::plan_against_older_map(
        &ctx,
        &Mock::failing(),
        &diff,
        map_path.to_str().unwrap(),
        9,
        own.clone(),
        base.clone(),
    );
    assert_eq!((files, rev, own_change), (own, base, None), "{why}");
    assert!(why.contains("dependency map not used (since"), "{why}");
    assert!(
        why.contains("BUILD loads apps/newpkg/defs.bzl, which changed since then"),
        "{why}"
    );
}

#[test]
fn a_map_miss_with_an_unchanged_root_build_widened_in_plans_the_own_files_live() {
    // The map cannot answer for the widened files (apps/newpkg is new), so
    // the live query plans the change's own files: no sweep, though the
    // widened files include an unchanged root BUILD.
    let d = queue_repo("miss-root-build");
    let mock = queue_mock();
    let mut e = Engine::new(d.to_str().unwrap(), &mock);
    e.rdeps_map = Some(old_map(&["", "apps/courier", "apps/wand"]));
    e.own_change = Some((v(&["apps/courier/Inbox.swift"]), "base".into()));
    let widened = v(&["BUILD", "apps/courier/Inbox.swift", "apps/newpkg/go.sum"]);
    let p = e.compute_plan(widened, "old", "HEAD").unwrap();
    assert!(!p.is_global_impact, "{}", p.sweep_reason);
    assert_eq!(p.plan_source, PLAN_SOURCE_LIVE);
    assert_eq!(names(&p), vec!["courier-macos"], "{}", p.plan_source_note);
}

#[test]
fn a_go_mod_changed_ahead_leaves_out_go_users_when_go_reaches_nothing_planned() {
    let at_map: &[(&str, &str)] = &[
        ("MODULE.bazel", GO_HUB_MODULE),
        (
            "BUILD",
            "alias(name = \"yaml\", actual = \"@in_gopkg_yaml_v3//:yaml_v3\")\n",
        ),
        (
            "tools/gotool/BUILD",
            "go_library(deps = [\"@in_gopkg_yaml_v3//:yaml_v3\"])\n",
        ),
        ("go.mod", "module t\n\ngo 1.25\n"),
    ];
    let between: &[(&str, &str)] = &[("go.mod", "module t\n\ngo 1.26\n")];
    let extra: &[(&str, &[&str])] = &[
        ("", &["//apps/wand:wand_test"]),
        ("tools/gotool", &["//tools/gotool:gotool_test"]),
    ];
    // Go dependencies reach only rules_go's nogo: the Courier entry is out
    // of their reach, so the root and tools/ users are left out.
    let (files, _, units, why, _, p) = plan_queue_entry_with(
        "fresh-go-narrow",
        at_map,
        between,
        extra,
        Some(&["//tools/lint:nogo"]),
    );
    assert_eq!(files, v(&["apps/courier/Inbox.swift", "go.mod"]), "{why}");
    assert!(
        why.contains("leaving out the packages that use a changed Go lockfile's dependencies"),
        "{why}"
    );
    assert!(!p.is_global_impact, "{}", p.sweep_reason);
    assert_eq!(units, vec!["courier-macos"], "{why}");
    // They reach Courier: the users are planned, as before.
    let (files, _, units, why, _, _) = plan_queue_entry_with(
        "fresh-go-reached",
        at_map,
        between,
        extra,
        Some(&["//apps/courier:courier_lib"]),
    );
    assert_eq!(
        files,
        v(&[
            "BUILD",
            "apps/courier/Inbox.swift",
            "go.mod",
            "tools/gotool/BUILD"
        ]),
        "{why}"
    );
    assert!(!why.contains("leaving out"), "{why}");
    assert_eq!(units, vec!["courier-macos", "wand-macos"], "{why}");
    let users = v(&[
        "BUILD",
        "apps/courier/Inbox.swift",
        "go.mod",
        "tools/gotool/BUILD",
    ]);
    // A go.mod in between that replaces a module with a directory here: the
    // broad way, whatever the map says.
    let replaced: &[(&str, &str)] = &[(
        "go.mod",
        "module t\n\ngo 1.26\n\nreplace x => ./apps/courier\n",
    )];
    let (files, _, _, why, _, _) = plan_queue_entry_with(
        "fresh-go-replace",
        at_map,
        replaced,
        extra,
        Some(&["//tools/lint:nogo"]),
    );
    assert_eq!(files, users, "{why}");
    // A map that cannot be read: the broad way.
    let (files, _, _, why, _, _) = plan_queue_entry_with(
        "fresh-go-badmap",
        at_map,
        between,
        extra,
        Some(&["<unreadable>"]),
    );
    assert_eq!(files, users, "{why}");
}

#[test]
fn root_config_changed_ahead_still_keeps_the_older_map_out() {
    // A root-config change ahead reaches everything; the older
    // map is not used, so the live query plans at the head (as before).
    let (d, _, base, head) = queue_git_repo(
        "fresh-global",
        &[],
        &[("MODULE.bazel", "module(name = \"t\")\n")],
    );
    let map_path = d.join("map.json");
    let ctx = Ctx::background();
    let root = d.to_str().unwrap().to_string();
    let first = rev_parse(&ctx, &root, &format!("{base}^"));
    fs::write(&map_path, format!(r#"{{"schema":1,"commit":"{first}"}}"#)).unwrap();
    let diff = DiffOptions {
        repo_root: root,
        base: base.clone(),
        head,
        event: "merge_group".to_string(),
        ..Default::default()
    };
    let own = v(&["apps/courier/Inbox.swift"]);
    let (files, rev, own_change, why) = crate::cli::plan_against_older_map(
        &ctx,
        &Mock::failing(),
        &diff,
        map_path.to_str().unwrap(),
        9,
        own.clone(),
        base.clone(),
    );
    assert_eq!((files, rev, own_change), (own, base, None), "{why}");
    assert!(why.contains("dependency map not used (since"), "{why}");
    assert!(why.contains("MODULE.bazel"), "{why}");
}

#[test]
fn a_moved_file_counts_in_both_packages() {
    let (d, _, _, head) = queue_git_repo("moved", &[], &[]);
    let root = d.to_str().unwrap().to_string();
    let ctx = Ctx::background();
    let run_git = |args: &[&str]| {
        let mut c = Cmd::new("git", args);
        c.dir = root.clone();
        let (r, out) = exec::run(&c, &ctx);
        assert!(
            r.is_ok(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run_git(&["config", "diff.renames", "true"]);
    run_git(&["mv", "apps/wand/Chip.swift", "apps/courier/Chip.swift"]);
    run_git(&["commit", "-m", "move"]);
    let diff = DiffOptions {
        repo_root: root.clone(),
        base: head.clone(),
        head: "HEAD".to_string(),
        event: "merge_group".to_string(),
        ..Default::default()
    };
    let (files, _) = git::extract_changed_files(&ctx, &diff);
    assert_eq!(
        files.unwrap(),
        v(&["apps/courier/Chip.swift", "apps/wand/Chip.swift"])
    );
}

#[test]
fn no_older_map_leaves_the_diff_alone() {
    let (d, _, base, head) =
        queue_git_repo("fresh-nomap", &[], &[("apps/wand/Chip.swift", "v2\n")]);
    let ctx = Ctx::background();
    let diff = DiffOptions {
        repo_root: d.to_str().unwrap().to_string(),
        base: base.clone(),
        head,
        event: "merge_group".to_string(),
        ..Default::default()
    };
    let own = v(&["apps/courier/Inbox.swift"]);
    // No map, and a map for the diff base itself: nothing to decide.
    let got = crate::cli::plan_against_older_map(
        &ctx,
        &Mock::failing(),
        &diff,
        "",
        9,
        own.clone(),
        base.clone(),
    );
    assert_eq!(got, (own.clone(), base.clone(), None, String::new()));
    let map_path = d.join("same.json");
    fs::write(&map_path, format!(r#"{{"schema":1,"commit":"{base}"}}"#)).unwrap();
    let got = crate::cli::plan_against_older_map(
        &ctx,
        &Mock::failing(),
        &diff,
        map_path.to_str().unwrap(),
        9,
        own.clone(),
        base.clone(),
    );
    assert_eq!(got, (own, base, None, String::new()));
}

#[test]
fn build_files_are_read_whatever_their_names_or_bytes() {
    // A quote and a non-ASCII letter in a path (git quotes both unless told
    // not to), a .bzl git thinks is binary, and an empty BUILD file.
    let odd_build = "load(\"//apps/wand:defs.bzl\", \"m\")\n";
    let (d, _, _, head) = queue_git_repo(
        "odd-paths",
        &[
            ("apps/wand/defs.bzl", "M = 1\n"),
            ("apps/q\"uote/BUILD", odd_build),
            ("apps/caf\u{e9}/BUILD", odd_build),
            ("apps/bin/BUILD", ""),
            (
                "apps/bin/blob.bzl",
                "load(\"//apps/wand:defs.bzl\", \"m\")\n\u{0}\n",
            ),
        ],
        &[],
    );
    let ctx = Ctx::background();
    let t = git::build_files_at(&ctx, d.to_str().unwrap(), &head).unwrap();
    let get = |p: &str| t.iter().find(|(q, _)| q == p).map(|(_, c)| c.clone());
    assert_eq!(get("apps/q\"uote/BUILD").as_deref(), Some(odd_build));
    assert_eq!(get("apps/caf\u{e9}/BUILD").as_deref(), Some(odd_build));
    assert_eq!(get("apps/bin/BUILD").as_deref(), Some(""));
    assert!(get("apps/bin/blob.bzl")
        .unwrap()
        .contains("//apps/wand:defs.bzl"));
    let planned = match widening_for(&v(&["apps/wand/defs.bzl"]), &[t]) {
        Widening::BuildFiles(b) => b,
        w => panic!("{w:?}"),
    };
    for want in ["apps/q\"uote/BUILD", "apps/caf\u{e9}/BUILD"] {
        assert!(planned.contains(&want.to_string()), "{planned:?}");
    }
}

#[cfg(unix)]
#[test]
fn a_symlinked_build_file_is_not_read_as_its_link() {
    let (d, _, _, _) = queue_git_repo("symlinked", &[], &[]);
    let root = d.to_str().unwrap().to_string();
    std::os::unix::fs::symlink("../wand/BUILD", d.join("apps/newpkg/link.bzl")).unwrap();
    let ctx = Ctx::background();
    let run_git = |args: &[&str]| {
        let mut c = Cmd::new("git", args);
        c.dir = root.clone();
        let (r, out) = exec::run(&c, &ctx);
        assert!(
            r.is_ok(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "link"]);
    let err = git::build_files_at(&ctx, &root, "HEAD").unwrap_err();
    assert!(err.contains("apps/newpkg/link.bzl is a symlink"), "{err}");
}

const PATCHED_MODULE: &str = "module(name = \"t\")\n\
    go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n\
    go_deps.from_file(go_work = \"//:go.work\")\n\
    go_deps.module_override(path = \"x\", patches = [\"//tools/go_deps:fix.patch\"])\n\
    tool = use_extension(\"//tools/go_deps:tool.bzl\", \"tool\", dev_dependency = True)\n";

#[test]
fn files_module_bazel_names_are_read_but_not_its_lockfiles() {
    let (d, _, _, head) = queue_git_repo(
        "named-files",
        &[
            ("MODULE.bazel", PATCHED_MODULE),
            ("go.work", "go 1.26\n"),
            ("tools/go_deps/BUILD", ""),
            ("tools/go_deps/fix.patch", "+deps = [\"@x//:y\"]\n"),
            ("tools/go_deps/tool.bzl", "T = 1\n"),
            ("tools/go_deps/other.patch", "named by nothing\n"),
            ("tools/go_deps/rs/Cargo.toml", "[package]\n"),
        ],
        &[],
    );
    let ctx = Ctx::background();
    let t = git::build_files_at(&ctx, d.to_str().unwrap(), &head).unwrap();
    let get = |p: &str| t.iter().find(|(q, _)| q == p).map(|(_, c)| c.clone());
    assert_eq!(
        get("tools/go_deps/fix.patch").as_deref(),
        Some("+deps = [\"@x//:y\"]\n")
    );
    assert_eq!(get("tools/go_deps/tool.bzl").as_deref(), Some("T = 1\n"));
    assert_eq!(get("go.work"), None, "a lockfile is not read");
    assert_eq!(
        get("tools/go_deps/rs/Cargo.toml").as_deref(),
        Some("[package]\n")
    );
    assert_eq!(
        get("tools/go_deps/other.patch"),
        None,
        "MODULE.bazel does not name it"
    );
}

#[cfg(unix)]
#[test]
fn a_symlinked_file_module_bazel_names_is_not_read_as_its_link() {
    let (d, _, _, _) = queue_git_repo(
        "named-symlink",
        &[
            ("MODULE.bazel", PATCHED_MODULE),
            ("tools/go_deps/BUILD", ""),
            ("real.patch", "x\n"),
        ],
        &[],
    );
    let root = d.to_str().unwrap().to_string();
    std::os::unix::fs::symlink("../../real.patch", d.join("tools/go_deps/fix.patch")).unwrap();
    let ctx = Ctx::background();
    let run_git = |args: &[&str]| {
        let mut c = Cmd::new("git", args);
        c.dir = root.clone();
        let (r, out) = exec::run(&c, &ctx);
        assert!(
            r.is_ok(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "link"]);
    let err = git::build_files_at(&ctx, &root, "HEAD").unwrap_err();
    assert!(
        err.contains("tools/go_deps/fix.patch is a symlink"),
        "{err}"
    );
}

// Board #16: with the map a few commits old, a package whose BUILD file
// changed in between (a release version bump) was planned as if this change
// had changed it, and its dependents ran: mac-tools woke in 17 of 84 merge
// groups for that alone. scope_widening keeps such a package only when one of
// its targets reaches this change at the head.

/// A version bump to Wand's BUILD file, ahead of a Courier entry.
fn wand_version_bump() -> String {
    unit_build("wand-macos", "//apps/wand:wand_test") + "# version = \"1.2.4\"\n"
}

#[test]
fn a_build_file_changed_ahead_that_cannot_reach_the_change_is_left_out() {
    let (files, rev, units, why, map_commit, p) = plan_queue_entry_reaching(
        "scope-drop",
        &[],
        &[("apps/wand/BUILD", &wand_version_bump())],
        &[],
        None,
        // Nothing in apps/wand depends on apps/courier at the head.
        &Mock::reaching(&[]),
    );
    assert_eq!(files, v(&["apps/courier/Inbox.swift"]), "{why}");
    assert_eq!(rev, map_commit, "the map still answers, for its own commit");
    assert_eq!(units, vec!["courier-macos"], "{why}");
    assert_eq!(p.affected_packages, Some(v(&["//apps/courier:all"])));
    assert!(why.contains("leaves out 1 of them (apps/wand)"), "{why}");
}

/// A Courier entry behind a commit that made apps/g depend on Courier; a
/// test in apps/t reached apps/g already when the map was built, so it
/// reaches Courier now only through that new edge, which the map lacks.
fn new_edge_entry(tag: &str, reach: &Mock) -> (Vec<String>, Vec<String>, String) {
    let (files, _, units, why, _, _) = plan_queue_entry_reaching(
        tag,
        &[
            ("apps/g/BUILD", "filegroup(name = \"g\")\n"),
            ("apps/t/BUILD", &unit_build("t-tests", "//apps/t:t_test")),
        ],
        &[(
            "apps/g/BUILD",
            "filegroup(name = \"g\", srcs = [\"//apps/courier:Inbox.swift\"])\n",
        )],
        &[
            ("apps/g", &["//apps/t:t_test"]),
            ("apps/t", &["//apps/t:t_test"]),
        ],
        None,
        reach,
    );
    (files, units, why)
}

#[test]
fn a_build_file_changed_ahead_with_a_new_edge_to_the_change_is_kept() {
    let (files, units, why) =
        new_edge_entry("scope-keep", &Mock::reaching(&[("apps/g", "apps/courier")]));
    assert_eq!(
        files,
        v(&["apps/courier/Inbox.swift", "apps/g/BUILD"]),
        "{why}"
    );
    assert_eq!(units, vec!["courier-macos", "t-tests"], "{why}");
    assert!(
        why.contains(
            "has a target that depends on this change at the head, so it keeps them (apps/g)"
        ),
        "{why}"
    );
    // The proof that keeping apps/g is what plans apps/t's test: were it
    // left out (a query that wrongly said apps/g does not reach), the map
    // alone would miss it.
    let (_, units, why) = new_edge_entry("scope-keep-neg", &Mock::reaching(&[]));
    assert_eq!(units, vec!["courier-macos"], "{why}");
}

#[test]
fn a_failed_reaching_query_keeps_the_whole_widening() {
    let (files, _, units, why, _, _) = plan_queue_entry_reaching(
        "scope-fail",
        &[],
        &[("apps/wand/BUILD", &wand_version_bump())],
        &[],
        None,
        &Mock::failing(),
    );
    assert_eq!(
        files,
        v(&["apps/courier/Inbox.swift", "apps/wand/BUILD"]),
        "{why}"
    );
    assert_eq!(units, vec!["courier-macos", "wand-macos"], "{why}");
    assert!(
        why.contains("keeps every one of them, since which of them reach this change could not be told (simulated query error)"),
        "{why}"
    );
    // A runner that cannot ask at all (the trait's default) keeps it too.
    let (_, _, units, why, _, _) = plan_queue_entry_reaching(
        "scope-cannot",
        &[],
        &[("apps/wand/BUILD", &wand_version_bump())],
        &[],
        None,
        &Mock::new(&[]),
    );
    assert_eq!(units, vec!["courier-macos", "wand-macos"], "{why}");
}

#[test]
fn only_build_files_changed_ahead_that_load_and_use_nothing_changed_can_be_left_out() {
    let base = tree(&[
        ("apps/a/BUILD", ""),
        ("apps/gone/BUILD", ""),
        ("apps/m/BUILD", ""),
        ("apps/m/defs.bzl", ""),
        ("apps/u/BUILD", "load(\"//apps/m:defs.bzl\", \"x\")\n"),
    ]);
    let head = tree(&[
        ("apps/a/BUILD", "# bumped\n"),
        ("apps/m/BUILD", ""),
        ("apps/m/defs.bzl", "# changed\n"),
        (
            "apps/u/BUILD",
            "load(\"//apps/m:defs.bzl\", \"x\")\n# bumped\n",
        ),
    ]);
    let between = v(&[
        "apps/a/BUILD",
        "apps/gone/BUILD",
        "apps/m/defs.bzl",
        "apps/u/BUILD",
    ]);
    let (w, skipped, prunable) = widening_for_scoped(&between, &[base, head], None);
    assert_eq!(
        w,
        Widening::BuildFiles(v(&[
            "apps/a/BUILD",
            "apps/gone/BUILD",
            "apps/m/defs.bzl",
            "apps/u/BUILD"
        ]))
    );
    assert!(!skipped);
    // apps/u loads the changed macro (no query follows a load) and
    // apps/gone is not at the head to be asked about: both stay.
    assert_eq!(prunable, v(&["apps/a/BUILD"]));
    // Whatever is not a BuildFiles widening has nothing to leave out.
    let (w, _, prunable) = widening_for_scoped(&v(&["apps/a/BUILD", ".bazelignore"]), &[], None);
    assert!(matches!(w, Widening::Full(_)));
    assert!(prunable.is_empty());
}

#[test]
fn scope_widening_keeps_everything_it_cannot_vouch_for() {
    let d = tmp("scope-unit");
    for p in ["apps/a/BUILD", "apps/b/BUILD", "apps/own/BUILD"] {
        write(&d, p, "");
    }
    let root = d.to_str().unwrap();
    let files = v(&["apps/a/BUILD", "apps/b/BUILD", "apps/m/defs.bzl"]);
    let prunable = v(&["apps/a/BUILD", "apps/b/BUILD"]);
    let own = v(&["apps/own/x.go"]);
    // apps/b reaches the change; apps/a does not.
    let s = scope_widening(
        &Mock::reaching(&[("apps/b", "apps/own")]),
        root,
        files.clone(),
        &prunable,
        &own,
    );
    assert_eq!(
        s.files,
        v(&["apps/b/BUILD", "apps/m/defs.bzl"]),
        "{}",
        s.note
    );
    assert!(
        s.note.contains("leaves out 1 of them (apps/a)"),
        "{}",
        s.note
    );
    // The change's own .bzl or lockfile reaches by loads or hubs.
    for f in [
        "apps/own/defs.bzl",
        "apps/own/go.sum",
        "apps/own/pnpm-lock.yaml",
    ] {
        let s = scope_widening(
            &Mock::reaching(&[]),
            root,
            files.clone(),
            &prunable,
            &v(&[f]),
        );
        assert_eq!(s.files, files, "{f}");
        assert!(s.note.contains("bazel query does not follow"), "{}", s.note);
    }
    // Nothing to leave out: no query, no note.
    let s = scope_widening(&Mock::failing(), root, files.clone(), &[], &own);
    assert_eq!((s.files, s.note), (files.clone(), String::new()));
    // A query error or one that cannot be asked keeps them.
    for m in [Mock::failing(), Mock::new(&[])] {
        let s = scope_widening(&m, root, files.clone(), &prunable, &own);
        assert_eq!(s.files, files);
        assert!(s.note.contains("could not be told"), "{}", s.note);
    }
}

#[test]
fn reaching_query_shape() {
    let q = reaching_query(&v(&["apps/g", ""]), &v(&["apps/own"]));
    assert_eq!(
        q,
        "let w = set(//apps/g:* //:*) in $w intersect rdeps(deps($w), set(//apps/own:*))"
    );
}

#[test]
fn a_failed_reaching_query_is_logged_by_its_error_line() {
    let e = "bazel query 'let w = ...' failed: exit status 7: Loading: 73 packages loaded\n\
             ERROR: Evaluation of subquery \"deps($w)\" failed: no such target '@@x//:y'\n\
             INFO: Streaming build results to: https://example.invalid";
    assert_eq!(
        query_error_line(e),
        "ERROR: Evaluation of subquery \"deps($w)\" failed: no such target '@@x//:y'"
    );
    assert_eq!(
        query_error_line("simulated query error"),
        "simulated query error"
    );
    assert_eq!(query_error_line(&"x".repeat(400)).len(), 303);
}

#[test]
fn reaching_output_in_any_other_form_keeps_the_whole_widening() {
    let d = tmp("scope-printed");
    for p in ["apps/a/BUILD", "apps/b/BUILD", "apps/own/BUILD"] {
        write(&d, p, "");
    }
    let root = d.to_str().unwrap();
    let files = v(&["apps/a/BUILD", "apps/b/BUILD"]);
    let own = v(&["apps/own/x.go"]);
    // Labels as --consistent_labels prints them, or any line that is not
    // `//pkg:name`: an error, so nothing is left out.
    for out in [
        "@@//apps/b:b\n",
        "@//apps/b:b\n",
        "//apps/b:b\n@@//apps/a:a\n",
        "apps/b\n",
        "//apps/b\n",
        "INFO: something\n",
    ] {
        let s = scope_widening(&Mock::printing(out), root, files.clone(), &files, &own);
        assert_eq!(s.files, files, "{out:?}: {}", s.note);
        assert!(
            s.note.contains("could not be told") && s.note.contains("not a main-repository label"),
            "{out:?}: {}",
            s.note
        );
    }
    // Plain labels are read by package: apps/b reaches, apps/a is left out.
    let s = scope_widening(
        &Mock::printing("//apps/b:b\n//apps/b:c\n\n"),
        root,
        files.clone(),
        &files,
        &own,
    );
    assert_eq!(s.files, v(&["apps/b/BUILD"]), "{}", s.note);
    // Nothing printed: nothing reaches, both are left out.
    let s = scope_widening(&Mock::printing(""), root, files.clone(), &files, &own);
    assert!(s.files.is_empty(), "{}", s.note);
    assert_eq!(
        crate::query::reaching_packages("//:root\n//a/b:c\n"),
        Ok(v(&["", "a/b"]))
    );
}

// ---------------------------------------------------------------------------
// tools/ classes: graph-scoped packages, runtime wrappers and docs (#6840).
// ---------------------------------------------------------------------------

/// A repository with the tools/ files #6840 changed: the tools/ root package
/// (an exports_files entry), the Bazelisk wrapper tools/bazel, and the inert
/// tools/worktree package. Units: one Linux unit whose test reaches //tools,
/// one that nothing changed reaches, and a macOS unit.
fn tools_repo(tag: &str, tools_build: &str) -> PathBuf {
    let d = tmp(tag);
    write(&d, "BUILD", "");
    write(&d, "tools/BUILD", tools_build);
    write(
        &d,
        "tools/bazel",
        "#!/usr/bin/env bash\nexec \"$BAZEL_REAL\" \"$@\"\n",
    );
    write(
        &d,
        "tools/worktree/BUILD",
        "rust_library(name = \"worktree_lib\")\n",
    );
    write(&d, "tools/worktree/README.md", "# worktree\n");
    write(&d, "tools/worktree/bazel_wrapper_test.sh", "#!/bin/sh\n");
    write(&d, "tools/worktree/src/lib.rs", "pub fn f() {}\n");
    write(&d, "tools/remote/BUILD", "rust_binary(name = \"setup\")\n");
    write(&d, "tools/platforms/BUILD", "platform(name = \"linux\")\n");
    write(
        &d,
        "packages/sdk/BUILD",
        r#"pipeline_unit(name = "sdk", tier = "L1", persona = "backend", runner = "ubuntu-26.04", test_targets = [":sdk_test"])"#,
    );
    write(
        &d,
        "apps/x/BUILD",
        r#"pipeline_unit(name = "x", tier = "L1", persona = "backend", runner = "ubuntu-26.04", test_targets = [":x_test"])"#,
    );
    write(
        &d,
        "apps/desktop/code/macos/BUILD",
        r#"pipeline_unit(name = "code-macos", tier = "L1", persona = "frontend", runner = "xcode-27", test_targets = [":mac_test"])"#,
    );
    d
}

const TOOLS_BUILD_6840: &str = r#"load("@rules_rust//rust:defs.bzl", "rust_binary")

package(default_visibility = ["//:__subpackages__"])

exports_files(["workspace-status.sh", "bazel"])

rust_binary(name = "workspace-status", srcs = ["src/workspace_status/main.rs"])
"#;

fn tools_runner() -> Mock {
    Mock::new(&[
        ("//tools:all", &["//packages/sdk:sdk_test"]),
        ("//tools/worktree:all", &["//tools/worktree:worktree_test"]),
    ])
}

const PR_6840_FILES: &[&str] = &[
    "tools/BUILD",
    "tools/bazel",
    "tools/worktree/BUILD",
    "tools/worktree/README.md",
    "tools/worktree/bazel_wrapper_test.sh",
    "tools/worktree/src/lib.rs",
];

#[test]
fn pr_6840_tools_change_runs_only_what_the_graph_reaches() {
    let d = tools_repo("tools-6840", TOOLS_BUILD_6840);
    let runner = tools_runner();
    let p = Engine::new(d.to_str().unwrap(), &runner)
        .compute_plan(v(PR_6840_FILES), "main", "HEAD")
        .unwrap();
    assert!(!p.is_global_impact, "{}", p.sweep_reason);
    let names: Vec<&str> = p.matrix.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, vec!["sdk"], "{p:?}");
    assert_eq!(
        p.affected_packages,
        Some(v(&["//tools/worktree:all", "//tools:all"]))
    );
}

#[test]
fn tools_bazel_alone_is_not_global_and_runs_what_rdeps_finds_for_its_package() {
    let d = tools_repo("tools-bazel", TOOLS_BUILD_6840);
    let root = d.to_str().unwrap();
    assert_eq!(
        check_global_impact_in(root, &v(&["tools/bazel"])),
        (false, String::new())
    );
    assert_eq!(
        check_global_impact(&v(&["tools/bazel"])),
        (false, String::new())
    );
    // It maps to //tools like any file, so the tests that use it as data
    // (the wrapper's own test) are what the units come from.
    let runner = tools_runner();
    let p = Engine::new(root, &runner)
        .compute_plan(v(&["tools/bazel"]), "main", "HEAD")
        .unwrap();
    assert!(!p.is_global_impact, "{}", p.sweep_reason);
    assert_eq!(p.affected_packages, Some(v(&["//tools:all"])));
    assert_eq!(p.targets, Some(v(&["//packages/sdk:sdk_test"])));
    let names: Vec<&str> = p.matrix.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, vec!["sdk"], "{p:?}");
    // And with nothing depending on //tools, nothing runs.
    let none = Mock::new(&[]);
    let p = Engine::new(root, &none)
        .compute_plan(v(&["tools/bazel"]), "main", "HEAD")
        .unwrap();
    assert!(!p.is_global_impact, "{}", p.sweep_reason);
    assert!(p.matrix.is_empty(), "{p:?}");
}

#[test]
fn tools_classes_global_impact() {
    let d = tools_repo("tools-classes", TOOLS_BUILD_6840);
    write(&d, "tools/crates/BUILD", "rust_binary(name = \"lock\")\n");
    let root = d.to_str().unwrap();
    let core = |f: &str| (true, format!("core toolchain directory changed: {f}"));
    let not = (false, String::new());
    let cases: Vec<(Vec<&str>, (bool, String))> = vec![
        // #6840's own files: a graph-scoped BUILD, a runtime wrapper, an
        // inert tool and its docs.
        (PR_6840_FILES.to_vec(), not.clone()),
        // Genuinely global entries stay global.
        (vec!["tools/preset.bazelrc"], core("tools/preset.bazelrc")),
        (vec!["tools/java17.bazelrc"], core("tools/java17.bazelrc")),
        (vec!["tools/remote.bazelrc"], core("tools/remote.bazelrc")),
        (vec!["tools/downloader.cfg"], core("tools/downloader.cfg")),
        (
            vec!["tools/workspace-status.sh"],
            core("tools/workspace-status.sh"),
        ),
        (vec!["tools/tools.lock.json"], core("tools/tools.lock.json")),
        (vec!["tools/platforms/BUILD"], core("tools/platforms/BUILD")),
        (
            vec!["tools/toolchains/BUILD"],
            core("tools/toolchains/BUILD"),
        ),
        (vec!["tools/go_deps/x.patch"], core("tools/go_deps/x.patch")),
        (vec!["tools/rules_rs/x"], core("tools/rules_rs/x")),
        (vec!["tools/android_ndk/x"], core("tools/android_ndk/x")),
        (vec!["tools/android_sdk/x"], core("tools/android_sdk/x")),
        (vec!["tools/testinfra/x"], core("tools/testinfra/x")),
        (vec!["tools/apple/x"], core("tools/apple/x")),
        (vec!["tools/crates/hub/x"], core("tools/crates/hub/x")),
        (
            vec!["tools/crates/hub/Cargo.toml"],
            core("tools/crates/hub/Cargo.toml"),
        ),
        // A .bzl file: rdeps follows no load edge. A macro-only package and
        // a .bzl inside a graph-scoped directory alike.
        (vec!["tools/pytest/defs.bzl"], core("tools/pytest/defs.bzl")),
        (vec!["tools/remote/defs.bzl"], core("tools/remote/defs.bzl")),
        (vec!["tools/crates/defs.bzl"], core("tools/crates/defs.bzl")),
        // An unlisted tools/ entry: unknown is global.
        (vec!["tools/newdir/x"], core("tools/newdir/x")),
        (vec!["tools/newfile"], core("tools/newfile")),
        // Docs mixed with code no longer force a sweep.
        (vec!["tools/README.md", "apps/x.go"], not.clone()),
        (
            vec!["tools/OWNERS.yaml", "tools/catalog-info.yaml"],
            not.clone(),
        ),
        (vec!["tools/toolchains/README.md"], not.clone()),
        // Graph-scoped, non-.bzl files.
        (
            vec!["tools/crates/src/lock.rs", "tools/crates/BUILD"],
            not.clone(),
        ),
        (
            vec!["tools/remote/BUILD", "tools/remote/src/main.rs"],
            not.clone(),
        ),
        (
            vec!["tools/package.json", "tools/src/workspace_status/lib.rs"],
            not.clone(),
        ),
    ];
    for (files, want) in cases {
        assert_eq!(check_global_impact_in(root, &v(&files)), want, "{files:?}");
    }
    // Every graph-scoped entry: a source file in it is not global, a .bzl
    // file in it is.
    for e in GRAPH_SCOPED_TOOLS {
        let (src, bzl) = match e.strip_suffix('/') {
            Some(dir) => (format!("tools/{dir}/x.rs"), format!("tools/{dir}/x.bzl")),
            None => (format!("tools/{e}"), String::new()),
        };
        if src != "tools/BUILD" {
            assert_eq!(check_global_impact(&v(&[&src])), not, "{src}");
        }
        if !bzl.is_empty() {
            assert_eq!(check_global_impact(&v(&[&bzl])), core(&bzl), "{bzl}");
        }
    }
    for w in RUNTIME_WRAPPERS {
        let f = format!("tools/{w}");
        assert_eq!(check_global_impact(&v(&[&f])), not, "{f}");
    }
}

#[test]
fn a_graph_scoped_build_file_that_declares_a_toolchain_or_platform_is_global() {
    for (tag, content) in [
        (
            "tc",
            "toolchain(name = \"t\", toolchain = \":x\", toolchain_type = \":y\")\n",
        ),
        ("go-tc", "go_toolchain(name = \"t\")\n"),
        ("tc-type", "toolchain_type(name = \"y\")\n"),
        (
            "platform",
            "platform(name = \"p\", constraint_values = [])\n",
        ),
        (
            "constraint",
            "constraint_value(name = \"c\", constraint_setting = \":s\")\n",
        ),
    ] {
        let d = tools_repo(&format!("tools-decl-{tag}"), content);
        let root = d.to_str().unwrap();
        let (global, reason) = check_global_impact_in(root, &v(&["tools/BUILD"]));
        assert!(global, "{tag}");
        assert_eq!(
            reason,
            "core toolchain directory changed: tools/BUILD (it declares a toolchain or platform)",
            "{tag}"
        );
        let runner = tools_runner();
        let p = Engine::new(root, &runner)
            .compute_plan(v(PR_6840_FILES), "main", "HEAD")
            .unwrap();
        assert!(p.is_global_impact, "{tag}");
        assert_eq!(p.matrix.len(), 3, "{tag}: every unit");
    }
    // Through a main-repository macro it loads, by any spelling of the label.
    for (tag, load) in [
        ("abs", "//rules/tc:defs.bzl"),
        ("at", "@//rules/tc:defs.bzl"),
        ("self", "@vitruvian_core//rules/tc:defs.bzl"),
    ] {
        let d = tools_repo(
            &format!("tools-macro-{tag}"),
            &format!("load(\"{load}\", \"rust_tc\")\n\nrust_tc(name = \"t\")\n"),
        );
        write(&d, "MODULE.bazel", "module(name = \"vitruvian_core\")\n");
        write(&d, "rules/tc/BUILD", "");
        write(&d, "rules/tc/defs.bzl", "load(\":impl.bzl\", \"x\")\n");
        write(
            &d,
            "rules/tc/impl.bzl",
            "def x():\n    native.toolchain(name = \"t\")\n",
        );
        let (global, reason) = check_global_impact_in(d.to_str().unwrap(), &v(&["tools/BUILD"]));
        assert!(global, "{tag}");
        assert_eq!(
            reason,
            "core toolchain directory changed: tools/BUILD (rules/tc/impl.bzl, which it loads, declares a toolchain or platform)",
            "{tag}"
        );
    }
    // An external macro is not read; a main-repository one that cannot be
    // read, or a BUILD file that cannot (deleted), is global.
    let d = tools_repo(
        "tools-macro-external",
        "load(\"@rules_rust//rust:defs.bzl\", \"rust_binary\")\nload(\"@npm//:defs.bzl\", \"x\")\n",
    );
    assert_eq!(
        check_global_impact_in(d.to_str().unwrap(), &v(&["tools/BUILD"])),
        (false, String::new())
    );
    let d = tools_repo(
        "tools-macro-missing",
        "load(\"//nowhere:defs.bzl\", \"x\")\n",
    );
    assert!(check_global_impact_in(d.to_str().unwrap(), &v(&["tools/BUILD"])).0);
    let d = tools_repo("tools-build-gone", "");
    assert_eq!(
        check_global_impact_in(d.to_str().unwrap(), &v(&["tools/dupcheck/BUILD"])),
        (
            true,
            "core toolchain directory changed: tools/dupcheck/BUILD (it could not be read, so it may declare a toolchain or platform)".to_string()
        )
    );
    // Path-only, a graph-scoped BUILD file is global: its content is unknown.
    assert!(check_global_impact(&v(&["tools/BUILD"])).0);
    assert!(check_global_impact(&v(&["tools/remote/BUILD"])).0);
}

#[test]
fn owners_yaml_is_a_docs_file() {
    assert!(is_docs_only(&v(&["tools/OWNERS.yaml"])));
    assert!(!is_docs_only(&v(&[
        "tools/OWNERS.yaml",
        "tools/remote/src/main.rs"
    ])));
}

// QA review of #6852: probes of the graph-scoped tools/ rule.

#[test]
fn qa_6852_a_global_change_still_selects_every_unit() {
    let d = tools_repo("qa-6852-global", TOOLS_BUILD_6840);
    write(&d, "MODULE.bazel", "module(name = \"vitruvian_core\")\n");
    write(&d, "tools/preset.bazelrc", "common --x\n");
    write(&d, "tools/toolchains/BUILD", "toolchain(name = \"t\")\n");
    let root = d.to_str().unwrap();
    for files in [
        vec!["MODULE.bazel"],
        vec!["tools/preset.bazelrc"],
        vec!["tools/toolchains/BUILD"],
        // Graph-scoped and docs files beside it do not hide it.
        vec![
            "tools/remote/src/main.rs",
            "tools/README.md",
            "tools/bazel",
            "tools/preset.bazelrc",
        ],
    ] {
        let runner = tools_runner();
        let p = Engine::new(root, &runner)
            .compute_plan(v(&files), "main", "HEAD")
            .unwrap();
        assert!(p.is_global_impact, "{files:?}: {p:?}");
        assert_eq!(
            p.matrix.len(),
            3,
            "{files:?}: every unit, the macOS one too"
        );
    }
}

#[test]
fn qa_6852_a_moved_build_file_is_judged_at_both_ends() {
    // The planner diffs with --no-renames, so a move is a delete and an add.
    let d = tools_repo("qa-6852-move", TOOLS_BUILD_6840);
    fs::remove_file(d.join("tools/platforms/BUILD")).unwrap();
    write(
        &d,
        "tools/remote/platforms/BUILD",
        "filegroup(name = \"p\")\n",
    );
    let root = d.to_str().unwrap();
    // Out of a global package: the deleted end is global by its path.
    let (global, reason) = check_global_impact_in(
        root,
        &v(&["tools/remote/platforms/BUILD", "tools/platforms/BUILD"]),
    );
    assert!(global);
    assert_eq!(
        reason,
        "core toolchain directory changed: tools/platforms/BUILD"
    );
    // Within a graph-scoped package: the deleted end cannot be read.
    assert!(
        check_global_impact_in(
            root,
            &v(&["tools/remote/platforms/BUILD", "tools/remote/gone/BUILD"])
        )
        .0
    );
    // The added end alone declares nothing: graph-scoped.
    assert_eq!(
        check_global_impact_in(root, &v(&["tools/remote/platforms/BUILD"])),
        (false, String::new())
    );
}

#[test]
fn qa_6852_an_unchanged_macro_that_declares_a_platform_keeps_its_build_file_global() {
    let d = tools_repo("qa-6852-samepkg", TOOLS_BUILD_6840);
    write(
        &d,
        "tools/remote/BUILD",
        "load(\":defs.bzl\", \"tc\")\n\ntc(name = \"t\")\n",
    );
    write(
        &d,
        "tools/remote/defs.bzl",
        "load(\"//tools/remote:internal/impl.bzl\", \"x\")\n\ndef tc(name):\n    x(name)\n",
    );
    write(
        &d,
        "tools/remote/internal/impl.bzl",
        "def x(name):\n    native.platform(name = name)\n",
    );
    let root = d.to_str().unwrap();
    // Only the BUILD file changed; the macro two loads away declares.
    let (global, reason) = check_global_impact_in(root, &v(&["tools/remote/BUILD"]));
    assert!(global);
    assert!(
        reason.contains("tools/remote/internal/impl.bzl, which it loads,"),
        "{reason}"
    );
    // A load cycle with no declaration ends, and is not global.
    write(&d, "tools/remote/BUILD", "load(\":a.bzl\", \"a\")\n");
    write(&d, "tools/remote/a.bzl", "load(\":b.bzl\", \"b\")\n");
    write(&d, "tools/remote/b.bzl", "load(\":a.bzl\", \"a\")\n");
    assert_eq!(
        check_global_impact_in(root, &v(&["tools/remote/BUILD"])),
        (false, String::new())
    );
}

#[test]
fn only_markdown_and_metadata_skip_the_global_check_in_tools() {
    // An unknown data file in a global directory stays global: only Markdown
    // and the DOCS_NAMES files are skipped (QA #13).
    let core = |f: &str| (true, format!("core toolchain directory changed: {f}"));
    for f in [
        "tools/toolchains/x.txt",
        "tools/platforms/x.png",
        "tools/apple/x.svg",
        "tools/go_deps/x.jpg",
        "tools/testinfra/x.jpeg",
        "tools/newdir/notes.txt",
    ] {
        assert_eq!(check_global_impact(&v(&[f])), core(f), "{f}");
    }
    for f in [
        "tools/toolchains/README.md",
        "tools/apple/notes.md",
        "tools/OWNERS.yaml",
        "tools/platforms/OWNERS",
        "tools/catalog-info.yaml",
        "tools/testinfra/CODEOWNERS",
        // Graph-scoped: a data file there reaches what rdeps finds.
        "tools/dupcheck/allow.txt",
    ] {
        assert_eq!(check_global_impact(&v(&[f])), (false, String::new()), "{f}");
    }
}

#[test]
fn repo_bazel_and_bazelignore_are_global() {
    for f in ["REPO.bazel", ".bazelignore", "./REPO.bazel"] {
        let clean = f.trim_start_matches("./");
        assert_eq!(
            check_global_impact(&v(&[f])),
            (
                true,
                format!("root build/toolchain config changed: {clean}")
            ),
            "{f}"
        );
    }
    // Only at the root: a nested one is an ordinary file.
    assert!(!check_global_impact(&v(&["apps/x/REPO.bazel"])).0);
}

#[test]
fn a_txt_is_docs_only_under_docs_or_as_a_license() {
    // The tests of the other docs-only gates have the same lists, so the three
    // cannot drift: tools/ci/src/relevant_paths/tests.rs and
    // tools/ci/src/affected_targets/cli_test.rs.
    for f in [
        "tools/agent-app/workflow-allowlist.txt",
        "tools/dupcheck/allow.txt",
        "catalog/public-key.txt",
        "apps/mcp/vitruvian-slack-mcp/version.txt",
        "tools/license/ignore-globs.txt",
        "apps/x/kt_license_header.txt",
        "notes.txt",
    ] {
        assert!(!is_docs_only(&v(&[f, "docs/guide.md"])), "{f}");
    }
    for f in [
        "docs/notes.txt",
        "LICENSE.txt",
        "apps/x/font/OFL.txt",
        "apps/x/fonts/OFL-IBMPlexSans.txt",
        "apps/x/osd_fonts/LICENSE-GPL3.txt",
    ] {
        assert!(is_docs_only(&v(&[f])), "{f}");
    }
}

#[test]
fn a_pip_lock_is_never_docs() {
    for f in [
        "requirements/all.txt",
        "requirements/runtime.txt",
        "requirements.txt",
        "apps/py/requirements_lock.txt",
        "apps/py/requirements-dev.txt",
        "docs/requirements.txt",
    ] {
        assert!(is_pip_lock(f), "{f}");
        assert!(!is_docs_only(&v(&[f])), "{f}");
        assert!(!is_docs_only(&v(&[f, "docs/guide.md"])), "{f}");
    }
    for f in [
        "notes.txt",
        "docs/x.txt",
        "requirements/all.in",
        "tools/dupcheck/allow.txt",
    ] {
        assert!(!is_pip_lock(f), "{f}");
    }
    // Like the other lockfiles: a dependency update.
    assert_eq!(
        classify_persona_and_operation(&v(&["requirements/all.txt"]), false, false).1,
        Operation::DepUpdate
    );
    // The plan goes on to the graph instead of stopping as docs-only.
    let d = tmp("pip-lock");
    write(&d, "BUILD", "");
    write(
        &d,
        "requirements/BUILD",
        "pip_compile(name = \"requirements.all\")\n",
    );
    write(&d, "requirements/all.txt", "x==1\n");
    write(
        &d,
        "apps/py/BUILD",
        r#"pipeline_unit(name = "py", tier = "L1", persona = "backend", runner = "ubuntu-26.04", test_targets = [":py_test"])"#,
    );
    let runner = Mock::new(&[("//requirements:all", &["//apps/py:py_test"])]);
    let p = Engine::new(d.to_str().unwrap(), &runner)
        .compute_plan(v(&["requirements/all.txt"]), "main", "HEAD")
        .unwrap();
    assert!(!p.is_docs_only);
    assert_eq!(p.affected_packages, Some(v(&["//requirements:all"])));
    let names: Vec<&str> = p.matrix.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, vec!["py"], "{p:?}");
}

// --- per-file selection --------------------------------------------------------

/// A suite with a Mac and an Android unit, and a catalog package whose files
/// they read one by one: the Mac app reads catalog/src, the Android app the
/// update feed, and no unit reads tools.json (the catalog's own test does).
fn per_file_map(per_file: bool) -> RdepsMap {
    let mut tests = BTreeMap::new();
    tests.insert(
        "suite/android".to_string(),
        v(&["//suite/android:android_test"]),
    );
    tests.insert(
        "suite/core".to_string(),
        v(&[
            "//suite/android:android_test",
            "//suite/desktop:desktop_test",
        ]),
    );
    tests.insert(
        "suite/desktop".to_string(),
        v(&["//suite/desktop:desktop_test"]),
    );
    tests.insert(
        "catalog".to_string(),
        v(&["//catalog:catalog_test", "//suite/android:android_test"]),
    );
    let mut up = BTreeMap::new();
    up.insert(
        "suite-macos".to_string(),
        v(&["catalog", "suite/core", "suite/desktop"]),
    );
    up.insert(
        "suite-android".to_string(),
        v(&["catalog", "suite/android", "suite/core"]),
    );
    let mut uf = BTreeMap::new();
    uf.insert(
        "suite-macos".to_string(),
        v(&[
            "catalog/src/lib.rs",
            "suite/core/lib.rs",
            "suite/desktop/main.swift",
        ]),
    );
    uf.insert(
        "suite-android".to_string(),
        v(&[
            "catalog/android/feed.json",
            "suite/android/Main.kt",
            "suite/core/lib.rs",
        ]),
    );
    RdepsMap {
        schema: RDEPS_MAP_SCHEMA,
        commit: "abc".into(),
        packages: Some(v(&[
            "catalog",
            "suite",
            "suite/android",
            "suite/core",
            "suite/desktop",
        ])),
        tests: Some(tests),
        unit_packages: if per_file {
            Some(up)
        } else {
            // A map from before per-file selection: macOS units only.
            Some(up.into_iter().filter(|(k, _)| k == "suite-macos").collect())
        },
        files: if per_file {
            Some(v(&[
                "catalog/android/feed.json",
                "catalog/src/lib.rs",
                "catalog/tools.json",
                "suite/android/Main.kt",
                "suite/android/Unused.kt",
                "suite/core/lib.rs",
                "suite/desktop/main.swift",
            ]))
        } else {
            None
        },
        unit_files: if per_file { Some(uf) } else { None },
        go_deps_reach: None,
    }
}

fn per_file_plan(m: RdepsMap, files: &[&str]) -> Plan {
    let d = tmp(&format!("perfile-{}", files.join("+").replace('/', "_")));
    write(&d, "suite/BUILD", SUITE_BUILD);
    for pkg in ["suite/android", "suite/core", "suite/desktop", "catalog"] {
        write(&d, &format!("{pkg}/BUILD"), "");
    }
    let failing = Mock::failing();
    let mut e = Engine::new(d.to_str().unwrap(), &failing);
    e.rdeps_map = Some(m);
    let p = e.compute_plan(v(files), "abc", "HEAD").unwrap();
    assert_eq!(p.plan_source, PLAN_SOURCE_MAP);
    p
}

fn per_file_units(m: RdepsMap, files: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = per_file_plan(m, files)
        .matrix
        .into_iter()
        .map(|m| m.name)
        .collect();
    names.sort();
    names
}

#[test]
fn a_changed_source_file_wakes_only_the_units_that_read_it() {
    // The per-package rule: tools.json is in the catalog package, which
    // both units reach, so a catalog bump woke both.
    assert_eq!(
        per_file_units(per_file_map(false), &["catalog/tools.json"]),
        v(&["suite-android", "suite-macos"])
    );
    // Per file: neither reads it.
    assert!(per_file_units(per_file_map(true), &["catalog/tools.json"]).is_empty());
    // Each wakes for the file it does read.
    assert_eq!(
        per_file_units(per_file_map(true), &["catalog/src/lib.rs"]),
        v(&["suite-macos"])
    );
    assert_eq!(
        per_file_units(per_file_map(true), &["catalog/android/feed.json"]),
        v(&["suite-android"])
    );
    assert_eq!(
        per_file_units(per_file_map(true), &["suite/core/lib.rs"]),
        v(&["suite-android", "suite-macos"])
    );
    // A file in a unit's own package that its targets do not read.
    assert!(per_file_units(per_file_map(true), &["suite/android/Unused.kt"]).is_empty());
}

#[test]
fn build_files_new_files_and_unknown_files_keep_the_per_package_rule() {
    // A BUILD file can change any target in its package.
    assert_eq!(
        per_file_units(per_file_map(true), &["catalog/BUILD"]),
        v(&["suite-android", "suite-macos"])
    );
    // The BUILD file that declares the units wakes them, though no target of
    // theirs depends on it: it is their own package.
    assert_eq!(
        per_file_units(per_file_map(true), &["suite/BUILD"]),
        v(&["suite-android", "suite-macos"])
    );
    // A file the map does not know is new since the base, or no target names
    // it: a glob may pick it up, so it wakes what reaches its package.
    assert_eq!(
        per_file_units(per_file_map(true), &["catalog/new.json"]),
        v(&["suite-android", "suite-macos"])
    );
    // A new file in a unit's own package wakes it, as before.
    assert_eq!(
        per_file_units(per_file_map(true), &["suite/android/New.kt"]),
        v(&["suite-android"])
    );
    // Mixed: the per-file part wakes no one, the per-package part wakes the
    // unit whose own package it is.
    assert_eq!(
        per_file_units(
            per_file_map(true),
            &["catalog/tools.json", "suite/android/New.kt"]
        ),
        v(&["suite-android"])
    );
}

#[test]
fn a_unit_the_map_does_not_describe_keeps_the_per_package_rule() {
    let mut m = per_file_map(true);
    m.unit_files.as_mut().unwrap().remove("suite-android");
    // suite-macos goes per file and sleeps; suite-android, unknown to the
    // map, wakes by the per-package rule (the catalog's tests list its test).
    assert_eq!(
        per_file_units(m, &["catalog/tools.json"]),
        v(&["suite-android"])
    );
}

#[test]
fn per_file_selection_leaves_the_build_test_targets_per_package() {
    // build-test reads targets and affected_packages; they do not change.
    for per_file in [false, true] {
        let p = per_file_plan(per_file_map(per_file), &["catalog/tools.json"]);
        assert_eq!(
            p.targets,
            Some(v(&[
                "//catalog:catalog_test",
                "//suite/android:android_test"
            ]))
        );
        assert_eq!(p.affected_packages, Some(v(&["//catalog:all"])));
    }
}

#[test]
fn split_change_sorts_each_file() {
    let d = tmp("split");
    for pkg in ["a", "a/b", "tools/x"] {
        write(&d, &format!("{pkg}/BUILD"), "");
    }
    let known: std::collections::HashSet<&str> = ["a/f.txt", "a/b/g.rs", "a/BUILD", "a/rules.bzl"]
        .into_iter()
        .collect();
    let s = split_change(
        d.to_str().unwrap(),
        &v(&[
            "a/f.txt",
            "./a/b/g.rs",
            "a/BUILD",
            "a/rules.bzl",
            "a/new.txt",
            "tools/x/y.sh",
        ]),
        &v(&[
            "//a/b:all",
            "//a:all",
            "//tools/x:all",
            "//toolchain/users:all",
        ]),
        &known,
    );
    let files: std::collections::BTreeSet<&str> = s.files.iter().map(|f| f.as_str()).collect();
    let pkgs: std::collections::BTreeSet<&str> = s.packages.iter().map(|p| p.as_str()).collect();
    // Known source files go per file; BUILD and .bzl files, a new file and
    // an unknown one go per package, and so does a package the gates added.
    assert_eq!(files, ["a/b/g.rs", "a/f.txt"].into_iter().collect());
    assert_eq!(
        pkgs,
        ["a", "toolchain/users", "tools/x"].into_iter().collect()
    );
}

#[test]
fn compute_unit_reach_records_packages_and_source_files() {
    let e = edges(&[
        ("//app:test", &["//app:main.rs", "//lib:lib", "@crates//:x"]),
        ("//lib:lib", &["//lib:lib.rs", "//lib:gen_out"]),
        ("@crates//:x", &["//third_party/x:data.txt"]),
        ("//app:main.rs", &[]),
        ("//lib:lib.rs", &[]),
        ("//lib:gen_out", &[]),
        ("//third_party/x:data.txt", &[]),
    ]);
    let mut roots = BTreeMap::new();
    roots.insert("app-unit".to_string(), v(&["//app:test"]));
    roots.insert("ghost".to_string(), v(&["//gone:test"]));
    // lib:gen_out is generated, so it is no source file.
    let files: std::collections::HashSet<String> =
        ["app/main.rs", "lib/lib.rs", "third_party/x/data.txt"]
            .iter()
            .map(|s| s.to_string())
            .collect();
    let (pkgs, srcs) = compute_unit_reach(&roots, &e, &files);
    assert_eq!(
        pkgs.get("app-unit"),
        Some(&v(&["app", "lib", "third_party/x"]))
    );
    assert_eq!(
        srcs.get("app-unit"),
        Some(&v(&["app/main.rs", "lib/lib.rs", "third_party/x/data.txt"]))
    );
    assert!(!pkgs.contains_key("ghost") && !srcs.contains_key("ghost"));
}

#[test]
fn label_paths_and_home_tests() {
    assert_eq!(label_path("//a/b:c/d.txt"), "a/b/c/d.txt");
    assert_eq!(label_path("//:x"), "x");
    let tests = v(&[
        "//apps/x:t",
        "//apps/x/sub:t2",
        "//apps/xy:t3",
        "//other:t4",
    ]);
    assert_eq!(
        crate::query::home_tests(&v(&["apps/x"]), &tests),
        v(&["//apps/x:t", "//apps/x/sub:t2"])
    );
    // The root package is no home: every test is under it.
    assert!(crate::query::home_tests(&v(&[""]), &tests).is_empty());
}

#[test]
fn per_file_fields_survive_a_round_trip() {
    let d = tmp("perfile-roundtrip");
    let p = d.join("map.json");
    let m0 = per_file_map(true);
    fs::write(&p, unitfile::gocompat::json::marshal(&m0)).unwrap();
    let m = load_rdeps_map(p.to_str().unwrap(), "abc").unwrap().unwrap();
    assert_eq!(m.files, m0.files);
    assert_eq!(m.unit_files, m0.unit_files);
    assert_eq!(m.unit_packages, m0.unit_packages);
}
