/*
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
*/

// Package revision renders the plain (non-secret) environment of the
// tabula-web service. The revision name derived from it lives in the shared
// revisionname package.
package revision

// EnvMap builds the plain (non-secret) environment for the web service.
//
// apiURL is PUBLIC (it's the same host the browser is told to allow via CSP
// connect-src) but is deliberately NOT NEXT_PUBLIC_-prefixed: this app's
// image is built ONCE and promoted unchanged across dev/nonprod/prod
// (tabula-deploy.yaml), and a NEXT_PUBLIC_ var is inlined into the client
// bundle at `next build` time — it can only ever hold one environment's
// value. Plain API_URL is read at request time instead (tabula/web/lib/
// runtime-config.ts, tabula/web/proxy.ts), so each environment's own
// Cloud Run revision correctly resolves its own API host from the SAME
// built image. Empty means ABSENT rather than empty-string, matching
// apps/suites/vitruvian-tabs/infra/app/revision.EnvMap, so an unconfigured env is a missing key
// instead of an empty one — and hashes differently.
func EnvMap(apiURL, sentryDSN string) map[string]string {
	env := map[string]string{
		"NODE_ENV": "production",
		"HOSTNAME": "0.0.0.0",
	}
	if apiURL != "" {
		env["API_URL"] = apiURL
	}
	if sentryDSN != "" {
		env["SENTRY_DSN"] = sentryDSN
		env["NEXT_PUBLIC_SENTRY_DSN"] = sentryDSN
	}
	return env
}
