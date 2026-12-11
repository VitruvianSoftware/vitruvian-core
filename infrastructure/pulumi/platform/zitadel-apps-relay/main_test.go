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
	"encoding/json"
	"fmt"
	"reflect"
	"sort"
	"sync"
	"testing"

	"github.com/pulumi/pulumi/sdk/v3/go/common/resource"
	"github.com/pulumi/pulumi/sdk/v3/go/pulumi"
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

// recordedResource is one resource the program declared, as the mock engine saw it.
type recordedResource struct {
	Name   string
	Inputs resource.PropertyMap
}

// recordingMocks answers every resource with "<name>-id" and keeps what it was
// asked to create, so a test can read the real program's inputs.
type recordingMocks struct {
	mu        sync.Mutex
	resources map[string][]recordedResource // by resource type token
}

const (
	tokProject   = "zitadel:index/project:Project"
	tokRole      = "zitadel:index/projectRole:ProjectRole"
	tokGrant     = "zitadel:index/userGrant:UserGrant"
	tokMember    = "zitadel:index/projectMember:ProjectMember"
	tokOidcApp   = "zitadel:index/applicationOidc:ApplicationOidc"
	relayOrgID   = "378818267051001367"
	deployUserID = "379063537265279324"
)

func (m *recordingMocks) NewResource(args pulumi.MockResourceArgs) (string, resource.PropertyMap, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.resources[args.TypeToken] = append(m.resources[args.TypeToken], recordedResource{Name: args.Name, Inputs: args.Inputs})
	state := resource.PropertyMap{}
	for k, v := range args.Inputs {
		state[k] = v
	}
	if args.TypeToken == tokOidcApp {
		state["clientId"] = resource.NewStringProperty(args.Name + "-client-id")
	}
	return args.Name + "-id", state, nil
}

func (m *recordingMocks) Call(args pulumi.MockCallArgs) (resource.PropertyMap, error) {
	return args.Args, nil
}

// runProgram runs the real stack program over the committed development
// config (the values that matter to these tests, written out here), under
// Pulumi's mock engine.
func runProgram(t *testing.T) *recordingMocks {
	t.Helper()
	cfg, err := json.Marshal(map[string]string{
		"zitadel-apps-relay:projectName":      "relay",
		"zitadel-apps-relay:orgId":            relayOrgID,
		"zitadel-apps-relay:roleKey":          "relay-user",
		"zitadel-apps-relay:projectRoleCheck": "true",
		"zitadel-apps-relay:grantUserIds":     "378818267051722263",
		"zitadel-apps-relay:deployUserId":     deployUserID,
	})
	if err != nil {
		t.Fatal(err)
	}
	t.Setenv("PULUMI_CONFIG", string(cfg))
	mocks := &recordingMocks{resources: map[string][]recordedResource{}}
	if err := pulumi.RunErr(program, pulumi.WithMocks("zitadel-apps-relay", "development", mocks)); err != nil {
		t.Fatalf("program: %v", err)
	}
	return mocks
}

func (m *recordingMocks) named(t *testing.T, token, name string) resource.PropertyMap {
	t.Helper()
	for _, r := range m.resources[token] {
		if r.Name == name {
			return r.Inputs
		}
	}
	t.Fatalf("no %s named %q", token, name)
	return nil
}

func stringList(p resource.PropertyValue) []string {
	var out []string
	for _, v := range p.ArrayValue() {
		out = append(out, v.StringValue())
	}
	return out
}

// The waitlist is its own project with no role check: anyone with an account
// may sign up, which the relay project's role check would refuse. Its roles
// switch is off too, since the project has no roles to assert.
func TestWaitlistProjectHasNoRoleCheck(t *testing.T) {
	m := runProgram(t)
	p := m.named(t, tokProject, "relay-waitlist")
	if got := p["name"].StringValue(); got != "relay-waitlist" {
		t.Errorf("project name %q", got)
	}
	if v, ok := p["projectRoleCheck"]; !ok || v.BoolValue() {
		t.Errorf("waitlist projectRoleCheck must be set to false, got %v (present=%v)", v, ok)
	}
	if v, ok := p["projectRoleAssertion"]; !ok || v.BoolValue() {
		t.Errorf("waitlist projectRoleAssertion must be set to false, got %v (present=%v)", v, ok)
	}
	if got := p["orgId"].StringValue(); got != relayOrgID {
		t.Errorf("waitlist org %q, want the relay's org %q", got, relayOrgID)
	}
}

