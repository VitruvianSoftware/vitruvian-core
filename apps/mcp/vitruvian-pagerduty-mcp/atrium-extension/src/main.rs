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

//! The PagerDuty tool for Vitruvian Atrium, written with the Rust kit. It
//! puts the incidents that need you in the island, with Ack, Snooze and a
//! two-step Resolve, a status on the closed island, a page in Settings, and
//! four commands for the Command Bar. All of it is `pdctl`, which does the
//! talking to PagerDuty: this program holds no credentials.

mod extension;
mod pd_bridge;

use std::cell::RefCell;
use std::rc::Rc;

use vitruvian_tool_kit::{features, App, PanelAnswer, Tool, ToolError};

use extension::{Caps, Extension};
use pd_bridge::{Locator, ProcessRunner};

const VERSION: &str = "0.1.7"; // x-release-please-version

type Shared = Rc<RefCell<Extension<ProcessRunner>>>;

fn caps(app: &App<'_>) -> Caps {
    Caps {
        rich_rows: app.supports(features::RICH_ROWS),
    }
}

/// Puts the closed island's status and the gallery's badge where the
/// incidents stand. The app may refuse either: the tool goes on without.
fn show_status(app: &mut App<'_>, shared: &Shared) {
    let (view, badge) = {
        let ext = shared.borrow();
        (ext.status(), ext.badge_count())
    };
    if let Err(error) = app.ui().status_with(view.state, view.options()) {
        app.log(&format!("no status: {error}"));
    }
    // The badge needs `notify`, which the manifest lists.
    let _ = app.ui().badge(badge, false);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let runner = ProcessRunner::new(Locator::from_environment(&args));
    let shared: Shared = Rc::new(RefCell::new(Extension::new(runner)));
    let mut tool = Tool::new(VERSION);

    // The island page: opened with a fresh read, then each tap.
    let opened = shared.clone();
    let acted = shared.clone();
    let island = tool.panel(
        "pagerduty",
        move |app, _panel| {
            opened.borrow_mut().refresh();
            show_status(app, &opened);
            Ok(Some(opened.borrow().page(caps(app))))
        },
        move |app, _panel, event| {
            let Some(block) = event.block.as_deref() else {
                return Ok(PanelAnswer::Keep);
            };
            if event.kind != "tap" {
                return Ok(PanelAnswer::Keep);
            }
            let caps = caps(app);
            let before = acted.borrow().page(caps);
            if acted.borrow_mut().tap(block).is_none() {
                return Ok(PanelAnswer::Keep);
            }
            show_status(app, &acted);
            let after = acted.borrow().page(caps);
            Ok(if after == before {
                PanelAnswer::Keep
            } else {
                PanelAnswer::Page(after)
            })
        },
    );

    // The Settings page: setup and the numbers `pdctl doctor` gives.
    let opened = shared.clone();
    let acted = shared.clone();
    tool.panel(
        "settings",
        move |app, _panel| {
            opened.borrow_mut().refresh_doctor();
            show_status(app, &opened);
            Ok(Some(opened.borrow().settings_page()))
        },
        move |app, _panel, event| {
            let Some(block) = event.block.as_deref() else {
                return Ok(PanelAnswer::Keep);
            };
            if event.kind != "tap" || !acted.borrow_mut().settings_tap(block) {
                return Ok(PanelAnswer::Keep);
            }
            show_status(app, &acted);
            Ok(PanelAnswer::Page(acted.borrow().settings_page()))
        },
    );

    for id in [
        "refreshIncidents",
        "ackLatestIncident",
        "snoozeLatestIncident",
        "openDashboard",
    ] {
        let shared = shared.clone();
        let island = island.clone();
        tool.command(id, move |app| {
            let result = shared.borrow_mut().command(id);
            show_status(app, &shared);
            island.render(app, &shared.borrow().page(caps(app)));
            match result {
                Ok(words) => {
                    // The words are for the person; no HUD is no failure.
                    let _ = app.notify().hud(&words, "bell.badge");
                    Ok(())
                }
                Err(why) => Err(ToolError::refused(why)),
            }
        });
    }

    // The status goes when the program ends, so it is set each time the
    // program starts, from a first read.
    let started = shared.clone();
    tool.on_start(move |app| {
        started.borrow_mut().refresh();
        show_status(app, &started);
    });

    tool.run();
}
