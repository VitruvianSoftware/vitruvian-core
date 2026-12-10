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

import "testing"

func TestEnvMap(t *testing.T) {
	const (
		project = "prj-d-bu2-oss-floating-c3d1"
		apiURL  = "https://tabula-api.dev.vitruviansoftware.dev/api/v1"
		extOrig = "chrome-extension://eblknkhkhfolhecoobmpjhfejfcmfoof"
	)

	t.Run("carries the public auth config when set", func(t *testing.T) {
		const sentryDSN = "https://e68b62b2a2f4064278c4e6915c1b4766@sentry-ingest.ipv1337.dev/11"
		env := EnvMap(project, apiURL, extOrig, "", sentryDSN)

		for key, want := range map[string]string{
			"NODE_ENV":                "production",
			"GOOGLE_CLOUD_PROJECT":    project,
			"SECRET_PREFIX":           SecretPrefix,
			"API_URL":                 apiURL,
			"AUTH_POSTMESSAGE_ORIGIN": extOrig,
			"SENTRY_DSN":              sentryDSN,
		} {
			if got := env[key]; got != want {
				t.Errorf("env[%q] = %q, want %q", key, got, want)
			}
		}
	})

	// Empty must mean ABSENT, not empty-string: the app's own fallbacks
	// (`process.env.API_URL || ...`) treat "" and unset identically, but an
	// explicitly-empty Cloud Run env var is noise in the revision diff and
	// hides which envs have been configured.
	t.Run("omits unset optional keys rather than setting them empty", func(t *testing.T) {
		env := EnvMap(project, "", "", "", "")

		for _, key := range []string{"API_URL", "AUTH_POSTMESSAGE_ORIGIN", "CORS_ORIGIN", "SENTRY_DSN"} {
			if _, ok := env[key]; ok {
				t.Errorf("env[%q] present (%q); want absent when unconfigured", key, env[key])
			}
		}
		if env["GOOGLE_CLOUD_PROJECT"] != project {
			t.Errorf("required keys must still be set; got %v", env)
		}
	})
}
