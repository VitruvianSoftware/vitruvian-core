# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

"""Verify bazel-repo-cache.yaml main gates, permissions isolation, needs, concurrency, the warm-macos gate, and bazel-repo-cache-warm composite guarantees."""

import os
import re
from pathlib import Path


def _resolve_workflow_path():
    env_path = os.environ.get("BAZEL_REPO_CACHE_WORKFLOW_PATH")
    if env_path and os.path.isfile(env_path):
        return Path(env_path)
    return (
        Path(__file__).resolve().parents[3] / ".github/workflows/bazel-repo-cache.yaml"
    )


def _resolve_keys_action_path():
    env_path = os.environ.get("KEYS_ACTION_PATH")
    if env_path and os.path.isfile(env_path):
        return Path(env_path)
    return (
        Path(__file__).resolve().parents[3]
        / ".github/actions/bazel-repo-cache-keys/action.yml"
    )


def _resolve_warm_action_path():
    env_path = os.environ.get("WARM_COMPOSITE_ACTION_PATH")
    if env_path and os.path.isfile(env_path):
        return Path(env_path)
    return (
        Path(__file__).resolve().parents[3]
        / ".github/actions/bazel-repo-cache-warm/action.yml"
    )


def _split_workflow(text):
    """Return `(header_lines, jobs)` where `jobs` maps job id to its lines."""
    header = []
    jobs = {}
    in_jobs = False
    current_job = None

    for raw in text.splitlines():
        stripped = raw.strip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(raw) - len(raw.lstrip(" "))
        if indent == 0:
            current_job = None
            if stripped == "jobs:":
                in_jobs = True
                continue
            in_jobs = False
            header.append(raw)
            continue
        if not in_jobs:
            header.append(raw)
            continue
        m = re.match(r"^  ([A-Za-z0-9_-]+):\s*$", raw)
        if m:
            current_job = m.group(1)
            jobs[current_job] = []
        elif current_job is not None:
            jobs[current_job].append(raw)

    return header, jobs


def _job_scalar(job_lines, key):
    prefix = f"    {key}:"
    for line in job_lines:
        if line.startswith(prefix):
            return line[len(prefix) :].split(" #", 1)[0].strip()
    return None


def _job_subblock(job_lines, key):
    header = f"    {key}:"
    block = []
    in_block = False
    for line in job_lines:
        indent = len(line) - len(line.lstrip(" "))
        if indent == 4:
            if line.strip() == header.strip():
                in_block = True
                continue
            if in_block:
                break
        elif in_block and indent >= 6:
            block.append(line.strip())
    return block


def _has_top_level_or(expr):
    depth = 0
    in_single = False
    i = 0
    while i < len(expr):
        ch = expr[i]
        if ch == "'":
            in_single = not in_single
        elif not in_single:
            if ch == "(":
                depth += 1
            elif ch == ")":
                depth -= 1
            elif ch == "|" and depth == 0 and i + 1 < len(expr) and expr[i + 1] == "|":
                return True
        i += 1
    return False


def test_save_jobs_are_main_only_with_event_condition():
    _header, jobs = _split_workflow(
        _resolve_workflow_path().read_text(encoding="utf-8")
    )
    for job_id in ("warm-linux-save", "warm-macos-save"):
        assert job_id in jobs, f"missing required save job {job_id}"
        if_expr = _job_scalar(jobs[job_id], "if")
        assert if_expr, f"{job_id} must declare an if: gate"
        bare = if_expr.removeprefix("${{").removesuffix("}}").strip()
        assert "github.ref == 'refs/heads/main'" in bare, (
            f"{job_id} if: must require refs/heads/main, got {if_expr!r}"
        )
        assert not _has_top_level_or(bare), (
            f"{job_id} if: must not have a top-level || escape hatch: {if_expr!r}"
        )
        for ev in ("push", "schedule", "workflow_dispatch"):
            assert f"github.event_name == '{ev}'" in bare, (
                f"{job_id} if: missing event condition for {ev}: {if_expr!r}"
            )


