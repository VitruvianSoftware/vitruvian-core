# Copyright (c) 2026 VitruvianSoftware
#
# SPDX-License-Identifier: MIT

"""Tests for the PagerDuty sidecar panel (pdctl client, watcher, decisions).

main.mjs is never imported: it needs the Antigravity sidecar SDK, which only
exists inside the app. app.js, index.html and styles.css are plain files
`pdctl dashboard` embeds, checked by ui_static_test.
"""

load("@aspect_rules_js//js:defs.bzl", "js_test")

# gazelle:ignore

# rules_js copies sources to the output tree from their own package, so the
# panel files are offered by `:sidecar_panel` in the app's root BUILD.
package(default_visibility = ["//visibility:private"])

js_test(
    name = "pd_client_test",
    size = "small",
    data = ["//apps/mcp/vitruvian-pagerduty-mcp:sidecar_panel"],
    entry_point = "pd_client.test.mjs",
)

js_test(
    name = "watcher_test",
    size = "small",
    data = ["//apps/mcp/vitruvian-pagerduty-mcp:sidecar_panel"],
    entry_point = "watcher.test.mjs",
)

js_test(
    name = "ui_static_test",
    size = "small",
    data = ["//apps/mcp/vitruvian-pagerduty-mcp:sidecar_panel"],
    entry_point = "ui_static.test.mjs",
)
