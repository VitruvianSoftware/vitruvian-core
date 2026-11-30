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
	"reflect"
	"testing"
)

func TestClientSpecsDefault(t *testing.T) {
	specs, err := clientSpecs("")
	if err != nil {
		t.Fatal(err)
	}
	if len(specs) != 4 {
		t.Fatalf("want connector-v2, claude-v2, the dashboard and apps, got %d clients", len(specs))
	}
	conn, claude := specs[0], specs[1]
	if conn.Key != "connector-v2" || conn.AppType != "OIDC_APP_TYPE_NATIVE" || len(conn.RedirectURIs) != 0 {
		t.Errorf("connector spec wrong: %+v", conn)
	}
	if !reflect.DeepEqual(conn.GrantTypes, []string{"OIDC_GRANT_TYPE_DEVICE_CODE", "OIDC_GRANT_TYPE_REFRESH_TOKEN"}) {
		t.Errorf("connector must use the device flow: %v", conn.GrantTypes)
	}
	if claude.Key != "claude-v2" || !reflect.DeepEqual(claude.RedirectURIs, []string{claudeCallback}) {
		t.Errorf("claude spec wrong: %+v", claude)
	}
	for _, s := range specs {
		for _, g := range s.GrantTypes {
			if g == "OIDC_GRANT_TYPE_IMPLICIT" {
				t.Errorf("%s: implicit grant must never be enabled", s.Key)
			}
		}
	}
}

func TestClientSpecsChatGPT(t *testing.T) {
	specs, err := clientSpecs(" https://chatgpt.com/connector/oauth/abc123 ,https://chatgpt.com/connector_platform_oauth_redirect")
	if err != nil {
		t.Fatal(err)
	}
	if len(specs) != 5 || specs[2].Key != "chatgpt-v2" || specs[2].ExportKey != "chatgptV2" {
		t.Fatalf("want a chatgpt-v2 client third, got %+v", specs)
	}
	want := []string{"https://chatgpt.com/connector/oauth/abc123", "https://chatgpt.com/connector_platform_oauth_redirect"}
	if !reflect.DeepEqual(specs[2].RedirectURIs, want) {
		t.Errorf("got %v want %v", specs[2].RedirectURIs, want)
	}
	if _, err := clientSpecs("https://oauth-redirect.googleusercontent.com/r/user_bound_custom-mcp-abc"); err == nil {
		t.Error("a callback on another host must be refused")
	}
}

func TestParseRedirectURIsRefusesWrongTargets(t *testing.T) {
	bad := []string{
		"http://chatgpt.com/connector/oauth/x",        // not https
		"https://chatgpt.com.evil.example/oauth",      // wrong host
		"https://evil.example/?r=https://chatgpt.com", // wrong host, query
		"https://chatgpt.com/connector/oauth/x?y=1",   // query
		"https://chatgpt.com/connector/oauth/x#frag",  // fragment
		"not a url at all",
		"https://chatgpt.com/",                                   // right host, wrong path
		"https://chatgpt.com/share/abc",                          // right host, wrong path
		"https://user@chatgpt.com/connector/oauth/x",             // userinfo
		"https://chatgpt.com/connectorevil",                      // look-alike of /connector
		"https://chatgpt.com/connector/oauth/",                   // prefix only, no id
		"https://chatgpt.com/connector/oauth/a/b",                // extra segment
		"https://chatgpt.com/connector/oauth/abc?",               // empty query
		"https://chatgpt.com/connector/oauth/abc#",               // empty fragment
		"HTTPS://chatgpt.com/connector/oauth/abc",                // upper-case scheme
		"https://chatgpt.com/connector/oauth/..",                 // dot-dot id
		"https://chatgpt.com/connector/oauth/.",                  // dot id
		`https://chatgpt.com/connector/oauth/x\..\..\share`,      // backslash walk
		"https://chatgpt.com/connector_platform_oauth_redirectx", // not the exact path
	}
	for _, raw := range bad {
		if _, err := parseRedirectURIs(raw, chatgptCallbackHost, chatgptCallbackPaths); err == nil {
			t.Errorf("%q: want refusal, got none", raw)
		}
	}
	if got, err := parseRedirectURIs(" , ", chatgptCallbackHost, chatgptCallbackPaths); err != nil || len(got) != 0 {
		t.Errorf("separators only: want empty and no error, got %v %v", got, err)
	}
}

