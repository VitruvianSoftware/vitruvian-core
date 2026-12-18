# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

"""Verify restore-key order in setup-bazel and lookup-only key in bazel-repo-cache-warm."""

import os
from pathlib import Path

import yaml


def _resolve_path(env_var, fallback_rel):
    env_path = os.environ.get(env_var)
    if env_path and os.path.isfile(env_path):
        return Path(env_path)
    return Path(__file__).resolve().parents[3] / fallback_rel


def _load_steps(path):
    doc = yaml.safe_load(Path(path).read_text(encoding="utf-8"))
    assert isinstance(doc, dict), f"{path} did not parse to a YAML mapping"
    runs = doc.get("runs", {})
    assert isinstance(runs, dict), f"{path} missing 'runs' mapping"
    steps = runs.get("steps", [])
    assert isinstance(steps, list), f"{path} missing 'runs.steps' list"
    return steps


def _render_platform_exprs(template, platform_os, platform_arch):
    rendered = template
    rendered = rendered.replace(
        "${{ runner.os == 'macOS' && 'darwin' || 'linux' }}", platform_os
    )
    rendered = rendered.replace(
        "${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}", platform_arch
    )
    rendered = rendered.replace("${{ inputs.platform-os }}", platform_os)
    rendered = rendered.replace("${{ inputs.platform-arch }}", platform_arch)
    rendered = rendered.replace(
        "${{ hashFiles('MODULE.bazel', 'MODULE.bazel.lock', '.bazelversion') }}",
        "deadbeef",
    )
    return rendered


def _find_restore_steps(path):
    return [
        s
        for s in _load_steps(path)
        if isinstance(s, dict)
        and (
            str(s.get("uses", "")).startswith("actions/cache/restore@")
            or "restore-keys" in (s.get("with") or {})
        )
    ]


def test_setup_bazel_action_restore_keys_exact_order_and_same_platform_legacy_last():
    path = _resolve_path(
        "SETUP_BAZEL_ACTION_PATH", ".github/actions/setup-bazel/action.yml"
    )
    restore_steps = _find_restore_steps(path)
    assert len(restore_steps) == 3, (
        f"{path}: expected 3 restore steps (debs, repository, gomod), got {len(restore_steps)}"
    )

    repo_steps = [
        s
        for s in restore_steps
        if "-repository-full-" in str((s.get("with") or {}).get("key") or "")
    ]
    assert len(repo_steps) == 1, f"{path}: expected 1 repository restore step"
    with_cfg = repo_steps[0].get("with") or {}
    exact_key = str(with_cfg.get("key") or "").strip()
    raw_restore_keys = with_cfg.get("restore-keys")
    assert raw_restore_keys is not None, f"{path}: expected non-empty restore-keys"

    restore_keys = [
        line.strip() for line in str(raw_restore_keys).splitlines() if line.strip()
    ]
    assert len(restore_keys) == 2, (
        f"{path}: expected exactly 2 restore-keys [full_prefix, legacy_prefix], got {restore_keys!r}"
    )

    full_prefix, legacy_prefix = restore_keys
    assert exact_key.split("-repository-full-")[0] == legacy_prefix.removesuffix(
        "-repository-"
    ), (
        f"{path}: legacy prefix {legacy_prefix!r} must use the exact same platform "
        f"expression as exact key {exact_key!r}"
    )
    assert full_prefix.endswith("-repository-full-"), (
        f"{path}: first restore-key must be the '-repository-full-' prefix, got {full_prefix!r}"
    )
    assert (
        legacy_prefix.endswith("-repository-")
        and "-repository-full-" not in legacy_prefix
    ), (
        f"{path}: last restore-key must be the same-platform legacy '-repository-' prefix, "
        f"got {legacy_prefix!r}"
    )

    lookup_order = [exact_key, full_prefix, legacy_prefix]
    for pos, arch in (("linux", "x64"), ("darwin", "arm64")):
        rendered = [_render_platform_exprs(k, pos, arch) for k in lookup_order]
        expected = [
            f"setup-bazel-1-{pos}-{arch}-repository-full-deadbeef",
            f"setup-bazel-1-{pos}-{arch}-repository-full-",
            f"setup-bazel-1-{pos}-{arch}-repository-",
        ]
        assert rendered == expected, (
            f"{path}: lookup order for {pos}-{arch} must be {expected!r}, got {rendered!r}"
        )
        other_pos, other_arch = (
            ("darwin", "arm64") if pos == "linux" else ("linux", "x64")
        )
        other_legacy = f"setup-bazel-1-{other_pos}-{other_arch}-repository-39c2ecfd"
        same_legacy = f"setup-bazel-1-{pos}-{arch}-repository-39c2ecfd"
        assert same_legacy.startswith(rendered[-1])
        assert not other_legacy.startswith(rendered[-1])

    gomod_steps = [
        s
        for s in restore_steps
        if str((s.get("with") or {}).get("key") or "").startswith("bazel-gomod-1-")
    ]
    assert len(gomod_steps) == 1, f"{path}: expected 1 bazel-gomod restore step"
    gomod_cfg = gomod_steps[0].get("with") or {}
    gomod_key = str(gomod_cfg.get("key") or "").strip()
    gomod_rks = [
        line.strip()
        for line in str(gomod_cfg.get("restore-keys") or "").splitlines()
        if line.strip()
    ]
    assert len(gomod_rks) == 1 and gomod_key.startswith(gomod_rks[0]), (
        f"{path}: gomod restore-keys {gomod_rks!r} must match key prefix of {gomod_key!r}"
    )

    debs_steps = [
        s
        for s in restore_steps
        if str((s.get("with") or {}).get("key") or "").startswith(
            "ci-debs-1-linux-x64-"
        )
    ]
    assert len(debs_steps) == 1, f"{path}: expected 1 ci-debs restore step"

    steps = _load_steps(path)
    gomod_idx = next(
        i
        for i, s in enumerate(steps)
        if isinstance(s, dict)
        and str((s.get("with") or {}).get("key") or "").startswith("bazel-gomod-1-")
    )
    assert steps[gomod_idx].get("id") == "gomod-cache", (
        f"{path}: gomod restore step must define id: gomod-cache"
    )
    notice_step = steps[gomod_idx + 1]
    notice_if = str(notice_step.get("if") or "")
    assert "steps.gomod-cache.outputs.cache-matched-key != ''" in notice_if, (
        f"{path}: partial-hit notice step must check cache-matched-key != '', got {notice_if!r}"
    )
    assert "steps.gomod-cache.outputs.cache-hit != 'true'" in notice_if, (
        f"{path}: partial-hit notice step must check cache-hit != 'true', got {notice_if!r}"
    )
    assert "::notice" in str(notice_step.get("run") or ""), (
        f"{path}: partial-hit notice step must emit ::notice"
    )


