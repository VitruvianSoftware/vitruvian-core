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

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

#[test]
fn test_mirror_build() {
    let test_srcdir = std::env::var("TEST_SRCDIR").expect("TEST_SRCDIR not set");
    let test_workspace = std::env::var("TEST_WORKSPACE").expect("TEST_WORKSPACE not set");
    let test_tmpdir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("TEST_TMPDIR not set"));

    let app = PathBuf::from(&test_srcdir)
        .join(&test_workspace)
        .join("apps/desktop/vitruvian-code");
    let mirror = test_tmpdir.join("mirror");
    let work = mirror.join("macos");
    fs::create_dir_all(&work).expect("create work dir");

    let status = Command::new("cp")
        .arg("-RL")
        .arg(app.join("macos/Package.swift"))
        .arg(app.join("macos/Sources"))
        .arg(app.join("macos/Tests"))
        .arg(app.join("macos/Resources"))
        .arg(&work)
        .status()
        .expect("cp macos sources");
    assert!(status.success(), "cp macos sources failed");

    // The syntax highlighter, the test helpers and the permissions package
    // live outside this folder (packages/syntax-highlight,
    // packages/macos-test-support, packages/macos-permissions/swift), so the
    // mirror carries its own copy of each beside macos/, and the export
    // rewrites Package.swift's paths to them. Lay the files out the same way,
    // with the same rewrites (tools/copybara/copy.bara.sky, "vitruvian-code").
    // Each pair is the folder under packages/ and its name in the mirror.
    let manifest_path = work.join("Package.swift");
    let mut manifest = fs::read_to_string(&manifest_path).expect("read Package.swift");
    for (package, mirrored) in [
        ("syntax-highlight", "syntax-highlight"),
        ("macos-test-support", "macos-test-support"),
        ("macos-permissions/swift", "macos-permissions"),
    ] {
        let src = PathBuf::from(&test_srcdir)
            .join(&test_workspace)
            .join("packages")
            .join(package);
        let status = Command::new("cp")
            .arg("-RL")
            .arg(&src)
            .arg(mirror.join(mirrored))
            .status()
            .unwrap_or_else(|e| panic!("cp {package}: {e}"));
        assert!(status.success(), "cp {package} failed");
        let monorepo_path = format!(r#"path: "../../../../packages/{package}""#);
        assert!(
            manifest.contains(&monorepo_path),
            "Package.swift no longer names {monorepo_path}; tools/copybara/copy.bara.sky rewrites exactly that"
        );
        manifest = manifest.replace(&monorepo_path, &format!(r#"path: "../{mirrored}""#));
    }
    fs::write(&manifest_path, manifest).expect("write Package.swift");

    // The contract tests read the helper's protocol examples from beside the tests.
    let protocol_dst = work.join("claude-helper");
    fs::create_dir_all(&protocol_dst).expect("create claude-helper dir");
    let status = Command::new("cp")
        .arg("-RL")
        .arg(app.join("macos/claude-helper/protocol"))
        .arg(&protocol_dst)
        .status()
        .expect("cp claude-helper protocol");
    assert!(status.success(), "cp claude-helper protocol failed");

    let status = Command::new("cp")
        .arg("-RL")
        .arg(app.join("testdata"))
        .arg(&mirror)
        .status()
        .expect("cp testdata");
    assert!(status.success(), "cp testdata failed");

    let home = test_tmpdir.join("home");
    fs::create_dir_all(&home).expect("create home dir");
    let build_dir = test_tmpdir.join("build");
    let cache_dir = test_tmpdir.join("cache");
    let dist_dir = test_tmpdir.join("dist");

    let status = Command::new("xcrun")
        .args([
            "swift",
            "build",
            "--package-path",
            work.to_str().unwrap(),
            "--scratch-path",
            build_dir.to_str().unwrap(),
            "--cache-path",
            cache_dir.to_str().unwrap(),
            "--disable-sandbox",
        ])
        .env("HOME", &home)
        .status()
        .expect("xcrun swift build");
    assert!(status.success(), "xcrun swift build failed");

    let bin_path_out = Command::new("xcrun")
        .args([
            "swift",
            "build",
            "--package-path",
            work.to_str().unwrap(),
            "--scratch-path",
            build_dir.to_str().unwrap(),
            "--cache-path",
            cache_dir.to_str().unwrap(),
            "--disable-sandbox",
            "--show-bin-path",
        ])
        .env("HOME", &home)
        .output()
        .expect("xcrun swift build --show-bin-path");
    assert!(
        bin_path_out.status.success(),
        "xcrun swift build --show-bin-path failed"
    );
    let built = PathBuf::from(String::from_utf8_lossy(&bin_path_out.stdout).trim());

    let bot_bin_rel = std::env::var("BOT_BIN").expect("BOT_BIN not set");
    let bot_bin_src = PathBuf::from(&test_srcdir)
        .join(&test_workspace)
        .join(bot_bin_rel);
    let bot_bin_dst = built.join("bot-engine");
    fs::copy(&bot_bin_src, &bot_bin_dst).expect("copy bot-engine beside built VitruvianCode");
    fs::set_permissions(&bot_bin_dst, fs::Permissions::from_mode(0o755)).expect("chmod bot-engine");

    let node_bin_rel = std::env::var("NODE_BIN").expect("NODE_BIN not set");
    let node_bin_src = PathBuf::from(&test_srcdir)
        .join(&test_workspace)
        .join(node_bin_rel);
    let node_bin_dst = built.join("node");
    fs::copy(&node_bin_src, &node_bin_dst).expect("copy node beside built VitruvianCode");
    fs::set_permissions(&node_bin_dst, fs::Permissions::from_mode(0o755)).expect("chmod node");

    let helper_rel = std::env::var("HELPER_BUNDLE").expect("HELPER_BUNDLE not set");
    let helper_src = PathBuf::from(&test_srcdir)
        .join(&test_workspace)
        .join(helper_rel);
    let helper_dst_dir = built.join("claude-helper");
    fs::create_dir_all(&helper_dst_dir)
        .expect("create claude-helper dir beside built VitruvianCode");
    fs::copy(&helper_src, helper_dst_dir.join("claude-helper.mjs"))
        .expect("copy claude-helper.mjs beside built VitruvianCode");

    let bundle_bin_rel = std::env::var("BUNDLE_BIN").expect("BUNDLE_BIN not set");
    let bundle_bin = PathBuf::from(&test_srcdir)
        .join(&test_workspace)
        .join(bundle_bin_rel);
    let status = Command::new(&bundle_bin)
        .arg(built.join("VitruvianCode"))
        .arg("0.0.0")
        .arg(&dist_dir)
        .current_dir(&work)
        .env("HOME", &home)
        .status()
        .expect("bundle-app");
    assert!(status.success(), "bundle-app failed");

    let packaged = dist_dir.join("Vitruvian Code.app");
    assert!(
        packaged.join("Contents/Helpers/bot-engine").is_file(),
        "packaged app must bundle Contents/Helpers/bot-engine"
    );
    assert!(
        packaged.join("Contents/Helpers/node").is_file(),
        "packaged app must bundle Contents/Helpers/node"
    );
    assert!(
        packaged
            .join("Contents/Resources/claude-helper/claude-helper.mjs")
            .is_file(),
        "packaged app must bundle Contents/Resources/claude-helper/claude-helper.mjs"
    );
    let ent_out = Command::new("codesign")
        .args(["-d", "--entitlements", "-", "--xml"])
        .arg(packaged.join("Contents/Helpers/node"))
        .output()
        .expect("inspect node entitlements");
    assert!(ent_out.status.success(), "codesign -d on node failed");
    let ent_xml = format!(
        "{}{}",
        String::from_utf8_lossy(&ent_out.stdout),
        String::from_utf8_lossy(&ent_out.stderr)
    );
    assert!(
        ent_xml.contains("com.apple.security.cs.allow-jit")
            && ent_xml.contains("com.apple.security.cs.allow-unsigned-executable-memory"),
        "packaged node must carry JIT entitlements: {}",
        ent_xml
    );
    let status = Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&packaged)
        .status()
        .expect("codesign --verify");
    assert!(status.success(), "codesign --verify failed");

    let test_out = Command::new("xcrun")
        .args([
            "swift",
            "test",
            "--package-path",
            work.to_str().unwrap(),
            "--scratch-path",
            build_dir.to_str().unwrap(),
            "--cache-path",
            cache_dir.to_str().unwrap(),
            "--disable-sandbox",
        ])
        .env_remove("TEST_SRCDIR")
        .env_remove("TEST_WORKSPACE")
        .env("HOME", &home)
        .env("CFFIXED_USER_HOME", &home)
        .env("VITRUVIAN_CODE_PACKAGED_APP", &packaged)
        .output()
        .expect("xcrun swift test");

    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&test_out.stdout),
        String::from_utf8_lossy(&test_out.stderr)
    );
    if !test_out.status.success() {
        eprintln!("{log}");
        panic!("xcrun swift test failed");
    }

    let summary = log
        .lines()
        .filter(|line| line.contains("Executed ") && line.contains("with 0 failures"))
        .last()
        .unwrap_or("");
    println!(
        "swift test: {}",
        if summary.is_empty() {
            "no summary line"
        } else {
            summary
        }
    );
    let ran_some = summary
        .split_whitespace()
        .nth(1)
        .and_then(|n| n.parse::<u32>().ok())
        .is_some_and(|n| n > 0);
    if !ran_some {
        eprintln!("{log}");
        panic!("swift test ran no tests");
    }

    let found = log
        .lines()
        .filter(|line| line.starts_with("packaged app: found "))
        .last()
        .unwrap_or("");
    println!(
        "{}",
        if found.is_empty() {
            "packaged app: not looked at"
        } else {
            found
        }
    );
    if found.is_empty() {
        eprintln!("{log}");
        panic!("no test looked for the copy of Mermaid in the packaged app");
    }
}
