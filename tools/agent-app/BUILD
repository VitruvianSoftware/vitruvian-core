# Copyright (c) 2026 VitruvianSoftware
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in
# all copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

"""The API half of standing up a per-agent GitHub App identity.

  bazel run //tools/agent-app -- convert <manifest-code> <out.pem> [<out.creds.json>]
  bazel run //tools/agent-app -- installations <app-id> <key.pem>
  bazel run //tools/agent-app -- repos <app-id> <key.pem> <installation-id>
  bazel run //tools/agent-app -- token <app-id> <key.pem> <installation-id>

Every agent pushes and merges as one human account, so PR authorship is not
attribution and no agent can approve another's work -- GitHub blocks
self-approval and every PR is self-authored from its point of view. The fix is
one GitHub App per agent; see docs/guides/agent-github-identities.md.

App CREATION is the one part that cannot live here. GitHub's Apps REST API has
fourteen endpoints and none of them creates an App: the only path is the
App-manifest flow, whose final step IS an API call (`convert`, below) but whose
`code` exists only after a signed-in human approves the handshake in a browser.
So the manual part is two clicks per agent and everything either side of them is
a target here -- which is the point, because these are the steps someone will
otherwise do by hand at 1am and mis-remember afterwards.

The runbook these implement is docs/guides/creating-an-agent-github-app.md.
"""

# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

# The tool, in Rust (src/agent_app/, built into permission_drift_lib, the
# package's one rust_library).
rust_binary(
    name = "agent-app",
    srcs = ["src/bin/agent_app.rs"],
    data = [
        "agents.tsv",
        "permissions.tsv",
        "workflow-allowlist.txt",
        # branch-delete's gate, found beside this binary or in its runfiles.
        "//tools/landed",
    ],
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    visibility = ["//visibility:public"],
    deps = [":permission_drift_lib"],
)

# agent-app.sh is no longer a source file: this genrule generates it, a two-line
# launcher that execs the Rust `:agent-app` beside it. //tools/git still runs it
# from runfiles (`_main/tools/agent-app/agent-app.sh`, overridable with
# AGENT_APP).
genrule(
    name = "agent_app_sh_shim",
    srcs = [":agent-app"],
    outs = ["agent-app.sh"],
    cmd = "printf '%s\\n' '#!/usr/bin/env bash' 'exec \"$$(cd \"$$(dirname \"$${BASH_SOURCE[0]}\")\" && pwd)/agent-app\" \"$$@\"' > $@ && chmod +x $@",
    executable = True,
    visibility = ["//visibility:public"],
)

alias(
    name = "agent-app-sh",
    actual = ":agent-app",
    visibility = ["//visibility:public"],
)

# branch-delete run end to end, as `bazel run` and from runfiles: it must find
# the //tools/landed gate either way. No key, so it stops before GitHub.
rust_test(
    name = "branch_delete_gate_test",
    size = "small",
    srcs = ["tests/branch_delete_gate.rs"],
    data = [
        "agents.tsv",
        ":agent-app",
    ],
    edition = "2021",
    env = {
        "AGENT_APP_BIN": "$(rootpath :agent-app)",
        "AGENT_REGISTRY_TSV": "$(rootpath agents.tsv)",
    },
)

# workflow-run run end to end: a refused input stops it before the token
# step, so the input rules are wired in, not just correct. No key, so it never
# reaches GitHub.
rust_test(
    name = "workflow_run_inputs_test",
    size = "small",
    srcs = ["tests/workflow_run_inputs.rs"],
    data = [
        "agents.tsv",
        "permissions.tsv",
        "workflow-allowlist.txt",
        ":agent-app",
    ],
    edition = "2021",
    env = {
        "AGENT_APP_BIN": "$(rootpath :agent-app)",
        "AGENT_PERMISSIONS_TSV": "$(rootpath permissions.tsv)",
        "AGENT_REGISTRY_TSV": "$(rootpath agents.tsv)",
        "WORKFLOW_ALLOWLIST_TXT": "$(rootpath workflow-allowlist.txt)",
    },
)

# read with no agent key falls back to the caller's GitHub credential (a cloud
# session's GH_TOKEN); writes never do. Real binary, empty key folder, fake gh.
rust_test(
    name = "read_token_fallback_test",
    size = "small",
    srcs = ["tests/read_token_fallback.rs"],
    data = [
        "agents.tsv",
        ":agent-app",
    ],
    edition = "2021",
    env = {
        "AGENT_APP_BIN": "$(rootpath :agent-app)",
        "AGENT_REGISTRY_TSV": "$(rootpath agents.tsv)",
    },
)

