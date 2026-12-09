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

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub mod auth_lib;
pub mod crypto;
pub mod device;
pub mod errors;
pub mod ids;
pub mod migration_guard;
pub mod presence;
pub mod scanner_reject;
pub mod schemas;
pub mod secrets;
pub mod server;
pub mod services;
pub mod store;
pub mod sync_events;
pub mod tiers;
pub mod tombstones;
pub mod workos;

#[cfg(test)]
mod tests_integration;
#[cfg(test)]
mod tests_unit;

// ============================================================================
// 1. Prisma Client Generation & Post-Processing (`generate-client.cjs`)
// ============================================================================

pub const GENERATED_DIR: &str = "src/generated/prisma";
pub const DEFAULT_PRISMA_SCHEMA: &str = "prisma/schema.prisma";

/// Recursively collect `.ts` source files (excluding `.d.ts` declaration files)
/// inside `dir` in deterministic sorted order.
pub fn collect_ts_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return out,
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|de| de.path())).collect();
    paths.sort();

    for p in paths {
        if p.is_dir() {
            out.extend(collect_ts_files(&p));
        } else if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            if name.ends_with(".ts") && !name.ends_with(".d.ts") {
                out.push(p);
            }
        }
    }
    out
}

/// Remove the `.ts` source files after TypeScript compilation so downstream
/// `ts_project` targets consume `.d.ts` for types and `.js` at runtime.
pub fn strip_ts_sources(files: &[PathBuf]) -> Result<usize, String> {
    let mut removed = 0usize;
    for f in files {
        fs::remove_file(f).map_err(|e| format!("Failed to unlink {}: {e}", f.display()))?;
        removed += 1;
    }
    Ok(removed)
}

pub fn run_generate_client(schema_path: &str, generated_dir: &Path) -> Result<usize, String> {
    let status = Command::new("npx")
        .args(["prisma", "generate", &format!("--schema={schema_path}")])
        .status()
        .map_err(|e| format!("Failed to execute prisma generate: {e}"))?;
    if !status.success() {
        return Err(format!(
            "prisma generate failed with exit code {}",
            status.code().unwrap_or(1)
        ));
    }

    let files = collect_ts_files(generated_dir);
    if !files.is_empty() {
        let mut tsc_cmd = Command::new("npx");
        tsc_cmd.args([
            "tsc",
            "--module",
            "NodeNext",
            "--target",
            "ES2022",
            "--moduleResolution",
            "NodeNext",
            "--declaration",
            "--esModuleInterop",
            "--resolveJsonModule",
            "--skipLibCheck",
        ]);
        for f in &files {
            tsc_cmd.arg(f);
        }
        let tsc_status = tsc_cmd
            .status()
            .map_err(|e| format!("Failed to execute tsc on generated Prisma client: {e}"))?;
        if !tsc_status.success() {
            return Err(format!(
                "tsc failed on generated Prisma client with exit code {}",
                tsc_status.code().unwrap_or(1)
            ));
        }
    }

    strip_ts_sources(&files)
}

// ============================================================================
// 2. Migration Deployment & Expand/Contract Phase Guard (`migrate_deploy_bin`)
// ============================================================================

pub const DEFAULT_DEPLOY_SCHEMA: &str = "apps/suites/vitruvian-tabs/api/prisma/schema.prisma";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationPhase {
    Expand,
    Contract,
}

impl MigrationPhase {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "expand" => Ok(Self::Expand),
            "contract" => Ok(Self::Contract),
            other => Err(format!(
                "migrate-deploy: --phase must be \"expand\" or \"contract\" (got \"{other}\")"
            )),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Expand => "expand",
            Self::Contract => "contract",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrateDeployConfig {
    pub schema: String,
    pub phase: MigrationPhase,
}

/// Parse `--schema <path>` and `--phase <expand|contract>` (also `--flag=value`).
///
/// Mirrors the Node wrapper this replaced: the FIRST occurrence of a flag
/// wins (it used `process.argv.indexOf`), unknown arguments are ignored, and a
/// bad phase exits 2. A flag with no value is also exit 2 -- the old wrapper
/// rejected a bare `--phase` the same way (it read `undefined`), and a bare
/// `--schema` crashed it; failing fast with a message is the safe equivalent.
pub fn parse_migrate_deploy_args(args: &[String]) -> Result<MigrateDeployConfig, (i32, String)> {
    let mut schema: Option<String> = None;
    let mut phase_str: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f == "--schema" || f == "--phase" => (f, Some(v.to_string())),
            _ => (arg, None),
        };
        if flag == "--schema" || flag == "--phase" {
            let value = match inline {
                Some(v) => v,
                None => {
                    i += 1;
                    match args.get(i) {
                        Some(v) => v.clone(),
                        None => return Err((2, format!("migrate-deploy: {flag} needs a value"))),
                    }
                }
            };
            let slot = if flag == "--schema" {
                &mut schema
            } else {
                &mut phase_str
            };
            if slot.is_none() {
                *slot = Some(value);
            }
        }
        i += 1;
    }

    let schema = schema.unwrap_or_else(|| DEFAULT_DEPLOY_SCHEMA.to_string());
    let phase =
        MigrationPhase::parse(phase_str.as_deref().unwrap_or("expand")).map_err(|msg| (2, msg))?;
    Ok(MigrateDeployConfig { schema, phase })
}