def test_actions_write_restricted_to_save_jobs():
    header, jobs = _split_workflow(_resolve_workflow_path().read_text(encoding="utf-8"))
    assert not any(re.match(r"^\s*actions:\s*write\b", line) for line in header), (
        "top-level workflow permissions must not grant actions: write"
    )

    save_jobs = {"warm-linux-save", "warm-macos-save"}
    verify_jobs = [jid for jid in jobs if re.fullmatch(r"warm-.*-verify", jid)]
    assert set(verify_jobs) >= {"warm-linux-verify", "warm-macos-verify"}, (
        f"expected warm-linux-verify and warm-macos-verify, got {sorted(jobs)}"
    )

    for jid, jlines in jobs.items():
        perms = _job_subblock(jlines, "permissions")
        has_actions_write = any(re.fullmatch(r"actions:\s*write", p) for p in perms)
        if jid in save_jobs:
            assert has_actions_write, f"{jid} must grant actions: write in permissions"
            assert any(re.fullmatch(r"contents:\s*read", p) for p in perms), (
                f"{jid} must declare contents: read in permissions"
            )
        else:
            assert not has_actions_write, (
                f"{jid} must not grant actions: write in permissions: {perms!r}"
            )


def test_save_jobs_serialized_via_needs_and_not_cancelled():
    _header, jobs = _split_workflow(
        _resolve_workflow_path().read_text(encoding="utf-8")
    )
    linux_needs = _job_scalar(jobs["warm-linux-save"], "needs")
    linux_needs_block = _job_subblock(jobs["warm-linux-save"], "needs")
    assert linux_needs == "warm-macos-save" or any(
        line.lstrip("- ").strip() == "warm-macos-save" for line in linux_needs_block
    ), (
        f"warm-linux-save must declare needs: warm-macos-save, got {linux_needs!r} / {linux_needs_block!r}"
    )

    linux_if = _job_scalar(jobs["warm-linux-save"], "if") or ""
    assert "!cancelled()" in linux_if, (
        f"warm-linux-save if: must include !cancelled(): {linux_if!r}"
    )

    # warm-macos-save waits only for its ubuntu gate, and runs when the gate
    # failed (!cancelled() and `!= 'false'`, so an empty output means "run").
    macos_needs = _job_scalar(jobs["warm-macos-save"], "needs")
    assert macos_needs == "warm-macos-gate", (
        f"warm-macos-save must declare needs: warm-macos-gate only, got {macos_needs!r}"
    )
    macos_if = _job_scalar(jobs["warm-macos-save"], "if") or ""
    assert "!cancelled()" in macos_if, (
        f"warm-macos-save if: must include !cancelled(): {macos_if!r}"
    )
    assert "needs.warm-macos-gate.outputs.run != 'false'" in macos_if, (
        f"warm-macos-save if: must run unless the gate said exactly 'false': {macos_if!r}"
    )
    assert "outputs.run == 'true'" not in macos_if, (
        "warm-macos-save must not require run == 'true': a failed gate would then skip the save"
    )


def test_save_jobs_have_distinct_per_platform_concurrency_groups():
    _header, jobs = _split_workflow(
        _resolve_workflow_path().read_text(encoding="utf-8")
    )
    expected = {
        "warm-linux-save": "bazel-repo-cache-save-linux",
        "warm-macos-save": "bazel-repo-cache-save-macos",
    }
    for jid, expected_group in expected.items():
        conc = _job_subblock(jobs[jid], "concurrency")
        assert f"group: {expected_group}" in conc, (
            f"{jid} concurrency must have group: {expected_group}, got {conc!r}"
        )
        assert "cancel-in-progress: false" in conc, (
            f"{jid} concurrency must set cancel-in-progress: false, got {conc!r}"
        )


