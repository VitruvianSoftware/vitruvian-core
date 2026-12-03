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

use super::*;

#[test]
fn newer_versions_compare_by_number_not_by_text() {
    assert_eq!(compare_versions("0.10.0", "0.9.0"), Ordering::Greater);
    assert_eq!(compare_versions("0.125.0", "0.173.0"), Ordering::Less);
    assert_eq!(compare_versions("2.1.331", "2.1.331"), Ordering::Equal);
    assert_eq!(compare_versions("2.1.334", "2.1.331"), Ordering::Greater);
}

#[test]
fn version_comparison_ignores_a_v_prefix_zero_padding_and_build_metadata() {
    assert_eq!(compare_versions("v2.3.2", "2.3.2"), Ordering::Equal);
    assert_eq!(compare_versions("1.2", "1.2.0"), Ordering::Equal);
    assert_eq!(compare_versions("1.2.1", "1.2"), Ordering::Greater);
    assert_eq!(compare_versions("1.0.0+abc", "1.0.0+def"), Ordering::Equal);
    // Homebrew's revision suffix is not part of what --version prints.
    assert_eq!(compare_versions("2.4.3_1", "2.4.3"), Ordering::Equal);
}

#[test]
fn a_release_is_newer_than_its_own_prerelease() {
    assert_eq!(compare_versions("1.0.0", "1.0.0-rc.1"), Ordering::Greater);
    assert_eq!(
        compare_versions("1.0.0-rc.2", "1.0.0-rc.10"),
        Ordering::Less
    );
    assert_eq!(
        compare_versions("1.0.0-alpha", "1.0.0-1"),
        Ordering::Greater
    );
    assert_eq!(
        compare_versions("0.174.0-alpha.1", "0.173.0"),
        Ordering::Greater
    );
}

#[test]
fn a_prerelease_with_more_identifiers_outranks_one_with_fewer() {
    // SemVer 2.0.0 section 11: when every earlier identifier is equal, the
    // longer list has the higher precedence. Missing is not the same as 0.
    assert_eq!(
        compare_versions("1.0.0-rc.0", "1.0.0-rc"),
        Ordering::Greater
    );
    assert_eq!(compare_versions("1.0.0-rc", "1.0.0-rc.0"), Ordering::Less);
    assert_eq!(
        compare_versions("1.0.0-alpha.0.0", "1.0.0-alpha.0"),
        Ordering::Greater
    );
    assert_eq!(
        compare_versions("1.0.0-rc.0", "1.0.0-rc.0"),
        Ordering::Equal
    );
}

#[test]
fn numeric_prerelease_identifiers_compare_as_numbers_and_rank_below_words() {
    assert_eq!(
        compare_versions("1.0.0-beta.2", "1.0.0-beta.11"),
        Ordering::Less
    );
    assert_eq!(
        compare_versions("1.0.0-alpha.1", "1.0.0-alpha.beta"),
        Ordering::Less
    );
    assert_eq!(
        compare_versions("1.0.0-alpha.beta", "1.0.0-alpha.1"),
        Ordering::Greater
    );
    assert_eq!(compare_versions("1.0.0-9", "1.0.0-10"), Ordering::Less);
    // Words compare as plain text, so case matters (uppercase sorts first).
    assert_eq!(
        compare_versions("1.0.0-Beta", "1.0.0-alpha"),
        Ordering::Less
    );
}

#[test]
fn the_semver_spec_ordering_example_holds() {
    // The chain from semver.org section 11.
    let chain = [
        "1.0.0-alpha",
        "1.0.0-alpha.1",
        "1.0.0-alpha.beta",
        "1.0.0-beta",
        "1.0.0-beta.2",
        "1.0.0-beta.11",
        "1.0.0-rc.1",
        "1.0.0",
    ];
    for (i, a) in chain.iter().enumerate() {
        for (j, b) in chain.iter().enumerate() {
            assert_eq!(compare_versions(a, b), i.cmp(&j), "{a} vs {b}");
        }
    }
}

