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
	"testing"

	project "github.com/VitruvianSoftware/pulumi-library/go/pkg/project_factory"
	"github.com/pulumi/pulumi/sdk/v3/go/pulumi"
)

func TestLoadSharedConfigDefaults(t *testing.T) {
	leaftest.AssertSharedConfigDefaults(t, "bu1", func(ctx *pulumi.Context) leaftest.SharedDefaults {
		cfg := loadSharedConfig(ctx)
		return leaftest.SharedDefaults{
			Env:                   cfg.Env,
			EnvCode:               cfg.EnvCode,
			BusinessCode:          cfg.BusinessCode,
			ProjectPrefix:         cfg.ProjectPrefix,
			InfraPipelineEnabled:  cfg.InfraPipelineEnabled,
			ApiPropagationSeconds: cfg.ApiPropagationSeconds,
			RandomSuffix:          cfg.RandomSuffix,
			Region:                cfg.Region,
			OrgStackName:          cfg.OrgStackName,
		}
	})
}

func TestBudgetConfig(t *testing.T) {
	leaftest.AssertBudgetConfig(t, func(amount float64) *project.BudgetConfig {
		return budgetConfig(&SharedConfig{BudgetAmount: amount})
	})
}

// TestCommonProjectLabels asserts the COMMON-folder label set used by the
// shared infra-pipeline project.
func TestCommonProjectLabels(t *testing.T) {
	cfg := &SharedConfig{
		Env:              pinnedEnv,
		EnvCode:          pinnedEnvCode,
		BusinessCode:     "bu1",
		BillingCode:      "1234",
		PrimaryContact:   "james@example.com",
		SecondaryContact: "kim@example.com",
	}
	leaftest.AssertCommonProjectLabels(t, "bu1", commonProjectLabels(cfg, "app-infra-pipelines"))
}
