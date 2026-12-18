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

"""`upstream_tracking`: Bazel macro wiring `:track_upstream` and `:upstream_test`."""

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_test")

def _encode_watch_hints(watch_hints, watch_hint_excludes):
    """Encodes watch_hints and optional exclusions into newline-delimited TSV lines."""
    lines = []
    for prefix in sorted(watch_hints.keys()):
        msg = watch_hints[prefix]
        if "\t" in prefix or "\n" in prefix:
            fail("upstream_tracking: watch_hints key must not contain tabs or newlines: %r" % prefix)
        if "\t" in msg or "\n" in msg:
            fail("upstream_tracking: watch_hints message must not contain tabs or newlines: %r" % msg)
        excludes = watch_hint_excludes.get(prefix, [])
        for ex in excludes:
            if "\t" in ex or "\n" in ex or "," in ex:
                fail("upstream_tracking: watch_hint_excludes entry must not contain tabs, newlines, or commas: %r" % ex)
        lines.append("%s\t%s\t%s" % (prefix, ",".join(excludes), msg))
    return "\n".join(lines)

def upstream_tracking(
        upstream_name,
        upstream_url,
        upstream_branch = "main",
        name = "track_upstream",
        test_name = "upstream_test",
        local_subdir = "upstream",
        changes = "local-changes.tsv",
        sync_doc = "SYNC.md",
        strip_mit_header = False,
        watch_hints = {},
        watch_hint_excludes = {},
        required_paths = [],
        visibility = None):
    """Declares `:track_upstream` and `:upstream_test` for an upstream-backed product.

    Args:
      upstream_name: Human-readable upstream project name (e.g. "DashHub", "Handy").
      upstream_url: Upstream Git repository URL.
      upstream_branch: Upstream Git branch to track (default: "main").
      name: Name of the runnable CLI target (default: "track_upstream").
      test_name: Name of the offline `local-changes.tsv` test target (default: "upstream_test").
      local_subdir: Subdirectory inside this Bazel package that mirrors upstream.
        Defaults to "upstream" (standard for Atrium extensions). Set to "" when
        the package root itself is the upstream copy (e.g. `gods-eye-view`).
      changes: Package-relative path to `local-changes.tsv` (default: "local-changes.tsv").
      sync_doc: Package-relative path to the sync runbook (default: "SYNC.md").
      strip_mit_header: Whether local files have VitruvianSoftware MIT headers added by
        `//tools/license:add` that must be stripped before comparing against upstream
        blobs. False for vendored `upstream/` trees excluded from `//tools/license`.
      watch_hints: Dict mapping upstream path prefix (e.g. `"web/"` or `"Cargo.toml"`)
        to a follow-up message emitted in `sync` reports whenever upstream changes
        a matching path (even inside a `deleted` directory).
      watch_hint_excludes: Optional dict mapping a `watch_hints` key to a list of
        more-specific prefixes excluded from that hint.
      required_paths: Optional list of paths (relative to `local_subdir`) that
        `:upstream_test` asserts are covered by a row in `local-changes.tsv`.
      visibility: Optional Bazel visibility for the generated targets.
    """
    pkg = native.package_name()
    clean_subdir = local_subdir.strip("/")
    local_dir = "%s/%s" % (pkg, clean_subdir) if clean_subdir else pkg
    changes_file = "%s/%s" % (pkg, changes) if pkg else changes
    sync_doc_file = "%s/%s" % (pkg, sync_doc) if pkg else sync_doc
    bazel_target = "//%s:%s" % (pkg, name)
    cache_slug = pkg.replace("/", "-") if pkg else upstream_name.lower().replace(" ", "-")
    if name != "track_upstream":
        # A package that tracks more than one upstream (one tracker per folder) needs a
        # cache per tracker, or their clones of different repositories would collide.
        cache_slug = "%s-%s" % (cache_slug, name)

    encoded_hints = _encode_watch_hints(watch_hints, watch_hint_excludes)

    bin_kwargs = {}
    if visibility != None:
        bin_kwargs["visibility"] = visibility

    # The tracker's settings. src/build_config.rs derives the same values from
    # this call in the BUILD file (`--from-build`), and `:upstream_test`
    # checks the two agree, so a change here must be mirrored there.
    track_env = {
        "UPSTREAM_TRACK_NAME": upstream_name,
        "UPSTREAM_TRACK_URL": upstream_url,
        "UPSTREAM_TRACK_BRANCH": upstream_branch,
        "UPSTREAM_TRACK_LOCAL_DIR": local_dir,
        "UPSTREAM_TRACK_CHANGES_FILE": changes_file,
        "UPSTREAM_TRACK_SYNC_DOC": sync_doc_file,
        "UPSTREAM_TRACK_BAZEL_TARGET": bazel_target,
        "UPSTREAM_TRACK_CACHE_SLUG": cache_slug,
        "UPSTREAM_TRACK_STRIP_MIT_HEADER": "1" if strip_mit_header else "0",
        "UPSTREAM_TRACK_WATCH_HINTS": encoded_hints,
    }

    rust_binary(
        name = name,
        srcs = [Label("//packages/upstream-track:src/main.rs")],
        edition = "2021",
        rustc_env = track_env,
        deps = [Label("//packages/upstream-track:vitruvian_upstream_track")],
        **bin_kwargs
    )

    # This package's BUILD file and changes list: what `--from-build` reads.
    # //packages/upstream-track:run_target_test builds every watched tracker
    # outside Bazel from them.
    native.filegroup(
        name = name + "_build_config",
        srcs = native.glob(["BUILD", "BUILD.bazel"], allow_empty = True) + [changes],
        visibility = ["//packages/upstream-track:__pkg__"],
    )

    rust_test(
        name = test_name,
        size = "small",
        srcs = [Label("//packages/upstream-track:src/test_main.rs")],
        data = [
            changes,
            ":" + name + "_build_config",
        ],
        edition = "2021",
        env = track_env | {
            "UPSTREAM_TRACK_CHANGES_RUNFILE": "$(rootpath %s)" % changes,
            "UPSTREAM_TRACK_REQUIRED_PATHS": "\n".join(required_paths),
        },
        use_libtest_harness = False,
        deps = [Label("//packages/upstream-track:vitruvian_upstream_track")],
    )
