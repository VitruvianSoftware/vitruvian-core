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

//! sync_downloads.py's logic: find each product's latest release, then
//! rewrite its version, download URLs and sizes in the catalog with the
//! script's own regular expressions, one substitution at a time.

use std::cmp::Ordering;
use std::io::Write;

use crate::difflib;
use crate::fetch;
use crate::json::Value;
use crate::pyerr::{self, Crash};
use crate::pyre;
use crate::pystr;

pub const DEFAULT_CATALOG: &str = "apps/web/vitruviansoftware-dev/_data/downloads.yml";

/// A non-negative integer of any size, as decimal digit values with no
/// leading zeros, ordered as numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BigNum(Vec<u8>);

impl BigNum {
    fn from_digits(digits: &[char]) -> BigNum {
        let mut v: Vec<u8> = digits
            .iter()
            .map(|c| pystr::decimal_value(*c).unwrap() as u8)
            .skip_while(|d| *d == 0)
            .collect();
        v.shrink_to_fit();
        BigNum(v)
    }

    pub fn zero() -> BigNum {
        BigNum(Vec::new())
    }

    pub fn to_u64(&self) -> u64 {
        self.0.iter().fold(0u64, |acc, d| {
            acc.saturating_mul(10).saturating_add(*d as u64)
        })
    }
}

impl Ord for BigNum {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0
            .len()
            .cmp(&other.0.len())
            .then_with(|| self.0.cmp(&other.0))
    }
}

impl PartialOrd for BigNum {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub type Semver = (BigNum, BigNum, BigNum);

/// `parse_semver`: the first `(\d+)\.(\d+)(?:\.(\d+))?` in the tag.
pub fn parse_semver(tag: &str) -> Semver {
    let re = pyre::compile(r"(\d+)\.(\d+)(?:\.(\d+))?");
    let chars: Vec<char> = tag.chars().collect();
    match re.search(&chars) {
        None => (BigNum::zero(), BigNum::zero(), BigNum::zero()),
        Some(m) => {
            let group = |g: usize| match m.spans[g] {
                Some((a, b)) => BigNum::from_digits(&chars[a..b]),
                None => BigNum::zero(),
            };
            (group(1), group(2), group(3))
        }
    }
}

/// `format_size`, for whatever JSON value the release gives as a size.
pub fn format_size(v: &Value) -> Result<String, Crash> {
    let b = match v.as_f64() {
        Some(b) => b,
        None => {
            return Err(Crash::new(
                "TypeError",
                format!(
                    "'<' not supported between instances of '{}' and 'int'",
                    v.type_name()
                ),
            ))
        }
    };
    if b < 1024.0 * 1024.0 {
        let kb = b / 1024.0;
        if kb.is_infinite() {
            return Err(Crash::new(
                "OverflowError",
                "cannot convert float infinity to integer",
            ));
        }
        let r = pystr::round_half_even(kb);
        return Ok(format!("{} KB", fmt_int(r)));
    }
    let mb = b / (1024.0 * 1024.0);
    if mb < 10.0 || (mb * 10.0) % 10.0 != 0.0 {
        Ok(format!("{} MB", pystr::format_fixed(mb, 1)))
    } else {
        Ok(format!("{} MB", fmt_int(mb.trunc())))
    }
}

/// An integer-valued float printed as Python prints `int(x)`.
fn fmt_int(x: f64) -> String {
    let s = format!("{:.0}", x);
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}

/// `get_latest_release`.
pub fn get_latest_release(
    repo: &str,
    tag_prefix: Option<&str>,
    token: Option<&str>,
) -> Result<Option<Value>, Crash> {
    if tag_prefix.map_or(true, |p| p.is_empty()) {
        let data = fetch::fetch_json(&format!("repos/{}/releases/latest", repo), token)?;
        if let Some(d) = &data {
            if d.truthy() && !pyerr::get_or(d, "prerelease", Value::Null)?.truthy() {
                return Ok(data);
            }
        }
    }
    let prefix = tag_prefix.unwrap_or("");
    let refs = fetch::fetch_json(
        &format!("repos/{}/git/matching-refs/tags/{}", repo, prefix),
        token,
    )?;
    let refs = match refs {
        Some(r) if r.truthy() => r,
        _ => {
            let releases =
                fetch::fetch_json(&format!("repos/{}/releases?per_page=50", repo), token)?;
            if let Some(rs) = releases {
                if rs.truthy() {
                    for r in pyerr::iterate(&rs)? {
                        if pyerr::get_or(&r, "prerelease", Value::Null)?.truthy() {
                            continue;
                        }
                        if prefix.is_empty() {
                            return Ok(Some(r));
                        }
                        let tag = pyerr::get_or(&r, "tag_name", Value::Str(String::new()))?;
                        if pyerr::as_str(&tag, "startswith")?.starts_with(prefix) {
                            return Ok(Some(r));
                        }
                    }
                }
            }
            return Ok(None);
        }
    };
    let mut valid: Vec<String> = Vec::new();
    for r in pyerr::iterate(&refs)? {
        let rf = pyerr::get_or(&r, "ref", Value::Str(String::new()))?;
        let name = pyerr::as_str(&rf, "replace")?.replace("refs/tags/", "");
        if name.to_lowercase().contains("beta") {
            continue;
        }
        if !prefix.is_empty() && !name.starts_with(prefix) {
            continue;
        }
        valid.push(name);
    }
    if valid.is_empty() {
        return Ok(None);
    }
    let mut keyed: Vec<(Semver, String)> =
        valid.into_iter().map(|t| (parse_semver(&t), t)).collect();
    // sort(reverse=True) is stable: equal versions keep their order.
    keyed.sort_by(|a, b| b.0.cmp(&a.0));
    let latest = &keyed[0].1;
    fetch::fetch_json(&format!("repos/{}/releases/tags/{}", repo, latest), token)
}

/// The catalog block Vitruvian Courier's download links live in.
const VITRUVIAN_COURIER_SCOPE: &str = r"id:\s*vitruvian-courier[\s\S]*?";

/// The vrelay connector's catalog entry id.
const VRELAY_ID: &str = "vitruvian-desktop-relay";
/// Its release tags are `vitruvian-relay-connector-v<version>`.
const VRELAY_PREFIX: &str = "vitruvian-relay-connector-v";
/// Where the entry goes when the first release is found: before this one, in
/// the Developer Tools & CLI category.
const VRELAY_BEFORE: &str = "      - id: homelab\n";

/// The entry as first written, once a release exists. Every value that
/// depends on a release (version, links, sizes, the tag, the version in the
/// install line) is filled in straight afterwards by the same code that keeps
/// them current, so nothing here is a version that can go stale. Nothing is
/// in the catalog before the first release (as for Vitruvian Courier), so the
/// downloads page never offers a file that is not there.
const VRELAY_ENTRY: &str = r#"      - id: vitruvian-desktop-relay
        name: Vitruvian Desktop Relay connector (vrelay)
        version: "0.0.0"
        summary: >-
          The Mac side of Vitruvian Desktop Relay: it lets Claude on the web or your phone use
          this Mac, and asks you before it does anything but read. It runs in the background,
          updates itself, and sets up its agent plugins. Apple silicon Macs only; needs Node.js
          22.12 or newer.
        platforms: ["macOS (Apple silicon only)"]
        downloads:
          - label: Connector tarball
            url: pending
            size: pending
            arch: arm64
          - label: SHA-256 checksum
            url: pending
            size: pending
            arch: arm64
          - label: Claude Desktop extension
            url: pending
            size: pending
        first_install:
          - label: Install it (Terminal), then sign in with ~/.local/share/vrelay/vrelay login
            command: v=0.0.0; base=https://github.com/VitruvianSoftware/vitruvian-core/releases/download/vitruvian-relay-connector-v$v; cd "$(mktemp -d)" && curl -fL --remote-name-all "$base/vrelay-$v-darwin-arm64.tar.gz" "$base/vrelay-$v-darwin-arm64.tar.gz.sha256" && shasum -a 256 -c "vrelay-$v-darwin-arm64.tar.gz.sha256" && tar -xzf "vrelay-$v-darwin-arm64.tar.gz" && "vrelay-$v/install" --from "vrelay-$v"
        releases_url: https://github.com/VitruvianSoftware/vitruvian-core/releases/tag/pending
        source_url: https://github.com/VitruvianSoftware/vitruvian-core/tree/main/apps/suites/vitruvian-relay/connector
        extensions_url: /ai/#vitruvian-desktop-relay-mcp
        extensions_label: Agent plugins for Claude, Codex, Gemini and more

"#;

struct Catalog {
    content: String,
}

impl Catalog {
    fn sub(&mut self, pattern: &str, template: String) -> Result<(), Crash> {
        let re = pyre::compile(pattern);
        self.content =
            pyre::sub1(&re, &template, &self.content).map_err(|e| Crash::new(e.class, e.msg))?;
        Ok(())
    }