// The relay project keeps its role check (invite-only) and role assertion,
// and gets nothing new: one role, one grant, one deploy member, all on it.
func TestRelayProjectIsUnchangedByTheWaitlist(t *testing.T) {
	m := runProgram(t)
	p := m.named(t, tokProject, "relay")
	if !p["projectRoleCheck"].BoolValue() {
		t.Error("the relay project must keep projectRoleCheck from config (true)")
	}
	if !p["projectRoleAssertion"].BoolValue() {
		t.Error("the relay project must keep role assertion on")
	}
	if got := p["orgId"].StringValue(); got != relayOrgID {
		t.Errorf("relay org %q", got)
	}

	// Every resource, by type: nothing but the new project and app was added,
	// and nothing about the waitlist hangs off the relay project.
	want := map[string][]string{
		tokProject: {"relay", "relay-waitlist"},
		tokRole:    {"relay-user"},
		tokGrant:   {"grant-378818267051722263"},
		tokMember:  {"deploy-owner"},
		tokOidcApp: {"relay-apps", "relay-claude-v2", "relay-connector-v2", "relay-dashboard", "relay-waitlist-web"},
	}
	for tok, names := range want {
		var got []string
		for _, r := range m.resources[tok] {
			got = append(got, r.Name)
		}
		sort.Strings(got)
		if !reflect.DeepEqual(got, names) {
			t.Errorf("%s: got %v, want %v", tok, got, names)
		}
	}
	for tok := range m.resources {
		if _, ok := want[tok]; !ok {
			t.Errorf("unexpected resource type %s", tok)
		}
	}
	for _, tok := range []string{tokRole, tokGrant, tokMember} {
		for _, r := range m.resources[tok] {
			if r.Inputs["projectId"].StringValue() != "relay-id" {
				t.Errorf("%s %s is on project %q, want only the relay project", tok, r.Name, r.Inputs["projectId"].StringValue())
			}
		}
	}
}

// The waitlist's one client: a public web client (PKCE, no secret) whose only
// way back is the waitlist callback.
func TestWaitlistAppIsPublicWithOneCallback(t *testing.T) {
	const want = "https://relay.vitruviansoftware.dev/waitlist/callback"
	m := runProgram(t)
	a := m.named(t, tokOidcApp, "relay-waitlist-web")
	if got := a["projectId"].StringValue(); got != "relay-waitlist-id" {
		t.Errorf("app is on project %q, want the waitlist project", got)
	}
	if got := a["name"].StringValue(); got != "relay-waitlist-web" {
		t.Errorf("app name %q", got)
	}
	if got := stringList(a["redirectUris"]); !reflect.DeepEqual(got, []string{want}) {
		t.Errorf("redirects %v, want exactly [%s]", got, want)
	}
	if got := stringList(a["grantTypes"]); !reflect.DeepEqual(got, []string{"OIDC_GRANT_TYPE_AUTHORIZATION_CODE"}) {
		t.Errorf("grant types %v", got)
	}
	if got := stringList(a["responseTypes"]); !reflect.DeepEqual(got, []string{"OIDC_RESPONSE_TYPE_CODE"}) {
		t.Errorf("response types %v", got)
	}
	for k, want := range map[string]string{
		"appType":         "OIDC_APP_TYPE_WEB",
		"authMethodType":  authNone,
		"accessTokenType": "OIDC_TOKEN_TYPE_JWT",
	} {
		if got := a[resource.PropertyKey(k)].StringValue(); got != want {
			t.Errorf("%s = %q, want %q", k, got, want)
		}
	}
	if v := a["devMode"]; v.BoolValue() {
		t.Error("devMode must be off")
	}
}

// The callback is pinned like the others: the relay host, one exact path.
func TestWaitlistCallbackIsPinned(t *testing.T) {
	const want = "https://relay.vitruviansoftware.dev/waitlist/callback"
	if waitlistCallback != want {
		t.Fatalf("waitlist callback is %q, want %q", waitlistCallback, want)
	}
	got, err := parseRedirectURIs(waitlistCallback, relayHost, waitlistCallbackPaths)
	if err != nil || !reflect.DeepEqual(got, []string{want}) {
		t.Fatalf("the pinned callback must pass: got %v %v", got, err)
	}
	for _, raw := range []string{
		"https://relay.vitruviansoftware.dev/auth/callback",         // the dashboard's
		"https://relay.vitruviansoftware.dev/waitlist/callback/x",   // extra segment
		"https://relay.vitruviansoftware.dev/waitlist/callbackx",    // look-alike path
		"https://relay.vitruviansoftware.dev/waitlist/callback?x=1", // query
		"http://relay.vitruviansoftware.dev/waitlist/callback",      // not https
		"https://relay.vitruviansoftware.dev.evil.example/waitlist/callback",
	} {
		if _, err := parseRedirectURIs(raw, relayHost, waitlistCallbackPaths); err == nil {
			t.Errorf("%q: want refusal, got none", raw)
		}
	}
}

