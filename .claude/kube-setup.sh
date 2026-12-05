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

# Bootstrap kubectl access to the homelab k3s cluster from a Claude Code *cloud*
# session, and ensure the OpenSSH client is present for `tailscale ssh`.
# Companion to tailscale-up.sh: that joins the tailnet using userspace
# networking and exposes a SOCKS5 proxy on localhost:1055; this installs kubectl
# (if absent) and writes a kubeconfig that dials the apiserver *through* that
# SOCKS5 proxy (cluster.proxy-url), so it works whether or not the sandbox has a
# TUN device. It also installs openssh-client if missing, since `tailscale ssh`
# shells out to the system ssh and the base image ships without it.
#
# Best-effort by design: a setup hiccup must never block the Claude session, so
# every failure path exits 0 (mirrors tailscale-up.sh).
#
# SECRET HANDLING: the cluster-admin ServiceAccount token is deliberately NOT
# committed. Provide it as the LAB_SA_TOKEN environment variable in the Claude
# Code cloud environment settings. Fetch its value from a machine that already
# has cluster admin with:
#   kubectl -n claude-code get secret claude-code-token \
#     -o jsonpath='{.data.token}' | base64 -d
#
# The CA below is the cluster's public CA certificate (not a secret); it pins
# TLS to the k3s apiserver, whose serving cert carries k8s-api.lab.ipv1337.dev
# as a SAN (tls-san), so the HA failover name validates against any control
# plane that answers.
set -uo pipefail

# Cloud sessions only — no-op on a local checkout.
[ "${VITRUVIAN_CLOUD_SESSION:-}" = "true" ] || [ "${CLAUDE_CODE_REMOTE:-}" = "true" ] || exit 0

# Pick up anything //tools/cloud-bootstrap resolved for this session's profile.
# Hooks are separate processes, so a LAB_SA_TOKEN it fetched from Secret Manager
# is NOT in this one's environment. A LAB_SA_TOKEN set directly on the cloud
# environment still works unchanged; cloud-bootstrap leaves those alone.
_session_env="$HOME/.config/vitruvian-core/cloud/session.env"
# shellcheck disable=SC1090 # path is fixed; the file is 0600 and machine-written
[ -f "$_session_env" ] && . "$_session_env"

# Use sudo for privileged moves only when not already root.
priv=()
if [ "$(id -u)" -ne 0 ] && command -v sudo >/dev/null 2>&1; then
	priv=(sudo)
fi

# Ensure the OpenSSH client — `tailscale ssh <host>` execs the system `ssh`, and
# the base sandbox image ships without it. Cached into the snapshot after first run.
if ! command -v ssh >/dev/null 2>&1; then
	if ! "${priv[@]}" apt-get install -y openssh-client >/dev/null 2>&1; then
		"${priv[@]}" apt-get update >/dev/null 2>&1 &&
			"${priv[@]}" apt-get install -y openssh-client >/dev/null 2>&1 ||
			echo "kube-setup: openssh-client install failed — 'tailscale ssh' won't work" >&2
	fi
fi

# Install the agent SSH key for passwordless ssh to ANY tailnet host (Linux or
# macOS), beyond keyless Tailscale SSH (which is Linux/BSD-only). CLAUDE_SSH_KEY
# may hold the private key EITHER as raw PEM (the whole -----BEGIN... block) or as
# base64-of-PEM; we tolerate CRs and line-wrapping either way (a wrapped/truncated
# paste is the usual corruption). Its public half goes in each host's
# authorized_keys. No-op if the var is unset.
if [ -n "${CLAUDE_SSH_KEY:-}" ] && [ ! -s "$HOME/.ssh/id_ed25519" ]; then
	mkdir -p "$HOME/.ssh" && chmod 700 "$HOME/.ssh"
	if printf '%s' "$CLAUDE_SSH_KEY" | grep -q 'PRIVATE KEY'; then
		# Already PEM — write verbatim, just strip CRs.
		printf '%s\n' "$CLAUDE_SSH_KEY" | tr -d '\r' >"$HOME/.ssh/id_ed25519"
	else
		# base64 — drop any whitespace/wrapping before decoding.
		printf '%s' "$CLAUDE_SSH_KEY" | tr -d '[:space:]' | base64 -d >"$HOME/.ssh/id_ed25519" 2>/dev/null
	fi
	chmod 600 "$HOME/.ssh/id_ed25519"
	if ssh-keygen -y -f "$HOME/.ssh/id_ed25519" >/dev/null 2>&1; then
		# Always regenerate the .pub FROM the private key: ssh decides which key to
		# OFFER from id_ed25519.pub, so a stale/mismatched .pub silently advertises
		# the wrong key (publickey denied even though the private key is correct).
		ssh-keygen -y -f "$HOME/.ssh/id_ed25519" >"$HOME/.ssh/id_ed25519.pub" 2>/dev/null
		# tailscale ssh / ssh pick up this identity; accept-new avoids interactive
		# host-key prompts (no known_hosts yet); GSSAPI off skips auth methods that
		# stall over the SOCKS proxy before publickey is tried.
		if ! grep -qs id_ed25519 "$HOME/.ssh/config"; then
			printf 'Host *\n\tIdentityFile ~/.ssh/id_ed25519\n\tIdentitiesOnly yes\n\tStrictHostKeyChecking accept-new\n\tGSSAPIAuthentication no\n' >>"$HOME/.ssh/config"
			chmod 600 "$HOME/.ssh/config"
		fi
	else
		echo "kube-setup: CLAUDE_SSH_KEY is not a valid SSH private key — give it as raw PEM or single-line base64, and check it wasn't truncated or line-wrapped" >&2
		rm -f "$HOME/.ssh/id_ed25519"
	fi