    fn version(&mut self, id: &str, tag: &str) -> Result<(), Crash> {
        self.sub(
            &format!(r#"(id:\s*{}[\s\S]*?version:\s*")[^"]+(")"#, id),
            format!("\\g<1>{}\\g<2>", tag),
        )
    }

    /// The url and size lines under a label, inside the block that starts
    /// with `scope` (a regex prefix such as `id:\s*vitruvian-speaker[\s\S]*?`).
    fn asset(&mut self, scope: &str, label: &str, url: &str, size: &str) -> Result<(), Crash> {
        self.sub(
            &format!(
                r"({}label:\s*{}[\s\S]*?url:\s*)[^\n]+([\s\S]*?size:\s*)[^\n]+",
                scope, label
            ),
            format!("\\g<1>{}\\g<2>{}", url, size),
        )
    }

    /// Adds the vrelay connector's entry if the catalog has none.
    fn add_vrelay_entry(&mut self) -> Result<(), Crash> {
        if self.content.contains(&format!("- id: {}\n", VRELAY_ID)) {
            return Ok(());
        }
        let Some(at) = self.content.find(VRELAY_BEFORE) else {
            return Err(Crash::new(
                "ValueError",
                format!(
                    "cannot add the {} entry: the catalog has no `{}` entry to put it before",
                    VRELAY_ID,
                    VRELAY_BEFORE.trim()
                ),
            ));
        };
        self.content.insert_str(at, VRELAY_ENTRY);
        Ok(())
    }

    /// Everything a connector release changes in the catalog: the entry (added
    /// on the first release), its version, tag link, install line and each
    /// file's link and size. `files` are `(file name, url, size)`.
    fn apply_vrelay_release(
        &mut self,
        tag_name: &str,
        files: &[(String, String, String)],
    ) -> Result<(), Crash> {
        let ver = tag_name.replace(VRELAY_PREFIX, "");
        self.add_vrelay_entry()?;
        self.version(VRELAY_ID, &ver)?;
        self.releases_url(VRELAY_ID, tag_name)?;
        self.vrelay_install_line(&ver)?;
        let scope = format!(r"id:\s*{}\n[\s\S]*?", VRELAY_ID);
        for (name, url, size) in files {
            if let Some(label) = vrelay_label(name) {
                self.asset(&scope, label, url, size)?;
            }
        }
        Ok(())
    }

    /// The version in the vrelay entry's install line (`v=X.Y.Z;`).
    fn vrelay_install_line(&mut self, version: &str) -> Result<(), Crash> {
        self.sub(
            &format!(
                r"(id:\s*{}\n[\s\S]*?command:\s*v=)\d+\.\d+\.\d+(;)",
                VRELAY_ID
            ),
            format!("\\g<1>{}\\g<2>", version),
        )
    }

    fn releases_url(&mut self, id: &str, tag_name: &str) -> Result<(), Crash> {
        self.sub(
            &format!(
                r"(id:\s*{}[\s\S]*?releases_url:\s*https://github.com/VitruvianSoftware/vitruvian-core/releases/tag/)[^\n]+",
                id
            ),
            format!("\\g<1>{}", tag_name),
        )
    }
}

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", line);
}

fn str_of(v: &Value, key: &str, method: &str) -> Result<String, Crash> {
    let got = pyerr::get_or(v, key, Value::Str(String::new()))?;
    Ok(pyerr::as_str(&got, method)?.to_string())
}

fn assets(rel: &Value) -> Result<Vec<Value>, Crash> {
    pyerr::iterate(&pyerr::get_or(rel, "assets", Value::Arr(vec![]))?)
}

/// name, then (size, url): the script skips checksums before it formats.
struct Asset {
    name: Value,
    size: String,
    url: String,
}

fn read_asset(a: &Value, skip_signatures: bool) -> Result<Option<Asset>, Crash> {
    let name = pyerr::get_or(a, "name", Value::Str(String::new()))?;
    if skip_signatures {
        let n = pyerr::as_str(&name, "endswith")?;
        if n.ends_with(".sha256") || n.ends_with(".sig") {
            return Ok(None);
        }
    }
    let size = format_size(&pyerr::get_or(a, "size", Value::Int("0".into()))?)?;
    let url = pyerr::get_or(a, "browser_download_url", Value::Str(String::new()))?.py_str();
    Ok(Some(Asset { name, size, url }))
}

fn name_str(a: &Asset) -> &str {
    match &a.name {
        Value::Str(s) => s,
        _ => "",
    }
}

/// `sync_catalog`: the exit code, or the exception.
pub fn sync_catalog(
    path: &str,
    dry_run: bool,
    check: bool,
    token: Option<&str>,
) -> Result<i32, Crash> {
    if !std::path::Path::new(path).exists() {
        eprintln!("Error: Catalog file not found at {}", path);
        return Ok(1);
    }
    let bytes = std::fs::read(path).map_err(|e| Crash::os(&e, Some(path)))?;
    let text = String::from_utf8(bytes).map_err(|e| {
        Crash::new(
            "UnicodeDecodeError",
            format!(
                "'utf-8' codec can't decode byte at position {}: invalid utf-8",
                e.utf8_error().valid_up_to()
            ),
        )
    })?;
    // Text mode reads every line ending as \n.
    let original = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut cat = Catalog {
        content: original.clone(),
    };

    say("=== DISCOVERING LATEST RELEASES ===");

    const CORE: &str = "VitruvianSoftware/vitruvian-core";
    const DMG_LABELS: [(&str, &str); 4] = [
        ("arm64.dmg", "Apple Silicon DMG"),
        ("universal.dmg", "Universal DMG"),
        ("x86_64.dmg", "Intel x86_64 DMG"),
        ("universal.zip", "Universal ZIP"),
    ];

    // 1. Vitruvian Code
    if let Some(rel) = get_latest_release("VitruvianSoftware/vitruvian-code", None, token)? {
        if rel.truthy() {
            let tag = str_of(&rel, "tag_name", "lstrip")?
                .trim_start_matches('v')
                .to_string();
            say(&format!("✓ Vitruvian Code: v{}", tag));
            cat.version("vitruvian-code", &tag)?;
            for a in assets(&rel)? {
                let Some(asset) = read_asset(&a, true)? else {
                    continue;
                };
                let name = name_str(&asset);
                if let Some(label) = code_label(&name) {
                    cat.asset("", label, &asset.url, &asset.size)?;
                }
            }
        }
    }

    // 2. Vitruvian Atrium
    if let Some(rel) = get_latest_release(CORE, Some("vitruvian-atrium-v"), token)? {
        if rel.truthy() {
            let tag = str_of(&rel, "tag_name", "replace")?.replace("vitruvian-atrium-v", "");
            say(&format!("✓ Vitruvian Atrium: v{}", tag));
            cat.version("vitruvian-atrium", &tag)?;
            let list = assets(&rel)?;
            let mut has_universal_dmg = false;
            for a in &list {
                let name = pyerr::get_or(a, "name", Value::Str(String::new()))?;
                if pyerr::contains(&name, "universal.dmg")? {
                    has_universal_dmg = true;
                    break;
                }
            }
            let scope = r"id:\s*vitruvian-atrium[\s\S]*?";
            for a in list {
                let Some(asset) = read_asset(&a, true)? else {
                    continue;
                };
                let name = name_str(&asset);
                let label = if name.contains("arm64.dmg") {
                    Some("Apple Silicon DMG")
                } else if name.contains("universal.dmg")
                    // With no universal.dmg in the release, a plain .dmg is it.
                    || (!has_universal_dmg
                        && name.ends_with(".dmg")
                        && !name.contains("arm64")
                        && !name.contains("x86_64")
                        && !name.contains("beta"))
                {
                    Some("Universal DMG")
                } else if name.contains("x86_64.dmg") {
                    Some("Intel x86_64 DMG")
                } else if name.contains("universal.zip") {
                    Some("Universal ZIP")
                } else {
                    None
                };
                if let Some(label) = label {
                    cat.asset(scope, label, &asset.url, &asset.size)?;
                }
            }
        }
    }

    // 3. Vitruvian Speaker
    if let Some(rel) = get_latest_release(CORE, Some("vitruvian-speaker-v"), token)? {
        if rel.truthy() {
            let tag = str_of(&rel, "tag_name", "replace")?.replace("vitruvian-speaker-v", "");
            say(&format!("✓ Vitruvian Speaker: v{}", tag));
            cat.version("vitruvian-speaker", &tag)?;
            let list = assets(&rel)?;
            let mut has_universal_zip = false;
            for a in &list {
                let name = pyerr::get_or(a, "name", Value::Str(String::new()))?;
                if pyerr::contains(&name, "universal.zip")? {
                    has_universal_zip = true;
                    break;
                }
            }
            let scope = r"id:\s*vitruvian-speaker[\s\S]*?";
            for a in list {
                let Some(asset) = read_asset(&a, true)? else {
                    continue;
                };
                let name = name_str(&asset);
                let label =
                    if let Some((_, label)) = DMG_LABELS.iter().find(|(n, _)| name.contains(n)) {
                        Some(*label)
                    } else if !has_universal_zip && name.ends_with("-macOS.zip") {
                        Some("Universal ZIP")
                    } else {
                        None
                    };
                if let Some(label) = label {
                    cat.asset(scope, label, &asset.url, &asset.size)?;
                }
            }
        }
    }

    // 3b. Vitruvian Courier: the same release shape as Vitruvian Speaker (both are packaged by
    // //tools/desktop-package). Until the catalog has a `vitruvian-courier` entry, which
    // is added by hand once the first release exists, nothing here matches and
    // the catalog is left alone.
    if let Some(rel) = get_latest_release(CORE, Some("vitruvian-courier-v"), token)? {
        if rel.truthy() {
            let tag = str_of(&rel, "tag_name", "replace")?.replace("vitruvian-courier-v", "");
            say(&format!("✓ Vitruvian Courier: v{}", tag));
            cat.version("vitruvian-courier", &tag)?;
            for a in assets(&rel)? {
                let Some(asset) = read_asset(&a, true)? else {
                    continue;
                };
                let name = name_str(&asset);
                if let Some((_, label)) = DMG_LABELS.iter().find(|(n, _)| name.contains(n)) {
                    cat.asset(VITRUVIAN_COURIER_SCOPE, label, &asset.url, &asset.size)?;
                }
            }
        }
    }

    // 4. devx and 5. homelab: the version only.
    for (repo, id) in [
        ("VitruvianSoftware/vitruvian-devx", "devx"),
        ("VitruvianSoftware/vitruvian-homelab", "homelab"),
    ] {
        if let Some(rel) = get_latest_release(repo, None, token)? {
            if rel.truthy() {
                let tag = str_of(&rel, "tag_name", "lstrip")?
                    .trim_start_matches('v')
                    .to_string();
                say(&format!("✓ {}: v{}", id, tag));
                cat.version(id, &tag)?;
            }
        }
    }

    // 6. gravastar-mouse
    if let Some(rel) = get_latest_release(CORE, Some("gravastar-mouse-v"), token)? {
        if rel.truthy() {
            let tag_name = str_of(&rel, "tag_name", "replace")?;
            let ver = tag_name.replace("gravastar-mouse-v", "");
            say(&format!("✓ gravastar-mouse: v{}", ver));
            cat.version("gravastar-mouse", &ver)?;
            cat.releases_url("gravastar-mouse", &tag_name)?;
        }
    }

    // 7. vitruvian-deck
    if let Some(rel) = get_latest_release(CORE, Some("vitruvian-deck-v"), token)? {
        if rel.truthy() {
            let tag_name = str_of(&rel, "tag_name", "replace")?;
            let ver = tag_name.replace("vitruvian-deck-v", "");
            say(&format!("✓ vitruvian-deck: v{}", ver));
            cat.version("vitruvian-deck", &ver)?;
            cat.releases_url("vitruvian-deck", &tag_name)?;
            for a in assets(&rel)? {
                let asset = read_asset(&a, false)?.unwrap();
                let label = match &asset.name {
                    Value::Str(n) if n == "vitruvian-deck.zip" => Some("Deck Bundle ZIP"),
                    Value::Str(n) if n == "firmware.bin" => Some("Firmware Binary"),
                    Value::Str(n) if n == "bootloader.bin" => Some("Bootloader Binary"),
                    Value::Str(n) if n == "partitions.bin" => Some("Partition Table"),
                    _ => None,
                };
                if let Some(label) = label {
                    cat.asset("", label, &asset.url, &asset.size)?;
                }
            }
        }
    }

    // 8. vitruvian-remote
    if let Some(rel) = get_latest_release(CORE, Some("vitruvian-remote-v"), token)? {
        if rel.truthy() {
            let tag_name = str_of(&rel, "tag_name", "replace")?;
            let ver = tag_name.replace("vitruvian-remote-v", "");
            say(&format!("✓ Vitruvian Remote: v{}", ver));
            cat.version("vitruvian-remote", &ver)?;
            cat.releases_url("vitruvian-remote", &tag_name)?;
            for a in assets(&rel)? {
                let Some(asset) = read_asset(&a, true)? else {
                    continue;
                };
                if name_str(&asset).ends_with(".apk") {
                    cat.asset(
                        r"id:\s*vitruvian-remote[\s\S]*?",
                        "Android APK",
                        &asset.url,
                        &asset.size,
                    )?;
                }
            }
        }
    }

    // 9. vitruvian-wand, 10. vitruvian-watch, 11. daytona-platinum: each asset
    // whose name ends a known way updates the link under its label; any other
    // file (checksums, the -macOS.zip alias, the zip) is left out.
    for (prefix, id, name, label_of) in [
        (
            "vitruvian-wand-v",
            "vitruvian-wand",
            "Vitruvian Wand",
            wand_label as fn(&str) -> Option<&'static str>,
        ),
        (
            "vitruvian-watch-v",
            "vitruvian-watch",
            "Vitruvian Watch",
            watch_label,
        ),
        (
            "daytona-platinum-v",
            "daytona-platinum",
            "Daytona Platinum",
            daytona_label,
        ),
    ] {
        if let Some(rel) = get_latest_release(CORE, Some(prefix), token)? {
            if rel.truthy() {
                let tag_name = str_of(&rel, "tag_name", "replace")?;
                let ver = tag_name.replace(prefix, "");
                say(&format!("✓ {}: v{}", name, ver));
                cat.version(id, &ver)?;
                cat.releases_url(id, &tag_name)?;
                let scope = format!(r"id:\s*{}\n[\s\S]*?", id);
                for a in assets(&rel)? {
                    let Some(asset) = read_asset(&a, true)? else {
                        continue;
                    };
                    if let Some(label) = label_of(name_str(&asset)) {
                        cat.asset(&scope, label, &asset.url, &asset.size)?;
                    }
                }
            }
        }
    }

    // 12. The vrelay connector (Vitruvian Desktop Relay): its entry is added at
    // the first release, then kept current like the others.
    if let Some(rel) = get_latest_release(CORE, Some(VRELAY_PREFIX), token)? {
        if rel.truthy() {
            let tag_name = str_of(&rel, "tag_name", "replace")?;
            let ver = tag_name.replace(VRELAY_PREFIX, "");
            say(&format!("✓ Vitruvian Desktop Relay connector: v{}", ver));
            let mut files = Vec::new();
            for a in assets(&rel)? {
                let Some(asset) = read_asset(&a, false)? else {
                    continue;
                };
                files.push((name_str(&asset).to_string(), asset.url, asset.size));
            }
            cat.apply_vrelay_release(&tag_name, &files)?;
        }
    }

    if original == cat.content {
        say("\nAll package versions and download URLs are already up to date.");
        return Ok(0);
    }

    let diff = difflib::unified_diff(
        &pystr::splitlines_keepends(&original),
        &pystr::splitlines_keepends(&cat.content),
        &format!("a/{}", path),
        &format!("b/{}", path),
    );

    if check {
        say("\nCatalog is out of date! Diff:");
        say(&diff);
        return Ok(1);
    }
    if dry_run {
        say("\nDry-run mode. Proposed diff:");
        say(&diff);
        return Ok(0);
    }
    std::fs::write(path, cat.content.as_bytes()).map_err(|e| Crash::os(&e, Some(path)))?;
    say(&format!("\nSuccessfully updated {}", path));
    Ok(0)
}

/// The catalog label of one of Vitruvian Wand's release files, by how its name ends.
pub fn wand_label(name: &str) -> Option<&'static str> {
    const LABELS: [(&str, &str); 5] = [
        ("-universal.dmg", "Universal DMG"),
        ("-arm64.dmg", "Apple Silicon DMG"),
        ("-x86_64.dmg", "Intel x86_64 DMG"),
        ("-linux-x86_64.tar.gz", "Linux x86_64 tar.gz"),
        (".apk", "Android APK"),
    ];
    LABELS
        .iter()
        .find(|(end, _)| name.ends_with(end))
        .map(|(_, label)| *label)
}

