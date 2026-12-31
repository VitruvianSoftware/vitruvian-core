#!/usr/bin/env bash
# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT
#
# Prints the serial of the first emulator adb can talk to, waiting until it can.
#
# The guest restarts its adb service just after it reports the boot finished, so
# for a moment `adb devices` lists the emulator as `offline`. Asking once failed
# the job on 2026-12-09 and twice on 2026-12-22, each time beside the emulator's
# own "adb: device offline".
#
# Usage: adb_serial.sh <seconds to wait>

set -euo pipefail

deadline=$((SECONDS + ${1:?usage: adb_serial.sh <seconds to wait>}))
while true; do
	serial="$(adb devices | awk '$2 == "device" { print $1; exit }')"
	if [ -n "$serial" ]; then
		echo "$serial"
		exit 0
	fi
	if [ "$SECONDS" -ge "$deadline" ]; then
		echo "adb still lists no usable device:" >&2
		adb devices >&2
		exit 1
	fi
	sleep "${ADB_SERIAL_POLL:-1}"
done