#[test]
fn a_pin_must_match_exactly_but_latest_accepts_newer() {
    assert!(meets("0.173.0", "0.173.0", true));
    assert!(!meets("0.174.0", "0.173.0", true));
    assert!(meets("0.174.0", "0.173.0", false));
    assert!(!meets("0.125.0", "0.173.0", false));
}

#[test]
fn it_reads_the_version_out_of_what_each_tool_prints() {
    assert_eq!(
        extract_version("codex-cli 0.173.0\n").as_deref(),
        Some("0.173.0")
    );
    assert_eq!(extract_version("opencode v2.3.2").as_deref(), Some("2.3.2"));
    assert_eq!(
        extract_version("2.1.331 (Claude Code)").as_deref(),
        Some("2.1.331")
    );
    assert_eq!(extract_version("1.5.23").as_deref(), Some("1.5.23"));
    assert_eq!(extract_version("Error: spawn ENOENT"), None);
    assert_eq!(extract_version(""), None);
}

#[test]
fn decide_marks_broken_and_missing_copies_before_comparing_versions() {
    let works = |v: &str| Health::Works(v.to_string());
    let broken = Health::Broken {
        why: "exited 1".into(),
        detail: "boom".into(),
    };
    assert_eq!(decide(None, "1.0.0", false, false), Action::Install);
    assert_eq!(
        decide(Some(&broken), "1.0.0", false, false),
        Action::Reinstall
    );
    assert_eq!(
        decide(Some(&works("1.0.0")), "1.0.0", false, false),
        Action::Current
    );
    assert_eq!(
        decide(Some(&works("0.9.0")), "1.0.0", false, false),
        Action::Upgrade
    );
    assert_eq!(
        decide(Some(&works("1.0.0")), "1.0.0", false, true),
        Action::Reinstall
    );
    assert_eq!(
        decide(Some(&works("1.1.0")), "1.0.0", true, false),
        Action::Upgrade
    );
}

#[test]
fn the_built_in_allowlist_parses_and_names_codex() {
    let tools = load_tools().expect("tools.json parses");
    let codex = &tools["codex"];
    assert_eq!(codex.method, Method::Npm);
    assert_eq!(codex.package, "@openai/codex");
    assert_eq!(codex.check, vec!["--version"]);
    for (name, t) in &tools {
        assert_eq!(name, &t.name);
        assert!(!t.package.is_empty() && !t.bin.is_empty(), "{name}");
    }
}