/// The catalog label of one of Vitruvian Watch's four APKs.
pub fn watch_label(name: &str) -> Option<&'static str> {
    const LABELS: [(&str, &str); 4] = [
        ("VitruvianWatchPulse-", "Pulse APK"),
        ("VitruvianWatchRemote-", "Remote APK"),
        ("VitruvianWatchHome-", "Home APK"),
        ("VitruvianWatchCode-", "Code APK"),
    ];
    if !name.ends_with(".apk") {
        return None;
    }
    LABELS
        .iter()
        .find(|(start, _)| name.starts_with(start))
        .map(|(_, label)| *label)
}

/// The Daytona Platinum watch face's one download.
pub fn daytona_label(name: &str) -> Option<&'static str> {
    (name.starts_with("DaytonaPlatinum-") && name.ends_with(".apk")).then_some("Watch Face APK")
}

/// The catalog label of one of the vrelay connector's release files: the
/// tarball, the checksum beside it, and the Claude Desktop extension.
pub fn vrelay_label(name: &str) -> Option<&'static str> {
    if name.ends_with("-darwin-arm64.tar.gz.sha256") {
        Some("SHA-256 checksum")
    } else if name.ends_with("-darwin-arm64.tar.gz") {
        Some("Connector tarball")
    } else if name.ends_with(".mcpb") {
        Some("Claude Desktop extension")
    } else {
        None
    }
}

