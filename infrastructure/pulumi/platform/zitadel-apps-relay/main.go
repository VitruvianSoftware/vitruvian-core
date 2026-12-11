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

// The Zitadel project and OIDC clients for the Vitruvian Relay
// (docs/superpowers/specs/2026-11-07-vitruvian-relay-design.md §6).
//
// The clients all issue JWT access tokens, so the relay can validate them
// locally against JWKS. All are public (no secret) with PKCE, and all assert
// the user's roles in their access tokens: the relay refuses a token without
// the role claim.
//
// The connector-v2 client is the program on the user's computer. It signs in
// with the OAuth device flow (RFC 8628), so it has no redirect URI at all.
//
// Claude's "use your own OAuth client" option is the claude-v2 client. Claude's
// hosted apps (web, desktop, mobile) use one fixed callback.
//
// The chatgpt-v2 client is created only when chatgptRedirectUris is set. Our
// Zitadel does not advertise RFC 9207 issuer identification, so ChatGPT uses a
// per-connector callback (https://chatgpt.com/connector/oauth/{id}) that is
// only known after the connector is started in ChatGPT's UI.
//
// The "-v2" names are history: the first clients (relay-connector,
// relay-claude, relay-gemini, from the P0 spike and the single-user alpha) were
// made with role assertion off, the provider can only change that by replacing
// (= deleting) a client, so role-asserting copies were made beside them. The
// old ones and the direct Gemini client (relay-gemini-v2, replaced by the apps
// client below) were deleted in PR #5621. Renaming the survivors would
// replace them too, so the names stay.
//
// The dashboard client is the relay's own server-rendered web page, where
// signed-in people see their computers and activity. The relay does the
// sign-in (authorization code with PKCE, no secret) and checks the same role
// claim as the MCP endpoint. Its callback is on the relay's own host.
//
// The apps client is for AI apps that connect through the relay's own OAuth
// endpoints (Gemini today). Those apps sign people in with the relay, and the
// relay signs them in here (authorization code with PKCE, no secret, callback
// on the relay's own host). Its id token carries name and email so the relay's
// consent page can say who is approving. The relay only uses it once its
// app sign-in switch is on, so creating it changes nothing live.
//
// WHY ITS OWN PROJECT: Zitadel's audience scope is per project, so sharing a
// project with another app would blur that boundary. But note what the sibling
// vitruvian-slack-mcp stack established: in this instance `aud` is caller-authored (any
// authenticated user can request any project's audience scope). The relay must
// therefore authorise on the token's client id (azp) and subject, never on
// `aud` alone. Exported clientIds exist for exactly that pin.
//
// WHO MAY SIGN IN (P2, invite-only): projectRoleCheck is on, so a sign-in only
// completes for someone holding the relay-user role through a user grant.
// James holds it through grantUserIds; other people through inviteUserIds. All
// are plain user grants in the project's own org, applied by CI. There is no
// separate customer org in P2: creating one needs an instance-level (IAM_OWNER)
// machine user, and this stack's is ORG_OWNER. A person who registers in that
// org on their own holds no role, so they get nothing (README: Sign-up and
// invites).
//
// ROLE CLAIM: the project asserts roles, so access tokens carry
// urn:zitadel:iam:org:project:{projectId}:roles. The relay requires the role
// key inside it. The exported roleClaim output is that claim name.
//
// DEPLOY USER: CI's machine user (deployUserId) is ORG_OWNER, which in this
// Zitadel can create and change apps but not delete them (project.app.delete
// is only in PROJECT_OWNER and IAM_OWNER). ORG_OWNER may add project members,
// so the stack makes that user PROJECT_OWNER of this project. Without it, an
// approved delete fails with PermissionDenied (AUTH-3jknH), as on 2026-11-30.
//
// APPLYING: CI only, over tailnet (the public edge 403s the management API).
// See ../zitadel-apps/APPLYING-FROM-CI.md and
// .github/workflows/zitadel-apps-relay-apply.yaml. Never `:import` a client
// from this stack: the provider plans a replacement and deletes the live one
// (the sibling stack lost its client that way on 2026-06-26).
package main