fi

# Install kubectl if missing. Cached into the container snapshot after the first
# session, so subsequent sessions skip the download.
if ! command -v kubectl >/dev/null 2>&1; then
	ver="$(curl -fsSL https://dl.k8s.io/release/stable.txt 2>/dev/null || echo v1.31.0)"
	case "$(uname -m)" in
	x86_64) karch=amd64 ;;
	aarch64 | arm64) karch=arm64 ;;
	*) karch=amd64 ;;
	esac
	if curl -fsSLo /tmp/kubectl "https://dl.k8s.io/release/${ver}/bin/linux/${karch}/kubectl"; then
		chmod +x /tmp/kubectl
		"${priv[@]}" mv /tmp/kubectl /usr/local/bin/kubectl
	else
		echo "kube-setup: kubectl download failed — skipping" >&2
		exit 0
	fi
fi

if [ -z "${LAB_SA_TOKEN:-}" ]; then
	echo "kube-setup: LAB_SA_TOKEN not set — add it to the cloud environment variables (see header)" >&2
	exit 0
fi

# Strip any stray whitespace/newlines from the token. A ServiceAccount JWT never
# contains whitespace, so this is safe and guards against a trailing newline
# accidentally captured when setting the env var (which yields a 401).
sa_token="${LAB_SA_TOKEN//[$' \t\r\n']/}"

# Write the kubeconfig with restrictive perms.
mkdir -p "${HOME}/.kube"
(
	umask 077
	cat >"${HOME}/.kube/config" <<KUBECONFIG
apiVersion: v1
kind: Config
clusters:
  - name: lab
    cluster:
      server: https://k8s-api.lab.ipv1337.dev:6443
      certificate-authority-data: LS0tLS1CRUdJTiBDRVJUSUZJQ0FURS0tLS0tCk1JSUJkekNDQVIyZ0F3SUJBZ0lCQURBS0JnZ3Foa2pPUFFRREFqQWpNU0V3SHdZRFZRUUREQmhyTTNNdGMyVnkKZG1WeUxXTmhRREUzTnpnek56a3dNakF3SGhjTk1qWXdOVEV3TURFeE1ESXdXaGNOTXpZd05UQTNNREV4TURJdwpXakFqTVNFd0h3WURWUVFEREJock0zTXRjMlZ5ZG1WeUxXTmhRREUzTnpnek56a3dNakF3V1RBVEJnY3Foa2pPClBRSUJCZ2dxaGtqT1BRTUJCd05DQUFRMGg0S21MeWtDd1F2dno0YWNKayt6UjRDSEhCRVZ1Z2pQbUcvMHprZHIKREliVERHSk5XR2xMZkVKMDlSWm9DUzVBWEVDZ3FvRDNzak9NVk1qWkFiWVdvMEl3UURBT0JnTlZIUThCQWY4RQpCQU1DQXFRd0R3WURWUjBUQVFIL0JBVXdBd0VCL3pBZEJnTlZIUTRFRmdRVUZTeXpxTjZvaHhmSHk1QnN3YUkxClVXOU5PQUV3Q2dZSUtvWkl6ajBFQXdJRFNBQXdSUUlnWWpIb3NKa0JlNmZHVTVjY2k5WlhkRWM1NGljMmUvOXEKMWZHVEhNQTJReHNDSVFERGpyYzRYREc2WVhOOGJIUE5aQjVPK2xuOUVnczJPK2g5L0xoa01JaW10Zz09Ci0tLS0tRU5EIENFUlRJRklDQVRFLS0tLS0K
      proxy-url: socks5://localhost:1055
contexts:
  - name: lab
    context:
      cluster: lab
      user: claude-code
      namespace: default
current-context: lab
users:
  - name: claude-code
    user:
      token: ${sa_token}
KUBECONFIG
)
chmod 600 "${HOME}/.kube/config"

