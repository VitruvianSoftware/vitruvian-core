// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

// Pins #4120 step 1 for this leaf: oauth-user-inspector's read-only PR preview identity is
// switched ON in the committed stack config, is OFF by default for any other
// app, and is bound to the dedicated oauth-user-inspector-preview Environment rather than the
// deploy Environment.

package main

import (
	"foundation-projects/modules/leaftest"
	"testing"

	"github.com/pulumi/pulumi/sdk/v3/go/pulumi"
)

const previewApp = "oauth-user-inspector"

func TestCommittedConfigEnablesPreviewIdentity(t *testing.T) {
	leaftest.AssertCommittedPreviewIdentityEnabled(t, "foundation-projects-bu1-development", previewApp)
}

func TestPreviewIdentityConfigLoading(t *testing.T) {
	leaftest.AssertPreviewIdentityConfigLoading(t, "bu1", previewApp, func(ctx *pulumi.Context) []leaftest.PreviewAppSnapshot {
		cfg := loadProjectsConfig(ctx)
		out := make([]leaftest.PreviewAppSnapshot, len(cfg.Apps))
		for i, a := range cfg.Apps {
			out[i] = leaftest.PreviewAppSnapshot{
				Name:            a.Name,
				PreviewIdentity: a.PreviewIdentity,
				PreviewEnv:      a.PreviewGitHubEnvironment(),
				DeployEnv:       a.GitHubEnvironment(cfg.Env),
			}
		}
		return out
	})
}
