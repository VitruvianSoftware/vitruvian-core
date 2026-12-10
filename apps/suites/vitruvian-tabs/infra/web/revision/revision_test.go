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

package revision

import (
	"testing"

	"github.com/VitruvianSoftware/vitruvian-core/apps/suites/vitruvian-tabs/infra/revisionname"
)

func TestEnvMap(t *testing.T) {
	const apiURL = "https://tabula-api.dev.vitruviansoftware.dev/api/v1"

	t.Run("always carries NODE_ENV and HOSTNAME", func(t *testing.T) {
		env := EnvMap("", "")
		for key, want := range map[string]string{
			"NODE_ENV": "production",
			"HOSTNAME": "0.0.0.0",
		} {
			if got := env[key]; got != want {
				t.Errorf("env[%q] = %q, want %q", key, got, want)
			}
		}
	})

	t.Run("carries API_URL and SENTRY_DSN when set", func(t *testing.T) {
		const sentryDSN = "https://e68b62b2a2f4064278c4e6915c1b4766@sentry-ingest.ipv1337.dev/11"
		env := EnvMap(apiURL, sentryDSN)
		if got := env["API_URL"]; got != apiURL {
			t.Errorf("env[API_URL] = %q, want %q", got, apiURL)
		}
		if got := env["SENTRY_DSN"]; got != sentryDSN {
			t.Errorf("env[SENTRY_DSN] = %q, want %q", got, sentryDSN)
		}
		if got := env["NEXT_PUBLIC_SENTRY_DSN"]; got != sentryDSN {
			t.Errorf("env[NEXT_PUBLIC_SENTRY_DSN] = %q, want %q", got, sentryDSN)
		}
	})

	// Empty must mean ABSENT, not empty-string — matches
	// apps/suites/vitruvian-tabs/infra/app/revision.EnvMap's contract (see its own test for why:
	// an explicitly-empty Cloud Run env var is noise in the revision diff and
	// hides which envs have been configured).
	t.Run("omits API_URL and SENTRY_DSN rather than setting them empty when unconfigured", func(t *testing.T) {
		env := EnvMap("", "")
		if _, ok := env["API_URL"]; ok {
			t.Errorf("env[API_URL] present (%q); want absent when unconfigured", env["API_URL"])
		}
		if _, ok := env["SENTRY_DSN"]; ok {
			t.Errorf("env[SENTRY_DSN] present (%q); want absent when unconfigured", env["SENTRY_DSN"])
		}
	})
}

// A Cloud Run revision name identifies image AND config together, so it must
// change whenever API_URL changes: the exact env value that was silently wrong
// across environments when it was a build-time constant in the client bundle.
func TestRevisionNameTracksAPIURL(t *testing.T) {
	const (
		svc    = "tabula-web-development"
		digest = "1c144786"
	)
	a := revisionname.Name(svc, digest, EnvMap("https://a.example/api/v1", ""))
	b := revisionname.Name(svc, digest, EnvMap("https://b.example/api/v1", ""))
	if a == b {
		t.Errorf("same revision name %q for different API_URL, so a promotion to a new env would keep serving the OLD env's API host", a)
	}
}