# Pre-save deletion currently runs inside the capacity-guard step
# (`cache_capacity_guard.py`); any future dedicated pre-save-delete step must
# also be explicitly listed here.
ALLOWED_WARM_TOKEN_STEPS = frozenset(
    {
        "Check Actions cache capacity before saving",
        "Confirm saved cache and prune superseded same-platform entries",
    }
)


def _record_step_field(step, field_line, line_no):
    m = re.match(r"^(name|id|uses|if):\s*(.+?)\s*$", field_line)
    if not m:
        return
    key, raw_val = m.group(1), m.group(2)
    val = raw_val.split(" #", 1)[0].strip()
    if len(val) >= 2 and val[0] == val[-1] and val[0] in ("'", '"'):
        val = val[1:-1]
    if key == "uses":
        step["uses"] = val
        step["uses_line"] = line_no
    elif not step[key]:
        step[key] = val


def _split_composite_steps(text):
    """Split a composite action's `runs.steps` into step dicts with line bounds."""
    steps = []
    in_runs = False
    in_steps = False
    step_indent = None
    current = None

    for line_no, raw in enumerate(text.splitlines(), start=1):
        stripped = raw.strip()
        if not stripped or stripped.startswith("#"):
            if current is not None:
                current["lines"].append(raw)
            continue

        indent = len(raw) - len(raw.lstrip(" "))
        if indent == 0:
            in_runs = stripped == "runs:"
            in_steps = False
            step_indent = None
            current = None
            continue

        if not in_runs:
            continue

        if not in_steps:
            if stripped == "steps:":
                in_steps = True
            continue

        if step_indent is None:
            if stripped.startswith("- "):
                step_indent = indent
            elif indent <= 2:
                in_steps = False
                continue

        if indent < step_indent:
            in_steps = False
            current = None
            continue

        if indent == step_indent and stripped.startswith("- "):
            current = {
                "start_line": line_no,
                "name": "",
                "id": "",
                "uses": "",
                "uses_line": None,
                "if": "",
                "lines": [raw],
                "text": "",
            }
            steps.append(current)
            _record_step_field(current, stripped[2:].lstrip(), line_no)
            continue

        if current is not None:
            current["lines"].append(raw)
            if indent == step_indent + 2:
                _record_step_field(current, stripped, line_no)

    for step in steps:
        step["text"] = "\n".join(step["lines"])
    return steps


def _step_with_scalar(step, key):
    """Return the scalar value of `key:` inside a step's `with:` mapping, or None."""
    lines = step["lines"]
    if not lines:
        return None
    step_indent = len(lines[0]) - len(lines[0].lstrip(" "))
    with_indent = None
    prefix = f"{key}:"
    for raw in lines[1:]:
        stripped = raw.strip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(raw) - len(raw.lstrip(" "))
        if with_indent is None:
            if indent == step_indent + 2 and stripped == "with:":
                with_indent = indent
            continue
        if indent <= with_indent:
            break
        if indent == with_indent + 2 and stripped.startswith(prefix):
            val = stripped[len(prefix) :].split(" #", 1)[0].strip()
            if len(val) >= 2 and val[0] == val[-1] and val[0] in ("'", '"'):
                val = val[1:-1]
            return val
    return None


def test_warm_composite_capacity_guard_precedes_every_save_step():
    steps = _split_composite_steps(
        _resolve_warm_action_path().read_text(encoding="utf-8")
    )
    guard_steps = [
        s
        for s in steps
        if "capacity" in s["name"].lower()
        or s["id"] == "capacity-guard"
        or "cache_capacity_guard.py" in s["text"]
    ]
    assert len(guard_steps) == 1, (
        f"expected exactly 1 capacity guard step, got {[(s['start_line'], s['name']) for s in guard_steps]}"
    )
    guard = guard_steps[0]

    save_steps = [s for s in steps if s["uses"].startswith("actions/cache/save@")]
    assert save_steps, "expected at least one actions/cache/save@ step"

    for save in save_steps:
        assert guard["start_line"] < save["start_line"], (
            f"capacity guard step '{guard['name']}' (line {guard['start_line']}) "
            f"must precede save step '{save['name']}' (line {save['start_line']})"
        )
        assert guard["start_line"] < save["uses_line"], (
            f"capacity guard step '{guard['name']}' (line {guard['start_line']}) "
            f"must precede save uses: line {save['uses_line']}"
        )


