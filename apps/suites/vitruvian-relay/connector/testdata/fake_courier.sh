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

# A tiny stand-in for Vitruvian Courier's `vitruvian-courier-engine
# mcp-stdio`, for courier.rs's tests. It lists all thirteen of Courier's
# tools, write tools included, so the tests can show vrelay drops them. The
# test's folder comes in FAKE_COURIER_DIR: every start appends a line to
# DIR/spawns, and every tools/call appends the tool's name to DIR/calls. It
# answers each call with the name and whether VITRUVIAN_COURIER_TOKEN was set
# (never its value).

if [ "${1:-}" != "mcp-stdio" ]; then
	echo "usage: fake_courier.sh mcp-stdio" >&2
	exit 2
fi
dir="${FAKE_COURIER_DIR:?}"
echo $$ >>"$dir/spawns"
if [ -n "${VITRUVIAN_COURIER_TOKEN:-}" ]; then has_token=yes; else has_token=no; fi

reply() {
	printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$1" "$2"
}

tool() {
	printf '{"name":"%s","description":"%s does a thing","inputSchema":{"type":"object"}}' "$1" "$1"
}

tools=""
for t in get_accounts search search_chats search_messages get_chat list_messages \
	search_docs send_message send_file archive_chat set_chat_reminder \
	clear_chat_reminder focus_app; do
	tools="$tools${tools:+,}$(tool "$t")"
done

while IFS= read -r line; do
	id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
	method=$(printf '%s' "$line" | sed -n 's/.*"method":"\([^"]*\)".*/\1/p')
	case "$method" in
	initialize)
		reply "$id" '{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"fake-courier","version":"0"}}'
		;;
	tools/list)
		reply "$id" "{\"tools\":[$tools]}"
		;;
	tools/call)
		name=$(printf '%s' "$line" | sed -n 's/.*"params":{[^}]*"name":"\([^"]*\)".*/\1/p')
		[ -n "$name" ] || name=$(printf '%s' "$line" | sed -n 's/.*"name":"\([^"]*\)".*/\1/p')
		echo "$name" >>"$dir/calls"
		reply "$id" "{\"content\":[{\"type\":\"text\",\"text\":\"courier $name token $has_token\"}]}"
		;;
	"") ;;
	*)
		if [ -n "$id" ]; then
			printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"no %s"}}\n' "$id" "$method"
		fi
		;;
	esac
done