import (
	"fmt"
	"net/url"
	"regexp"
	"strconv"
	"strings"

	"github.com/pulumi/pulumi/sdk/v3/go/pulumi"
	"github.com/pulumi/pulumi/sdk/v3/go/pulumi/config"
	"github.com/pulumiverse/pulumi-zitadel/sdk/go/zitadel"
)

const cfgNamespace = "zitadel-apps-relay"

// claudeCallback is the one redirect URI Claude's hosted apps use for a
// manually registered client (claude.com/docs/connectors/building/authentication).
const claudeCallback = "https://claude.ai/api/mcp/auth_callback"

// Where each app may receive the authorization code. Host AND path are pinned:
// the host alone would accept any path on a shared redirector, and a bare
// prefix would accept look-alikes such as /connectorevil.
const (
	chatgptCallbackHost = "chatgpt.com"
	// relayHost is where the relay's own web pages live. Sign-in itself stays
	// on auth.ipv1337.dev.
	relayHost = "relay.vitruviansoftware.dev"
)

// The dashboard's sign-in callback and where Zitadel sends people after sign-out.
const (
	dashboardCallback = "https://" + relayHost + "/auth/callback"
	dashboardLogout   = "https://" + relayHost + "/"
	// appsCallback is where the relay receives the code when it signs people in
	// on behalf of an AI app.
	appsCallback = "https://" + relayHost + "/oauth/callback"
	// waitlistCallback is where the relay receives the code when someone signs
	// in to join the waitlist. It is its own client in its own project.
	waitlistCallback = "https://" + relayHost + "/waitlist/callback"
)

// waitlistProjectName is the waitlist's project. A fixed name, not the
// projectName config, which only renames the relay project.
const waitlistProjectName = "relay-waitlist"

// pathRule allows one callback path shape: either exactly Exact, or Prefix
// followed by an id of letters, digits, "_" and "-" only. The narrow id
// alphabet refuses "/", a backslash (browsers read it as "/"), "%" and the dot
// segments "." and "..", any of which could walk the path somewhere else.
type pathRule struct {
	Exact  string
	Prefix string
}

func (r pathRule) matches(path string) bool {
	// A rule with neither field set would accept any id-shaped path.
	if r.Exact == "" && r.Prefix == "" {
		return false
	}
	if r.Exact != "" {
		return path == r.Exact
	}
	id, ok := strings.CutPrefix(path, r.Prefix)
	return ok && callbackID.MatchString(id)
}

var callbackID = regexp.MustCompile(`^[A-Za-z0-9_-]+$`)

var (
	// https://chatgpt.com/connector/oauth/{id} and the fixed
	// https://chatgpt.com/connector_platform_oauth_redirect.
	chatgptCallbackPaths = []pathRule{
		{Prefix: "/connector/oauth/"},
		{Exact: "/connector_platform_oauth_redirect"},
	}
	// The relay dashboard has exactly one callback.
	dashboardCallbackPaths = []pathRule{{Exact: "/auth/callback"}}
	// The apps client has exactly one callback too.
	appsCallbackPaths = []pathRule{{Exact: "/oauth/callback"}}
	// So does the waitlist client.
	waitlistCallbackPaths = []pathRule{{Exact: "/waitlist/callback"}}
)

// clientSpec is everything about one OIDC client that this stack decides.
// Built by pure functions so the decisions are unit-tested; main only turns
// specs into resources.
type clientSpec struct {
	Key string // resource name suffix, e.g. "connector-v2"
	// ExportKey prefixes the stack outputs, e.g. "connectorV2" gives connectorV2ClientId.
	ExportKey    string
	AppType      string
	GrantTypes   []string
	RedirectURIs []string
	// AuthMethod is how the client authenticates at the token endpoint.
	// OIDC_AUTH_METHOD_TYPE_NONE = public client, PKCE required.
	AuthMethod string
	// PostLogoutURIs is where Zitadel may send the browser after sign-out.
	PostLogoutURIs []string
	// AccessTokenRoleAssertion puts the user's roles into the access token.
	// Only read when the client is created (the provider ignores later changes).
	AccessTokenRoleAssertion bool
	// IDTokenUserinfoAssertion puts the user's name and email into the id
	// token. Off for every client but apps, so existing plans do not move.
	// Only read when the client is created (the provider ignores later changes).
	IDTokenUserinfoAssertion bool
}