func TestParseBoolIsStrict(t *testing.T) {
	if _, err := parseBool("yes", "projectRoleCheck"); err == nil {
		t.Error(`"yes" must be refused, not read as false`)
	}
	if v, err := parseBool("true", "projectRoleCheck"); err != nil || !v {
		t.Errorf("true: got %v %v", v, err)
	}
	if v, err := parseBool("", "projectRoleCheck"); err != nil || v {
		t.Errorf("empty: got %v %v", v, err)
	}
}

func TestResolveGrantUserIDs(t *testing.T) {
	if _, err := resolveGrantUserIDs(true, " , ", "relay-user"); err == nil {
		t.Error("role check on with no real grant must be refused")
	}
	got, err := resolveGrantUserIDs(true, " 378818267051722263 ", "relay-user")
	if err != nil || !reflect.DeepEqual(got, []string{"378818267051722263"}) {
		t.Errorf("got %v %v", got, err)
	}
	if got, err := resolveGrantUserIDs(false, "", "relay-user"); err != nil || len(got) != 0 {
		t.Errorf("check off, no grants: got %v %v", got, err)
	}
}

func TestEmptyPathRuleMatchesNothing(t *testing.T) {
	for _, p := range []string{"/abc", "abc", "/"} {
		if (pathRule{}).matches(p) {
			t.Errorf("empty rule matched %q", p)
		}
	}
}

func TestDashboardRedirectIsPinned(t *testing.T) {
	const want = "https://relay.vitruviansoftware.dev/auth/callback"
	if dashboardCallback != want {
		t.Fatalf("dashboard callback is %q, want %q", dashboardCallback, want)
	}
	// The one allowed callback passes the same check every other client uses.
	got, err := parseRedirectURIs(dashboardCallback, relayHost, dashboardCallbackPaths)
	if err != nil || !reflect.DeepEqual(got, []string{want}) {
		t.Fatalf("the pinned callback must pass: got %v %v", got, err)
	}
	// Anything else, even on the relay's own host, must be refused.
	bad := []string{
		"http://relay.vitruviansoftware.dev/auth/callback",               // not https
		"https://relay.vitruviansoftware.dev/",                           // the post-logout page, not a callback
		"https://relay.vitruviansoftware.dev/auth/callback/x",            // extra segment
		"https://relay.vitruviansoftware.dev/auth/callbackx",             // look-alike path
		"https://relay.vitruviansoftware.dev/auth/callback?next=/admin",  // query
		"https://relay.vitruviansoftware.dev/auth/callback#",             // empty fragment
		"https://relay.vitruviansoftware.dev/mcp",                        // another relay path
		"https://relay-spike.ipv1337.dev/auth/callback",                  // the old spike host
		"https://relay.vitruviansoftware.dev.evil.example/auth/callback", // look-alike host
		"HTTPS://relay.vitruviansoftware.dev/auth/callback",              // upper-case scheme
		`https://relay.vitruviansoftware.dev/auth/callback\..\evil`,      // backslash walk
	}
	for _, raw := range bad {
		if _, err := parseRedirectURIs(raw, relayHost, dashboardCallbackPaths); err == nil {
			t.Errorf("%q: want refusal, got none", raw)
		}
	}

	// The dashboard client uses exactly that callback and nothing wider.
	specs, err := clientSpecs("")
	if err != nil {
		t.Fatal(err)
	}
	var d *clientSpec
	for i := range specs {
		if specs[i].Key == "dashboard" {
			d = &specs[i]
		}
	}
	if d == nil {
		t.Fatal("no dashboard client")
	}
	if !reflect.DeepEqual(d.RedirectURIs, []string{want}) {
		t.Errorf("dashboard redirects: got %v", d.RedirectURIs)
	}
	if !reflect.DeepEqual(d.PostLogoutURIs, []string{"https://relay.vitruviansoftware.dev/"}) {
		t.Errorf("dashboard post-logout: got %v", d.PostLogoutURIs)
	}
	if d.AppType != "OIDC_APP_TYPE_WEB" || d.AuthMethod != authNone {
		t.Errorf("dashboard must be a public web client with PKCE: %+v", d)
	}
	if !reflect.DeepEqual(d.GrantTypes, []string{"OIDC_GRANT_TYPE_AUTHORIZATION_CODE"}) {
		t.Errorf("dashboard must use the authorization code grant only: %v", d.GrantTypes)
	}
	if !d.AccessTokenRoleAssertion {
		t.Error("dashboard access tokens must carry the role claim the relay checks")
	}
}

