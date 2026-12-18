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

//! The app that started the brain, and only it, may loosen the brain's own
//! settings (Freefall public #958; `server/__init__.py`). The app hands the
//! brain a fresh random token in `FREEFALL_OWNER_TOKEN`; the brain takes it
//! out of its environment at once, so nothing it starts inherits it. The
//! token never crosses the socket: in session.create the app sends a fresh
//! nonce and HMAC-SHA256(token, "freefall owner app\n" + nonce), and the
//! brain answers HMAC-SHA256(token, "freefall owner brain\n" + nonce) in
//! session.created. The two labels keep one side's proof from being
//! replayed as the other's, and each nonce is good once.
//!
//! A brain started with a token serves that app only: any other client is
//! closed before it has a session. A brain started by hand (no token)
//! serves any local client, and those can only make settings stricter.

use std::collections::HashSet;
use std::sync::Mutex;

use hmac::{Hmac, Mac};
use serde_json::{Map, Value};
use sha2::Sha256;

/// Where the app puts the token (`OWNER_TOKEN_ENV`).
pub const OWNER_TOKEN_ENV: &str = "FREEFALL_OWNER_TOKEN";
/// The label of the app's half of the proof (`OWNER_APP_ROLE`).
pub const APP_ROLE: &[u8] = b"freefall owner app\n";
/// The label of the brain's half (`OWNER_BRAIN_ROLE`).
pub const BRAIN_ROLE: &[u8] = b"freefall owner brain\n";
/// Why another client gets no session from the app's brain.
pub const STRANGER: &str = "this brain serves only the app that started it";

