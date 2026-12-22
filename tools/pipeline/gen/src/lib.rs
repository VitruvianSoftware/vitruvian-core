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

//! //tools/pipeline/gen in Rust: reads pipeline_unit() declarations (or
//! `.pipeline.json` files with --units-dir) and writes the presubmit
//! workflow, the dynamic matrix, the units as JSON, or their dependency
//! order. Output, messages and exit codes match the Go tool (`:gen-go`)
//! byte for byte; the parity test holds it to that.

pub mod actionpins;
pub mod dag;
pub mod flags;
pub mod gostr;
pub mod matrix;
pub mod render;
pub mod unit;
pub mod unitfile;

use std::io::Write;

use unit::{Unit, SCHEMA_VERSION};

/// Go's `unitOf`: a BUILD-file declaration as a generator unit.
pub fn unit_of(u: unitfile::Unit) -> Unit {
    Unit {
        schema: SCHEMA_VERSION,
        concurrency_group: format!("pipeline-{}", u.name),
        name: u.name,
        package: u.package,
        test_targets: Some(u.test_targets),
        tier: u.tier,
        runner: u.runner,
        persona: u.persona,
        timeout_minutes: u.timeout_minutes,
        depends_on: u.depends_on,
        needs_emulator: u.needs_emulator,
        emulator_system_image: u.emulator_system_image,
        artifacts: u.artifacts,
        env: u.env,
        build_flags: u.build_flags,
        go_module_cache: u.go_module_cache,
        tags: Vec::new(),
    }
}

/// Go's `parseUnitsFromBuildContent`.
pub fn parse_units_from_build_content(content: &str, pkg: &str) -> Result<Vec<Unit>, Vec<u8>> {
    Ok(unitfile::parse(content.as_bytes(), pkg)?
        .into_iter()
        .map(unit_of)
        .collect())
}

/// How a run ends: the exit code after everything has been written.
struct Out<'a> {
    stdout: &'a mut dyn Write,
    stderr: &'a mut dyn Write,
}

impl Out<'_> {
    fn fail(&mut self, m: &[u8]) -> i32 {
        let _ = self.stderr.write_all(m);
        let _ = self.stderr.write_all(b"\n");
        1
    }
    /// What the Go runtime printed for an unrecovered panic; exit 2.
    fn panic(&mut self, m: &str) -> i32 {
        let _ = write!(
            self.stderr,
            "panic: {m}\n\ngoroutine 1 [running]:\nmain.main()\n"
        );
        2
    }
}

fn units_from_dir(units_dir: &str) -> Result<Vec<Unit>, String> {
    let mut files = unit::find_unit_files(units_dir);
    if files.is_empty() {
        // Try reading JSON files directly in dir.
        if let Some(names) = gostr::read_dir_names(units_dir) {
            for n in names {
                if n.ends_with(".json") {
                    files.push(gostr::join(units_dir, &n));
                }
            }
        }
    }
    unit::load_units(&files).map_err(|e| format!("failed to load units from {units_dir}: {e}"))
}