func TestRoleClaimNamesTheProject(t *testing.T) {
	if got, want := roleClaim("378818267051999999"), "urn:zitadel:iam:org:project:378818267051999999:roles"; got != want {
		t.Errorf("got %q want %q", got, want)
	}
}

func TestInviteUserIDsRefuseDuplicates(t *testing.T) {
	james := []string{"1"}
	if _, err := resolveInviteUserIDs(james, "2, 1"); err == nil {
		t.Error("an id in both grantUserIds and inviteUserIds must be refused")
	}
	if _, err := resolveInviteUserIDs(james, "2,3, 2"); err == nil {
		t.Error("an id twice in inviteUserIds must be refused")
	}
	if _, err := resolveGrantUserIDs(true, "1, 1", "relay-user"); err == nil {
		t.Error("an id twice in grantUserIds must be refused")
	}
	got, err := resolveInviteUserIDs(james, " 2 , 3 ")
	if err != nil || !reflect.DeepEqual(got, []string{"2", "3"}) {
		t.Errorf("got %v %v", got, err)
	}
	if got, err := resolveInviteUserIDs(james, ""); err != nil || len(got) != 0 {
		t.Errorf("empty: got %v %v", got, err)
	}
}

func TestInviteUserIDsMayBeEmpty(t *testing.T) {
	// No invitees yet is a normal state: only James holds the role.
	if got, err := resolveGrantUserIDs(false, "", "relay-user"); err != nil || len(got) != 0 {
		t.Errorf("got %v %v", got, err)
	}
	got, err := resolveGrantUserIDs(false, " 1, 2 ,,3", "relay-user")
	if err != nil || !reflect.DeepEqual(got, []string{"1", "2", "3"}) {
		t.Errorf("got %v %v", got, err)
	}
}

// The resource name is projectName + "-" + Key. Changing a key renames the
// resource, which the provider plans as a replace: it deletes the live client
// and its id, and every connector or AI app using it stops signing in. So the
// set of keys is pinned exactly, and every client is public and asserts roles
// (the relay refuses a token without the role claim).
func TestLiveClientSetIsPinned(t *testing.T) {
	specs, err := clientSpecs("https://chatgpt.com/connector/oauth/abc")
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]string{
		"connector-v2": "connectorV2",
		"claude-v2":    "claudeV2",
		"chatgpt-v2":   "chatgptV2",
		"dashboard":    "dashboard",
		"apps":         "apps",
	}
	got := map[string]string{}
	for _, sp := range specs {
		if _, dup := got[sp.Key]; dup {
			t.Fatalf("duplicate client key %q", sp.Key)
		}
		got[sp.Key] = sp.ExportKey
		if !sp.AccessTokenRoleAssertion {
			t.Errorf("%s must assert roles in access tokens", sp.Key)
		}
		if sp.AuthMethod != authNone {
			t.Errorf("%s must be public (PKCE, no secret), got %s", sp.Key, sp.AuthMethod)
		}
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("client keys/export keys:\n got  %v\n want %v", got, want)
	}
	// Every field of the three -v2 clients, as they were created. grantTypes
	// and redirectUris are not in the ignore list, so a change there would
	// update the live client; a change to appType would replace it.
	device := []string{"OIDC_GRANT_TYPE_DEVICE_CODE", "OIDC_GRANT_TYPE_REFRESH_TOKEN"}
	code := []string{"OIDC_GRANT_TYPE_AUTHORIZATION_CODE", "OIDC_GRANT_TYPE_REFRESH_TOKEN"}
	wantSpecs := map[string]clientSpec{
		"connector-v2": {Key: "connector-v2", ExportKey: "connectorV2", AppType: "OIDC_APP_TYPE_NATIVE", GrantTypes: device, RedirectURIs: []string{}, AuthMethod: authNone, AccessTokenRoleAssertion: true},
		"claude-v2":    {Key: "claude-v2", ExportKey: "claudeV2", AppType: "OIDC_APP_TYPE_WEB", GrantTypes: code, RedirectURIs: []string{claudeCallback}, AuthMethod: authNone, AccessTokenRoleAssertion: true},
		"chatgpt-v2":   {Key: "chatgpt-v2", ExportKey: "chatgptV2", AppType: "OIDC_APP_TYPE_WEB", GrantTypes: code, RedirectURIs: []string{"https://chatgpt.com/connector/oauth/abc"}, AuthMethod: authNone, AccessTokenRoleAssertion: true},
	}
	for _, sp := range specs {
		if w, ok := wantSpecs[sp.Key]; ok && !reflect.DeepEqual(sp, w) {
			t.Errorf("%s changed:\n got  %+v\n want %+v", sp.Key, sp, w)
		}
	}
}