const authNone = "OIDC_AUTH_METHOD_TYPE_NONE"

// clientSpecs returns the clients to create. chatgptRaw is the
// comma-separated chatgptRedirectUris config; empty means no ChatGPT client.
func clientSpecs(chatgptRaw string) ([]clientSpec, error) {
	specs := []clientSpec{
		{
			Key:                      "connector-v2",
			ExportKey:                "connectorV2",
			AppType:                  "OIDC_APP_TYPE_NATIVE",
			GrantTypes:               []string{"OIDC_GRANT_TYPE_DEVICE_CODE", "OIDC_GRANT_TYPE_REFRESH_TOKEN"},
			RedirectURIs:             []string{},
			AuthMethod:               authNone,
			AccessTokenRoleAssertion: true,
		},
		{
			Key:                      "claude-v2",
			ExportKey:                "claudeV2",
			AppType:                  "OIDC_APP_TYPE_WEB",
			GrantTypes:               []string{"OIDC_GRANT_TYPE_AUTHORIZATION_CODE", "OIDC_GRANT_TYPE_REFRESH_TOKEN"},
			RedirectURIs:             []string{claudeCallback},
			AuthMethod:               authNone,
			AccessTokenRoleAssertion: true,
		},
	}
	chatgpt, err := parseRedirectURIs(chatgptRaw, chatgptCallbackHost, chatgptCallbackPaths)
	if err != nil {
		return nil, err
	}
	if len(chatgpt) > 0 {
		specs = append(specs, clientSpec{
			Key:                      "chatgpt-v2",
			ExportKey:                "chatgptV2",
			AppType:                  "OIDC_APP_TYPE_WEB",
			GrantTypes:               []string{"OIDC_GRANT_TYPE_AUTHORIZATION_CODE", "OIDC_GRANT_TYPE_REFRESH_TOKEN"},
			RedirectURIs:             chatgpt,
			AuthMethod:               authNone,
			AccessTokenRoleAssertion: true,
		})
	}
	// The dashboard's callback is a fixed constant, but it goes through the same
	// check as the configured ones so a typo in it can never ship.
	dashboard, err := parseRedirectURIs(dashboardCallback, relayHost, dashboardCallbackPaths)
	if err != nil {
		return nil, err
	}
	specs = append(specs, clientSpec{
		Key:                      "dashboard",
		ExportKey:                "dashboard",
		AppType:                  "OIDC_APP_TYPE_WEB",
		GrantTypes:               []string{"OIDC_GRANT_TYPE_AUTHORIZATION_CODE"},
		RedirectURIs:             dashboard,
		AuthMethod:               authNone,
		PostLogoutURIs:           []string{dashboardLogout},
		AccessTokenRoleAssertion: true,
	})
	// Same pinned-callback check for the apps client.
	apps, err := parseRedirectURIs(appsCallback, relayHost, appsCallbackPaths)
	if err != nil {
		return nil, err
	}
	specs = append(specs, clientSpec{
		Key:                      "apps",
		ExportKey:                "apps",
		AppType:                  "OIDC_APP_TYPE_WEB",
		GrantTypes:               []string{"OIDC_GRANT_TYPE_AUTHORIZATION_CODE", "OIDC_GRANT_TYPE_REFRESH_TOKEN"},
		RedirectURIs:             apps,
		AuthMethod:               authNone,
		AccessTokenRoleAssertion: true,
		IDTokenUserinfoAssertion: true,
	})
	return specs, nil
}

