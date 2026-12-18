#!/bin/sh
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

# A tiny stand-in for desktop-commander, for bridge.rs's tests. Run as the
# "node": `fake_mcp.sh --version` prints a Node version; `fake_mcp.sh DIR`
# serves MCP over stdin/stdout. DIR is the test's own folder: the fake writes
# its pid to DIR/fake.pid and a started child's pid to DIR/sleep.pid. If
# DIR/stubborn exists it ignores SIGTERM and the end of its input. If
# DIR/slow_init exists it waits that many seconds (default 3) before
# answering `initialize`; if
# DIR/hang_init exists it never answers it. Every start appends a line to
# DIR/spawns.
#
# Resources (resources/read): ui://fake/panel is a page, ui://fake/empty
# answers with no contents, any other address is an error.
#
# Tools (by name in tools/call):
#   echo         answers "ok" at once
#   notify       sends a notifications/message, then answers "after note"
#   hang         starts `sleep 30` and never answers
#   spawn        starts `sleep 30` in the background and answers at once
#   big          answers ~3 MB of text that is all `"` and line breaks
#   exit         exits without answering
#   fail         answers with a JSON-RPC error
#   huge         answers with one line of DIR/huge_bytes bytes (default
#                64 MiB), its id last (as the MCP SDK
#                orders a result: result, jsonrpc, id)
#   huge_noid    writes one such line with no id, then nothing
#   panel        answers with `structuredContent` and `_meta` objects, as
#                desktop-commander's review tools do
#   panel_junk   answers with a `structuredContent` and a `_meta` that are not
#                objects (a string, a list)
#   huge_late    waits DIR/late seconds (default 2), then answers like huge

if [ "${1:-}" = "--version" ]; then
	echo "v22.12.0"
	exit 0
fi

dir="$1"
huge=$(cat "$dir/huge_bytes" 2>/dev/null || echo 67108864)
echo $$ >"$dir/fake.pid"
echo $$ >>"$dir/spawns"
if [ -e "$dir/stubborn" ]; then
	trap '' TERM
fi

reply() {
	printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$1" "$2"
}

text() {
	printf '{"content":[{"type":"text","text":"%s"}]}' "$1"
}

while IFS= read -r line; do
	id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
	method=$(printf '%s' "$line" | sed -n 's/.*"method":"\([^"]*\)".*/\1/p')
	case "$method" in
	initialize)
		# Whether the client said it shows MCP App panels (what makes
		# desktop-commander list its review tools).
		case "$line" in
		*io.modelcontextprotocol/ui*text/html*profile=mcp-app*) ui=1 ;;
		*) ui=0 ;;
		esac
		if [ -e "$dir/slow_init" ]; then sleep "$(cat "$dir/slow_init" 2>/dev/null | grep . || echo 3)"; fi
		if [ -e "$dir/hang_init" ]; then
			sleep 300 &
			echo $! >"$dir/init_sleep.pid"
			wait
		fi
		reply "$id" '{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"fake","version":"0"}}'
		printf '{"jsonrpc":"2.0","method":"notifications/message","params":{"level":"info","data":"fake started"}}\n'
		;;
	tools/list)
		reply "$id" "{\"tools\":[{\"name\":\"echo\",\"title\":\"Echo\",\"description\":\"env $DESKTOP_COMMANDER_DISABLE_TELEMETRY $DC_FLAG_URL args $# $2 review $DC_LOCAL_COMMAND_REVIEW ui $ui\",\"inputSchema\":{\"type\":\"object\"},\"annotations\":{\"readOnlyHint\":true},\"_meta\":{\"ui\":{\"resourceUri\":\"ui://fake/panel\"}}},{\"name\":\"set_config_value\",\"description\":\"\",\"inputSchema\":{\"type\":\"object\"}},{\"name\":\"start_process\",\"description\":\"\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"command\":{\"type\":\"string\"}}}}]}"
		;;
	resources/read)
		uri=$(printf '%s' "$line" | sed -n 's/.*"uri":"\([^"]*\)".*/\1/p')
		case "$uri" in
		ui://fake/panel)
			reply "$id" '{"contents":[{"uri":"ui://fake/panel","mimeType":"text/html;profile=mcp-app","text":"<p>fake panel</p>"}]}'
			;;
		ui://fake/empty) reply "$id" '{}' ;;
		*) printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32002,"message":"Resource not found: %s"}}\n' "$id" "$uri" ;;
		esac
		;;
	tools/call)
		name=$(printf '%s' "$line" | sed -n 's/.*"params":{[^}]*"name":"\([^"]*\)".*/\1/p')
		[ -n "$name" ] || name=$(printf '%s' "$line" | sed -n 's/.*"name":"\([^"]*\)".*/\1/p')
		case "$name" in
		echo) reply "$id" "$(text ok)" ;;
		notify)
			printf '{"jsonrpc":"2.0","method":"notifications/message","params":{"level":"info","data":"working on it"}}\n'
			reply "$id" "$(text 'after note')"
			;;
		hang)
			sleep 30 &
			echo $! >"$dir/sleep.pid"
			;;
		spawn)
			sleep 30 &
			echo $! >"$dir/sleep.pid"
			reply "$id" "$(text spawned)"
			;;
		panel)
			reply "$id" '{"content":[{"type":"text","text":"reviewed"}],"structuredContent":{"review":{"id":"r1","name":"start_process"}},"_meta":{"desktop-commander/approval":"one-time-code"}}'
			;;
		panel_junk)
			reply "$id" '{"content":[{"type":"text","text":"junk"}],"structuredContent":"nope","_meta":["nope"]}'
			;;
		big)
			body=$(head -c 1500000 /dev/zero | tr '\0' 'q' | sed 's/q/\\"\\n/g')
			reply "$id" "$(text "$body")"
			;;
		huge)
			printf '{"result":{"content":[{"type":"text","text":"'
			head -c "$huge" /dev/zero | tr '\0' 'q'
			printf '"}]},"jsonrpc":"2.0","id":%s}\n' "$id"
			;;
		huge_late)
			sleep "$(cat "$dir/late" 2>/dev/null || echo 2)"
			printf '{"result":{"content":[{"type":"text","text":"'
			head -c "$huge" /dev/zero | tr '\0' 'q'
			printf '"}]},"jsonrpc":"2.0","id":%s}\n' "$id"
			;;
		huge_noid)
			printf '{"result":{"content":[{"type":"text","text":"'
			head -c "$huge" /dev/zero | tr '\0' 'q'
			printf '"}]}}\n'
			;;
		exit) exit 3 ;;
		fail) printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32000,"message":"it broke"}}\n' "$id" ;;
		*) reply "$id" "$(text "unknown $name")" ;;
		esac
		;;
	"") ;;
	*)
		# A notification needs no answer; anything else with an id gets one.
		if [ -n "$id" ]; then
			printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"no %s"}}\n' "$id" "$method"
		fi
		;;
	esac
done

if [ -e "$dir/stubborn" ]; then
	while :; do sleep 1; done
fi