pub fn prisma_config_path_for_schema(schema: &str) -> PathBuf {
    let schema_dir = Path::new(schema).parent().unwrap_or_else(|| Path::new("."));
    schema_dir.join("..").join("prisma.config.ts")
}

pub fn prepare_migrate_env(
    ambient: &BTreeMap<String, String>,
    cwd: &Path,
) -> BTreeMap<String, String> {
    let mut env = ambient.clone();
    env.insert("PRISMA_HIDE_UPDATE_MESSAGE".to_string(), "1".to_string());

    for key in ["PRISMA_SCHEMA_ENGINE_BINARY", "PRISMA_QUERY_ENGINE_LIBRARY"] {
        if let Some(val) = env.get(key).cloned() {
            if !val.is_empty() {
                let p = Path::new(&val);
                let resolved = if p.is_absolute() {
                    p.to_path_buf()
                } else {
                    cwd.join(p)
                };
                env.insert(key.to_string(), resolved.display().to_string());
            }
        }
    }
    env
}

/// Pure parser (unit-testable without Prisma or a database): extracts unique
/// `*_contract` migration names that Prisma lists under `"…have not yet been applied"`.
pub fn contracts_in_status(status_output: &str) -> Vec<String> {
    let lower = status_output.to_ascii_lowercase();
    let marker = match lower.find("not yet been applied") {
        Some(idx) => idx,
        None => return Vec::new(),
    };
    let tail = &status_output[marker..];
    let candidates = extract_migration_identifiers(tail);
    let mut unique = Vec::new();
    for name in candidates {
        if name.ends_with("_contract") && !unique.contains(&name) {
            unique.push(name);
        }
    }
    unique
}