def test_warm_composite_action_lookup_has_no_restore_keys():
    path = _resolve_path(
        "WARM_COMPOSITE_ACTION_PATH",
        ".github/actions/bazel-repo-cache-warm/action.yml",
    )
    restore_steps = _find_restore_steps(path)
    assert len(restore_steps) == 3, (
        f"{path}: expected 3 lookup-only actions/cache/restore steps, got {len(restore_steps)}"
    )
    keys = [str((s.get("with") or {}).get("key") or "") for s in restore_steps]
    # The repository and gomod keys come from bazel-repo-cache-keys (below).
    assert "${{ env.REPO_KEY }}" in keys, keys
    assert "${{ env.GOMOD_KEY }}" in keys, keys
    assert any(k.startswith("ci-debs-1-linux-x64-") for k in keys), keys
    for step in restore_steps:
        with_cfg = step.get("with") or {}
        assert with_cfg.get("lookup-only") is True, (
            f"{path}: lookup step {step.get('id')!r} must set lookup-only: true"
        )
        assert not with_cfg.get("restore-keys"), (
            f"{path}: lookup-only step must not define restore-keys"
        )


def test_keys_action_saves_under_the_keys_setup_bazel_restores():
    """bazel-repo-cache-keys (save side) == setup-bazel (restore side), per platform."""
    keys_path = _resolve_path(
        "KEYS_ACTION_PATH", ".github/actions/bazel-repo-cache-keys/action.yml"
    )
    (keys_step,) = _load_steps(keys_path)
    env = keys_step["env"]
    run = keys_step["run"]
    repo_tpl = next(
        line.strip().removeprefix('echo "repo-key=').removesuffix('"')
        for line in run.splitlines()
        if 'echo "repo-key=' in line
    )
    gomod_tpl = next(
        line.strip().removeprefix('echo "gomod-key=').removesuffix('"')
        for line in run.splitlines()
        if 'echo "gomod-key=' in line
    )

    setup_path = _resolve_path(
        "SETUP_BAZEL_ACTION_PATH", ".github/actions/setup-bazel/action.yml"
    )
    setup_keys = [
        str((s.get("with") or {}).get("key") or "").strip()
        for s in _find_restore_steps(setup_path)
    ]
    setup_repo = next(k for k in setup_keys if "-repository-full-" in k)
    setup_gomod = next(k for k in setup_keys if k.startswith("bazel-gomod-1-"))
    lock_expr = env["LOCK_HASH_INPUT"]
    gomod_expr = env["GOMOD_HASH_INPUT"]
    assert lock_expr in setup_repo, (lock_expr, setup_repo)
    assert gomod_expr in setup_gomod, (gomod_expr, setup_gomod)

    for pos, arch in (("linux", "x64"), ("darwin", "arm64")):

        def save(tpl):
            return (
                tpl.replace("${platform}", f"{pos}-{arch}")
                .replace("${LOCK_HASH_INPUT}", "LOCK")
                .replace("${GOMOD_HASH_INPUT}", "GOMOD")
            )

        def restore(key):
            return (
                _render_platform_exprs(key, pos, arch)
                .replace("deadbeef", "LOCK")
                .replace(gomod_expr, "GOMOD")
            )

        assert (
            save(repo_tpl)
            == restore(setup_repo)
            == (f"setup-bazel-1-{pos}-{arch}-repository-full-LOCK")
        )
        assert (
            save(gomod_tpl)
            == restore(setup_gomod)
            == (f"bazel-gomod-1-{pos}-{arch}-GOMOD")
        )