#[test]
fn a_bad_allowlist_entry_is_rejected() {
    let bad = |entry: &str| parse_tools(&format!(r#"{{"tools":{{"x":{entry}}}}}"#));
    assert!(bad(r#"{"method":"curl-sh","package":"x"}"#).is_err());
    assert!(bad(r#"{"method":"npm","package":"--global"}"#).is_err());
    assert!(bad(r#"{"method":"npm","package":"a b"}"#).is_err());
    assert!(bad(r#"{"method":"npm","package":"x","bin":"../x"}"#).is_err());
    assert!(bad(r#"{"method":"npm","package":"x","check":[]}"#).is_err());
    assert!(bad(r#"{"method":"npm","package":"x"}"#).is_ok());
}

#[test]
fn npm_steps_name_the_prefix_and_put_its_bin_first_on_path() {
    let npm = Path::new("/opt/homebrew/bin/npm");
    let prefix = Path::new("/opt/homebrew");
    let steps = npm_steps(
        npm,
        Some(prefix),
        "@openai/codex",
        "0.173.0",
        Action::Upgrade,
    );
    assert_eq!(steps.len(), 1);
    assert_eq!(
        steps[0].display(),
        "PATH=/opt/homebrew/bin:$PATH /opt/homebrew/bin/npm install -g --prefix /opt/homebrew @openai/codex@0.173.0"
    );
}

#[test]
fn a_repair_installs_over_the_top_and_never_uninstalls() {
    let npm = Path::new("/opt/homebrew/bin/npm");
    let prefix = Path::new("/opt/homebrew");
    for action in [Action::Reinstall, Action::Install, Action::Upgrade] {
        let steps = npm_steps(npm, Some(prefix), "@openai/codex", "0.173.0", action);
        assert_eq!(steps.len(), 1, "{action:?}");
        assert!(
            steps
                .iter()
                .all(|s| !s.args.iter().any(|a| a == "uninstall")),
            "{action:?}: {steps:?}"
        );
    }
    // A reinstall asks npm to re-fetch, so a copy npm thinks is fine is still replaced.
    let steps = npm_steps(
        npm,
        Some(prefix),
        "@openai/codex",
        "0.173.0",
        Action::Reinstall,
    );
    assert!(steps[0].args.iter().any(|a| a == "--force"), "{steps:?}");
}

#[test]
fn the_owning_prefix_is_read_from_the_real_path() {
    let real = Path::new("/home/u/.local/share/mise/installs/node/24.13.0/lib/node_modules/@openai/codex/bin/codex.js");
    assert_eq!(
        npm_prefix_of(real, "@openai/codex"),
        Some(PathBuf::from(
            "/home/u/.local/share/mise/installs/node/24.13.0"
        ))
    );
    assert_eq!(
        npm_prefix_of(
            Path::new("/opt/homebrew/Cellar/opencode/2.3.2/bin/opencode"),
            "@openai/codex"
        ),
        None
    );
}

#[test]
fn brew_info_is_read_for_formulae_and_casks() {
    let formula = r#"{"formulae":[{"versions":{"stable":"2.4.3"},"installed":[{"version":"2.3.2"}]}],"casks":[]}"#;
    let i = parse_brew_info(formula, false).unwrap();
    assert_eq!(
        (i.latest.as_str(), i.installed.as_deref()),
        ("2.4.3", Some("2.3.2"))
    );
    let cask = r#"{"formulae":[],"casks":[{"version":"2.1.334","installed":"2.1.331"}]}"#;
    let i = parse_brew_info(cask, true).unwrap();
    assert_eq!(
        (i.latest.as_str(), i.installed.as_deref()),
        ("2.1.334", Some("2.1.331"))
    );
    let none = r#"{"formulae":[{"versions":{"stable":"1.0"},"installed":[]}],"casks":[]}"#;
    assert_eq!(parse_brew_info(none, false).unwrap().installed, None);
    assert!(parse_brew_info("not json", false).is_err());
}

#[test]
fn arguments_are_checked() {
    let a = |s: &[&str]| parse_args(&s.iter().map(|x| x.to_string()).collect::<Vec<_>>());
    let (cmd, words, opts) = a(&["install", "codex", "--dry-run", "--version", "v0.1.2"]).unwrap();
    assert_eq!(
        (cmd.as_str(), words),
        ("install", vec!["codex".to_string()])
    );
    assert!(opts.dry_run);
    assert_eq!(opts.version.as_deref(), Some("0.1.2"));
    assert!(a(&["install", "codex", "--version", "latest;rm"]).is_err());
    assert!(a(&["install", "--bogus"]).is_err());
    assert!(a(&[]).is_err());
}

#[test]
fn a_mise_shim_is_a_shim_even_though_mise_lives_in_homebrew() {
    let tools = load_tools().unwrap();
    let codex = &tools["codex"];
    let shim = Path::new("/home/u/.local/share/mise/shims/codex");
    let real = Path::new("/opt/homebrew/Cellar/mise/2026.12.1/bin/mise");
    assert_eq!(classify(codex, shim, real), Origin::Shim);
    let brewed = Path::new("/opt/homebrew/Cellar/opencode/2.3.2/bin/opencode");
    assert_eq!(
        classify(
            &tools["opencode"],
            Path::new("/opt/homebrew/bin/opencode"),
            brewed
        ),
        Origin::BrewFormula
    );
}

#[test]
fn the_claude_cask_is_the_latest_channel_one_that_is_installed_here() {
    // Verified against real Homebrew: `claude-code` is the stable channel and
    // lags (2.1.331 when `claude-code@latest` was 2.1.334). The machine's
    // install is the @latest cask, so naming the other would install a second
    // Claude Code beside it. Change this only on purpose.
    let tools = load_tools().unwrap();
    assert_eq!(tools["claude"].method, Method::BrewCask);
    assert_eq!(tools["claude"].package, "claude-code@latest");
    assert_eq!(tools["opencode"].method, Method::Brew);
    assert_eq!(tools["opencode"].package, "opencode");
}
