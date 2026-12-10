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
// vitruvian-tabs API service. The revision NAME derived from that environment
// lives in the shared revisionname package, used by both this stack
// (../main.go) and the deploy preflight (../cmd/revname).
package revision

// SecretPrefix namespaces vitruvian-tabs's Secret Manager reads so co-tenant OSS apps
// in a shared project cannot collide, and is injected as SECRET_PREFIX so the
// running container reads its own secrets. It is part of the rendered env, so
// changing it changes the revision hash.
const SecretPrefix = "TABULA_"

// EnvMap builds the plain (non-secret) environment for the service.
//
// apiURL and postMessageOrigin are both PUBLIC values (a URL and a
// chrome-extension:// origin), and both are load-bearing for the extension
// login flow. Empty means ABSENT rather than empty-string, so an unconfigured
// env is a missing key instead of an empty one — and hashes differently.
func EnvMap(project, apiURL, postMessageOrigin, corsOrigin, sentryDSN string) map[string]string {
	env := map[string]string{
		"NODE_ENV":             "production",
		"GOOGLE_CLOUD_PROJECT": project,
		"SECRET_PREFIX":        SecretPrefix,
	}
	if apiURL != "" {
		env["API_URL"] = apiURL
	}
	if postMessageOrigin != "" {
		env["AUTH_POSTMESSAGE_ORIGIN"] = postMessageOrigin
	}
	if corsOrigin != "" {
		env["CORS_ORIGIN"] = corsOrigin
	}
	if sentryDSN != "" {
		env["SENTRY_DSN"] = sentryDSN
	}
	return env
}