# Persist env for the session so kubectl + ad-hoc curl just work.
#
# Each line is added only if the file does not already hold it. This hook runs
# on every SessionStart, resume and compact included, and the harness keeps the
# file across them; appending unconditionally grew it a copy per run until
# Claude Code, which inlines it into every Bash call, hit the exec argument
# limit and every command failed with E2BIG (2026-12-04).
persist_env() {
	grep -qxF -- "$1" "$CLAUDE_ENV_FILE" 2>/dev/null || printf '%s\n' "$1" >>"$CLAUDE_ENV_FILE"
}
if [ -n "${CLAUDE_ENV_FILE:-}" ]; then
	persist_env "export KUBECONFIG=${HOME}/.kube/config"
	# //tools/gitops falls back to the only context, but say it outright.
	persist_env "export KUBE_CONTEXT=lab"
	persist_env 'export NO_PROXY="100.64.0.0/10,k8s-api.lab.ipv1337.dev,.lab.ipv1337.dev,localhost,127.0.0.1"'
fi

# Say whether the apiserver actually answers. This line is what the agent sees:
# Claude Code adds a SessionStart hook's stdout to the session and never shows it
# stderr from a hook that exits 0, so the failures tailscale-up.sh reports are
# invisible to it. It used to claim "reachable" unconditionally, which sent
# agents at a cluster they could not reach once TS_AUTHKEY had been revoked.
#
# .claude/session-start.sh runs tailscale-up.sh to completion first, but this
# may also run beside it (Claude Code runs an event's hooks in parallel), so if
# tailscale-up.sh is still joining the tailnet, wait while it runs (it gives
# `tailscale up` 30s), then report the state it left.
written="kube-setup: kubeconfig written (context 'lab')"
help="see docs/admin/claude-code-cloud-sessions.md, Kubernetes access"

backend_state() {
	sed -n 's/^[[:space:]]*"BackendState":[[:space:]]*"\([^"]*\)".*/\1/p' | head -n1
}

# tailscaled's health messages (e.g. "The last login error was: …"), one line.
health_messages() {
	awk '/"Health":[[:space:]]*\[[[:space:]]*$/ { on = 1; next }
		on && /^[[:space:]]*\]/ { exit }
		on { sub(/^[[:space:]]*"/, ""); sub(/",?[[:space:]]*$/, ""); printf "%s%s", sep, $0; sep = "; " }'
}

if ! command -v tailscale >/dev/null 2>&1; then
	echo "${written}, but the apiserver is NOT reachable: tailscale is not installed (the session's profile does not list it; see tools/cloud-bootstrap/profiles.tsv)"
	exit 0
fi

# A shell running the script, not any command that merely names it.
joining='^([^ ]*/)?(ba)?sh [^ ]*/tailscale-up\.sh$'
for _ in $(seq 1 60); do
	pgrep -f "$joining" >/dev/null 2>&1 || break
	tailscale status --json 2>/dev/null | backend_state | grep -qx Running && break
	sleep 1
done
status_json="$(tailscale status --json 2>/dev/null)"
state="$(printf '%s\n' "$status_json" | backend_state)"

if [ -z "$state" ]; then
	if [ -z "${TS_AUTHKEY:-}" ]; then
		reason="tailscaled is not running because TS_AUTHKEY is not set"
	else
		reason="tailscaled is not running (see /tmp/tailscaled.log)"
	fi
	echo "${written}, but the apiserver is NOT reachable: ${reason}; ${help}"
	exit 0
fi

if [ "$state" != Running ]; then
	health="$(printf '%s\n' "$status_json" | health_messages)"
	echo "${written}, but the apiserver is NOT reachable: the tailnet is ${state}${health:+ (${health})}; reissue TS_AUTHKEY if it was revoked or has expired, ${help}"
	exit 0
fi

# The first dial after joining can fail while the DERP path to the control
# planes is still being set up: tailscaled's SOCKS5 proxy answers "general SOCKS
# server failure", and the same probe succeeds seconds later. Retry only that,
# a few times; any other answer (Unauthorized, a timeout) is reported at once.
for attempt in 1 2 3; do
	if probe="$(kubectl --kubeconfig "${HOME}/.kube/config" --request-timeout=10s get --raw=/version 2>&1)"; then
		echo "${written}; apiserver reachable via SOCKS5 :1055"
		exit 0
	fi
	case "$probe" in
	*"SOCKS server failure"*) [ "$attempt" -lt 3 ] && sleep "${KUBE_SETUP_RETRY_SLEEP:-5}" ;;
	*) break ;;
	esac
done
case "$probe" in
*Unauthorized*) reason="the apiserver rejected LAB_SA_TOKEN (Unauthorized)" ;;
*) reason="the tailnet is up but kubectl got: $(printf '%s\n' "$probe" | grep -v '^[[:space:]]*$' | tail -n1)" ;;
esac
echo "${written}, but the apiserver is NOT reachable: ${reason}; ${help}"
exit 0
