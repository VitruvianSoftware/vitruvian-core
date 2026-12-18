#!/usr/bin/env bash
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

set -euo pipefail

WRAPPER="$TEST_SRCDIR/_main/tools/bazel"
if [ ! -x "$WRAPPER" ]; then
  echo "missing executable wrapper at $WRAPPER" >&2
  exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

fake_bazel="$tmp/fake-bazel"
cat <<'EOF' > "$fake_bazel"
#!/usr/bin/env bash
printf '%s\n' "$@"
EOF
chmod +x "$fake_bazel"

assert_args() {
  local desc="$1"
  local workdir="$2"
  local expected="$3"
  shift 3
  local actual
  actual=$(cd "$workdir" && BAZEL_REAL="$fake_bazel" "$workdir/tools/bazel" "$@" | paste -sd '|' -)
  if [ "$actual" != "$expected" ]; then
    echo "FAIL [$desc]: expected '$expected', got '$actual'" >&2
    exit 1
  fi
}

# 1. Primary checkout (.git directory) must pass through untouched even if user.bazelrc has max_idle_secs.
primary="$tmp/primary"
mkdir -p "$primary/.git" "$primary/tools" "$primary/sub/dir"
cp "$WRAPPER" "$primary/tools/bazel"
printf 'startup --max_idle_secs=900\n' > "$primary/user.bazelrc"
assert_args "primary checkout passthrough" "$primary" "info|server_pid" info server_pid

# 2. Secondary worktree (.git file) injects --max_idle_secs=900 from user.bazelrc (also when invoked via sub/dir).
wt="$tmp/wt"
mkdir -p "$wt/tools" "$wt/sub/dir"
printf 'gitdir: %s/.git/worktrees/wt\n' "$primary" > "$wt/.git"
cp "$WRAPPER" "$wt/tools/bazel"
printf 'startup --output_user_root=/tmp/out\nstartup --max_idle_secs=900\n' > "$wt/user.bazelrc"

actual_sub=$(cd "$wt/sub/dir" && BAZEL_REAL="$fake_bazel" "$wt/tools/bazel" test //... | paste -sd '|' -)
if [ "$actual_sub" != "--max_idle_secs=900|test|//..." ]; then
  echo "FAIL [subdir invoke]: got '$actual_sub'" >&2
  exit 1
fi

# 3. Secondary worktree also injects --max_idle_secs=900 on shutdown (matching running server).
assert_args "shutdown keeps idle flag" "$wt" "--max_idle_secs=900|shutdown" shutdown

# 4. Separate-value startup flag before subcommand does not confuse command detection.
assert_args "startup flag taking value before build" "$wt" "--max_idle_secs=900|--output_base|/tmp/b|build|//..." --output_base /tmp/b build //...
assert_args "startup flag taking value before version" "$wt" "--output_base|/tmp/b|version" --output_base /tmp/b version

# 5. Explicit CLI --max_idle_secs, --batch, --ignore_all_rc_files, version, help pass through untouched.
assert_args "explicit --max_idle_secs=300" "$wt" "--max_idle_secs=300|info" --max_idle_secs=300 info
assert_args "explicit --max_idle_secs 300" "$wt" "--max_idle_secs|300|info" --max_idle_secs 300 info
assert_args "--batch" "$wt" "--batch|info" --batch info
assert_args "--ignore_all_rc_files" "$wt" "--ignore_all_rc_files|info" --ignore_all_rc_files info
assert_args "version" "$wt" "version" version
assert_args "help" "$wt" "help|startup_options" help startup_options

# 6. Missing BAZEL_REAL fails loudly instead of looping.
if (cd "$wt" && env -u BAZEL_REAL "$wt/tools/bazel" info >/dev/null 2>&1); then
  echo "FAIL [missing BAZEL_REAL]: expected non-zero exit" >&2
  exit 1
fi

echo "PASS"