def test_warm_composite_prune_runs_only_after_save_steps():
    steps = _split_composite_steps(
        _resolve_warm_action_path().read_text(encoding="utf-8")
    )
    prune_steps = [
        s
        for s in steps
        if "prune" in s["name"].lower() or "cache_prune.py" in s["text"]
    ]
    assert prune_steps, "expected at least one prune step"

    save_steps = [s for s in steps if s["uses"].startswith("actions/cache/save@")]
    assert save_steps, "expected at least one actions/cache/save@ step"

    for prune in prune_steps:
        assert any(prune["start_line"] > save["start_line"] for save in save_steps), (
            f"prune step '{prune['name']}' (line {prune['start_line']}) "
            "must run after at least one actions/cache/save@ step"
        )
        for save in save_steps:
            assert prune["start_line"] > save["start_line"], (
                f"prune step '{prune['name']}' (line {prune['start_line']}) "
                f"must not precede save step '{save['name']}' (line {save['start_line']})"
            )


def test_warm_composite_github_token_restricted_to_guard_prune_and_pre_save_delete_steps():
    steps = _split_composite_steps(
        _resolve_warm_action_path().read_text(encoding="utf-8")
    )
    assert steps, "expected composite steps in bazel-repo-cache-warm/action.yml"
    step_names = {s["name"] for s in steps}
    assert ALLOWED_WARM_TOKEN_STEPS <= step_names, (
        f"missing allowed token steps {sorted(ALLOWED_WARM_TOKEN_STEPS - step_names)}"
    )

    for step in steps:
        if "GH_TOKEN" in step["text"] or "GITHUB_TOKEN" in step["text"]:
            assert step["name"] in ALLOWED_WARM_TOKEN_STEPS, (
                f"GH_TOKEN/GITHUB_TOKEN is allowed only on {sorted(ALLOWED_WARM_TOKEN_STEPS)}, "
                f"found in step '{step['name']}' (line {step['start_line']})"
            )


def test_warm_composite_save_steps_gated_on_save_mode_and_cache_miss():
    steps = _split_composite_steps(
        _resolve_warm_action_path().read_text(encoding="utf-8")
    )
    save_steps = [s for s in steps if s["uses"].startswith("actions/cache/save@")]
    assert save_steps, "expected at least one actions/cache/save@ step"

    for save in save_steps:
        if_expr = save["if"]
        assert if_expr, (
            f"save step '{save['name']}' (line {save['start_line']}) must declare an if: gate"
        )
        bare = if_expr.removeprefix("${{").removesuffix("}}").strip()
        norm = " ".join(bare.split()).replace('"', "'")
        assert "inputs.mode == 'save'" in norm, (
            f"save step '{save['name']}' (line {save['start_line']}) if: must require inputs.mode == 'save', got {if_expr!r}"
        )
        assert not _has_top_level_or(norm), (
            f"save step '{save['name']}' (line {save['start_line']}) if: must not have a top-level || escape hatch: {if_expr!r}"
        )
        if save["id"].startswith("gomod-"):
            expected_lookup = "steps.gomod-cache-lookup.outputs.cache-hit != 'true'"
        elif save["id"].startswith("debs-"):
            expected_lookup = "steps.debs-cache-lookup.outputs.cache-hit != 'true'"
        else:
            expected_lookup = "steps.cache-lookup.outputs.cache-hit != 'true'"
        assert expected_lookup in norm, (
            f"save step '{save['name']}' (line {save['start_line']}) if: must guard on {expected_lookup}, got {if_expr!r}"
        )


