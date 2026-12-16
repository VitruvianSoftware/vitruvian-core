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

//! The relay as an OAuth authorization server for AI apps that register
//! themselves (Gemini). Nothing here is stored: client credentials are
//! derived from a server key, and tokens are sealed with it.

pub mod clients;
mod consent;
mod http;
/// The rate-limit key for a request (its caller's address), shared with the
/// GitHub hook.
pub(crate) use self::http::client_key;
pub mod pending;
pub mod seal;
#[cfg(test)]
mod tests;
mod token;

pub use clients::{parse_registration, production_callback, RegisterError};
pub(crate) use http::app_protected_resource_metadata;
pub use http::{handle, wants};
pub use pending::{IssuedCode, Pending};
pub use seal::AppKeys;