fn extract_migration_identifiers(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 15 < bytes.len() {
        // Match \d{14}_[A-Za-z0-9_]+
        let is_14_digits = bytes[i..i + 14].iter().all(|b| b.is_ascii_digit());
        if is_14_digits && bytes[i + 14] == b'_' {
            let mut end = i + 15;
            while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                end += 1;
            }
            if end > i + 15 {
                out.push(text[i..end].to_string());
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Contract migration directories present in the source tree (name ends in `_contract`).
pub fn contract_dirs_on_disk(schema: &str) -> Vec<String> {
    let schema_dir = Path::new(schema).parent().unwrap_or_else(|| Path::new("."));
    let migrations_dir = schema_dir.join("migrations");
    let entries = match fs::read_dir(migrations_dir) {
        Ok(rd) => rd,
        Err(_) => return Vec::new(),
    };
    let mut dirs: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.ends_with("_contract"))
        .collect();
    dirs.sort();
    dirs
}

/// Evaluate the expand-phase guard given `migrate status` output.
pub fn verify_expand_phase_status(status_output: &str) -> Result<(), (i32, String)> {
    let lower = status_output.to_ascii_lowercase();
    if !lower.contains("not yet been applied") && !lower.contains("up to date") {
        return Err((
            3,
            format!(
                "migrate-deploy: a *_contract migration exists but `migrate status` could \
not be read, so we cannot confirm it is already applied. Refusing the \
EXPAND phase to avoid sweeping a backward-incompatible migration into a \
blue-green rollout. Apply contracts deliberately via `--phase contract`. \
Status output:\n{status_output}"
            ),
        ));
    }

    let pending = contracts_in_status(status_output);
    if !pending.is_empty() {
        let bullets = pending
            .iter()
            .map(|c| format!("  - {c}"))
            .collect::<Vec<_>>()
            .join("\n");
        return Err((
            3,
            format!(
                "migrate-deploy: refusing to apply in the EXPAND phase -- `migrate deploy` \
would sweep in {} pending *_contract migration(s):\n{}\n\
Contract (backward-incompatible) migrations must be applied deliberately, \
AFTER the new revision has soaked, via `--phase contract`. See \
docs/engineering/application-development-principles.md#expandcontract-migrations.",
                pending.len(),
                bullets
            ),
        ));
    }

    Ok(())
}

/// Runs `op`, retrying while the kernel reports the executable as busy (ETXTBSY).
///
/// Linux refuses to exec a file that some process still has open for writing.
/// In a multithreaded test binary that can happen to a newly written script
/// when another thread forks between the write and the exec and briefly
/// inherits the write descriptor until it execs. A few short retries clear
/// that microsecond window; any other error, or a file that stays busy, is
/// returned unchanged.
fn retry_busy<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut delay = Duration::from_millis(5);
    for _ in 0..6 {
        match op() {
            Err(e) if e.kind() == io::ErrorKind::ExecutableFileBusy => {
                thread::sleep(delay);
                delay *= 2;
            }
            other => return other,
        }
    }
    op()
}

/// The whole `migrate_deploy_bin` flow, with the Prisma CLI injected so tests
/// can stand in a fake one. Returns the process exit code:
///   2  bad arguments;
///   3  EXPAND phase refused (a pending `*_contract` migration, or a contract
///      exists on disk and `migrate status` could not be read: fail closed);
///   otherwise `prisma migrate deploy`'s own exit code (1 if it was killed or
///   could not be started).
///
/// `migrate status` is consulted only in the expand phase AND only when a
/// `*_contract` directory exists on disk, so a normal deploy pays nothing extra.
/// Concurrency and retries are Prisma's: `migrate deploy` takes its own
/// Postgres advisory lock, and this wrapper adds no retry (a failed migration
/// must stop the rollout, not be re-attempted).
pub fn run_migrate_deploy(
    args: &[String],
    ambient: &BTreeMap<String, String>,
    cwd: &Path,
    prisma_cli: &Path,
) -> i32 {
    let cfg = match parse_migrate_deploy_args(args) {
        Ok(c) => c,
        Err((code, msg)) => {
            eprintln!("{msg}");
            return code;
        }
    };

    let env = prepare_migrate_env(ambient, cwd);
    let schema_arg = format!("--schema={}", cfg.schema);
    let config_arg = format!(
        "--config={}",
        prisma_config_path_for_schema(&cfg.schema).display()
    );

    if cfg.phase == MigrationPhase::Expand && !contract_dirs_on_disk(&cfg.schema).is_empty() {
        let combined = match retry_busy(|| {
            Command::new(prisma_cli)
                .args(["migrate", "status", &schema_arg, &config_arg])
                .env_clear()
                .envs(&env)
                .output()
        }) {
            Ok(o) => format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ),
            // Unreadable status: verify_expand_phase_status fails closed on it.
            Err(e) => format!("could not start {}: {e}", prisma_cli.display()),
        };
        if let Err((code, msg)) = verify_expand_phase_status(&combined) {
            eprintln!("{msg}");
            return code;
        }
    }

    match retry_busy(|| {
        Command::new(prisma_cli)
            .args(["migrate", "deploy", &schema_arg, &config_arg])
            .env_clear()
            .envs(&env)
            .status()
    }) {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!(
                "migrate-deploy: could not start the Prisma CLI at {}: {e}",
                prisma_cli.display()
            );
            1
        }
    }
}

// ============================================================================
// 3. E2E Test User Seeding, JWT Signing, and DB Helpers (`seed-test-user.ts`)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestUserSpec {
    pub id: &'static str,
    pub email: &'static str,
    pub name: &'static str,
    pub tier: &'static str,
}

pub const TEST_USER: TestUserSpec = TestUserSpec {
    id: "00000000-0000-0000-0000-e2e000000000",
    email: "e2e-test@tabula.dev",
    name: "E2E Test User",
    tier: "free",
};

pub const CONV_TEST_USER: TestUserSpec = TestUserSpec {
    id: "00000000-0000-0000-0000-e2e000000002",
    email: "e2e-conv@tabula.dev",
    name: "E2E Convergence User",
    tier: "free",
};