def test_warm_composite_bazelisk_setup_cache_save_gated_on_save_mode():
    steps = _split_composite_steps(
        _resolve_warm_action_path().read_text(encoding="utf-8")
    )
    setup_steps = [
        s for s in steps if s["uses"].startswith("bazel-contrib/setup-bazel@")
    ]
    assert len(setup_steps) == 1, (
        f"expected exactly 1 bazel-contrib/setup-bazel@ step, got {[(s['start_line'], s['name']) for s in setup_steps]}"
    )
    setup = setup_steps[0]
    cache_save = _step_with_scalar(setup, "cache-save")
    assert cache_save == "${{ inputs.mode == 'save' }}", (
        f"setup step '{setup['name']}' (line {setup['start_line']}) cache-save: must be "
        f"'${{{{ inputs.mode == 'save' }}}}', got {cache_save!r}"
    )


KEYS_ACTION = "./.github/actions/bazel-repo-cache-keys"
WARM_ACTION = "./.github/actions/bazel-repo-cache-warm"


def _load_yaml(path):
    import yaml

    return yaml.safe_load(Path(path).read_text(encoding="utf-8"))


def _workflow_doc():
    return _load_yaml(_resolve_workflow_path())


def _on(doc):
    # PyYAML reads the bare key `on:` as the boolean True.
    return doc.get("on", doc.get(True))


def _step_using(job, action):
    steps = [s for s in job.get("steps", []) if s.get("uses") == action]
    assert len(steps) == 1, f"expected exactly one step using {action}, got {steps!r}"
    return steps[0]


def test_warm_macos_verify_does_not_run_on_pull_request():
    jobs = _workflow_doc()["jobs"]
    verify_if = str(jobs["warm-macos-verify"]["if"])
    assert "pull_request" not in verify_if, (
        f"warm-macos-verify must not run on pull_request (about 300 Mac-minutes a day): {verify_if!r}"
    )
    assert "github.event_name == 'workflow_dispatch'" in verify_if, verify_if
    assert not _has_top_level_or(verify_if), verify_if
    # Linux verify still runs on pull_request.
    assert "pull_request" in str(jobs["warm-linux-verify"]["if"])


