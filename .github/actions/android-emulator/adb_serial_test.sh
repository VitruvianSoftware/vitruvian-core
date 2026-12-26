#!/usr/bin/env bash
# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT
#
# Tests adb_serial.sh with a fake adb whose device list changes between calls,
# and that action.yml waits through it instead of asking adb once.

set -euo pipefail

SCRIPT="${ADB_SERIAL_SCRIPT:?set by the BUILD rule}"
ACTION="${ANDROID_EMULATOR_ACTION_PATH:?set by the BUILD rule}"
export ADB_SERIAL_POLL=0

BIN="${TEST_TMPDIR:?run under bazel test}/bin"
mkdir -p "$BIN"
export PATH="$BIN:$PATH"

fail() {
	echo "FAIL: $*" >&2
	exit 1
}

# Answers call N with $CASE/N, or with the last one there is.
cat >"$BIN/adb" <<'ADB'
#!/usr/bin/env bash
[ "$*" = devices ] || { echo "unexpected: adb $*" >&2; exit 99; }
n=$(($(cat "$CASE/calls" 2>/dev/null || echo 0) + 1))
echo "$n" >"$CASE/calls"
while [ ! -f "$CASE/$n" ]; do n=$((n - 1)); done
printf 'List of devices attached\n'
cat "$CASE/$n"
ADB
chmod +x "$BIN/adb"

# One argument per call to adb: what it lists under its header.
answers() {
	CASE="$(mktemp -d "$TEST_TMPDIR/case.XXXXXX")"
	export CASE
	local n=0 a
	for a in "$@"; do
		n=$((n + 1))
		printf '%b' "$a" >"$CASE/$n"
	done
}

answers 'emulator-5554\tdevice\n'
[ "$(bash "$SCRIPT" 0)" = emulator-5554 ] || fail "a ready device is printed at once"

answers 'emulator-5554\toffline\n' '' 'emulator-5554\tdevice\n'
[ "$(bash "$SCRIPT" 30)" = emulator-5554 ] || fail "waits while the device is offline or missing"
[ "$(cat "$CASE/calls")" = 3 ] || fail "asks again until adb lists it"

answers 'emulator-5554\toffline\n'
if out="$(bash "$SCRIPT" 0 2>"$CASE/err")"; then fail "an offline device is not ready"; fi
[ -z "$out" ] || fail "prints no serial when there is none"
grep -q 'emulator-5554.*offline' "$CASE/err" || fail "shows what adb listed"

# shellcheck disable=SC2016 # the literal text of action.yml
grep -qF 'serial="$(bash "${GITHUB_ACTION_PATH}/adb_serial.sh"' "$ACTION" ||
	fail "action.yml does not wait for the serial with adb_serial.sh"
# shellcheck disable=SC2016
if grep -qF 'serial="$(adb devices' "$ACTION"; then fail "action.yml asks adb only once"; fi

echo "PASS"