/// `owner_proof`: hex HMAC-SHA256(token, role + nonce).
pub fn proof(token: &str, role: &[u8], nonce: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(token.as_bytes()).expect("HMAC takes any key");
    mac.update(role);
    mac.update(nonce.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `_valid_nonce`: 32 to 128 ASCII letters and digits.
fn valid_nonce(nonce: &str) -> bool {
    (32..=128).contains(&nonce.len()) && nonce.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// `hmac.compare_digest`: equal, in a time that does not depend on where
/// the two first differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// `take_owner_token`: the token, if one at least 32 characters long was
/// given. `take` reads the variable and removes it from the environment.
pub fn take_token(take: impl FnOnce(&str) -> Option<String>) -> Option<String> {
    take(OWNER_TOKEN_ENV).filter(|t| t.len() >= 32)
}

/// The owner token of the app that started this brain (`Hub`'s half).
pub struct Owner {
    token: String,
    /// Nonces already proved: a proof is good once.
    used: Mutex<HashSet<String>>,
}

impl std::fmt::Debug for Owner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Owner(<token>)") // the token is never printed
    }
}

impl Owner {
    pub fn new(token: String) -> Owner {
        Owner {
            token,
            used: Mutex::new(HashSet::new()),
        }
    }

    /// `Hub.owner_proof`: the brain's answer when `data` (session.create's
    /// data) proves the token, else None. Removes the owner fields, and the
    /// old raw `owner_token`, so nothing after this sees them.
    pub fn answer(&self, data: &mut Map<String, Value>) -> Option<String> {
        let nonce = data.remove("owner_nonce");
        let presented = data.remove("owner_proof");
        data.remove("owner_token"); // the old form: the raw token is no longer accepted
        let (Some(Value::String(nonce)), Some(Value::String(presented))) = (nonce, presented)
        else {
            return None;
        };
        if !valid_nonce(&nonce) {
            return None;
        }
        let mut used = self.used.lock().unwrap();
        if used.contains(&nonce)
            || !same(
                presented.as_bytes(),
                proof(&self.token, APP_ROLE, &nonce).as_bytes(),
            )
        {
            return None;
        }
        used.insert(nonce.clone());
        Some(proof(&self.token, BRAIN_ROLE, &nonce))
    }
}

/// `Hub.owner_proof` on a brain with no token: nobody is the owner, and the
/// owner fields are still removed.
pub fn strip(data: &mut Map<String, Value>) {
    for k in ["owner_nonce", "owner_proof", "owner_token"] {
        data.remove(k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TOKEN: &str = "test-owner-token-00000000000000000000000000000000";

    fn fields(token: &str, nonce: &str) -> Map<String, Value> {
        let v = json!({"owner_nonce": nonce, "owner_proof": proof(token, APP_ROLE, nonce), "modes": ["dry-run"]});
        v.as_object().unwrap().clone()
    }

    #[test]
    fn proves_once_and_answers_with_the_brain_label() {
        let owner = Owner::new(TOKEN.into());
        let nonce = "a".repeat(64);
        let mut data = fields(TOKEN, &nonce);
        // The old raw token goes too, never stored or logged with the rest.
        data.insert("owner_token".into(), json!(TOKEN));
        assert_eq!(
            owner.answer(&mut data),
            Some(proof(TOKEN, BRAIN_ROLE, &nonce))
        );
        assert_eq!(Value::Object(data), json!({"modes": ["dry-run"]}));
        assert_eq!(owner.answer(&mut fields(TOKEN, &nonce)), None);
    }

    #[test]
    fn refuses_strangers() {
        let owner = Owner::new(TOKEN.into());
        let n = "b".repeat(40);
        let wrong = format!("wrong-token-{}", "0".repeat(32));
        let mut cases = vec![
            Map::new(),
            fields(&wrong, &n),
            fields(TOKEN, &n[..31]),
            fields(TOKEN, &format!("{}-", &n[..39])),
            fields(TOKEN, &"c".repeat(129)),
        ];
        let mut replayed = fields(TOKEN, &n);
        replayed.insert("owner_proof".into(), json!(proof(TOKEN, BRAIN_ROLE, &n)));
        cases.push(replayed);
        let mut upper = fields(TOKEN, &n);
        let p = proof(TOKEN, APP_ROLE, &n).to_uppercase();
        upper.insert("owner_proof".into(), json!(p));
        cases.push(upper);
        let mut number = fields(TOKEN, &n);
        number.insert("owner_nonce".into(), json!(12345));
        cases.push(number);
        let mut raw = Map::new();
        raw.insert("owner_token".into(), json!(TOKEN));
        cases.push(raw);
        for mut c in cases {
            assert_eq!(owner.answer(&mut c), None, "{c:?}");
        }
        // Nonces at the limits are fine.
        assert!(owner.answer(&mut fields(TOKEN, &"d".repeat(32))).is_some());
        assert!(owner.answer(&mut fields(TOKEN, &"e".repeat(128))).is_some());
    }

    #[test]
    fn proofs_match_pythons_owner_proof() {
        // freefall.server.owner_proof at the pinned commit.
        assert_eq!(
            proof(TOKEN, APP_ROLE, &"a".repeat(64)),
            "1b6eb962d95494d4712c796c898066a7626264280b22d8eab4fa4b22c12e4ce3"
        );
        assert_eq!(
            proof(TOKEN, BRAIN_ROLE, "Nonce0123456789abcdefABCDEF0123456789"),
            "b3ef0334127a72f27caa1293d5e9e7ba82641713fd1338b4dc1aa775963318ad"
        );
    }

    #[test]
    fn takes_only_a_long_token() {
        assert_eq!(take_token(|_| Some("short".into())), None);
        assert_eq!(take_token(|_| Some("t".repeat(31))), None);
        assert_eq!(take_token(|_| Some("t".repeat(32))), Some("t".repeat(32)));
        assert_eq!(take_token(|_| None), None);
        assert_eq!(
            take_token(|k| (k == OWNER_TOKEN_ENV).then(|| TOKEN.into())),
            Some(TOKEN.into())
        );
        assert_eq!(format!("{:?}", Owner::new(TOKEN.into())), "Owner(<token>)");
    }
}