// waitlistSpec is the waitlist's one client, a public web client with PKCE like
// the dashboard's. It asserts no roles: its project has none, and the relay's
// waitlist checker wants only a signed-in subject. Its callback goes through the
// same pinned-path check as the others.
func waitlistSpec() (clientSpec, error) {
	redirects, err := parseRedirectURIs(waitlistCallback, relayHost, waitlistCallbackPaths)
	if err != nil {
		return clientSpec{}, err
	}
	return clientSpec{
		Key:          "web",
		ExportKey:    "waitlist",
		AppType:      "OIDC_APP_TYPE_WEB",
		GrantTypes:   []string{"OIDC_GRANT_TYPE_AUTHORIZATION_CODE"},
		RedirectURIs: redirects,
		AuthMethod:   authNone,
	}, nil
}

// roleClaim is the access-token claim that holds the user's roles for this
// project, as an object keyed by role key.
func roleClaim(projectID string) string {
	return "urn:zitadel:iam:org:project:" + projectID + ":roles"
}

// parseRedirectURIs splits a comma-separated list and refuses anything that is
// not an exact https URL on wantHost whose path matches one of rules. A
// redirect URI on the wrong host or path would hand an authorization code to
// someone else, so a typo is an apply error.
func parseRedirectURIs(raw, wantHost string, rules []pathRule) ([]string, error) {
	var out []string
	for _, part := range strings.Split(raw, ",") {
		s := strings.TrimSpace(part)
		if s == "" {
			continue
		}
		// Checked on the raw text, before parsing: Go drops an empty "?" or "#"
		// (ForceQuery, empty Fragment) and lower-cases the scheme, so the parsed
		// URL alone can't see these.
		if strings.ContainsAny(s, "\\?#") || !strings.HasPrefix(s, "https://") {
			return nil, fmt.Errorf("%s: redirect URI %q must start with lower-case https:// and contain no backslash, ? or #", cfgNamespace, s)
		}
		u, err := url.Parse(s)
		if err != nil || u.Scheme != "https" || u.Host != wantHost || u.User != nil || u.RawQuery != "" || u.Fragment != "" ||
			u.RawPath != "" || !anyRuleMatches(rules, u.Path) {
			return nil, fmt.Errorf("%s: redirect URI %q is not an allowed https callback on %s (no query, fragment or extra path segments)", cfgNamespace, s, wantHost)
		}
		out = append(out, s)
	}
	return out, nil
}

func anyRuleMatches(rules []pathRule, path string) bool {
	for _, r := range rules {
		if r.matches(path) {
			return true
		}
	}
	return false
}

// parseBool is strict on purpose: cfg.GetBool turns an unparseable value into
// false, which would silently disable the role check.
func parseBool(raw, key string) (bool, error) {
	if raw == "" {
		return false, nil
	}
	v, err := strconv.ParseBool(raw)
	if err != nil {
		return false, fmt.Errorf("%s:%s must be a boolean (%q is not one); refusing to apply", cfgNamespace, key, raw)
	}
	return v, nil
}

// splitIDs turns a comma-separated list of user ids into a clean slice.
func splitIDs(raw string) []string {
	var ids []string
	for _, id := range strings.Split(raw, ",") {
		if trimmed := strings.TrimSpace(id); trimmed != "" {
			ids = append(ids, trimmed)
		}
	}
	return ids
}

// resolveGrantUserIDs enforces that the role check and its grant land in the
// same apply. Check on with nobody granted locks everyone out, and the
// failure shows up later as a rejected login rather than as a config change.
func resolveGrantUserIDs(projectRoleCheck bool, raw, roleKey string) ([]string, error) {
	ids := splitIDs(raw)
	if dup := firstDuplicate(ids); dup != "" {
		return nil, fmt.Errorf("%s:grantUserIds lists %q more than once; refusing to apply", cfgNamespace, dup)
	}
	if projectRoleCheck && len(ids) == 0 {
		return nil, fmt.Errorf(
			"%s:projectRoleCheck is true but grantUserIds is empty; refusing to apply. "+
				"Grant %q to at least one user in the same apply, or leave the check off",
			cfgNamespace, roleKey,
		)
	}
	return ids, nil
}