pub const ALL_SEED_USERS: &[TestUserSpec] = &[TEST_USER, CONV_TEST_USER];

pub const VALID_PRISMA_MODELS: &[&str] = &[
    "user",
    "workspace",
    "tab",
    "backup",
    "session",
    "spaceGroup",
    "section",
    "resource",
    "note",
    "task",
    "spaceCollaborator",
    "shareLink",
];

pub fn resolve_prisma_model_name(input: &str) -> Result<&'static str, String> {
    let lower = input.to_ascii_lowercase();
    for &m in VALID_PRISMA_MODELS {
        if m.to_ascii_lowercase() == lower {
            return Ok(m);
        }
    }
    Err(format!(
        "Error: Model \"{input}\" not found. Available models: {}",
        VALID_PRISMA_MODELS.join(", ")
    ))
}

pub fn escape_sql_literal(val: &str) -> String {
    val.replace('\'', "''")
}

/// Build an idempotent PostgreSQL `INSERT ... ON CONFLICT ("id") DO UPDATE` statement
/// matching the `prisma.user.upsert(...)` in `seed-test-user.ts`.
pub fn build_user_upsert_sql(user: &TestUserSpec) -> String {
    format!(
        "INSERT INTO \"users\" (\"id\", \"email\", \"name\", \"tier\", \"updated_at\") \
VALUES ('{}', '{}', '{}', '{}', CURRENT_TIMESTAMP) \
ON CONFLICT (\"id\") DO UPDATE SET \
\"email\" = EXCLUDED.\"email\", \
\"name\" = EXCLUDED.\"name\", \
\"tier\" = EXCLUDED.\"tier\", \
\"updated_at\" = CURRENT_TIMESTAMP;",
        escape_sql_literal(user.id),
        escape_sql_literal(user.email),
        escape_sql_literal(user.name),
        escape_sql_literal(user.tier),
    )
}

/// Format deterministic bcrypt-compatible hash string for test fixtures.
pub fn deterministic_test_bcrypt_hash(password: &str, cost: u32) -> String {
    let digest = sha256(password.as_bytes());
    let b64 = base64url_encode(&digest);
    // Bcrypt hashes are 60 chars: `$2b$<2-digit cost>$<22-char salt><31-char hash>`
    let salt = "tabulae2etestsaltvalue"; // 22 chars
    let mut hash_part = b64.replace('-', ".").replace('_', "/");
    while hash_part.len() < 31 {
        hash_part.push('A');
    }
    hash_part.truncate(31);
    format!("$2b${cost:02}${salt}{hash_part}")
}

/// Sign an RFC 7519 HS256 JWT token for the given test user with a 24-hour expiration,
/// matching `jwt.sign({ id, email, tier }, jwtSecret, { expiresIn: "24h" })`.
pub fn sign_test_user_jwt(user: &TestUserSpec, jwt_secret: &str, issued_at_secs: u64) -> String {
    let exp = issued_at_secs + 24 * 60 * 60;
    let header_json = r#"{"alg":"HS256","typ":"JWT"}"#;
    let payload_json = format!(
        r#"{{"id":"{}","email":"{}","tier":"{}","iat":{},"exp":{}}}"#,
        user.id, user.email, user.tier, issued_at_secs, exp
    );
    let header_b64 = base64url_encode(header_json.as_bytes());
    let payload_b64 = base64url_encode(payload_json.as_bytes());
    let signing_input = format!("{header_b64}.{payload_b64}");
    let sig = hmac_sha256(jwt_secret.as_bytes(), signing_input.as_bytes());
    let sig_b64 = base64url_encode(&sig);
    format!("{signing_input}.{sig_b64}")
}

pub fn format_seed_stdout(user: &TestUserSpec, token: &str) -> String {
    [
        "[seed-test-user] Starting...".to_string(),
        format!("[seed-test-user] User created/updated: {}", TEST_USER.email),
        format!(
            "[seed-test-user] User created/updated: {}",
            CONV_TEST_USER.email
        ),
        "[seed-test-user] Token generated successfully".to_string(),
        format!("E2E_TEST_TOKEN={token}"),
        format!("E2E_TEST_USER_ID={}", user.id),
        format!("E2E_TEST_USER_EMAIL={}", user.email),
    ]
    .join("\n")
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_700_000_000)
}