/// The whole program. `argv0` is only used in the usage text.
pub fn run(argv0: &str, args: &[String], stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32 {
    let mut o = Out { stdout, stderr };
    let f = match flags::parse(args) {
        Ok(f) => f,
        Err(flags::FlagError::Help) => {
            let _ = o.stderr.write_all(flags::usage(argv0).as_bytes());
            return 0;
        }
        Err(flags::FlagError::Bad(m)) => {
            let _ = writeln!(o.stderr, "{m}");
            let _ = o.stderr.write_all(flags::usage(argv0).as_bytes());
            return 2;
        }
    };

    let mut repo_root = f.repo_root.clone();
    if repo_root.is_empty() {
        match std::env::var("BUILD_WORKSPACE_DIRECTORY") {
            Ok(ws) if !ws.is_empty() => repo_root = ws,
            _ => match gostr::getwd() {
                Ok(wd) => repo_root = wd,
                Err(e) => {
                    return o.fail(
                        format!(
                            "failed to get current working directory: {}",
                            gostr::errno_text(&e)
                        )
                        .as_bytes(),
                    )
                }
            },
        }
    }

    let units = if !f.units_dir.is_empty() {
        let mut d = f.units_dir.clone();
        if !gostr::is_abs(&d) {
            d = gostr::join(&repo_root, &d);
        }
        match units_from_dir(&d) {
            Ok(u) => u,
            Err(e) => return o.fail(e.as_bytes()),
        }
    } else {
        match unitfile::discover(&repo_root) {
            Ok(u) => u.into_iter().map(unit_of).collect(),
            Err(e) => {
                let mut m =
                    format!("failed to discover units in workspace {repo_root}: ").into_bytes();
                m.extend_from_slice(&e);
                return o.fail(&m);
            }
        }
    };

    let dag = match dag::build_dag(&units) {
        Ok(d) => d,
        Err(e) => return o.fail(format!("DAG validation failed: {e}").as_bytes()),
    };

    let mut format = f.format.as_str();
    if format == "matrix"
        && !f.output_file.is_empty()
        && (f.output_file.ends_with(".yaml") || f.output_file.ends_with(".yml"))
    {
        format = "workflow";
    }

    let generated = match format {
        "workflow" => {
            match render::render_presubmit_workflow(&units, &mut actionpins::load_default) {
                Ok(s) => s,
                Err(render::RenderError::Dag(e)) => {
                    return o.fail(format!("failed to render workflow: {e}").as_bytes())
                }
                Err(render::RenderError::Panic(m)) => return o.panic(&m),
            }
        }
        "json" => unit::marshal_indent(&units) + "\n",
        "dag" => match dag.topological_order() {
            Ok(ordered) => {
                let names: Vec<&str> = ordered.iter().map(|u| u.name.as_str()).collect();
                names.join("\n") + "\n"
            }
            Err(e) => return o.fail(format!("topological sort failed: {e}").as_bytes()),
        },
        _ => matrix::render_matrix_json(&matrix::compile_matrix(&units, &f.tier, &f.persona)),
    };

    let mut out_path = f.output_file.clone();
    if !out_path.is_empty() && !gostr::is_abs(&out_path) {
        out_path = gostr::join(&repo_root, &out_path);
    }

    if f.check {
        if out_path.is_empty() {
            return o.fail(b"--check requires --output-file");
        }
        let existing = match gostr::read_file(&out_path) {
            Ok(b) => b,
            Err(e) => {
                return o.fail(format!("failed to read output file {out_path}: {e}").as_bytes())
            }
        };
        if existing != generated.as_bytes() {
            return o.fail(
                format!(
                    "ERROR: {} is out of date with pipeline_unit() declarations. Run 'bazel run //tools/pipeline:gen' to update.",
                    f.output_file
                )
                .as_bytes(),
            );
        }
        let _ = writeln!(
            o.stdout,
            "✓ {} matches generated output cleanly",
            f.output_file
        );
        return 0;
    }

    if !out_path.is_empty() {
        if let Err(e) = gostr::mkdir_all(&gostr::dir(&out_path)) {
            return o.fail(format!("failed to create directory for {out_path}: {e}").as_bytes());
        }
        if let Err(e) = gostr::write_file(&out_path, generated.as_bytes()) {
            return o.fail(format!("failed to write output file: {e}").as_bytes());
        }
    } else {
        let _ = o.stdout.write_all(generated.as_bytes());
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pins() -> Result<actionpins::Pins, String> {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("gen-rs-pins-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("action.yml");
        let sha = "0123456789abcdef0123456789abcdef01234567";
        let body: String = [
            "actions/checkout",
            "actions/setup-go",
            "actions/cache/restore",
            "actions/cache/save",
            "actions/upload-artifact",
        ]
        .iter()
        .map(|a| format!("    - uses: {a}@{sha} # v1\n"))
        .collect();
        std::fs::write(&p, body).unwrap();
        actionpins::load(p.to_str().unwrap())
    }

    fn render(units: &[Unit]) -> String {
        render::render_presubmit_workflow(units, &mut pins).unwrap()
    }

    fn unit(name: &str) -> Unit {
        Unit {
            schema: 1,
            name: name.into(),
            package: "a".into(),
            test_targets: Some(vec![format!("//{name}:t")]),
            tier: "L1".into(),
            runner: "ubuntu-26.04".into(),
            persona: "all".into(),
            timeout_minutes: 10,
            ..Default::default()
        }
    }

    /// The merge-queue fast pass fails safe: an empty verdict (failed build,
    /// failed or skipped step) runs everything, and agent-fast-lane is gone.
    #[test]
    fn queued_fast_pass_fails_safe() {
        let got = render(&[unit("alpha")]);
        assert!(crate::render::PLAN_GATE_FOR_TEST.contains("steps.queued.outputs.verdict != 'hit'"));
        assert!(
            crate::render::PLAN_GATE_FOR_TEST.contains("steps.fastpass.outputs.verdict != 'hit'")
        );
        assert!(got.contains("          if [ \"$QUEUED\" = \"hit\" ]; then\n"));
        assert!(got.contains("          if [ \"$FASTPASS\" = \"hit\" ]; then\n"));
        let fastpass_start = got.find("        id: fastpass\n").unwrap();
        let fastpass_block = &got[fastpass_start..got.find("Free up runner disk space").unwrap()];
        assert!(
            fastpass_block.contains("if: steps.release.outputs.skip != 'true' && steps.queued.outputs.verdict != 'hit'\n"),
            "fastpass lookup step must not gate on its own output:\n{fastpass_block}"
        );
        assert!(
            !fastpass_block.contains("steps.fastpass.outputs.verdict"),
            "fastpass lookup step must not reference its own verdict:\n{fastpass_block}"
        );
        assert!(!got.contains("fastlane"), "unexpected fastlane:\n{got}");
        assert!(
            !got.contains("agent-fast-lane"),
            "unexpected agent-fast-lane:\n{got}"
        );
        for bad in [
            "verdict == 'full'",
            "verdict != 'full'",
            "verdict == 'miss'",
            "verdict != 'miss'",
        ] {
            assert!(!got.contains(bad), "{bad}");
        }
    }

    #[test]
    fn jobs_are_gated_on_the_plan_and_fail_open() {
        let mut beta = unit("beta");
        beta.depends_on = vec!["alpha".into()];
        let got = render(&[unit("alpha"), beta]);
        assert!(got.contains("  plan:\n"));
        assert!(got.contains("ALL_UNITS: '[\"alpha\",\"beta\"]'"));
        assert!(got.contains("    needs: [plan, unit-alpha]\n"));
        assert!(got.contains("contains(fromJSON(needs.plan.outputs.units || '[]'), 'beta')"));
        assert!(got.contains("    needs: [plan, unit-alpha, unit-beta]\n"));
        assert!(got.contains("set +e -u -o pipefail"));
    }

    /// Only the plan job diffs against a base, so only it fetches history. A
    /// unit that asks for it again pays for a clone it never reads.
    #[test]
    fn only_the_plan_job_clones_history() {
        let got = render(&[unit("alpha"), unit("beta")]);
        assert_eq!(got.matches("fetch-history").count(), 1, "{got}");
        let plan = &got[got.find("  plan:\n").unwrap()..got.find("  unit-alpha:\n").unwrap()];
        // ...and of that history only commits and trees (planning asks which
        // paths changed, never what an old file held), in a step that retries
        // its fetch, after a plain shallow checkout.
        assert!(plan.contains(
            "          persist-credentials: false\n      - uses: ./.github/actions/fetch-history\n"
        ));
        // Never actions/checkout's own history or filter: its blobless
        // checkout downloads files in a request nothing retries.
        assert!(!got.contains("fetch-depth"), "{got}");
        assert!(!got.contains("filter: blob:none"), "{got}");
    }

    /// In the merge queue, and only there, every unit's `bazel test` retries a
    /// failing test once (flaky_record files the ones that then pass). The
    /// retry comes before the unit's own flags so they still win, and the
    /// `bazel build` fallback for a unit with no tests never takes it.
    #[test]
    fn only_merge_queue_runs_retry_a_failing_test() {
        let mut flagged = unit("flagged");
        flagged.build_flags = vec!["--config=foo".into()];
        let mut mac = unit("mac");
        mac.runner = "xcode-27".into();
        let got = render(&[unit("alpha"), flagged, mac]);
        let retry = "          test_flags=()\n          if [ \"${GITHUB_EVENT_NAME}\" = merge_group ]; then\n            test_flags=(--flaky_test_attempts=2)\n          fi\n";
        let tests: Vec<&str> = got
            .lines()
            .filter(|l| l.trim_start().starts_with("bazel test "))
            .collect();
        assert_eq!(tests.len(), 3, "{got}");
        assert_eq!(got.matches(retry).count(), 3, "{got}");
        for l in &tests {
            assert!(
                l.trim_start()
                    .starts_with("bazel test ${test_flags[@]+\"${test_flags[@]}\"} ${extra_flags[@]+\"${extra_flags[@]}\"} ${cache_flags[@]+\"${cache_flags[@]}\"} "),
                "{l}"
            );
            let fallback = &l[l.find("bazel build").expect("build fallback")..];
            assert!(!fallback.contains("test_flags"), "{l}");
        }
        assert!(!got.contains(" \"${test_flags[@]}\""), "{got}");
        assert!(!got.contains(" \"${extra_flags[@]}\""), "{got}");
        assert!(!got.contains(" \"${cache_flags[@]}\""), "{got}");
        assert_eq!(got.matches("flaky_test_attempts").count(), 3, "{got}");
    }

    #[test]
    fn emulator_artifacts_flags_and_env_render() {
        let mut u = unit("with");
        u.needs_emulator = true;
        u.artifacts.insert("zebra".into(), "z.txt".into());
        u.artifacts.insert("alpha".into(), "app.apk".into());
        u.build_flags = vec!["--fat_apk_cpu=arm64-v8a,x86_64".into()];
        u.env.insert(
            "ANDROID_NDK_HOME".into(),
            "${{ env.ANDROID_NDK_ROOT }}".into(),
        );
        let got = render(&[u]);
        assert!(got.contains("uses: ./.github/actions/android-emulator"));
        assert!(got.contains("--test_env=ANDROID_SERIAL"));
        assert!(got.contains("extra_flags+=(\"--fat_apk_cpu=arm64-v8a,x86_64\")"));
        assert!(got.contains("      ANDROID_NDK_HOME: \"${{ env.ANDROID_NDK_ROOT }}\"\n"));
        assert!(!got.contains("bazel info"));
        assert!(got.contains(
            "bazel cquery ${extra_flags[@]+\"${extra_flags[@]}\"} ${cache_flags[@]+\"${cache_flags[@]}\"} --output=files '//:app.apk'"
        ));
        assert!(got.contains("grep -E '/app\\.apk$'"));
        assert!(got.contains("cp -L \"$f\" '.pipeline-artifacts/alpha/'"));
        assert!(got.find("name: alpha").unwrap() < got.find("name: zebra").unwrap());
        assert!(got.contains("--config=remotecache-ci"));
    }

    /// A unit that names a system image (a Wear OS lane) passes it, and the
    /// API level read from it, to the emulator action; a phone unit keeps
    /// the action's default and passes neither.
    #[test]
    fn emulator_system_image_reaches_the_action_with_its_api_level() {
        let mut wear = unit("wear");
        wear.needs_emulator = true;
        wear.emulator_system_image = "system-images;android-37.2;android-wear-signed;x86_64".into();
        let mut phone = unit("phone");
        phone.needs_emulator = true;
        let got = render(&[wear, phone]);
        let w = &got[got.find("  unit-wear:\n").unwrap()..];
        let w = &w[..w.find("Build & Test Unit wear").unwrap()];
        assert!(
            w.contains("        uses: ./.github/actions/android-emulator\n        with:\n          api-level: \"37.2\"\n          system-image: \"system-images;android-37.2;android-wear-signed;x86_64\"\n\n"),
            "{w}"
        );
        let p = &got[got.find("  unit-phone:\n").unwrap()..];
        let p = &p[..p.find("Build & Test Unit phone").unwrap()];
        assert!(
            p.contains("        uses: ./.github/actions/android-emulator\n\n"),
            "{p}"
        );
        assert!(!p.contains("system-image"), "{p}");
    }

    #[test]
    fn emulator_api_level_reads_only_well_formed_coordinates() {
        use crate::unit::emulator_api_level as api;
        assert_eq!(
            api("system-images;android-35;google_atd;x86_64"),
            Some("35")
        );
        assert_eq!(
            api("system-images;android-37.2;android-wear-signed;x86_64"),
            Some("37.2")
        );
        assert_eq!(
            api("system-images;android-35-ext15;android-wear;x86_64"),
            None
        );
        assert_eq!(
            api("system-images;android-37.2.1;android-wear;x86_64"),
            None
        );
        assert_eq!(api("system-images;android-;android-wear;x86_64"), None);
        assert_eq!(api("system-images;android-36;;x86_64"), None);
        assert_eq!(api("system-images;android-36;wear;x86 64"), None);
        assert_eq!(api("platforms;android-36;wear;x86_64"), None);
        assert_eq!(api("system-images;android-36;wear"), None);
        assert_eq!(api("system-images;android-36;wear;x86_64;extra"), None);
    }

    /// A unit that runs `go` itself restores the warmed module cache before
    /// its targets, without installing Go, and turns the proxy off only on
    /// an exact hit. A unit without the attribute gets neither step.
    #[test]
    fn go_module_cache_restores_before_the_targets_and_gates_the_proxy() {
        let mut u = unit("iac");
        u.go_module_cache = vec![
            "infrastructure/pulumi/**/go.sum".into(),
            "apps/*/*/infra/**/go.sum".into(),
        ];
        let got = render(&[u, unit("plain")]);
        let job = &got[got.find("  unit-iac:\n").unwrap()..got.find("  unit-plain:\n").unwrap()];
        assert!(job.contains(
            "      - name: Restore the Go module cache\n        id: go-mod-cache\n        uses: ./.github/actions/setup-go\n        with:\n          mode: restore\n          install: \"false\"\n          image-os-fallback: ubuntu26\n          go-version-file: go.mod\n          cache-dependency-path: |\n            infrastructure/pulumi/**/go.sum\n            apps/*/*/infra/**/go.sum\n\n"
        ), "{job}");
        assert!(job.contains("          if [ \"${CACHE_HIT}\" = \"true\" ]; then\n            echo \"GOPROXY=off\" >> \"$GITHUB_ENV\"\n"));
        assert!(job.contains("::warning title=Go module cache miss::"));
        assert!(job.contains("echo \"GOMODCACHE=${GOMODCACHE_PATH}\" >> \"$GITHUB_ENV\""));
        // Restored before the targets run, or GOPROXY=off arrives too late.
        assert!(
            job.find("Serve Go modules from the cache only").unwrap()
                < job.find("Build & Test Unit iac").unwrap()
        );
        let plain = &got[got.find("  unit-plain:\n").unwrap()..];
        assert!(!plain.contains("go-mod-cache"), "{plain}");
        assert!(!plain.contains("GOPROXY"), "{plain}");
    }

    #[test]
    fn hosted_image_os_maps_only_ubuntu_labels() {
        assert_eq!(
            render::hosted_image_os("ubuntu-26.04").as_deref(),
            Some("ubuntu26")
        );
        assert_eq!(
            render::hosted_image_os("ubuntu-24.04").as_deref(),
            Some("ubuntu24")
        );
        assert_eq!(render::hosted_image_os("xcode-27"), None);
        assert_eq!(render::hosted_image_os("ubuntu-latest"), None);
        assert_eq!(render::hosted_image_os("vitruvian-queue"), None);
    }

    #[test]
    fn nested_artifact_label_and_anchored_pattern_render() {
        let mut u = unit("remote");
        u.artifacts.insert(
            "vitruvian-remote-apk".into(),
            "apps/mobile/vitruvian-remote/app.apk".into(),
        );
        u.build_flags =
            vec!["--android_platforms=@rules_android//:arm64-v8a,@rules_android//:x86_64".into()];
        let got = render(&[u]);
        assert!(!got.contains("bazel info"));
        assert!(got.contains(
            "cquery_out=$(bazel cquery ${extra_flags[@]+\"${extra_flags[@]}\"} ${cache_flags[@]+\"${cache_flags[@]}\"} --output=files '//apps/mobile/vitruvian-remote:app.apk')"
        ));
        assert!(got.contains("grep -E '/apps/mobile/vitruvian-remote/app\\.apk$'"));
        assert!(got
            .contains("'artifact vitruvian-remote-apk: expected exactly one existing file, got:'"));
        assert!(got.contains("mkdir -p '.pipeline-artifacts/vitruvian-remote-apk'"));
        assert!(got.contains("cp -L \"$f\" '.pipeline-artifacts/vitruvian-remote-apk/'"));
    }

    #[test]
    fn emitted_artifact_check_handles_unsigned_multiple_missing_and_valid() {
        let mut u = unit("remote");
        u.artifacts.insert(
            "vitruvian-remote-apk".into(),
            "apps/mobile/vitruvian-remote/app.apk".into(),
        );
        let got = render(&[u]);
        let start = got
            .find("          cquery_out=$(bazel cquery")
            .expect("cquery line");
        let end = got
            .find("      - name: Upload vitruvian-remote-apk")
            .expect("upload step");
        let snippet: String = got[start..end]
            .lines()
            .map(|l| l.strip_prefix("          ").unwrap_or(l))
            .collect::<Vec<_>>()
            .join("\n");

        let base = std::env::temp_dir().join(format!("gen-artifact-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let bin_dir = base.join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let bazel_stub = bin_dir.join("bazel");
        std::fs::write(
            &bazel_stub,
            "#!/usr/bin/env bash\nprintf '%s' \"$STUB_CQUERY_OUT\"\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&bazel_stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        let run_case = |case: &str, cquery_out: &str, create_rel: Option<&str>| {
            let work = base.join(case);
            std::fs::create_dir_all(&work).unwrap();
            if let Some(rel) = create_rel {
                let p = work.join(rel);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(&p, b"apk-bytes").unwrap();
            }
            let script = format!(
                "set -euo pipefail\nextra_flags=('--android_platforms=@rules_android//:arm64-v8a,@rules_android//:x86_64')\ncache_flags=('--config=remotecache-ci')\n{snippet}\n"
            );
            let path_env = format!(
                "{}:{}",
                bin_dir.display(),
                std::env::var("PATH").unwrap_or_default()
            );
            std::process::Command::new("bash")
                .args(["-c", &script])
                .current_dir(&work)
                .env("PATH", path_env)
                .env("STUB_CQUERY_OUT", cquery_out)
                .output()
                .unwrap()
        };

        // 1. Only app_unsigned.apk: must not match app.apk and must fail with clear error.
        let out = run_case(
            "unsigned_only",
            "bazel-out/k8-fastbuild-ST-111/bin/apps/mobile/vitruvian-remote/app_unsigned.apk\n",
            None,
        );
        assert!(!out.status.success());
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(
                "artifact vitruvian-remote-apk: expected exactly one existing file, got:"
            ),
            "{stderr}"
        );

        // 2. Multiple matching app.apk outputs: must fail and print candidates.
        let p1 = "bazel-out/k8-fastbuild-ST-aaa/bin/apps/mobile/vitruvian-remote/app.apk";
        let p2 = "bazel-out/k8-fastbuild-ST-bbb/bin/apps/mobile/vitruvian-remote/app.apk";
        let out = run_case("multiple", &format!("{p1}\n{p2}\n"), Some(p1));
        assert!(!out.status.success());
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(
                "artifact vitruvian-remote-apk: expected exactly one existing file, got:"
            ),
            "{stderr}"
        );
        assert!(stderr.contains(p1) && stderr.contains(p2), "{stderr}");

        // 3. Matching file missing on disk: must fail and print the missing candidate.
        let out = run_case("missing_file", &format!("{p1}\n"), None);
        assert!(!out.status.success());
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(
                "artifact vitruvian-remote-apk: expected exactly one existing file, got:"
            ),
            "{stderr}"
        );
        assert!(stderr.contains(p1), "{stderr}");

        // 4. Both app_unsigned.apk and one existing app.apk: succeeds and copies only app.apk.
        let valid_rel =
            "bazel-out/k8-fastbuild-ST-deadbeef/bin/apps/mobile/vitruvian-remote/app.apk";
        let unsigned_rel =
            "bazel-out/k8-fastbuild-ST-deadbeef/bin/apps/mobile/vitruvian-remote/app_unsigned.apk";
        let out = run_case(
            "valid",
            &format!("{unsigned_rel}\n{valid_rel}\n"),
            Some(valid_rel),
        );
        assert!(
            out.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let copied = base.join("valid/.pipeline-artifacts/vitruvian-remote-apk/app.apk");
        assert_eq!(std::fs::read(&copied).unwrap(), b"apk-bytes");
        assert!(!base
            .join("valid/.pipeline-artifacts/vitruvian-remote-apk/app_unsigned.apk")
            .exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn mac_runners() {
        for (r, want) in [
            ("xcode-27", true),
            ("macos-latest", true),
            ("macos-26", true),
            ("ubuntu-26.04", false),
            ("ubuntu-latest", false),
        ] {
            assert_eq!(render::is_mac_runner(r), want, "{r}");
        }
        let mut u = unit("mac");
        u.runner = "xcode-27".into();
        let got = render(&[u]);
        assert!(got.contains("extra_flags=(--config=macos-app)"));
        assert!(got.contains("Select the pinned Xcode"));
    }

    /// Phase 2 of the queue-runner spec: the default Linux runner is routed to
    /// the homelab for merge-queue jobs only, every other label is untouched,
    /// and the text is the exact rule //tools/ci:queue_runner_routing allows
    /// (its every_workflow_in_the_repo_passes test holds presubmit.yaml to it).
    #[test]
    fn linux_jobs_route_merge_queue_runs_to_the_homelab() {
        const ROUTED: &str = "runs-on: ${{ github.event_name == 'merge_group' && vars.QUEUE_RUNNER == 'on' && vars.QUEUE_RUNNER_FALLBACK != 'on' && 'vitruvian-queue' || 'ubuntu-26.04' }}\n";
        let linux = unit("linux");
        let mut mac = unit("mac");
        mac.runner = "xcode-27".into();
        let mut other = unit("other");
        other.runner = "ubuntu-latest".into();
        let mut emu = unit("emu");
        emu.needs_emulator = true;
        let got = render(&[linux, mac, other, emu]);

        let job = |name: &str| {
            let start = got.find(&format!("  unit-{name}:\n")).expect(name);
            got[start..].lines().nth(2).unwrap().to_string() + "\n"
        };
        assert_eq!(job("linux"), format!("    {ROUTED}"));
        assert_eq!(job("mac"), "    runs-on: xcode-27\n");
        assert_eq!(job("other"), "    runs-on: ubuntu-latest\n");
        assert_eq!(job("emu"), "    runs-on: ubuntu-26.04\n");

        let after = |header: &str| {
            let start = got.find(header).expect(header);
            got[start..]
                .lines()
                .find(|l| l.trim_start().starts_with("runs-on:"))
                .unwrap()
                .to_string()
                + "\n"
        };
        const ROUTED_LIGHT: &str = "runs-on: ${{ (github.event_name == 'merge_group' || (github.event_name == 'push' && github.ref == 'refs/heads/main')) && vars.QUEUE_RUNNER == 'on' && vars.QUEUE_RUNNER_FALLBACK != 'on' && 'vitruvian-queue-light' || 'ubuntu-26.04' }}\n";
        assert_eq!(after("  plan:\n"), format!("    {ROUTED}"));
        // Fan-in verdict check (1s jq over $NEEDS_JSON) routes to the
        // dedicated light pool so it is neither head-of-line blocked behind
        // vitruvian-queue unit-* jobs nor starved on GitHub-hosted runners.
        assert_eq!(after("  gate:\n"), format!("    {ROUTED_LIGHT}"));
        // Main-only and slow: stays hosted (spec phase 2).
        assert_eq!(after("  rdeps-map:\n"), "    runs-on: ubuntu-26.04\n");
        // Never the push-to-main rule on the heavy vitruvian-queue pool, and
        // never a bare label.
        assert!(!got.contains("refs/heads/main')) && vars.QUEUE_RUNNER == 'on' && vars.QUEUE_RUNNER_FALLBACK != 'on' && 'vitruvian-queue'"));
        assert!(!got.contains("runs-on: vitruvian-queue"));
    }

    #[test]
    fn missing_pin_is_a_panic() {
        let err = render::render_presubmit_workflow(&[unit("a")], &mut || {
            Err("actionpins: failed to find pin manifest: x".into())
        });
        assert_eq!(
            err,
            Err(render::RenderError::Panic(
                "actionpins: failed to find pin manifest: x [recovered, repanicked]".into()
            ))
        );
    }

    #[test]
    fn build_content_units() {
        let units = parse_units_from_build_content(
            "pipeline_unit(\n    name = \"plain\",\n    test_targets = [\":lib\"],\n    tier = \"L1\",\n)\n",
            "pkg",
        )
        .unwrap();
        assert_eq!(units.len(), 1);
        assert!(units[0].artifacts.is_empty());
        assert_eq!(units[0].test_targets, Some(vec!["//pkg:lib".to_string()]));
        assert_eq!(units[0].timeout_minutes, 20);
    }
}
