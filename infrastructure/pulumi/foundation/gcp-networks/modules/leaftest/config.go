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
	"os"
	"testing"

	"github.com/pulumi/pulumi/sdk/v3/go/common/resource"
	"github.com/pulumi/pulumi/sdk/v3/go/pulumi"
	"github.com/stretchr/testify/assert"
)

// Mocks implements pulumi.MockResourceMonitor for foundation network leaf tests.
type Mocks int

func (Mocks) NewResource(args pulumi.MockResourceArgs) (string, resource.PropertyMap, error) {
	return args.Name + "_id", args.Inputs, nil
}

func (Mocks) Call(args pulumi.MockCallArgs) (resource.PropertyMap, error) {
	return args.Args, nil
}

// WithCanonicalRegionFallback runs fn inside a mocked Pulumi context with
// NETWORKS_DEFAULT_REGION and NETWORKS_SECONDARY_REGION forced empty so fallback
// defaults are exercised.
func WithCanonicalRegionFallback(t *testing.T, fn func(*pulumi.Context) error) {
	t.Helper()
	t.Setenv("NETWORKS_DEFAULT_REGION", "")
	t.Setenv("NETWORKS_SECONDARY_REGION", "")
	t.Setenv("PULUMI_CONFIG", `{"project:org_id":"123"}`)
	err := pulumi.RunErr(fn, pulumi.WithMocks("project", "stack", Mocks(0)))
	assert.NoError(t, err)
}

// SpokeNetDefaults captures the default fields loaded from a spoke leaf's NetConfig.
type SpokeNetDefaults struct {
	Region1                       string
	Region2                       string
	OrgStackName                  string
	NatNumAddresses               int
	FirewallPoliciesEnableLogging bool
	DnsEnableLogging              bool
	EnforceVpcSc                  bool
	NatEnabled                    bool
	WindowsActivationEnabled      bool
}

// AssertSpokeNetConfigDefaults verifies the spoke leaf's canonical fallback defaults.
func AssertSpokeNetConfigDefaults(t *testing.T, load func(*pulumi.Context) SpokeNetDefaults) {
	t.Helper()
	WithCanonicalRegionFallback(t, func(ctx *pulumi.Context) error {
		cfg := load(ctx)

		// Region defaults are pinned to the canonical bootstrap regions
		// (common_config.default_region / default_region_2). If a config drift
		// makes this fail, fix the config back to bootstrap — do NOT relax the
		// assertion (that is how the secondary silently became us-south1).
		assert.Equal(t, "us-central1", cfg.Region1)
		assert.Equal(t, "us-west1", cfg.Region2)
		assert.Equal(t, "ipv1337/foundation-org-shared/production", cfg.OrgStackName)
		assert.Equal(t, 2, cfg.NatNumAddresses)
		assert.True(t, cfg.FirewallPoliciesEnableLogging)
		assert.True(t, cfg.DnsEnableLogging)
		assert.False(t, cfg.EnforceVpcSc) // Dry-run first

		// Verify feature toggle defaults (all false matching upstream)
		assert.False(t, cfg.NatEnabled)
		assert.False(t, cfg.WindowsActivationEnabled)
		return nil
	})
}

// AssertCommittedRegionsAreCanonical verifies Pulumi.production.yaml commits the canonical bootstrap regions.
func AssertCommittedRegionsAreCanonical(t *testing.T) {
	t.Helper()
	b, err := os.ReadFile("Pulumi.production.yaml")
	if err != nil {
		t.Fatalf("read Pulumi.production.yaml: %v", err)
	}
	s := string(b)
	assert.Contains(t, s, `default_region: "us-central1"`, "committed default_region must be the canonical primary (bootstrap common_config.default_region)")
	assert.Contains(t, s, `secondary_region: "us-west1"`, "committed secondary_region must be the canonical secondary (bootstrap common_config.default_region_2)")
	assert.NotContains(t, s, "us-south1", "no networks stack may commit us-south1 (the historical drift)")
}