// resolveInviteUserIDs reads inviteUserIds. Invitees are plain user grants like
// James's, so an id in both lists (or twice in one) is a config mistake: it
// would be two grants of the same role to one user.
func resolveInviteUserIDs(grantIDs []string, raw string) ([]string, error) {
	ids := splitIDs(raw)
	if dup := firstDuplicate(ids); dup != "" {
		return nil, fmt.Errorf("%s:inviteUserIds lists %q more than once; refusing to apply", cfgNamespace, dup)
	}
	have := map[string]bool{}
	for _, id := range grantIDs {
		have[id] = true
	}
	for _, id := range ids {
		if have[id] {
			return nil, fmt.Errorf("%s: user %q is in both grantUserIds and inviteUserIds; list each user once", cfgNamespace, id)
		}
	}
	return ids, nil
}

// resolveDeployUserID reads deployUserId: required, and a Zitadel id (digits
// only), so a typo can't grant project ownership to the wrong account.
func resolveDeployUserID(raw string) (string, error) {
	id := strings.TrimSpace(raw)
	if !zitadelID.MatchString(id) {
		return "", fmt.Errorf("%s:deployUserId must be the CI machine user's Zitadel id (digits only), got %q; refusing to apply", cfgNamespace, raw)
	}
	return id, nil
}

var zitadelID = regexp.MustCompile(`^[0-9]+$`)

// deployMemberRoles is the deploy user's role on this project. PROJECT_OWNER is
// the narrowest built-in role that holds project.app.delete in this Zitadel.
func deployMemberRoles() []string { return []string{"PROJECT_OWNER"} }

// firstDuplicate returns the first id seen twice, or "".
func firstDuplicate(ids []string) string {
	seen := map[string]bool{}
	for _, id := range ids {
		if seen[id] {
			return id
		}
		seen[id] = true
	}
	return ""
}

// newOidcApp declares one OIDC client in project, named <projectName>-<key>.
func newOidcApp(ctx *pulumi.Context, project *zitadel.Project, projectName string, s clientSpec, clientOpts pulumi.ResourceOption) (*zitadel.ApplicationOidc, error) {
	appArgs := &zitadel.ApplicationOidcArgs{
		ProjectId:     project.ID(),
		Name:          pulumi.String(projectName + "-" + s.Key),
		RedirectUris:  pulumi.ToStringArray(s.RedirectURIs),
		ResponseTypes: pulumi.StringArray{pulumi.String("OIDC_RESPONSE_TYPE_CODE")},
		GrantTypes:    pulumi.ToStringArray(s.GrantTypes),
		AppType:       pulumi.String(s.AppType),
		// NONE: public client, PKCE (S256) required by Zitadel.
		AuthMethodType:           pulumi.String(s.AuthMethod),
		Version:                  pulumi.String("OIDC_VERSION_1_0"),
		AccessTokenType:          pulumi.String("OIDC_TOKEN_TYPE_JWT"),
		DevMode:                  pulumi.Bool(false),
		AccessTokenRoleAssertion: pulumi.Bool(s.AccessTokenRoleAssertion),
		IdTokenRoleAssertion:     pulumi.Bool(false),
		IdTokenUserinfoAssertion: pulumi.Bool(s.IDTokenUserinfoAssertion),
	}
	// Set only where there is one, so the existing clients' plans do not move.
	if len(s.PostLogoutURIs) > 0 {
		appArgs.PostLogoutRedirectUris = pulumi.ToStringArray(s.PostLogoutURIs)
	}
	return zitadel.NewApplicationOidc(ctx, projectName+"-"+s.Key, appArgs, clientOpts)
}

// waitlistOutputs are the waitlist's stack outputs. The relay chart reads the
// first three; AccessTokenType is exported for the same reason as the other
// clients' (the project ignores that field, so Pulumi never reconciles it).
type waitlistOutputs struct {
	ProjectID, ClientID, OrgID, AccessTokenType pulumi.Output
}

