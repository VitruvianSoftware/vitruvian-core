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

//! Verifies vendored Handy MIT assets (catalog.json, Silero VAD GGUF, LICENSE),
//! holds vitruvian-tool.json's selectedModel options to catalog.json, and enforces
//! that zero Handy logos/icons/brand image assets ever enter `upstream/`.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

fn env_path(var: &str) -> PathBuf {
    PathBuf::from(std::env::var(var).unwrap_or_else(|_| panic!("{var} must be set")))
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display())) {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out);
        } else {
            out.push(path);
        }
    }
}

#[test]
fn catalog_and_vad_assets_are_valid_and_brand_free() {
    let license_path = env_path("UPSTREAM_LICENSE_PATH");
    let license_text = fs::read_to_string(&license_path).expect("read upstream/LICENSE");
    assert!(
        license_text.contains("MIT License"),
        "upstream/LICENSE must preserve the MIT License"
    );

    // Ensure zero image/icon brand assets under upstream/
    let upstream_dir = license_path.parent().expect("upstream dir");
    let mut files = Vec::new();
    collect_files(upstream_dir, &mut files);
    let forbidden_exts = ["png", "jpg", "jpeg", "icns", "ico", "svg", "webp"];
    for f in &files {
        if let Some(ext) = f.extension().and_then(|e| e.to_str()) {
            assert!(
                !forbidden_exts.contains(&ext.to_lowercase().as_str()),
                "forbidden brand/media asset in upstream/: {}",
                f.display()
            );
        }
    }

    // Check Silero VAD GGUF magic header
    let vad_path = env_path("VAD_PATH");
    let vad_bytes = fs::read(&vad_path).expect("read silero-vad-v6.2-F32.gguf");
    assert!(
        vad_bytes.len() > 500_000,
        "Silero VAD file unexpectedly small: {} bytes",
        vad_bytes.len()
    );
    assert_eq!(
        &vad_bytes[0..4],
        b"GGUF",
        "Silero VAD file must start with GGUF magic header"
    );

    // Parse catalog.json and verify every selectedModel option in vitruvian-tool.json exists with SHA-256
    let catalog_path = env_path("CATALOG_PATH");
    let catalog: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&catalog_path).expect("read catalog.json"))
            .expect("parse catalog.json");
    assert_eq!(
        catalog["schema"].as_i64(),
        Some(2),
        "catalog schema must be 2"
    );

    let models = catalog["models"].as_array().expect("catalog.models array");
    let mut valid_ids = HashSet::new();
    for m in models {
        let id = m["id"].as_str().expect("model id");
        let quant = m["quant"].as_str().unwrap_or("Q8_0");
        if let Some(file) = m["files"].get(quant) {
            let sha = file["sha256"].as_str().unwrap_or("");
            if sha.len() == 64 && sha.chars().all(|c| c.is_ascii_hexdigit()) {
                valid_ids.insert(id.to_string());
            }
        }
    }
    assert!(
        valid_ids.contains("parakeet-unified-en-0.6b"),
        "default model parakeet-unified-en-0.6b must exist with valid SHA-256"
    );

    let manifest_path = env_path("MANIFEST_PATH");
    let manifest: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(&manifest_path).expect("read vitruvian-tool.json"),
    )
    .expect("parse vitruvian-tool.json");
    let prefs = manifest["preferences"]
        .as_array()
        .expect("preferences array");
    let selected_pref = prefs
        .iter()
        .find(|p| p["id"].as_str() == Some("selectedModel"))
        .expect("selectedModel preference missing");
    let options = selected_pref["options"]
        .as_array()
        .expect("selectedModel options");
    assert!(!options.is_empty());
    for opt in options {
        let val = opt["value"].as_str().expect("option value");
        assert!(
            valid_ids.contains(val),
            "vitruvian-tool.json selectedModel option '{val}' missing or missing SHA-256 in catalog.json"
        );
    }
}
