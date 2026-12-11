<!--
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
-->

# zitadel-apps-relay

The Zitadel project and sign-in clients for the Vitruvian Relay
([design spec](../../../../docs/superpowers/specs/2026-11-07-vitruvian-relay-design.md)).

| Client | Who uses it | How it signs in |
|---|---|---|
| `relay-connector-v2` | The program on the user's computer (`vrelay`) | OAuth device flow: the terminal shows a code, the user approves it in a browser. No redirect URI |
| `relay-claude-v2` | Claude (web, desktop, mobile), via "Use your own OAuth client" | Authorization code with PKCE, callback `https://claude.ai/api/mcp/auth_callback` |
| `relay-chatgpt-v2` | ChatGPT, only once `chatgptRedirectUris` is set | Authorization code with PKCE, ChatGPT's per-connector callback |
| `relay-dashboard` | The relay's own web page, where signed-in people see their computers and activity | Authorization code with PKCE, no secret. Callback `https://relay.vitruviansoftware.dev/auth/callback`, after sign-out back to `https://relay.vitruviansoftware.dev/` |
| `relay-apps` | The relay itself, signing people in for AI apps (Gemini) that connect through the relay's own sign-in endpoints | Authorization code with PKCE, no secret. Callback exactly `https://relay.vitruviansoftware.dev/oauth/callback`. Carries name and email in the id token, so the consent page can say who is approving. Its id is the `appsClientId` output |

All of the relay project's clients are public clients (no secret; PKCE is required), issue JWT access
tokens, so the relay can check them locally against Zitadel's public keys, and
put the user's roles in the access token, which the relay requires.

The waitlist has its own project, `relay-waitlist`, with one client:

| Client | Who uses it | How it signs in |
|---|---|---|
| `relay-waitlist-web` | The relay's public waitlist page, where someone signs in to ask for an invite | Authorization code with PKCE, no secret. Callback exactly `https://relay.vitruviansoftware.dev/waitlist/callback`. Its id, the project id and the org id are the `waitlistClientId`, `waitlistProjectId` and `waitlistOrgId` outputs, which the relay chart reads |

**Why a second project with no role check.** The `relay` project is invite-only:
its `projectRoleCheck` is on, so only someone holding `relay-user` can sign in.
A waitlist is for people who do not hold that role yet, so it cannot share that
project. `relay-waitlist` has no roles, `projectRoleCheck` off and
`projectRoleAssertion` off. Signing in there proves who someone is and grants
nothing: the relay's waitlist page only records the person, and the invite is
still a `relay-user` grant in `relay`. The relay project and its check are
unchanged. The waitlist client is `OIDC_APP_TYPE_WEB`, JWT access tokens, and its
callback goes through the same pinned-path check as the others.

The stack gives `relay-waitlist` no deploy-user member (unlike `relay`): nothing
reads that project as the CI machine user. The cost is that removing the client
later would hit the same "ORG_OWNER cannot delete apps" refusal described in
`main.go` until that member is added.

**Why "-v2".** The first clients (`relay-connector`, `relay-claude`,
`relay-gemini`, made for the P0 spike and the single-user alpha) had role
assertion off. Zitadel's provider can only change that by replacing the client,
which deletes it and its id, so role-asserting copies were made beside them.
The old three, and `relay-gemini-v2` (a direct Gemini client that needed every
user's own callback listed here, replaced by `relay-apps`), were deleted in
PR #5621. Renaming the survivors would replace them too, so the names stay.
`TestLiveClientSetIsPinned` fails on any rename.

Callbacks are checked on host **and** exact path shape before anything is
created:

- ChatGPT: `https://chatgpt.com/connector/oauth/{id}`, or exactly
  `https://chatgpt.com/connector_platform_oauth_redirect`
- Dashboard: exactly `https://relay.vitruviansoftware.dev/auth/callback` (a fixed
  value in `main.go`, checked the same way)
- Apps: exactly `https://relay.vitruviansoftware.dev/oauth/callback` (fixed too)

`{id}` is letters, digits, `_` and `-` only. Anything else is an apply error: a
look-alike path, an extra segment, a `.` or `..` id, a `%` escape, a backslash, a
`?` or `#` (even empty), or a scheme other than lower-case `https://`. A wrong
callback would send the sign-in code somewhere else.

## Two things to know

- **`aud` is not a boundary in this Zitadel.** Any signed-in user can ask for any
  project's audience scope. The relay must accept a token only when its client
  id (`azp`) is one of this stack's clients **and** its subject is allowed. See
  `zitadel-apps-mcp-slack`'s README for how that was established.
- **Access is invite-only.** You can sign in only if you hold the `relay-user`
  role through a user grant. `projectRoleCheck` is on, and the stack refuses to
  apply it without at least one grant in `grantUserIds`, because that
  combination locks everyone out and looks like a server bug at the next login.

## Who can sign in

- **James** holds `relay-user` through `grantUserIds` (his account in the
  "Vitruvian" org). That grant already names the role, so it carries over. The
  relay now refuses tokens without the role, so James must hold it before the
  new relay image rolls out. After an apply, `roleClaim` and `projectId` show
  what the relay checks.
- **Everyone else** is listed in `inviteUserIds` (comma-separated, in the
  stack config). Each id gets a plain user grant of `relay-user`, exactly like
  James's. Their users live in the same org as the project (the "Vitruvian"
  org). Merge the change and CI applies it. Nobody is granted by hand in the
  console. A user id may appear once, and not in both lists: the stack refuses
  to apply otherwise.