// export writes the outputs in a fixed order, under the names the chart uses.
func (o waitlistOutputs) export(ctx *pulumi.Context) {
	ctx.Export("waitlistProjectId", o.ProjectID)
	ctx.Export("waitlistClientId", o.ClientID)
	ctx.Export("waitlistOrgId", o.OrgID)
	ctx.Export("waitlistAccessTokenType", o.AccessTokenType)
}

// newWaitlist declares the waitlist's project and its one client, and returns
// the outputs the relay chart needs.
//
// The project is separate from the relay's on purpose: the relay project has
// projectRoleCheck on (invite-only), and a waitlist is for people who have no
// role yet. This project has no roles and no check, so any account in the org
// can sign in to ask for an invite; signing in grants nothing on the relay.
// The relay never reads this project as the deploy user, so there is no
// deploy-owner member here (see README).
func newWaitlist(ctx *pulumi.Context, orgID string, clientOpts pulumi.ResourceOption) (waitlistOutputs, error) {
	projectArgs := &zitadel.ProjectArgs{
		Name: pulumi.String(waitlistProjectName),
		// Both off, and set explicitly so the plan shows them: no roles exist
		// to check or to put in a token.
		ProjectRoleAssertion: pulumi.Bool(false),
		ProjectRoleCheck:     pulumi.Bool(false),
	}
	if orgID != "" {
		projectArgs.OrgId = pulumi.String(orgID)
	}
	project, err := zitadel.NewProject(ctx, waitlistProjectName, projectArgs, pulumi.IgnoreChanges([]string{"orgId"}))
	if err != nil {
		return waitlistOutputs{}, err
	}
	spec, err := waitlistSpec()
	if err != nil {
		return waitlistOutputs{}, err
	}
	app, err := newOidcApp(ctx, project, waitlistProjectName, spec, clientOpts)
	if err != nil {
		return waitlistOutputs{}, err
	}
	return waitlistOutputs{
		ProjectID: project.ID().ToStringOutput(),
		// Plain text, like the other client ids: it is not a credential.
		ClientID:        pulumi.Unsecret(app.ClientId),
		OrgID:           project.OrgId,
		AccessTokenType: app.AccessTokenType,
	}, nil
}

func main() { pulumi.Run(program) }

