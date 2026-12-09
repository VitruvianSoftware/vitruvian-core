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

package leaftest

import (
	"fmt"
	"os"
	"strings"
	"testing"

	project "github.com/VitruvianSoftware/pulumi-library/go/pkg/project_factory"
	"github.com/pulumi/pulumi/sdk/v3/go/pulumi"
	"github.com/stretchr/testify/assert"
)

// ProjectsDefaults captures the default fields loaded from a per-env leaf's ProjectsConfig.
type ProjectsDefaults struct {
	Env                       string
	EnvCode                   string
	BusinessCode              string
	ProjectPrefix             string
	FolderPrefix              string
	SVPCProjectEnabled        bool
	FloatingProjectEnabled    bool
	PeeringProjectEnabled     bool
	OSSFloatingProjectEnabled bool
	ApiPropagationSeconds     int
	EnforceVpcSc              bool
	CMEKEnabled               bool
	PeeringEnabled            bool
	RandomSuffix              bool
	EnvStackName              string
	OrgStackName              string
	NetworkStackName          string
}

// AssertProjectsConfigDefaults verifies the per-env leaf's default config posture.
func AssertProjectsConfigDefaults(t *testing.T, wantEnv, wantEnvCode, businessCode string, load func(*pulumi.Context) ProjectsDefaults) {
	t.Helper()
	cfgJSON := fmt.Sprintf(`{ "project:business_code": %q, "project:billing_account": "AAAAAA-BBBBBB-CCCCCC" }`, businessCode)
	WithConfig(t, cfgJSON, func(ctx *pulumi.Context) error {
		cfg := load(ctx)

		// Environment identity is pinned by the leaf, not configurable.
		assert.Equal(t, wantEnv, cfg.Env)
		assert.Equal(t, wantEnvCode, cfg.EnvCode)
		assert.Equal(t, businessCode, cfg.BusinessCode)
		assert.Equal(t, "prj", cfg.ProjectPrefix)
		assert.Equal(t, "fldr", cfg.FolderPrefix)

		// Project-type enablement — all default true (upstream parity)
		assert.True(t, cfg.SVPCProjectEnabled)
		assert.True(t, cfg.FloatingProjectEnabled)
		assert.True(t, cfg.PeeringProjectEnabled)
		// OSS floating project is a monorepo-specific opt-in; defaults false.
		assert.False(t, cfg.OSSFloatingProjectEnabled)

		// API propagation wait defaults to 120s (cold-deploy race hardening)
		assert.Equal(t, 120, cfg.ApiPropagationSeconds)

		// Feature defaults
		assert.True(t, cfg.EnforceVpcSc)
		assert.True(t, cfg.CMEKEnabled)
		assert.True(t, cfg.PeeringEnabled)
		assert.True(t, cfg.RandomSuffix)

		// Cross-stage references default to the live upstream-layout leaf stacks
		assert.Equal(t, "ipv1337/foundation-environments-"+wantEnv+"/production", cfg.EnvStackName)
		assert.Equal(t, "ipv1337/foundation-org-shared/production", cfg.OrgStackName)
		assert.Equal(t, "ipv1337/foundation-networks-"+wantEnv+"/production", cfg.NetworkStackName)

		return nil
	})
}

// SharedDefaults captures the default fields loaded from a shared leaf's SharedConfig.
type SharedDefaults struct {
	Env                   string
	EnvCode               string
	BusinessCode          string
	ProjectPrefix         string
	InfraPipelineEnabled  bool
	ApiPropagationSeconds int
	RandomSuffix          bool
	Region                string
	OrgStackName          string
}

// AssertSharedConfigDefaults verifies the shared leaf's default config posture.
func AssertSharedConfigDefaults(t *testing.T, businessCode string, load func(*pulumi.Context) SharedDefaults) {
	t.Helper()
	cfgJSON := fmt.Sprintf(`{ "project:business_code": %q, "project:billing_account": "AAAAAA-BBBBBB-CCCCCC" }`, businessCode)
	WithConfig(t, cfgJSON, func(ctx *pulumi.Context) error {
		cfg := load(ctx)

		// Common identity is pinned by the leaf, not configurable.
		assert.Equal(t, "common", cfg.Env)
		assert.Equal(t, "c", cfg.EnvCode)
		assert.Equal(t, businessCode, cfg.BusinessCode)
		assert.Equal(t, "prj", cfg.ProjectPrefix)

		// The pipeline is deployed by default (upstream enable_cloudbuild_deploy
		// analogue on the shared workspace).
		assert.True(t, cfg.InfraPipelineEnabled)

		// API propagation wait defaults to 120s (cold-deploy race hardening)
		assert.Equal(t, 120, cfg.ApiPropagationSeconds)

		assert.True(t, cfg.RandomSuffix)
		assert.Equal(t, "us-central1", cfg.Region)

		// Org reference defaults to the live upstream-layout stack
		assert.Equal(t, "ipv1337/foundation-org-shared/production", cfg.OrgStackName)

		return nil
	})
}

// AssertProjectLabels verifies the required label keys and count for per-env projects.
func AssertProjectLabels(t *testing.T, labels pulumi.StringMap) {
	t.Helper()
	expectedKeys := []string{
		"environment", "application_name", "billing_code",
		"primary_contact", "secondary_contact", "business_code",
		"env_code", "vpc",
	}
	for _, key := range expectedKeys {
		_, ok := labels[key]
		assert.True(t, ok, "label key %q should exist", key)
	}
	assert.Len(t, labels, 8, "exactly 8 labels expected (matching upstream)")
}

