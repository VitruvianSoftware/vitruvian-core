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

//! `vrelay`, the connector that runs on the Mac: sign-in, the device key,
//! token refresh, `status`, the rules, the bridge to desktop-commander and
//! the WebSocket link to the relay (`run`). The installer is `scripts/`.

pub mod agents;
pub mod auth;
pub mod awake;
pub mod bridge;
pub mod commands;
pub mod config;
pub mod control;
pub mod courier;
pub mod desktop;
pub mod diagnostics;
pub mod jobs;
pub mod jsonc;
pub mod keys;
pub mod link;
pub mod mcp;
pub mod panel_tools;
pub mod permissions;
pub mod phone;
pub mod privacy;
pub mod proc;
pub mod prompt;
pub mod redact;
pub mod relaunch;
pub mod rules;
pub mod secrets;
pub mod shutdown;
pub mod state;
pub mod status;
pub mod stopping;
pub mod tarcheck;
pub mod update;
pub mod version;

#[cfg(test)]
mod agents_tests;
#[cfg(test)]
mod commands_tests;
#[cfg(test)]
mod jsonc_tests;
#[cfg(test)]
mod mcp_tests;
#[cfg(test)]
mod permissions_tests;
#[cfg(test)]
mod phone_tests;
#[cfg(test)]
mod privacy_tests;
#[cfg(test)]
mod tarcheck_tests;
#[cfg(test)]
mod update_tests;

/// Every error here is a message for the person at the terminal.
pub type Result<T> = std::result::Result<T, String>;