// The apps client is what the relay itself signs people in with when an AI app
// (Gemini today) connects through the relay's own OAuth endpoints. It is public
// with PKCE, and its id token must carry the person's name and email so the
// consent page can say who is approving.
func TestAppsClientIsPublicWithRoleAssertion(t *testing.T) {
	const want = "https://relay.vitruviansoftware.dev/oauth/callback"
	if appsCallback != want {
		t.Fatalf("apps callback is %q, want %q", appsCallback, want)
	}
	got, err := parseRedirectURIs(appsCallback, relayHost, appsCallbackPaths)
	if err != nil || !reflect.DeepEqual(got, []string{want}) {
		t.Fatalf("the pinned callback must pass: got %v %v", got, err)
	}
	bad := []string{
		"https://relay.vitruviansoftware.dev/auth/callback",              // the dashboard's
		"https://relay.vitruviansoftware.dev/oauth/callback/x",           // extra segment
		"https://relay.vitruviansoftware.dev/oauth/callbackx",            // look-alike path
		"https://relay.vitruviansoftware.dev/oauth/callback?next=/admin", // query
		"http://relay.vitruviansoftware.dev/oauth/callback",              // not https
		"https://relay.vitruviansoftware.dev.evil.example/oauth/callback",
	}
	for _, raw := range bad {
		if _, err := parseRedirectURIs(raw, relayHost, appsCallbackPaths); err == nil {
			t.Errorf("%q: want refusal, got none", raw)
		}
	}

	specs, err := clientSpecs("")
	if err != nil {
		t.Fatal(err)
	}
	var a *clientSpec
	for i := range specs {
		if specs[i].Key == "apps" {
			a = &specs[i]
		}
	}
	if a == nil {
		t.Fatal("no apps client")
	}
	if a.ExportKey != "apps" {
		t.Errorf("export key %q: the output must be appsClientId", a.ExportKey)
	}
	if !reflect.DeepEqual(a.RedirectURIs, []string{want}) {
		t.Errorf("apps redirects: got %v", a.RedirectURIs)
	}
	if len(a.PostLogoutURIs) != 0 {
		t.Errorf("apps has no sign-out page: %v", a.PostLogoutURIs)
	}
	if a.AppType != "OIDC_APP_TYPE_WEB" || a.AuthMethod != authNone {
		t.Errorf("apps must be a public web client with PKCE: %+v", a)
	}
	if !reflect.DeepEqual(a.GrantTypes, []string{"OIDC_GRANT_TYPE_AUTHORIZATION_CODE", "OIDC_GRANT_TYPE_REFRESH_TOKEN"}) {
		t.Errorf("apps grants: %v", a.GrantTypes)
	}
	if !a.AccessTokenRoleAssertion {
		t.Error("apps access tokens must carry the role claim the relay checks")
	}
	if !a.IDTokenUserinfoAssertion {
		t.Error("apps id tokens must carry name and email for the consent page")
	}
	// Moving the id-token switch on any other client would change its plan.
	for _, sp := range specs {
		if sp.Key != "apps" && sp.IDTokenUserinfoAssertion {
			t.Errorf("%s: id-token userinfo assertion must stay off", sp.Key)
		}
	}
}

func TestResolveDeployUserID(t *testing.T) {
	if got, err := resolveDeployUserID(" 379063537265279324 "); err != nil || got != "379063537265279324" {
		t.Errorf("got %q %v", got, err)
	}
	for _, bad := range []string{"", " ", "zitadel-apps-deploy", "3790635372652793x4", "1,2"} {
		if _, err := resolveDeployUserID(bad); err == nil {
			t.Errorf("%q: want refusal, got none", bad)
		}
	}
}

// The deploy user needs project.app.delete, which ORG_OWNER lacks here. Pin
// the role so a "tidier" IAM_OWNER-style change, or dropping it, is a choice.
func TestDeployMemberIsProjectOwnerOnly(t *testing.T) {
	if got := deployMemberRoles(); !reflect.DeepEqual(got, []string{"PROJECT_OWNER"}) {
		t.Errorf("deploy member roles: got %v, want [PROJECT_OWNER]", got)
	}
}