// program declares every resource and output. It is separate from main so the
// tests can run the real thing against Pulumi's mock engine.
func program(ctx *pulumi.Context) error {
	cfg := config.New(ctx, cfgNamespace)
	orgID := cfg.Get("orgId")
	projectName := cfg.Get("projectName")
	if projectName == "" {
		projectName = "relay"
	}
	roleKey := cfg.Get("roleKey")
	if roleKey == "" {
		roleKey = "relay-user"
	}
	projectRoleCheck, err := parseBool(cfg.Get("projectRoleCheck"), "projectRoleCheck")
	if err != nil {
		return err
	}
	grantIDs, err := resolveGrantUserIDs(projectRoleCheck, cfg.Get("grantUserIds"), roleKey)
	if err != nil {
		return err
	}
	inviteIDs, err := resolveInviteUserIDs(grantIDs, cfg.Get("inviteUserIds"))
	if err != nil {
		return err
	}
	specs, err := clientSpecs(cfg.Get("chatgptRedirectUris"))
	if err != nil {
		return err
	}
	deployUserID, err := resolveDeployUserID(cfg.Get("deployUserId"))
	if err != nil {
		return err
	}

	ignoreOrg := pulumi.IgnoreChanges([]string{"orgId"})

	projectArgs := &zitadel.ProjectArgs{
		Name: pulumi.String(projectName),
		// On, so access tokens carry the roles claim the relay checks.
		ProjectRoleAssertion: pulumi.Bool(true),
		ProjectRoleCheck:     pulumi.Bool(projectRoleCheck),
	}
	if orgID != "" {
		projectArgs.OrgId = pulumi.String(orgID)
	}
	project, err := zitadel.NewProject(ctx, projectName, projectArgs, ignoreOrg)
	if err != nil {
		return err
	}

	role, err := zitadel.NewProjectRole(ctx, roleKey, &zitadel.ProjectRoleArgs{
		ProjectId:   project.ID(),
		RoleKey:     pulumi.String(roleKey),
		DisplayName: pulumi.String("Relay user"),
	}, ignoreOrg)
	if err != nil {
		return err
	}

	// James's grant and the invitees' grants are the same kind of thing, so
	// one loop. The resource name "grant-<id>" is unchanged for James's
	// existing grant, so it is not replaced.
	for _, userID := range append(append([]string(nil), grantIDs...), inviteIDs...) {
		grantArgs := &zitadel.UserGrantArgs{
			ProjectId: project.ID(),
			UserId:    pulumi.String(userID),
			RoleKeys:  pulumi.StringArray{pulumi.String(roleKey)},
		}
		if orgID != "" {
			grantArgs.OrgId = pulumi.String(orgID)
		}
		// The grant names the role by key, not by a resource output, so
		// Pulumi sees no dependency and creates both at once. Zitadel then
		// refuses the grant (Errors.Project.Role.NotFound, first apply
		// 2026-11-09). DependsOn makes the grant wait for the role.
		if _, err := zitadel.NewUserGrant(ctx, "grant-"+userID, grantArgs, ignoreOrg, pulumi.DependsOn([]pulumi.Resource{role})); err != nil {
			return err
		}
	}

	// The deploy user's ORG_OWNER cannot delete apps; PROJECT_OWNER here can
	// (see DEPLOY USER above). Pulumi runs deletes of removed resources
	// after creates, so a delete in the same apply sees this membership.
	memberArgs := &zitadel.ProjectMemberArgs{
		ProjectId: project.ID(),
		UserId:    pulumi.String(deployUserID),
		Roles:     pulumi.ToStringArray(deployMemberRoles()),
	}
	if orgID != "" {
		memberArgs.OrgId = pulumi.String(orgID)
	}
	if _, err := zitadel.NewProjectMember(ctx, "deploy-owner", memberArgs, ignoreOrg); err != nil {
		return err
	}

	// Replace-triggering fields the provider does not read back; ignoring
	// them stops a spurious diff from replacing (= deleting) a live client.
	clientOpts := pulumi.IgnoreChanges([]string{
		"appType", "version", "accessTokenType", "accessTokenRoleAssertion",
		"idTokenRoleAssertion", "idTokenUserinfoAssertion", "clockSkew", "orgId",
	})

	for _, s := range specs {
		app, err := newOidcApp(ctx, project, projectName, s, clientOpts)
		if err != nil {
			return err
		}
		// The provider marks clientId secret, so it would print as
		// [secret]. A client id is not a credential: it goes into the
		// relay's config and the AI apps' connector settings, so it is
		// reported in plain text.
		ctx.Export(s.ExportKey+"ClientId", pulumi.Unsecret(app.ClientId))
		if s.AuthMethod != authNone {
			// Stays a secret output: encrypted in state, masked in logs.
			// Read it with the stack target's --show-secrets.
			ctx.Export(s.ExportKey+"ClientSecret", app.ClientSecret)
		}
		// Exported because it is ignored above, so Pulumi never reconciles
		// it; the relay's local JWT validation depends on it being JWT.
		ctx.Export(s.ExportKey+"AccessTokenType", app.AccessTokenType)
	}

	// The waitlist's own project and client. The relay project above is not
	// touched by it.
	waitlistOuts, err := newWaitlist(ctx, orgID, clientOpts)
	if err != nil {
		return err
	}
	waitlistOuts.export(ctx)

	ctx.Export("projectId", project.ID())
	ctx.Export("roleClaim", project.ID().ApplyT(func(id pulumi.ID) string {
		return roleClaim(string(id))
	}).(pulumi.StringOutput))
	ctx.Export("projectRoleCheck", project.ProjectRoleCheck)
	ctx.Export("scopes", project.ID().ApplyT(func(id pulumi.ID) string {
		return "openid offline_access urn:zitadel:iam:org:project:id:" + string(id) + ":aud"
	}).(pulumi.StringOutput))
	return nil
}
