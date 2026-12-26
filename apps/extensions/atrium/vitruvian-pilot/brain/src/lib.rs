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

//! Vitruvian Pilot's brain, in Rust: the part of Freefall that plans.
//!
//! Freefall's Python brain is being replaced behind the same wire contract
//! (`upstream/protocol/freefall-protocol.v1.json`), one part at a time. The
//! command grammar, the safety rules and the protocol types are upstream's
//! own Rust (`upstream/clients/`); this crate is the session around them.
//! Every part is held to what the Python brain does: see the parity tests.

pub mod acting;
pub mod activity;
pub mod app_notes;
pub mod control;
pub mod crop;
pub mod decide;
pub mod drawing;
pub mod egress;
pub mod element_gate;
pub mod fastlane;
pub mod first_press;
pub mod frame;
pub mod image_gen;
pub mod instant;
pub mod live;
pub mod mcp;
pub mod memory;
pub mod modes;
pub mod numbers;
pub mod open_links;
pub mod owner;
pub mod permission_prompts;
pub mod planner;
pub mod point;
pub mod privacy;
pub mod prompt;
pub mod providers;
pub mod pyjson;
pub mod routines;
pub mod safety;
pub mod sends;
pub mod server;
pub mod session;
pub mod settle;
pub mod stream_guard;
pub mod system_items;
pub mod table_proof;
pub mod tasks;
pub mod telemetry;
pub mod textrules;
pub mod typed_text;
pub mod workflows;