def test_warm_macos_gate_key_equals_save_key():
    """The gate checks exactly the keys warm-macos-save would look up and save.

    Both read them from the one keys action with the same platform, and the
    warm composite's lookup/save keys come only from that action's outputs.
    """
    jobs = _workflow_doc()["jobs"]
    gate = jobs["warm-macos-gate"]
    save = jobs["warm-macos-save"]

    gate_keys = _step_using(gate, KEYS_ACTION)
    save_warm = _step_using(save, WARM_ACTION)
    for field in ("platform-os", "platform-arch"):
        assert gate_keys["with"][field] == save_warm["with"][field], (
            f"warm-macos-gate {field}={gate_keys['with'][field]!r} != "
            f"warm-macos-save {field}={save_warm['with'][field]!r}"
        )
    assert save_warm["with"]["mode"] == "save"

    gate_step = next(s for s in gate["steps"] if s.get("id") == "gate")
    env = gate_step["env"]
    keys_id = gate_keys["id"]
    assert env["REPO_KEY"] == f"${{{{ steps.{keys_id}.outputs.repo-key }}}}", env
    assert env["GOMOD_KEY"] == f"${{{{ steps.{keys_id}.outputs.gomod-key }}}}", env
    assert env["REPO_VERSION"] == f"${{{{ steps.{keys_id}.outputs.repo-version }}}}", (
        env
    )
    assert (
        env["GOMOD_VERSION"] == f"${{{{ steps.{keys_id}.outputs.gomod-version }}}}"
    ), env
    # Each key is checked together with its own version.
    assert '--key "$REPO_KEY" --version "$REPO_VERSION"' in gate_step["run"]
    assert '--key "$GOMOD_KEY" --version "$GOMOD_VERSION"' in gate_step["run"]
    # The xcode-27 runner's $HOME: the versions hash the paths under it.
    assert gate_keys["with"]["home"] == "/Users/runner", gate_keys["with"]
    assert gate["outputs"]["run"] == "${{ steps.gate.outputs.run }}"

    warm = _load_yaml(_resolve_warm_action_path())
    warm_steps = warm["runs"]["steps"]
    keys_steps = [s for s in warm_steps if s.get("uses") == KEYS_ACTION]
    assert len(keys_steps) == 1, keys_steps
    assert keys_steps[0]["with"] == {
        "platform-os": "${{ inputs.platform-os }}",
        "platform-arch": "${{ inputs.platform-arch }}",
    }, keys_steps[0]
    wid = keys_steps[0]["id"]
    validate = next(s for s in warm_steps if s.get("name") == "Validate warm mode")
    assert (
        validate["env"]["REPO_KEY_INPUT"] == f"${{{{ steps.{wid}.outputs.repo-key }}}}"
    )
    assert (
        validate["env"]["GOMOD_KEY_INPUT"]
        == f"${{{{ steps.{wid}.outputs.gomod-key }}}}"
    )
    assert 'echo "REPO_KEY=$REPO_KEY_INPUT"' in validate["run"]
    assert 'echo "GOMOD_KEY=$GOMOD_KEY_INPUT"' in validate["run"]
    # The paths warm saves from are the ones the keys action's versions hash.
    assert (
        validate["env"]["REPO_PATH_INPUT"]
        == f"${{{{ steps.{wid}.outputs.repo-path }}}}"
    )
    assert (
        validate["env"]["GOMOD_PATH_INPUT"]
        == f"${{{{ steps.{wid}.outputs.gomod-path }}}}"
    )
    assert 'echo "REPO_PATH=$REPO_PATH_INPUT"' in validate["run"]
    assert 'echo "GOMOD_PATH=$GOMOD_PATH_INPUT"' in validate["run"]
    prepare = next(
        s for s in warm_steps if s.get("name") == "Prepare clean warm directories"
    )
    assert 'REPO="${REPO_PATH}"' in prepare["run"]
    assert 'GOMOD="${GOMOD_PATH}"' in prepare["run"]

    cache_steps = [
        s
        for s in warm_steps
        if str(s.get("uses", "")).startswith(
            ("actions/cache/restore@", "actions/cache/save@")
        )
    ]
    repo_keys = [
        s["with"]["key"] for s in cache_steps if s["with"]["path"] == "${{ env.REPO }}"
    ]
    gomod_keys = [
        s["with"]["key"] for s in cache_steps if s["with"]["path"] == "${{ env.GOMOD }}"
    ]
    assert len(repo_keys) >= 2 and set(repo_keys) == {"${{ env.REPO_KEY }}"}, repo_keys
    assert len(gomod_keys) >= 2 and set(gomod_keys) == {"${{ env.GOMOD_KEY }}"}, (
        gomod_keys
    )
    warm_text = _resolve_warm_action_path().read_text(encoding="utf-8")
    assert "hashFiles(" not in warm_text, (
        "bazel-repo-cache-warm must take its key hashes from bazel-repo-cache-keys, not hashFiles()"
    )


# Live entry versions on refs/heads/main, 2026-12-18 (Actions caches API).
LIVE_VERSIONS = {
    ("darwin", "arm64"): (
        "/Users/runner",
        "f00eabe8580db70cf4bbf166ae9a5d355cd1efb769e0b84744f737422b88169b",
        "9ccf7b755007bdc422a6f427259e93777cccd5b66494fe3699e152ccbfa0077b",
    ),
    ("linux", "x64"): (
        "/home/runner",
        "9e22b4f26e31395b570cf9d8314d2d2c211a3bf8d3297dd3b09f95787f812930",
        "fd98ba31b46b906d99220c296847c06edbef8f4d86ed90004081e33efd02f324",
    ),
}