- **There is no separate customer org in P2.** A separate org (with the
  project granted to it) needs an instance-level `IAM_OWNER` machine user. The
  CI machine user for this stack is only `ORG_OWNER`, and no stack with an
  `IAM_OWNER` user exists yet. Until one does, invitees live in the project's
  org. Access is still gated by the role, so someone who registers in that org
  on their own holds no role and gets nothing.
- The project asserts roles, so access tokens carry
  `urn:zitadel:iam:org:project:{projectId}:roles`, an object keyed by role key.
  That claim name is the `roleClaim` output. The relay checks it, and it still
  checks the client id and the subject too, never the audience alone.

## Sign-up and invites

Findings from reading the repo on 2026-11-21:

- **Open self-registration needs a login policy with `allowRegister`**, set on
  the org (or the instance). This stack does not set one, so
  registration stays off. The instance's own default is not in GitOps and I
  could not read the live setting (there is no read-only Bazel target for
  Zitadel's management API; the API is reachable only from CI over the tailnet).
- **No SMTP is configured.** `gitops/argocd/platform/zitadel/applicationset.yaml`
  has no mail settings, and nothing else under `gitops/` mentions SMTP. Without
  mail, Zitadel cannot send the email-verification or password-reset messages
  that open sign-up depends on.

So, for P2, there is **no open sign-up**. An invited person is created in the
project's org (their user is not made by this stack, because a password cannot
live in git), James gives them the first password in person or over a private
channel, and they set their own password at first sign-in. James then adds their
user id to `inviteUserIds` and CI grants them the role. Open self-registration
(`allowRegister`) moves to P3, once Zitadel has SMTP.

## Applying

CI only, never from a workstation: the public edge blocks Zitadel's management
API. `.github/workflows/zitadel-apps-relay-apply.yaml` runs `up` on every push
to `main` that changes this stack, and can also be dispatched from `main`
(`preview` by default). wren can dispatch it (`bazel run //tools/agent-app --
workflow-run zitadel-apps-relay-apply.yaml -f action=preview`); James allowed
that on 2026-11-09. The job prints the client ids and checks every client issues
JWTs.

Every apply runs through the plan guard (`//tools/pulumi:guarded-up`): a plan
that deletes or replaces anything is refused unless a commit in the push names
the resource on an `Allow-destroy: <urn>` line. A manual run approves nothing,
so a delete can only apply from a reviewed, merged commit.

**Deletes need project ownership.** CI's machine user (`zitadel-apps-deploy`,
`deployUserId`) is `ORG_OWNER`, which in this Zitadel can create and change apps
but not delete them: `project.app.delete` is only in `PROJECT_OWNER` and
`IAM_OWNER`. The stack makes that user `PROJECT_OWNER` of this project (resource
`deploy-owner`). Without it, an approved delete fails with `PermissionDenied`
(`AUTH-3jknH`), which is what the first apply of PR #5621 hit.

Never run the `:import` target here. The provider plans a replacement, which
deletes the live client.

## Interface
- Internal implementation components

## Invariants
- None

## Side Effects
- [main.go:124]: `return nil, fmt.Errorf("%s: redirect URI %q must be an https URL on %s with n...`

## Verification
- Run: `bazel test //infrastructure/pulumi/platform/zitadel-apps-relay/...`