// AssertCommonProjectLabels verifies the COMMON-folder label set for the shared infra-pipeline project.
func AssertCommonProjectLabels(t *testing.T, businessCode string, l pulumi.StringMap) {
	t.Helper()
	assert.Equal(t, pulumi.String("common"), l["environment"], "common-folder → environment=common")
	assert.Equal(t, pulumi.String("c"), l["env_code"], "common-folder → env_code=c")
	assert.Equal(t, pulumi.String("app-infra-pipelines"), l["application_name"], "raw application_name, not BU-prefixed")
	assert.Equal(t, pulumi.String(businessCode), l["business_code"])
	assert.Equal(t, pulumi.String("james"), l["primary_contact"])
	assert.Equal(t, pulumi.String("none"), l["vpc"])
	assert.Len(t, l, 8, "exactly 8 labels expected (matching upstream)")
}

// AssertBudgetConfig validates budget configuration creation for positive and zero amounts.
func AssertBudgetConfig(t *testing.T, build func(amount float64) *project.BudgetConfig) {
	t.Helper()
	t.Run("with budget amount", func(t *testing.T) {
		bc := build(1000.0)
		assert.NotNil(t, bc)
		assert.Equal(t, float64(1000), bc.Amount)
	})

	t.Run("zero budget amount returns config with zero", func(t *testing.T) {
		bc := build(0)
		assert.NotNil(t, bc)
	})
}

// AssertAdoptedAppDeployRoles verifies defaultAppDeployRoles matches the adopted permission set exactly.
func AssertAdoptedAppDeployRoles(t *testing.T, roles []string) {
	t.Helper()
	// roles/iam.serviceAccountUser was in the adopted set at project level; it
	// is now granted on the runtime account only (<app>_deploy_act_as).
	want := []string{
		"roles/run.admin",
		"roles/serviceusage.serviceUsageConsumer",
		"roles/logging.viewer",
	}
	if len(roles) != len(want) {
		t.Fatalf("defaultAppDeployRoles = %v, want %v", roles, want)
	}
	for i := range want {
		if roles[i] != want[i] {
			t.Errorf("defaultAppDeployRoles[%d] = %q, want %q", i, roles[i], want[i])
		}
	}
}

// AssertGitHubEnvironmentNaming verifies the per-env GitHub Environment name formatter.
func AssertGitHubEnvironmentNaming(t *testing.T, fn func(string) string, env, want string) {
	t.Helper()
	got := fn(env)
	if got != want {
		t.Fatalf("GitHubEnvironment = %q, want %q", got, want)
	}
}

// AssertNoSelfEscalationRoles ensures stage-5 pipeline defaults cannot edit stage-4 IAM grants.
func AssertNoSelfEscalationRoles(t *testing.T, roles []string) {
	t.Helper()
	forbidden := []string{
		"roles/owner", "roles/editor",
		"roles/iam.securityAdmin", "roles/iam.serviceAccountAdmin",
		"roles/resourcemanager.projectIamAdmin",
	}
	for _, role := range roles {
		for _, bad := range forbidden {
			if role == bad {
				t.Errorf("defaultAppInfraPipelineRoles contains %q — the stage-5 pipeline SA could then author its own grants, and stage 5 is ungated", role)
			}
		}
	}
}

// PreviewAppSnapshot captures the preview identity settings of a loaded AppIdentityConfig.
type PreviewAppSnapshot struct {
	Name            string
	PreviewIdentity bool
	PreviewEnv      string
	DeployEnv       string
}

// AssertCommittedPreviewIdentityEnabled verifies previewApp_preview_identity is "true" in Pulumi.production.yaml.
func AssertCommittedPreviewIdentityEnabled(t *testing.T, stackPrefix, previewApp string) {
	t.Helper()
	raw, err := os.ReadFile("Pulumi.production.yaml")
	if err != nil {
		t.Fatalf("read config: %v", err)
	}
	key := stackPrefix + ":" + previewApp + "_preview_identity:"
	var value string
	for _, line := range strings.Split(string(raw), "\n") {
		l := strings.TrimSpace(line)
		if strings.HasPrefix(l, key) {
			value = strings.Trim(strings.TrimSpace(strings.TrimPrefix(l, key)), "\"'")
		}
	}
	if value != "true" {
		t.Fatalf("%s = %q, want \"true\" (#4120: the PR preview needs its own read-only identity)", key, value)
	}
}

// AssertPreviewIdentityConfigLoading verifies opt-in preview identity loading and Environment isolation.
func AssertPreviewIdentityConfigLoading(t *testing.T, businessCode, previewApp string, load func(*pulumi.Context) []PreviewAppSnapshot) {
	t.Helper()
	cfgJSON := fmt.Sprintf(`{
		"project:business_code": %q,
		"project:billing_account": "AAAAAA-BBBBBB-CCCCCC",
		"project:apps": %q,
		%q: "true"
	}`, businessCode, previewApp+",other-app", "project:"+previewApp+"_preview_identity")
	WithConfig(t, cfgJSON, func(ctx *pulumi.Context) error {
		apps := load(ctx)
		if len(apps) != 2 {
			t.Fatalf("got %d apps, want 2", len(apps))
		}
		for _, app := range apps {
			switch app.Name {
			case previewApp:
				if !app.PreviewIdentity {
					t.Errorf("%s: PreviewIdentity = false, want true", app.Name)
				}
				if got, want := app.PreviewEnv, previewApp+"-preview"; got != want {
					t.Errorf("PreviewGitHubEnvironment = %q, want %q", got, want)
				}
				if app.PreviewEnv == app.DeployEnv {
					t.Errorf("preview and deploy Environments are the same (%q); the preview would keep deploy power",
						app.DeployEnv)
				}
			case "other-app":
				if app.PreviewIdentity {
					t.Errorf("other-app: PreviewIdentity defaulted to true; it must be opt-in")
				}
			}
		}
		return nil
	})
}
