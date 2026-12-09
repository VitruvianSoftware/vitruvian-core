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

package main

import (
	"foundation-projects/modules/leaftest"
	"foundation-projects/modules/leaftest/baseenv"
	"testing"

	project "github.com/VitruvianSoftware/pulumi-library/go/pkg/project_factory"
	"github.com/pulumi/pulumi/sdk/v3/go/pulumi"
	"github.com/stretchr/testify/assert"
)

func TestLoadProjectsConfigDefaults(t *testing.T) {
	leaftest.AssertProjectsConfigDefaults(t, pinnedEnv, pinnedEnvCode, "bu1", func(ctx *pulumi.Context) leaftest.ProjectsDefaults {
		cfg := loadProjectsConfig(ctx)
		return leaftest.ProjectsDefaults{
			Env:                       cfg.Env,
			EnvCode:                   cfg.EnvCode,
			BusinessCode:              cfg.BusinessCode,
			ProjectPrefix:             cfg.ProjectPrefix,
			FolderPrefix:              cfg.FolderPrefix,
			SVPCProjectEnabled:        cfg.SVPCProjectEnabled,
			FloatingProjectEnabled:    cfg.FloatingProjectEnabled,
			PeeringProjectEnabled:     cfg.PeeringProjectEnabled,
			OSSFloatingProjectEnabled: cfg.OSSFloatingProjectEnabled,
			ApiPropagationSeconds:     cfg.ApiPropagationSeconds,
			EnforceVpcSc:              cfg.EnforceVpcSc,
			CMEKEnabled:               cfg.CMEKEnabled,
			PeeringEnabled:            cfg.PeeringEnabled,
			RandomSuffix:              cfg.RandomSuffix,
			EnvStackName:              cfg.EnvStackName,
			OrgStackName:              cfg.OrgStackName,
			NetworkStackName:          cfg.NetworkStackName,
		}
	})
}

func TestProjectLabels(t *testing.T) {
	cfg := &ProjectsConfig{
		Env:              pinnedEnv,
		EnvCode:          pinnedEnvCode,
		BusinessCode:     "bu1",
		PrimaryContact:   "owner@example.com",
		SecondaryContact: "backup@example.com",
		BillingCode:      "12345",
	}
	leaftest.AssertProjectLabels(t, projectLabels(cfg, "base", "svpc"))
}

func TestBudgetConfig(t *testing.T) {
	leaftest.AssertBudgetConfig(t, func(amount float64) *project.BudgetConfig {
		return budgetConfig(&ProjectsConfig{BudgetAmount: amount})
	})
}

func TestProjectsConfigStruct(t *testing.T) {
	cfg := &ProjectsConfig{
		Env:           pinnedEnv,
		EnvCode:       pinnedEnvCode,
		BusinessCode:  "bu1",
		ProjectPrefix: "prj",
		FolderPrefix:  "fldr",
	}
	assert.Equal(t, pinnedEnv, cfg.Env)
	assert.Equal(t, pinnedEnvCode, cfg.EnvCode)
	assert.Equal(t, "bu1", cfg.BusinessCode)
	assert.Equal(t, "prj", cfg.ProjectPrefix)
	assert.Equal(t, "fldr", cfg.FolderPrefix)
}

func TestBaseEnvStructs(t *testing.T) {
	baseenv.AssertStructs(t)
}

// REGRESSION GUARD for the adoption of oauth-user-inspector's deploy SA.
func TestDefaultAppDeployRolesMatchAdoptedSet(t *testing.T) {
	leaftest.AssertAdoptedAppDeployRoles(t, defaultAppDeployRoles)
}

func TestAppGitHubEnvironmentNaming(t *testing.T) {
	leaftest.AssertGitHubEnvironmentNaming(t, AppIdentityConfig{Name: "oauth-user-inspector"}.GitHubEnvironment, "nonproduction", "oauth-user-inspector-nonproduction")
}

func TestAppInfraPipelineRolesCannotSelfEscalate(t *testing.T) {
	leaftest.AssertNoSelfEscalationRoles(t, defaultAppInfraPipelineRoles)
}