// ============================================================================
// Pure-Rust SHA-256, HMAC-SHA256, and Base64URL (Zero External Dependencies)
// ============================================================================

const K256: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];

        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K256[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha256(key);
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }

    let mut inner = Vec::with_capacity(64 + message.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(message);
    let inner_hash = sha256(&inner);

    let mut outer = Vec::with_capacity(64 + 32);
    outer.extend_from_slice(&opad);
    outer.extend_from_slice(&inner_hash);
    sha256(&outer)
}

pub fn base64url_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((input.len() * 4).div_ceil(3));
    let mut i = 0;
    while i + 3 <= input.len() {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8) | (input[i + 2] as u32);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push(TABLE[(n & 0x3f) as usize] as char);
        i += 3;
    }
    let rem = input.len() - i;
    if rem == 1 {
        let n = (input[i] as u32) << 16;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
    } else if rem == 2 {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

    static COUNTER: AtomicUsize = AtomicUsize::new(1);

    fn mk_tmp() -> PathBuf {
        let id = COUNTER.fetch_add(1, AtomicOrdering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "vitruvian-tabs-api-tools-rs-test-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn collect_and_strip_ts_sources_keeps_js_and_dts() {
        let root = mk_tmp();
        let sub = root.join("models");
        fs::create_dir_all(&sub).unwrap();

        fs::write(root.join("client.ts"), "export const x = 1;").unwrap();
        fs::write(root.join("client.js"), "exports.x = 1;").unwrap();
        fs::write(root.join("client.d.ts"), "export declare const x: number;").unwrap();
        fs::write(sub.join("user.ts"), "export interface User {}").unwrap();
        fs::write(sub.join("user.d.ts"), "export interface User {}").unwrap();

        let ts_files = collect_ts_files(&root);
        assert_eq!(ts_files.len(), 2);
        assert!(ts_files.iter().any(|p| p.ends_with("client.ts")));
        assert!(ts_files.iter().any(|p| p.ends_with("models/user.ts")));

        let removed = strip_ts_sources(&ts_files).unwrap();
        assert_eq!(removed, 2);
        assert!(!root.join("client.ts").exists());
        assert!(!sub.join("user.ts").exists());
        assert!(root.join("client.js").exists());
        assert!(root.join("client.d.ts").exists());
        assert!(sub.join("user.d.ts").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn contracts_in_status_extracts_pending_contracts_only() {
        let up_to_date = "\
Prisma schema loaded from prisma/schema.prisma
Datasource \"db\": PostgreSQL database \"postgres\"

10 migrations found in prisma/migrations
Database schema is up to date!
";
        assert!(contracts_in_status(up_to_date).is_empty());

        let mixed_status = "\
Prisma schema loaded from prisma/schema.prisma
Following migrations have already been applied:
  20251207000000_init
  20260601000000_drop_legacy_contract

Following 3 migrations have not yet been applied:
20260615000000_add_sharing_acl
20260620000000_remove_old_column_contract
20260621000000_cleanup_indexes_contract
20260620000000_remove_old_column_contract
";
        assert_eq!(
            contracts_in_status(mixed_status),
            vec![
                "20260620000000_remove_old_column_contract".to_string(),
                "20260621000000_cleanup_indexes_contract".to_string(),
            ]
        );
    }

    #[test]
    fn verify_expand_phase_status_enforces_fail_closed_and_contract_block() {
        let unreadable = verify_expand_phase_status("Error: P1001 Can't reach database");
        assert_eq!(unreadable.unwrap_err().0, 3);

        let pending_contract = "\
Following migration have not yet been applied:
20260620000000_remove_old_column_contract
";
        let err = verify_expand_phase_status(pending_contract).unwrap_err();
        assert_eq!(err.0, 3);
        assert!(err.1.contains("20260620000000_remove_old_column_contract"));

        let pending_expand_only = "\
Following migration have not yet been applied:
20260615000000_add_sharing_acl
";
        assert!(verify_expand_phase_status(pending_expand_only).is_ok());
    }

    #[test]
    fn parse_migrate_deploy_args_and_env_resolution() {
        let cfg = parse_migrate_deploy_args(&[
            "--schema".to_string(),
            "custom/prisma/schema.prisma".to_string(),
            "--phase".to_string(),
            "contract".to_string(),
        ])
        .unwrap();
        assert_eq!(cfg.schema, "custom/prisma/schema.prisma");
        assert_eq!(cfg.phase, MigrationPhase::Contract);

        let bad = parse_migrate_deploy_args(&["--phase".to_string(), "invalid".to_string()]);
        assert_eq!(bad.unwrap_err().0, 2);

        let mut ambient = BTreeMap::new();
        ambient.insert(
            "PRISMA_SCHEMA_ENGINE_BINARY".to_string(),
            "prisma/schema-engine".to_string(),
        );
        let env = prepare_migrate_env(&ambient, Path::new("/workspace/api"));
        assert_eq!(
            env.get("PRISMA_HIDE_UPDATE_MESSAGE").map(String::as_str),
            Some("1")
        );
        assert_eq!(
            env.get("PRISMA_SCHEMA_ENGINE_BINARY").map(String::as_str),
            Some("/workspace/api/prisma/schema-engine")
        );
    }

    #[test]
    fn contracts_in_status_matches_the_migration_safety_cases() {
        // The four cases the retired tools/ci/migration-safety.sh used to run against the
        // Node wrapper's parser, kept here next to the parser they guard.
        assert_eq!(
            contracts_in_status(
                "Following migration have not yet been applied:\n20260701000000_add_col\n20260702000000_drop_ws_id_contract"
            ),
            vec!["20260702000000_drop_ws_id_contract".to_string()]
        );
        assert!(contracts_in_status(
            "Following migration have not yet been applied:\n20260701000000_add_col"
        )
        .is_empty());
        assert!(contracts_in_status("Database schema is up to date!").is_empty());
        assert!(contracts_in_status(
            "Following migration have not yet been applied:\n20260701000000_contract_terms"
        )
        .is_empty());
        // Applied contracts listed BEFORE the marker are not pending.
        assert!(contracts_in_status(
            "Following migrations have already been applied:\n20260601000000_drop_contract\nFollowing migration have NOT YET BEEN APPLIED:\n20260701000000_add_col"
        )
        .is_empty());
    }

    #[test]
    fn parse_migrate_deploy_args_matches_the_node_wrapper() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        // Defaults.
        let cfg = parse_migrate_deploy_args(&[]).unwrap();
        assert_eq!(cfg.schema, DEFAULT_DEPLOY_SCHEMA);
        assert_eq!(cfg.phase, MigrationPhase::Expand);
        // First occurrence wins (the wrapper used argv.indexOf).
        let cfg = parse_migrate_deploy_args(&s(&[
            "--phase",
            "contract",
            "--phase",
            "expand",
            "--schema",
            "a/s.prisma",
            "--schema",
            "b/s.prisma",
        ]))
        .unwrap();
        assert_eq!(cfg.phase, MigrationPhase::Contract);
        assert_eq!(cfg.schema, "a/s.prisma");
        // `--flag=value` and unknown arguments.
        let cfg = parse_migrate_deploy_args(&s(&[
            "--verbose",
            "--phase=contract",
            "--schema=x/y.prisma",
        ]))
        .unwrap();
        assert_eq!(cfg.phase, MigrationPhase::Contract);
        assert_eq!(cfg.schema, "x/y.prisma");
        // A flag with no value, or a bad phase, is a usage error (exit 2).
        assert_eq!(
            parse_migrate_deploy_args(&s(&["--phase"])).unwrap_err().0,
            2
        );
        assert_eq!(
            parse_migrate_deploy_args(&s(&["--schema"])).unwrap_err().0,
            2
        );
        let bad = parse_migrate_deploy_args(&s(&["--phase", "Expand"])).unwrap_err();
        assert_eq!(bad.0, 2);
        assert_eq!(
            bad.1,
            "migrate-deploy: --phase must be \"expand\" or \"contract\" (got \"Expand\")"
        );
    }

    /// A stand-in Prisma CLI: records each invocation (args + two env vars) to
    /// `calls.log`, prints `status.txt` for `migrate status`, and exits with
    /// the code in `deploy_exit` for `migrate deploy`.
    struct FakePrisma {
        root: PathBuf,
        cli: PathBuf,
        schema: String,
    }

    impl FakePrisma {
        fn new(contract_on_disk: bool, status: Option<&str>, deploy_exit: i32) -> Self {
            use std::os::unix::fs::PermissionsExt;
            let root = mk_tmp();
            let migrations = root.join("prisma").join("migrations");
            fs::create_dir_all(migrations.join("20260101000000_init")).unwrap();
            if contract_on_disk {
                fs::create_dir_all(migrations.join("20260701000000_drop_col_contract")).unwrap();
            }
            if let Some(st) = status {
                fs::write(root.join("status.txt"), st).unwrap();
            }
            fs::write(root.join("deploy_exit"), deploy_exit.to_string()).unwrap();
            let cli = root.join("prisma-cli");
            fs::write(
                &cli,
                format!(
                    "#!/bin/sh\n\
                     d='{}'\n\
                     echo \"$* | hide=$PRISMA_HIDE_UPDATE_MESSAGE | engine=$PRISMA_SCHEMA_ENGINE_BINARY\" >> \"$d/calls.log\"\n\
                     if [ \"$2\" = status ]; then\n\
                       [ -f \"$d/status.txt\" ] || {{ echo 'Error: P1001 unreachable' >&2; exit 1; }}\n\
                       cat \"$d/status.txt\"; exit 1\n\
                     fi\n\
                     exit \"$(cat \"$d/deploy_exit\")\"\n",
                    root.display()
                ),
            )
            .unwrap();
            fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
            let schema = root
                .join("prisma")
                .join("schema.prisma")
                .display()
                .to_string();
            Self { root, cli, schema }
        }

        fn run(&self, phase: &str) -> i32 {
            let mut ambient = BTreeMap::new();
            ambient.insert("PATH".to_string(), "/usr/bin:/bin".to_string());
            ambient.insert(
                "PRISMA_SCHEMA_ENGINE_BINARY".to_string(),
                "engines/schema-engine".to_string(),
            );
            let args = vec![
                "--schema".to_string(),
                self.schema.clone(),
                "--phase".to_string(),
                phase.to_string(),
            ];
            run_migrate_deploy(&args, &ambient, Path::new("/ws"), &self.cli)
        }

        fn calls(&self) -> Vec<String> {
            fs::read_to_string(self.root.join("calls.log"))
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect()
        }
    }

    impl Drop for FakePrisma {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn run_migrate_deploy_without_contracts_skips_status_and_passes_the_exit_code_through() {
        let f = FakePrisma::new(false, None, 7);
        assert_eq!(f.run("expand"), 7);
        let calls = f.calls();
        assert_eq!(calls.len(), 1, "{calls:?}");
        let config = Path::new(&f.schema)
            .parent()
            .unwrap()
            .join("..")
            .join("prisma.config.ts");
        assert_eq!(
            calls[0],
            format!(
                "migrate deploy --schema={} --config={} | hide=1 | engine=/ws/engines/schema-engine",
                f.schema,
                config.display()
            )
        );
    }

    #[test]
    fn run_migrate_deploy_expand_refuses_a_pending_contract() {
        let f = FakePrisma::new(
            true,
            Some("Following migration have not yet been applied:\n20260701000000_drop_col_contract\n"),
            0,
        );
        assert_eq!(f.run("expand"), 3);
        let calls = f.calls();
        assert_eq!(calls.len(), 1, "deploy must not run: {calls:?}");
        assert!(calls[0].starts_with("migrate status "), "{calls:?}");
    }

    #[test]
    fn run_migrate_deploy_expand_proceeds_when_the_contract_is_already_applied() {
        let f = FakePrisma::new(true, Some("Database schema is up to date!\n"), 0);
        assert_eq!(f.run("expand"), 0);
        let calls = f.calls();
        assert_eq!(calls.len(), 2, "{calls:?}");
        assert!(calls[0].starts_with("migrate status "));
        assert!(calls[1].starts_with("migrate deploy "));
    }

    #[test]
    fn run_migrate_deploy_expand_fails_closed_when_status_is_unreadable() {
        let f = FakePrisma::new(true, None, 0);
        assert_eq!(f.run("expand"), 3);
        assert_eq!(f.calls().len(), 1, "deploy must not run");
    }

    #[test]
    fn run_migrate_deploy_contract_phase_applies_everything_without_status() {
        let f = FakePrisma::new(
            true,
            Some("Following migration have not yet been applied:\n20260701000000_drop_col_contract\n"),
            0,
        );
        assert_eq!(f.run("contract"), 0);
        let calls = f.calls();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert!(calls[0].starts_with("migrate deploy "));
    }

    #[test]
    fn retry_busy_recovers_from_executable_busy_and_preserves_other_errors() {
        let mut busy_then_ok = 0;
        let ok = retry_busy(|| {
            busy_then_ok += 1;
            if busy_then_ok < 3 {
                Err(io::Error::from(io::ErrorKind::ExecutableFileBusy))
            } else {
                Ok(42)
            }
        });
        assert_eq!(ok.unwrap(), 42);
        assert_eq!(busy_then_ok, 3);

        let mut other_err = 0;
        let err = retry_busy::<()>(|| {
            other_err += 1;
            Err(io::Error::from(io::ErrorKind::NotFound))
        })
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert_eq!(other_err, 1);

        let mut always_busy = 0;
        let err = retry_busy::<()>(|| {
            always_busy += 1;
            Err(io::Error::from(io::ErrorKind::ExecutableFileBusy))
        })
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::ExecutableFileBusy);
        assert_eq!(always_busy, 7);
    }

    #[test]
    fn run_migrate_deploy_retries_while_prisma_cli_is_busy() {
        let f = FakePrisma::new(false, None, 0);
        let held = fs::OpenOptions::new().write(true).open(&f.cli).unwrap();
        let release = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            drop(held);
        });

        let code = f.run("contract");

        release.join().unwrap();
        assert_eq!(code, 0);
        assert_eq!(f.calls().len(), 1);
    }

    #[test]
    fn run_migrate_deploy_reports_a_missing_cli_and_bad_args() {
        let f = FakePrisma::new(false, None, 0);
        let gone = f.root.join("no-such-cli");
        let ambient = BTreeMap::new();
        let args = vec!["--schema".to_string(), f.schema.clone()];
        assert_eq!(
            run_migrate_deploy(&args, &ambient, Path::new("/ws"), &gone),
            1
        );
        let bad = vec!["--phase".to_string(), "nope".to_string()];
        assert_eq!(
            run_migrate_deploy(&bad, &ambient, Path::new("/ws"), &f.cli),
            2
        );
        assert!(f.calls().is_empty());
    }

    #[test]
    fn contract_dirs_on_disk_discovers_only_contract_suffixed_directories() {
        let root = mk_tmp();
        let prisma_dir = root.join("prisma");
        let migrations = prisma_dir.join("migrations");
        fs::create_dir_all(migrations.join("20251207000000_init")).unwrap();
        fs::create_dir_all(migrations.join("20260701000000_drop_col_contract")).unwrap();
        fs::write(
            migrations.join("migration_lock.toml"),
            "provider = \"postgresql\"",
        )
        .unwrap();

        let schema = prisma_dir.join("schema.prisma");
        let found = contract_dirs_on_disk(&schema.display().to_string());
        assert_eq!(found, vec!["20260701000000_drop_col_contract".to_string()]);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn seed_test_user_sql_jwt_and_bcrypt_formatting() {
        let sql = build_user_upsert_sql(&TEST_USER);
        assert!(sql.contains("00000000-0000-0000-0000-e2e000000000"));
        assert!(sql.contains("e2e-test@tabula.dev"));
        assert!(sql.contains("ON CONFLICT (\"id\") DO UPDATE"));

        let conv_sql = build_user_upsert_sql(&CONV_TEST_USER);
        assert!(conv_sql.contains("00000000-0000-0000-0000-e2e000000002"));
        assert!(conv_sql.contains("e2e-conv@tabula.dev"));

        let token = sign_test_user_jwt(&TEST_USER, "e2e-test-jwt-secret-key", 1_700_000_000);
        let parts: Vec<&str> = token.split('.').collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0], "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9");

        let out = format_seed_stdout(&TEST_USER, &token);
        assert!(out.contains(&format!("E2E_TEST_TOKEN={token}")));
        assert!(out.contains("E2E_TEST_USER_ID=00000000-0000-0000-0000-e2e000000000"));
        assert!(out.contains("E2E_TEST_USER_EMAIL=e2e-test@tabula.dev"));

        let bcrypt = deterministic_test_bcrypt_hash("password123", 10);
        assert!(bcrypt.starts_with("$2b$10$"));
        assert_eq!(bcrypt.len(), 60);

        assert_eq!(
            resolve_prisma_model_name("SPACECOLLABORATOR").unwrap(),
            "spaceCollaborator"
        );
        assert!(resolve_prisma_model_name("nonexistent").is_err());
    }
}
