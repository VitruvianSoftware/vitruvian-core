{{/*
Copyright (c) 2026 VitruvianSoftware

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
*/}}

{{- define "vitruvian-relay.name" -}}vitruvian-relay{{- end -}}

{{- define "vitruvian-relay.labels" -}}
app.kubernetes.io/name: {{ include "vitruvian-relay.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end -}}

{{- define "vitruvian-relay.selectorLabels" -}}
app.kubernetes.io/name: {{ include "vitruvian-relay.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}

{{/*
Every value below fails the render when missing rather than defaulting: an
unset client id or role must never mean "let everyone in".
*/}}
{{- define "vitruvian-relay.imageRef" -}}
{{- $raw := required "image.digest is required: pin the image by digest, never a tag" .Values.image.digest | toString -}}
{{- $d := regexReplaceAll "^.*@" $raw "" -}}
{{- if not (regexMatch "^sha256:[0-9a-f]{64}$" $d) -}}
{{- fail (printf "image.digest must be \"sha256:<64 hex>\" (optionally \"<tag>@sha256:...\"), never a tag; got %q" $raw) -}}
{{- end -}}
{{ .Values.image.repository }}@{{ $d }}
{{- end -}}

{{/*
Who may sign in: the Zitadel project role a person must hold
(oidc.requiredRole). Required: without it the render fails, because a missing
check must never mean "let everyone in".
*/}}
{{- define "vitruvian-relay.requiredRole" -}}
{{- required "oidc.requiredRole is required: the Zitadel project role a person must hold (relay-user); without it every account in the instance would be admitted" .Values.oidc.requiredRole -}}
{{- end -}}

{{/*
The apps client's id, for app sign-in (appSignin.enabled). The relay refuses to
start without it, and also unless it is one of oidc.mcpClientIds (tokens it
issues must pass the same audience check as every other AI app's), so both are
refused here, at render time, rather than as a crash loop.
*/}}
{{- define "vitruvian-relay.appsClientId" -}}
{{- $id := required "oidc.appsClientId is required when appSignin.enabled is true (zitadel-apps-relay output appsClientId)" .Values.oidc.appsClientId | toString -}}
{{- $ids := splitList "," (.Values.oidc.mcpClientIds | toString | replace " " "") -}}
{{- if not (has $id $ids) -}}
{{- fail (printf "oidc.appsClientId %q must also be listed in oidc.mcpClientIds: the relay refuses to start otherwise" $id) -}}
{{- end -}}
{{ $id }}
{{- end -}}

{{/*
The waitlist's three ids, checked as a set: all three or none, the same rule the
relay applies at start (WAITLIST_CLIENT_ID, WAITLIST_PROJECT_ID and
WAITLIST_ORG_ID), and the waitlist client's id must be none of the other
clients' ids, so a half-set or colliding waitlist is refused here, at render time, rather
than as a crash loop. Renders nothing; the deployment includes it only to run the
check.
*/}}
{{- define "vitruvian-relay.waitlistCheck" -}}
{{- $o := .Values.oidc -}}
{{- if or $o.waitlistClientId $o.waitlistProjectId $o.waitlistOrgId -}}
{{- $missing := list -}}
{{- if not $o.waitlistClientId -}}{{- $missing = append $missing "oidc.waitlistClientId" -}}{{- end -}}
{{- if not $o.waitlistProjectId -}}{{- $missing = append $missing "oidc.waitlistProjectId" -}}{{- end -}}
{{- if not $o.waitlistOrgId -}}{{- $missing = append $missing "oidc.waitlistOrgId" -}}{{- end -}}
{{- if $missing -}}
{{- fail (printf "oidc.waitlistClientId, oidc.waitlistProjectId and oidc.waitlistOrgId must be set together (zitadel-apps-relay outputs waitlistClientId, waitlistProjectId, waitlistOrgId); missing: %s" (join ", " $missing)) -}}
{{- end -}}
{{- /* The waitlist pages use the dashboard's /static/ and /auth/login routes, which the dashboard publishes only while it is on. */ -}}
{{- if not $o.dashboardClientId -}}
{{- fail "oidc.dashboardClientId must be set when the waitlist is on: the waitlist pages use the dashboard's /static/ and /auth/login routes" -}}
{{- end -}}
{{- /* Its tokens must never work on /mcp, /devices, /connect, /auth/* or the app sign-in, so its client id may be none of theirs (the relay's own refusal). */ -}}
{{- $id := $o.waitlistClientId | toString -}}
{{- $others := splitList "," (.Values.oidc.mcpClientIds | toString | replace " " "") -}}
{{- $others = concat $others (list ($o.connectorClientId | toString) ($o.dashboardClientId | toString) ($o.appsClientId | toString)) -}}
{{- if has $id $others -}}
{{- fail (printf "oidc.waitlistClientId %q must not be in oidc.mcpClientIds or be oidc.connectorClientId, oidc.dashboardClientId or oidc.appsClientId: the relay refuses to start otherwise" $id) -}}
{{- end -}}
{{- end -}}
{{- end -}}

{{/*
MCP_CLIENT_LABELS: the mcpClientLabels map as Label=<client id>, comma
separated, in label order (so the render is stable).
*/}}
{{- define "vitruvian-relay.mcpClientLabels" -}}
{{- $pairs := list -}}
{{- range $label, $id := .Values.mcpClientLabels -}}
{{- $pairs = append $pairs (printf "%s=%s" $label ($id | toString)) -}}
{{- end -}}
{{- join "," $pairs -}}
{{- end -}}

{{/*
The upstream idle timeout, checked against the relay's own idle close (75 s,
header_read_timeout in src/http.rs): Envoy must drop an idle connection first,
or it reuses one the relay just closed (a 503). Accepts minutes and seconds,
e.g. "60s", "1m", "1m10s"; anything else, zero, or 75 s and up fails the render.
*/}}
{{- define "vitruvian-relay.upstreamIdleTimeout" -}}
{{- $t := required "upstreamIdleTimeout is required: keep it below the relay's 75 s idle close" .Values.upstreamIdleTimeout | toString -}}
{{- if not (regexMatch "^([0-9]+m)?([0-9]+s)?$" $t) -}}
{{- fail (printf "upstreamIdleTimeout must be minutes and/or seconds, like \"60s\" or \"1m10s\"; got %q" $t) -}}
{{- end -}}
{{- $m := regexFind "[0-9]+m" $t | trimSuffix "m" | default "0" | atoi -}}
{{- $s := regexFind "[0-9]+s" $t | trimSuffix "s" | default "0" | atoi -}}
{{- $total := add (mul $m 60) $s -}}
{{- if or (le $total 0) (ge $total 75) -}}
{{- fail (printf "upstreamIdleTimeout must be above 0 and below the relay's 75 s idle close (header_read_timeout); got %q (%d s)" $t $total) -}}
{{- end -}}
{{ $t }}
{{- end -}}

{{/*
Who hears about which repository, for status pushes (statusHooks.enabled):
"owner/name=<Zitadel user id>", comma separated. The relay refuses to start
without it, so an empty one is refused here, at render time.
*/}}
{{- define "vitruvian-relay.statusRepos" -}}
{{- $repos := required "statusHooks.repos is required when statusHooks.enabled is true: owner/name=<Zitadel user id>, comma separated" .Values.statusHooks.repos | toString -}}
{{- if not (contains "=" $repos) -}}
{{- fail (printf "statusHooks.repos must be owner/name=<Zitadel user id> pairs; got %q" $repos) -}}
{{- end -}}
{{ $repos }}
{{- end -}}