// The relay chart reads the first three; the access token type is exported
// like every other client's.
func TestWaitlistOutputs(t *testing.T) {
	t.Setenv("PULUMI_CONFIG", "{}")
	mocks := &recordingMocks{resources: map[string][]recordedResource{}}
	got := map[string]string{}
	var mu sync.Mutex
	err := pulumi.RunErr(func(ctx *pulumi.Context) error {
		outs, err := newWaitlist(ctx, relayOrgID, pulumi.IgnoreChanges([]string{"orgId"}))
		if err != nil {
			return err
		}
		for name, out := range map[string]pulumi.Output{
			"waitlistProjectId":       outs.ProjectID,
			"waitlistClientId":        outs.ClientID,
			"waitlistOrgId":           outs.OrgID,
			"waitlistAccessTokenType": outs.AccessTokenType,
		} {
			name := name
			out.ApplyT(func(v any) string {
				mu.Lock()
				defer mu.Unlock()
				switch x := v.(type) {
				case string:
					got[name] = x
				case *string: // the provider's optional outputs
					got[name] = *x
				default:
					got[name] = fmt.Sprintf("unexpected %T", v)
				}
				return ""
			})
		}
		return nil
	}, pulumi.WithMocks("zitadel-apps-relay", "development", mocks))
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]string{
		"waitlistProjectId":       "relay-waitlist-id",
		"waitlistClientId":        "relay-waitlist-web-client-id",
		"waitlistOrgId":           relayOrgID,
		"waitlistAccessTokenType": "OIDC_TOKEN_TYPE_JWT",
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("outputs %v, want %v", got, want)
	}
}

// Every pre-existing client is declared exactly as clientSpecs says. A change
// inside newOidcApp (shared by all of them) would otherwise only show up in
// CI's plan, as a replace of a live client.
func TestExistingAppsMatchTheirSpecs(t *testing.T) {
	m := runProgram(t)
	specs, err := clientSpecs("") // the test config sets no chatgptRedirectUris
	if err != nil {
		t.Fatal(err)
	}
	if len(specs) == 0 {
		t.Fatal("no specs")
	}
	if got := len(m.resources[tokOidcApp]); got != len(specs)+1 { // +1: the waitlist's
		t.Fatalf("%d apps declared, want %d specs plus the waitlist", got, len(specs))
	}
	for _, s := range specs {
		name := "relay-" + s.Key
		a := m.named(t, tokOidcApp, name)
		if got := a["projectId"].StringValue(); got != "relay-id" {
			t.Errorf("%s: project %q, want relay-id", name, got)
		}
		if got := a["name"].StringValue(); got != name {
			t.Errorf("%s: name %q", name, got)
		}
		lists := map[string][]string{
			"redirectUris":  s.RedirectURIs,
			"grantTypes":    s.GrantTypes,
			"responseTypes": {"OIDC_RESPONSE_TYPE_CODE"},
		}
		for k, want := range lists {
			if got := stringList(a[resource.PropertyKey(k)]); !reflect.DeepEqual(append([]string{}, got...), append([]string{}, want...)) {
				t.Errorf("%s: %s = %v, want %v", name, k, got, want)
			}
		}
		strs := map[string]string{
			"appType":         s.AppType,
			"authMethodType":  s.AuthMethod,
			"accessTokenType": "OIDC_TOKEN_TYPE_JWT",
			"version":         "OIDC_VERSION_1_0",
		}
		for k, want := range strs {
			if got := a[resource.PropertyKey(k)].StringValue(); got != want {
				t.Errorf("%s: %s = %q, want %q", name, k, got, want)
			}
		}
		bools := map[string]bool{
			"accessTokenRoleAssertion": s.AccessTokenRoleAssertion,
			"idTokenRoleAssertion":     false,
			"idTokenUserinfoAssertion": s.IDTokenUserinfoAssertion,
			"devMode":                  false,
		}
		for k, want := range bools {
			v, ok := a[resource.PropertyKey(k)]
			if !ok || v.BoolValue() != want {
				t.Errorf("%s: %s = %v (present=%v), want %v", name, k, v, ok, want)
			}
		}
		// Only set where the spec has one, so other clients' plans do not move.
		v, has := a["postLogoutRedirectUris"]
		if len(s.PostLogoutURIs) == 0 {
			if has && !v.IsNull() {
				t.Errorf("%s: postLogoutRedirectUris = %v, want unset", name, v)
			}
		} else if got := stringList(v); !reflect.DeepEqual(got, s.PostLogoutURIs) {
			t.Errorf("%s: postLogoutRedirectUris = %v, want %v", name, got, s.PostLogoutURIs)
		}
	}
}
