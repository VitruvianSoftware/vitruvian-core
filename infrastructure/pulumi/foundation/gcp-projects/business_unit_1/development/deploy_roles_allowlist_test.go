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

// Checks this leaf's role inputs against app_deploy_identity's allow-list:
// the built-in defaults and every role in the committed stack config.

package main

import (
	"foundation-projects/modules/leaftest"
	"testing"
)

func allowlistHooks() leaftest.AllowlistHooks {
	return leaftest.AllowlistHooks{
		DefaultAppDeployRoles:        defaultAppDeployRoles,
		DefaultAppInfraPipelineRoles: defaultAppInfraPipelineRoles,
		SplitAppList:                 splitAppList,
		ParseConditionalRoles:        parseConditionalRoles,
	}
}

func TestDefaultRolesPassTheAllowList(t *testing.T) {
	leaftest.AssertDefaultRolesPassAllowList(t, allowlistHooks())
}

func TestCommittedDeployRolesPassTheAllowList(t *testing.T) {
	leaftest.AssertCommittedDeployRolesPassAllowList(t, allowlistHooks())
}