def _run_keys_action(out, **inputs):
    import subprocess

    keys = _load_yaml(_resolve_keys_action_path())
    (step,) = keys["runs"]["steps"]
    # The step's own constants (compression, version salt); only the
    # ${{ }} inputs are replaced.
    env = {k: str(v) for k, v in step["env"].items() if "${{" not in str(v)}
    env.update(
        {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": "/home/tester",
            "GITHUB_OUTPUT": str(out),
            "HOME_INPUT": "",
            "LOCK_HASH_INPUT": "lockhash",
            "GOMOD_HASH_INPUT": "gomodhash",
        }
    )
    env.update(inputs)
    out.write_text("", encoding="utf-8")
    proc = subprocess.run(["bash", "-c", step["run"]], env=env, check=False)
    got = dict(
        line.split("=", 1) for line in out.read_text(encoding="utf-8").splitlines()
    )
    return proc.returncode, got


def test_keys_action_renders_keys_paths_and_live_versions():
    out = Path(os.environ.get("TEST_TMPDIR", "/tmp")) / "keys_output"
    for (pos, arch), (home, repo_v, gomod_v) in LIVE_VERSIONS.items():
        rc, got = _run_keys_action(
            out, PLATFORM_OS_INPUT=pos, PLATFORM_ARCH_INPUT=arch, HOME_INPUT=home
        )
        assert rc == 0
        assert got == {
            "platform": f"{pos}-{arch}",
            "lock-hash": "lockhash",
            "gomod-hash": "gomodhash",
            "repo-key": f"setup-bazel-1-{pos}-{arch}-repository-full-lockhash",
            "gomod-key": f"bazel-gomod-1-{pos}-{arch}-gomodhash",
            "repo-path": f"{home}/.cache/bazel-repo",
            "gomod-path": f"{home}/.cache/bazel-gomod",
            # The versions the live entries carry: same path, compression and
            # salt as actions/cache, so a hit here is a restorable entry.
            "repo-version": repo_v,
            "gomod-version": gomod_v,
        }, got

    # No home input: this runner's $HOME, as the warm composite uses it.
    rc, got = _run_keys_action(
        out, PLATFORM_OS_INPUT="linux", PLATFORM_ARCH_INPUT="x64"
    )
    assert rc == 0
    assert got["repo-path"] == "/home/tester/.cache/bazel-repo"
    assert got["gomod-path"] == "/home/tester/.cache/bazel-gomod"
    assert got["repo-version"] != LIVE_VERSIONS[("linux", "x64")][1]

    # An empty hash (no checkout) or a relative home must fail, not produce a
    # key or version that matches the wrong entry.
    for bad in ({"LOCK_HASH_INPUT": ""}, {"HOME_INPUT": "runner"}):
        rc, got = _run_keys_action(
            out, PLATFORM_OS_INPUT="darwin", PLATFORM_ARCH_INPUT="arm64", **bad
        )
        assert rc != 0, bad
        assert got == {}, bad


def test_gate_force_paths_cover_every_non_key_trigger_path():
    """A push the key cannot see (the warm logic itself) still wakes the Mac."""
    doc = _workflow_doc()
    push_paths = _on(doc)["push"]["paths"]
    gate_step = next(
        s for s in doc["jobs"]["warm-macos-gate"]["steps"] if s.get("id") == "gate"
    )
    force = re.findall(r'--force-path "([^"]+)"', gate_step["run"])
    keys_text = _resolve_keys_action_path().read_text(encoding="utf-8")
    hashed = set(
        re.findall(
            r"'([^']+)'", " ".join(re.findall(r"hashFiles\(([^)]*)\)", keys_text))
        )
    )

    def is_key_input(pattern):
        if pattern in hashed:
            return True
        if "*" in pattern:
            rx = re.compile("^" + re.escape(pattern).replace(r"\*", "[^/]+") + "$")
            return any(rx.match(h) for h in hashed)
        return False

    non_key = [p for p in push_paths if not is_key_input(p)]
    assert sorted(non_key) == sorted(force), (
        f"--force-path {sorted(force)} must equal the push paths that are not cache-key inputs {sorted(non_key)}"
    )
    assert _on(doc)["pull_request"]["paths"] == push_paths