# read pr view falls back to REST only when GitHub GraphQL is refused (the
# Claude Code cloud proxy). Real binary, fake gh, no network.
rust_test(
    name = "pr_view_rest_test",
    size = "small",
    srcs = ["tests/pr_view_rest.rs"],
    data = [
        "agents.tsv",
        ":agent-app",
    ],
    edition = "2021",
    env = {
        "AGENT_APP_BIN": "$(rootpath :agent-app)",
        "AGENT_REGISTRY_TSV": "$(rootpath agents.tsv)",
    },
    deps = ["@crates//:serde_json"],
)

# pr-hold and pr-update-branch's merge-queue guard end to end: real binary,
# fake gh/openssl/curl, no network (tests/queue_guard.rs).
rust_test(
    name = "queue_guard_test",
    size = "small",
    srcs = ["tests/queue_guard.rs"],
    data = [
        "agents.tsv",
        ":agent-app",
    ],
    edition = "2021",
    env = {
        "AGENT_APP_BIN": "$(rootpath :agent-app)",
        "AGENT_REGISTRY_TSV": "$(rootpath agents.tsv)",
    },
    deps = ["@crates//:serde_json"],
)

test_suite(
    name = "agent-app_test",
    tests = [
        ":branch_delete_gate_test",
        ":permission_drift_lib_test",
        ":pr_view_rest_test",
        ":queue_guard_test",
        ":read_token_fallback_test",
        ":workflow_run_inputs_test",
    ],
)

test_suite(
    name = "agent_app_test",
    tests = [
        ":branch_delete_gate_test",
        ":permission_drift_lib_test",
        ":pr_view_rest_test",
        ":queue_guard_test",
        ":read_token_fallback_test",
        ":workflow_run_inputs_test",
    ],
)

test_suite(
    name = "permission_drift_test",
    tests = [":permission_drift_lib_test"],
)

# The same check in Rust, standard library only (primary `:permission-drift`):
# the same command line, requests, report and exit codes. It carries what it
# needs of Python by hand: json and argparse (from
# //packages/pycompat/vitruvian-pycompat, shared with other ports),
# src/http.rs (urllib's errors and redirect rules; https:// runs curl, since
# std has no TLS). Optimised in every build mode.
#
# It also carries agent_app (src/agent_app/), the Rust `:agent-app` above: a
# package gets one rust_library (//tools/lint-naming), so the two share it.
# agent_app reads GitHub's JSON with vitruvian_jq and reuses shell-compat's
# bash behaviours.
rust_library(
    name = "permission_drift_lib",
    srcs = glob(
        ["src/**/*.rs"],
        exclude = [
            "src/main.rs",
            "src/bin/**",
        ],
    ),
    crate_name = "permission_drift",
    crate_root = "src/lib.rs",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    deps = [
        "//packages/jq:vitruvian_jq",
        "//packages/pycompat/vitruvian-pycompat:vitruvian_pycompat",
        "//tools/shell-compat:shell_compat",
        "@crates//:serde_json",
    ],
)

rust_binary(
    name = "permission-drift",
    srcs = ["src/main.rs"],
    data = [
        "agents.tsv",
        "permissions.tsv",
    ],
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    deps = [":permission_drift_lib"],
)

# The #[cfg(test)] unit tests in src/: every case in permission_drift_test,
# on a fake GitHub, plus the HTTP client against a local socket; and
# agent_app's argument rules, encodings and jq programs (src/agent_app/tests.rs).
rust_test(
    name = "permission_drift_lib_test",
    size = "small",
    crate = ":permission_drift_lib",
    data = [
        "agents.tsv",
        "permissions.tsv",
        "workflow-allowlist.txt",
        "//tools/landed",
    ],
    edition = "2021",
    env = {
        "LANDED_BIN": "$(rootpath //tools/landed)",
        # The committed list, so a test pins what each entry accepts.
        "WORKFLOW_ALLOWLIST_TXT": "$(rootpath workflow-allowlist.txt)",
    },
)

# The sources, for //packages/pycompat/vitruvian-pycompat:rustc_build_test, which
# builds this tool with plain rustc the way its scheduled workflow does.
filegroup(
    name = "rust_sources",
    srcs = glob(["src/**/*.rs"]),
    visibility = ["//packages/pycompat/vitruvian-pycompat:__pkg__"],
)