/// The label of one of Vitruvian Code's release assets that is a download.
/// The mirror names them VitruvianCode-<v>-macos.dmg (the build for every Mac),
/// -arm64.dmg, -x86_64.dmg and -macos.zip (what the app updates itself from).
/// The `.sha256` files beside the zip and the standalone tool zip are no
/// downloads, so a name must END with what identifies it.
pub fn code_label(name: &str) -> Option<&'static str> {
    const LABELS: [(&str, &str); 4] = [
        ("arm64.dmg", "Apple Silicon DMG"),
        ("macos.dmg", "Universal DMG"),
        ("x86_64.dmg", "Intel x86_64 DMG"),
        ("macos.zip", "Universal ZIP"),
    ];
    LABELS
        .iter()
        .find(|(needle, _)| name.ends_with(needle))
        .map(|(_, label)| *label)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn semver(tag: &str) -> (u64, u64, u64) {
        let (a, b, c) = parse_semver(tag);
        (a.to_u64(), b.to_u64(), c.to_u64())
    }

    // The cases in sync_downloads_test.py.
    #[test]
    fn vitruvian_courier_links_update_only_vitruvian_courier() {
        let original = "      - id: vitruvian-speaker\n        version: \"1.0.0\"\n        downloads:\n          - label: Universal DMG\n            url: https://example.invalid/hs.dmg\n            size: 1 MB\n      - id: vitruvian-courier\n        version: \"0.3.0\"\n        downloads:\n          - label: Universal DMG\n            url: https://example.invalid/old.dmg\n            size: 1 MB\n          - label: Apple Silicon DMG\n            url: https://example.invalid/old-arm64.dmg\n            size: 1 MB\n";
        let mut cat = Catalog {
            content: original.to_string(),
        };
        cat.version("vitruvian-courier", "0.3.1").unwrap();
        cat.asset(
            VITRUVIAN_COURIER_SCOPE,
            "Universal DMG",
            "https://example.invalid/new.dmg",
            "2 MB",
        )
        .unwrap();
        assert!(cat
            .content
            .contains("id: vitruvian-courier\n        version: \"0.3.1\""));
        assert!(cat
            .content
            .contains("url: https://example.invalid/new.dmg\n            size: 2 MB"));
        // Vitruvian Speaker's block, before Vitruvian Courier's, is untouched.
        assert!(cat.content.contains("version: \"1.0.0\""));
        assert!(cat.content.contains("https://example.invalid/hs.dmg"));
        assert!(cat.content.contains("old-arm64.dmg"));
    }

    #[test]
    fn vitruvian_courier_without_a_catalog_entry_changes_nothing() {
        let original = "      - id: vitruvian-speaker\n        version: \"1.0.0\"\n        downloads:\n          - label: Universal DMG\n            url: https://example.invalid/hs.dmg\n            size: 1 MB\n";
        let mut cat = Catalog {
            content: original.to_string(),
        };
        cat.version("vitruvian-courier", "0.3.1").unwrap();
        cat.asset(
            VITRUVIAN_COURIER_SCOPE,
            "Universal DMG",
            "https://example.invalid/new.dmg",
            "2 MB",
        )
        .unwrap();
        assert_eq!(cat.content, original);
    }

    #[test]
    fn wand_watch_and_daytona_files_map_to_their_labels() {
        assert_eq!(
            wand_label("VitruvianWand-0.1.1-universal.dmg"),
            Some("Universal DMG")
        );
        assert_eq!(wand_label("VitruvianWand-0.1.1.dmg"), None);
        assert_eq!(
            wand_label("VitruvianWand-0.1.1-arm64.dmg"),
            Some("Apple Silicon DMG")
        );
        assert_eq!(
            wand_label("VitruvianWand-0.1.1-x86_64.dmg"),
            Some("Intel x86_64 DMG")
        );
        assert_eq!(
            wand_label("VitruvianWand-0.1.1-linux-x86_64.tar.gz"),
            Some("Linux x86_64 tar.gz")
        );
        assert_eq!(wand_label("VitruvianWand-0.1.1.apk"), Some("Android APK"));
        assert_eq!(wand_label("VitruvianWand-0.1.1-universal.zip"), None);
        assert_eq!(wand_label("VitruvianWand-0.1.1-macOS.zip"), None);
        assert_eq!(
            watch_label("VitruvianWatchPulse-0.1.2.apk"),
            Some("Pulse APK")
        );
        assert_eq!(
            watch_label("VitruvianWatchRemote-0.1.2.apk"),
            Some("Remote APK")
        );
        assert_eq!(
            watch_label("VitruvianWatchHome-0.1.2.apk"),
            Some("Home APK")
        );
        assert_eq!(
            watch_label("VitruvianWatchCode-0.1.2.apk"),
            Some("Code APK")
        );
        assert_eq!(watch_label("VitruvianWatchCode-0.1.2.apk.sha256"), None);
        assert_eq!(
            daytona_label("DaytonaPlatinum-0.1.8.apk"),
            Some("Watch Face APK")
        );
        assert_eq!(daytona_label("DaytonaPlatinum-0.1.8.apk.sha256"), None);
    }

    /// The live catalog: every label the sync writes must exist in its own
    /// entry, or the lazy scope regex would run on into the next entry and
    /// overwrite that entry's link instead.
    #[test]
    fn the_live_catalog_has_every_wand_watch_and_daytona_label() {
        let catalog = include_str!("../../../apps/web/vitruviansoftware-dev/_data/downloads.yml");
        let entry = |id: &str| -> String {
            let start = catalog
                .find(&format!("- id: {}\n", id))
                .unwrap_or_else(|| panic!("no {} entry", id));
            let rest = &catalog[start + 1..];
            let end = rest
                .find("\n      - id: ")
                .or_else(|| rest.find("\n  - id: "));
            rest[..end.unwrap_or(rest.len())].to_string()
        };
        let checks: [(&str, Vec<&str>); 3] = [
            (
                "vitruvian-wand",
                vec![
                    "Universal DMG",
                    "Apple Silicon DMG",
                    "Intel x86_64 DMG",
                    "Linux x86_64 tar.gz",
                    "Android APK",
                ],
            ),
            (
                "vitruvian-watch",
                vec!["Pulse APK", "Remote APK", "Home APK", "Code APK"],
            ),
            ("daytona-platinum", vec!["Watch Face APK"]),
        ];
        for (id, labels) in checks {
            let block = entry(id);
            assert!(block.contains("version: \""), "{} has no version", id);
            assert!(
                block.contains("releases_url: https://github.com/VitruvianSoftware/vitruvian-core/releases/tag/"),
                "{} has no tag releases_url",
                id
            );
            for label in labels {
                assert!(
                    block.contains(&format!("label: {}\n", label)),
                    "{} has no {} download",
                    id,
                    label
                );
            }
        }
    }

    #[test]
    fn a_wand_sync_touches_only_the_wand_entry() {
        let original = "      - id: vitruvian-remote\n        version: \"0.1.46\"\n        downloads:\n          - label: Android APK\n            url: https://example.invalid/remote.apk\n            size: 9 MB\n      - id: vitruvian-wand\n        version: \"0.1.1\"\n        downloads:\n          - label: Android APK\n            url: https://example.invalid/wand-old.apk\n            size: 9 MB\n        releases_url: https://github.com/VitruvianSoftware/vitruvian-core/releases/tag/vitruvian-wand-v0.1.1\n";
        let mut cat = Catalog {
            content: original.to_string(),
        };
        cat.version("vitruvian-wand", "0.1.2").unwrap();
        cat.releases_url("vitruvian-wand", "vitruvian-wand-v0.1.2")
            .unwrap();
        cat.asset(
            r"id:\s*vitruvian-wand\n[\s\S]*?",
            "Android APK",
            "https://example.invalid/wand-new.apk",
            "10 MB",
        )
        .unwrap();
        assert!(cat.content.contains("https://example.invalid/remote.apk"));
        assert!(cat.content.contains("version: \"0.1.46\""));
        assert!(cat
            .content
            .contains("id: vitruvian-wand\n        version: \"0.1.2\""));
        assert!(cat
            .content
            .contains("wand-new.apk\n            size: 10 MB"));
        assert!(cat.content.contains("releases/tag/vitruvian-wand-v0.1.2"));
    }

    #[test]
    fn vitruvian_codes_downloads_are_the_dmgs_and_the_macos_zip_only() {
        assert_eq!(
            code_label("VitruvianCode-1.33.0-macos.dmg"),
            Some("Universal DMG")
        );
        assert_eq!(
            code_label("VitruvianCode-1.33.0-arm64.dmg"),
            Some("Apple Silicon DMG")
        );
        assert_eq!(
            code_label("VitruvianCode-1.33.0-x86_64.dmg"),
            Some("Intel x86_64 DMG")
        );
        assert_eq!(
            code_label("VitruvianCode-1.33.0-macos.zip"),
            Some("Universal ZIP")
        );
        // The checksum beside the zip, `-universal.zip`, and the tool are no downloads.
        assert_eq!(code_label("VitruvianCode-1.33.0-macos.zip.sha256"), None);
        assert_eq!(code_label("VitruvianCode-1.33.0-universal.zip"), None);
        assert_eq!(code_label("vitruvian-code-tool-1.33.0.zip"), None);
    }

    // ---- the vrelay connector (Vitruvian Desktop Relay)

    fn catalog_with_cli() -> Catalog {
        Catalog {
            content: "  - id: cli\n    items:\n      - id: devx\n        version: \"0.75.1\"\n\n      - id: homelab\n        version: \"1.6.1\"\n        downloads:\n          - label: Universal DMG\n            url: https://example.invalid/old.dmg\n            size: 1 MB\n".to_string(),
        }
    }

    /// What a release's sync does to the entry, for one made-up release.
    fn sync_vrelay(cat: &mut Catalog, ver: &str) {
        let tag = format!("{}{}", VRELAY_PREFIX, ver);
        let base = format!(
            "https://github.com/VitruvianSoftware/vitruvian-core/releases/download/{}",
            tag
        );
        let files: Vec<(String, String, String)> = [
            (format!("vrelay-{ver}-darwin-arm64.tar.gz"), "47.2 MB"),
            (format!("vrelay-{ver}-darwin-arm64.tar.gz.sha256"), "104 B"),
            (format!("vitruvian-desktop-relay-mcp-{ver}.mcpb"), "2.1 KB"),
            (format!("something-else-{ver}.txt"), "1 KB"),
        ]
        .into_iter()
        .map(|(name, size)| (name.clone(), format!("{base}/{name}"), size.to_string()))
        .collect();
        cat.apply_vrelay_release(&tag, &files).unwrap();
    }

    #[test]
    fn vrelay_files_map_to_their_labels() {
        assert_eq!(
            vrelay_label("vrelay-0.1.1-darwin-arm64.tar.gz"),
            Some("Connector tarball")
        );
        assert_eq!(
            vrelay_label("vrelay-0.1.1-darwin-arm64.tar.gz.sha256"),
            Some("SHA-256 checksum")
        );
        assert_eq!(
            vrelay_label("vitruvian-desktop-relay-mcp-0.1.1.mcpb"),
            Some("Claude Desktop extension")
        );
        assert_eq!(vrelay_label("vrelay-0.1.1-linux-x86_64.tar.gz"), None);
        assert_eq!(vrelay_label("notes.txt"), None);
    }

    #[test]
    fn the_first_release_adds_the_vrelay_entry_with_no_stale_value() {
        let mut cat = catalog_with_cli();
        let before = cat.content.clone();
        sync_vrelay(&mut cat, "0.1.1");
        let c = &cat.content;
        // Added in the CLI category, before homelab, and nothing else moved.
        assert!(c.find("id: vitruvian-desktop-relay").unwrap() < c.find("id: homelab").unwrap());
        assert!(c.find("id: devx").unwrap() < c.find("id: vitruvian-desktop-relay").unwrap());
        assert!(c.contains("id: homelab\n        version: \"1.6.1\"\n"));
        assert!(c.contains("url: https://example.invalid/old.dmg"), "{c}");
        assert_eq!(c.replace(VRELAY_ENTRY, "").len() > 0, true);
        assert!(before.len() < c.len());
        // Every value that depends on the release is the release's, none pending
        // and none the template's 0.0.0.
        let block =
            &c[c.find("id: vitruvian-desktop-relay").unwrap()..c.find("id: homelab").unwrap()];
        assert!(!block.contains("pending"), "{block}");
        assert!(!block.contains("0.0.0"), "{block}");
        assert!(block.contains("version: \"0.1.1\""));
        assert!(block.contains("releases/tag/vitruvian-relay-connector-v0.1.1"));
        assert!(block.contains("command: v=0.1.1; base="));
        assert!(block.contains("releases/download/vitruvian-relay-connector-v0.1.1/vrelay-0.1.1-darwin-arm64.tar.gz\n            size: 47.2 MB"));
        assert!(block.contains("vrelay-0.1.1-darwin-arm64.tar.gz.sha256\n            size: 104 B"));
        assert!(block.contains("vitruvian-desktop-relay-mcp-0.1.1.mcpb\n            size: 2.1 KB"));
    }

    #[test]
    fn a_later_release_updates_the_entry_in_place_and_nothing_else() {
        let mut cat = catalog_with_cli();
        sync_vrelay(&mut cat, "0.1.1");
        let first = cat.content.clone();
        // Again with the same release: no change at all.
        sync_vrelay(&mut cat, "0.1.1");
        assert_eq!(cat.content, first);
        // A newer one: the version, tag, links, sizes and the install line
        // follow; the other entries do not move.
        sync_vrelay(&mut cat, "0.2.0");
        assert_eq!(
            cat.content.matches("id: vitruvian-desktop-relay").count(),
            1
        );
        assert!(!cat.content.contains("0.1.1"), "{}", cat.content);
        assert!(cat.content.contains("command: v=0.2.0; base="));
        assert!(cat.content.contains("version: \"0.2.0\""));
        assert!(cat.content.contains("url: https://example.invalid/old.dmg"));
        assert!(cat
            .content
            .contains("id: homelab\n        version: \"1.6.1\""));
    }

    #[test]
    fn the_vrelay_entry_goes_nowhere_without_its_anchor() {
        let mut cat = Catalog {
            content: "  - id: cli\n    items:\n      - id: devx\n".to_string(),
        };
        assert!(cat.add_vrelay_entry().is_err());
        assert!(!cat.content.contains("vitruvian-desktop-relay"));
    }

    /// The real catalog has the anchor the entry is added before, and an
    /// entry that is there (once a release has put it there) has every label
    /// the sync writes, a tag link and an install line.
    #[test]
    fn the_live_catalog_takes_the_vrelay_entry() {
        let catalog = include_str!("../../../apps/web/vitruviansoftware-dev/_data/downloads.yml");
        assert!(
            catalog.contains(VRELAY_BEFORE),
            "no anchor for the vrelay entry"
        );
        let mut cat = Catalog {
            content: catalog.to_string(),
        };
        sync_vrelay(&mut cat, "9.9.9");
        let at = cat.content.find("id: vitruvian-desktop-relay").unwrap();
        let rest = &cat.content[at..];
        let block = &rest[..rest.find("\n      - id: ").unwrap()];
        for label in [
            "Connector tarball",
            "SHA-256 checksum",
            "Claude Desktop extension",
        ] {
            assert!(block.contains(&format!("label: {label}\n")), "{label}");
        }
        assert!(!block.contains("pending"));
        if let Some(live) = catalog.find("- id: vitruvian-desktop-relay\n") {
            let live = &catalog[live..];
            let live = &live[..live.find("\n      - id: ").unwrap_or(live.len())];
            for label in [
                "Connector tarball",
                "SHA-256 checksum",
                "Claude Desktop extension",
            ] {
                assert!(live.contains(&format!("label: {label}\n")), "live: {label}");
            }
            assert!(live.contains("command: v="));
            assert!(live.contains("releases/tag/vitruvian-relay-connector-v"));
            assert!(!live.contains("pending"));
        }
    }

    #[test]
    fn test_parse_semver() {
        assert_eq!(semver("v1.2.3"), (1, 2, 3));
        assert_eq!(semver("vitruvian-speaker-v1.11.0"), (1, 11, 0));
        assert_eq!(semver("vitruvian-atrium-v3.37.1"), (3, 37, 1));
        assert_eq!(semver("vitruvian-code-1.34.0"), (1, 34, 0));
        assert_eq!(semver("0.1.2"), (0, 1, 2));
        assert_eq!(semver("no-numbers"), (0, 0, 0));
    }

    #[test]
    fn parse_semver_edges() {
        assert_eq!(semver("v1.2"), (1, 2, 0));
        assert_eq!(semver("v1.2."), (1, 2, 0));
        assert_eq!(semver("x1.y2.3.4"), (2, 3, 4));
        assert_eq!(semver("v\u{0661}.\u{0662}"), (1, 2, 0));
        assert!(parse_semver("v99999999999999999999.0") > parse_semver("v9999999999999999999.0"));
    }

    fn size(n: f64) -> String {
        format_size(&Value::Float(n)).unwrap()
    }

    #[test]
    fn test_format_size_kilobytes() {
        assert_eq!(
            format_size(&Value::Int((500 * 1024).to_string())).unwrap(),
            "500 KB"
        );
        assert_eq!(
            format_size(&Value::Int((994 * 1024).to_string())).unwrap(),
            "994 KB"
        );
    }

    #[test]
    fn test_format_size_megabytes() {
        assert_eq!(
            format_size(&Value::Int((4 * 1024 * 1024).to_string())).unwrap(),
            "4.0 MB"
        );
        assert_eq!(
            format_size(&Value::Int((10 * 1024 * 1024).to_string())).unwrap(),
            "10 MB"
        );
        let n = (78.3f64 * 1024.0 * 1024.0) as i64;
        assert_eq!(format_size(&Value::Int(n.to_string())).unwrap(), "78.3 MB");
    }

    #[test]
    fn format_size_edges() {
        assert_eq!(size(512.0), "0 KB"); // 0.5 rounds to even
        assert_eq!(size(1536.0), "2 KB");
        assert_eq!(size(2560.0), "2 KB");
        assert_eq!(size(-512.0), "0 KB");
        assert_eq!(size(f64::NAN), "nan MB");
        assert_eq!(size(f64::INFINITY), "inf MB");
        assert_eq!(size(25.0 * 1024.0 * 1024.0), "25 MB");
        assert_eq!(size(25.5 * 1024.0 * 1024.0), "25.5 MB");
        assert_eq!(format_size(&Value::Bool(true)).unwrap(), "0 KB");
        assert_eq!(format_size(&Value::Null).unwrap_err().class, "TypeError");
        assert_eq!(
            format_size(&Value::Float(f64::NEG_INFINITY))
                .unwrap_err()
                .class,
            "OverflowError"
        );
    }
}
