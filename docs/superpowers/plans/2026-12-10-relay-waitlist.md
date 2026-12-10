# Relay Waitlist Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let anyone join a Vitruvian Desktop Relay waitlist by signing in through a separate Zitadel project, answer two optional questions, and leave again; let admins see the list. Ships turned off.

**Architecture:** A new Zitadel project `relay-waitlist` (no role check) with one web app. The relay gets a waitlist verifier pinned to that app's client id that accepts any subject, a separate waitlist session store and cookie, `/waitlist` routes, a `waitlist` table, and an admin page. With `WAITLIST_CLIENT_ID` unset every new route is a 404.

**Tech Stack:** Rust (hyper, tokio-postgres) in `apps/suites/vitruvian-relay/relay`, `packages/mcp-auth`, Helm chart, Pulumi Go (`infrastructure/pulumi/platform/zitadel-apps-relay`).

**Spec:** `docs/superpowers/specs/2026-12-10-relay-waitlist-design.md`

## Global Constraints

- All builds, tests and git writes through Bazel targets (`bazel test //...`, `//tools/git:commit --agent wren`); never raw `cargo`, `go test` or `git commit`.
- New files carry the repo's MIT licence header (copy it from a sibling file).
- Pages are server-rendered with no JavaScript, under the existing CSP; every user-supplied string goes through `pages::esc`.
- Every `POST` needs the session's CSRF token and `Origin` equal to `PUBLIC_URL`, or 403, like the dashboard.
- Logs carry codes and counts only, never answers, subjects of other people, or tokens.
- Never change `projectRoleCheck` on the `relay` project.
- `ai_app` values and labels, exactly: `claude` Claude, `chatgpt` ChatGPT, `gemini` Gemini, `other` Other. Empty means not answered.
- `use_case`: trimmed, at most 500 characters (chars, not bytes); longer input is cut to 500.
- Retention: waitlist entries whose `updated_at` is older than 365 days are deleted.
- Cookies: waitlist session `vr_waitlist`, waitlist sign-in state `vr_waitlist_auth`; same flags as the dashboard's (`HttpOnly`, `SameSite=Lax`, `Secure` when the public URL is https).
- Settings: `WAITLIST_CLIENT_ID`, `WAITLIST_PROJECT_ID`, `WAITLIST_ORG_ID` set together or not at all; `ADMIN_SUBJECTS` comma-separated, may be empty.
- Callback path: `/waitlist/callback`; production redirect `https://relay.vitruviansoftware.dev/waitlist/callback`.

## Review Focus

1. Answers containing HTML (`<script>`, quotes) must render escaped on the waitlist page and the admin page — test in Task 4 and Task 5.
2. A flood of waitlist sign-ins must not evict dashboard sessions — separate `Sessions` instance; test in Task 4.
3. Remove, then sign in again: a fresh entry with empty answers, new `joined_at` — test in Task 4.
4. Updating answers keeps an old entry alive past the purge (purge reads `updated_at`) — test in Task 2.
5. A revoked device must not count as "has added a Mac" — test in Task 2.

---

### Task 1: Any-subject verifier in `mcp-auth`

**Files:**
- Modify: `packages/mcp-auth/src/verifier.rs`, `packages/mcp-auth/src/lib.rs` (re-export), `packages/mcp-auth/README.md`
- Test: `packages/mcp-auth/src/verifier.rs` (existing `#[cfg(test)]` module)

**Interfaces:**
- Produces: `pub fn verifier_for_any_subject(cfg: VerifierConfig) -> Result<Verifier, String>` — accepts every subject whose token passes issuer, audience (`cfg.project_id`), client-id pin, signature and time checks. Refuses (Err) when `cfg.allowed_subjects` is non-empty ("use verifier() for a list") and, as today, when `allowed_client_ids` is empty or contains `""`.

- [ ] **Step 1: Write the failing tests**: `any_subject_verifier_accepts_any_sub` (two tokens, different `sub`, same pinned client: both `Ok`, `caller.subject` matches), `any_subject_verifier_still_pins_the_client` (other `client_id` → `Err`), `any_subject_verifier_refuses_a_subject_list`, `any_subject_verifier_refuses_empty_client_ids`, and `plain_verifier_still_refuses_an_empty_list` (existing behaviour unchanged).
- [ ] **Step 2: Run** `bazel test //packages/mcp-auth:vitruvian_mcp_auth_test` — expect the new tests to fail to compile.
- [ ] **Step 3: Implement** with an explicit `any_subject: bool` on `Verifier`, set only by the new constructor; the empty-list refusal is skipped only when it is true; the subject check is skipped only when it is true.
- [ ] **Step 4: Run** the same target — PASS. README: one paragraph naming the constructor and that it exists for sign-up flows pinned to their own client.
- [ ] **Step 5: Commit** `feat(mcp-auth): a verifier that accepts any subject for a pinned client`.

### Task 2: Settings and store

**Files:**
- Modify: `apps/suites/vitruvian-relay/relay/src/config.rs`, `src/store.rs`, `src/store_contract.rs`, `src/main.rs` (purge call)
- Create: `apps/suites/vitruvian-relay/relay/migrations/0002_waitlist.sql`

**Interfaces:**
- Produces in `config.rs`: `pub struct Waitlist { pub client_id: String, pub project_id: String, pub org_id: String }`; `Settings.waitlist: Option<Waitlist>`; `Settings.admin_subjects: Vec<String>`; `Settings::waitlist_callback_url(&self) -> String` (`{public_url}/waitlist/callback`).
- Produces in `store.rs`: `pub struct WaitlistEntry { pub subject: String, pub joined_at: SystemTime, pub updated_at: SystemTime, pub ai_app: Option<String>, pub use_case: Option<String>, pub has_device: bool }`; `pub const WAITLIST_KEEP: Duration` (365 days); `pub async fn purge_expired_waitlist(store: &dyn Store, now: SystemTime) -> Result<u64, StoreError>`; new `Store` methods:
  - `async fn join_waitlist(&self, subject: &str, now: SystemTime) -> Result<WaitlistEntry, StoreError>` (insert if absent; return the row)
  - `async fn save_waitlist_answers(&self, subject: &str, ai_app: Option<&str>, use_case: Option<&str>, now: SystemTime) -> Result<bool, StoreError>` (false if no row)
  - `async fn leave_waitlist(&self, subject: &str) -> Result<bool, StoreError>`
  - `async fn waitlist_entries(&self) -> Result<Vec<WaitlistEntry>, StoreError>` (newest `joined_at` first; `has_device` = owns a non-revoked device)
  - `async fn purge_waitlist_before(&self, t: SystemTime) -> Result<u64, StoreError>` (by `updated_at`)

- [ ] **Step 1: Write failing tests.** Config: the three waitlist settings all-or-none (each single one set → Err naming the missing ones); `WAITLIST_CLIENT_ID` equal to any MCP, connector, dashboard or apps client id → Err; `ADMIN_SUBJECTS=" a, b ,"` → `["a","b"]`; unset → `waitlist: None`, `admin_subjects: []`. Store contract (run against `MemStore` and `PgStore`): `join_is_idempotent` (second join keeps `joined_at`), `answers_update_updated_at`, `leave_removes_only_that_subject`, `entries_newest_first`, `has_device_ignores_revoked_devices`, `purge_keeps_recently_updated_entries` (joined 400 days ago, answered 10 days ago → kept), `purge_removes_untouched_entries`. Migration: `SCHEMA_VERSION` is 2 and a database at version 1 gains `waitlist` with `devices` and `activity` untouched.
- [ ] **Step 2: Run** `bazel test //apps/suites/vitruvian-relay/relay:unit_tests //apps/suites/vitruvian-relay/relay:postgres_tests` — new tests fail.
- [ ] **Step 3: Implement.** `0002_waitlist.sql`: `waitlist (subject text PRIMARY KEY, joined_at timestamptz NOT NULL, updated_at timestamptz NOT NULL, ai_app text, use_case text)` plus an index on `updated_at`; append `(2, include_str!(...))` to `MIGRATIONS`, `SCHEMA_VERSION = 2`. `has_device` via `EXISTS (SELECT 1 FROM devices d WHERE d.owner_sub = w.subject AND d.revoked_at IS NULL)`. Call `purge_expired_waitlist` from the same periodic loop that runs `purge_expired_activity`, logging the count under its own event name.
- [ ] **Step 4: Run** both targets — PASS.
- [ ] **Step 5: Commit** `feat(vitruvian-relay): waitlist settings and table`.

### Task 3: Waitlist verifier and sessions on `App`

**Files:**
- Modify: `apps/suites/vitruvian-relay/relay/src/http.rs`, `src/dashboard/mod.rs`, `src/main.rs`

**Interfaces:**
- Consumes: `verifier_for_any_subject` (Task 1), `Settings.waitlist` (Task 2).
- Produces: `App.waitlist_verifier: Option<Arc<Verifier>>`, set by `pub fn with_waitlist(self, verifier: Verifier) -> App` (so existing `App::new` callers and tests stay unchanged); `Dashboard.waitlist_sessions: Sessions`. `main.rs` builds the waitlist verifier only when `settings.waitlist` is `Some` (issuer as today, `project_id` = waitlist project, `allowed_client_ids` = `[waitlist.client_id]`).

- [ ] **Step 1: Write failing tests** in `src/http_tests.rs`: `waitlist_token_is_refused_everywhere_else` — a token minted for the waitlist client is refused at `POST /mcp/d/{device}`, `POST /devices`, `GET /connect` and `/auth/callback` (403/401 as each route refuses today); `other_tokens_are_refused_by_the_waitlist_verifier` — dashboard, connector and MCP-client tokens fail the waitlist verifier.
- [ ] **Step 2: Run** `bazel test //apps/suites/vitruvian-relay/relay:unit_tests` — fail.
- [ ] **Step 3: Implement** the field, builder and `main.rs` wiring.
- [ ] **Step 4: Run** — PASS.
- [ ] **Step 5: Commit** `feat(vitruvian-relay): a waitlist verifier and session store`.

### Task 4: Waitlist routes and pages

**Files:**
- Create: `apps/suites/vitruvian-relay/relay/src/dashboard/waitlist.rs`
- Modify: `src/dashboard/mod.rs` (routes, `wants`, the `RoleMissing` page text), `src/dashboard/pages.rs` (two pages), `src/dashboard/tests.rs`

**Interfaces:**
- Consumes: Tasks 2–3.
- Produces routes (all 404 when `app.waitlist_verifier` is `None`): `GET /waitlist` (no waitlist session → start sign-in; session → page), `GET /waitlist/callback`, `POST /waitlist` (fields `csrf`, `ai_app`, `use_case`), `POST /waitlist/remove` (field `csrf`). Pages: `pub fn waitlist_page(ctx: Ctx<'_>, entry: &WaitlistEntry, saved: bool) -> String`, `pub fn left_waitlist_page(ctx: Ctx<'_>) -> String`.

Sign-in mirrors the dashboard's (`authorize_url`, `callback`) with these differences: client = waitlist client id; redirect = `waitlist_callback_url()`; scope = `openid {audience_scope_for(waitlist.project_id)} urn:zitadel:iam:org:id:{waitlist.org_id}`; `prompt=select_account`; PKCE state in `vr_waitlist_auth`; token checked by the waitlist verifier; on success `join_waitlist`, then a session in `waitlist_sessions` (`vr_waitlist`), then redirect to `/waitlist`. Code exchange shares the dashboard's exchange slots (`app.dashboard.exchange`).

Page copy: title "You're on the list"; "We'll email you when there's a spot."; the two questions ("Which AI app do you use most?" with the four options and an empty "Choose one", and "What would you use Vitruvian Desktop Relay for?" with a 500-character limit); a Save button; after save, "Saved. Thanks." ; an "Already invited? Open your dashboard" link to `/auth/login`; a "Remove me from the list" button. Left page: "You're off the list" and a link to `/waitlist` to join again. The dashboard's `RoleMissing` page text becomes: "Your account signed in, but it has not been invited to Vitruvian Desktop Relay yet." with the link "Join the waitlist" to `/waitlist` when the waitlist is on, and today's text otherwise.

- [ ] **Step 1: Write failing tests** in `src/dashboard/tests.rs`:
  - `waitlist_routes_are_404_when_off` (all four routes, plus `/admin/waitlist` from Task 5 later).
  - `waitlist_sign_in_joins_and_shows_the_page` (entry exists, `vr_waitlist` set, page has the title and the form).
  - `waitlist_session_cannot_open_dashboard_pages` (`/devices`, `/activity`, `/devices/{id}` redirect to sign-in or refuse exactly as with no session).
  - `waitlist_post_needs_csrf_and_origin` (missing CSRF → 403; wrong `Origin` → 403; both for `/waitlist` and `/waitlist/remove`).
  - `waitlist_answers_are_checked` (unknown `ai_app` → 400 and nothing saved; 600-char `use_case` saved as its first 500 chars; whitespace-only → `None`).
  - `waitlist_answers_render_escaped` (`use_case = "<script>alert(1)</script>"` appears as `&lt;script&gt;` on the page).
  - `remove_then_rejoin_starts_fresh` (after remove, no entry and session ended; signing in again → new entry, empty answers, later `joined_at`).
  - `waitlist_sign_ins_do_not_evict_dashboard_sessions` (a dashboard session survives many waitlist sign-ins).
  - `role_missing_page_links_to_waitlist_when_on`.
- [ ] **Step 2: Run** `bazel test //apps/suites/vitruvian-relay/relay:unit_tests` — fail.
- [ ] **Step 3: Implement** in `waitlist.rs`, reusing `checked_form`, `say`, `with_cookie`, `Pkce`, `session::*` helpers rather than copying them.
- [ ] **Step 4: Run** — PASS.
- [ ] **Step 5: Commit** `feat(vitruvian-relay): waitlist sign-up page`.

### Task 5: Admin page

**Files:**
- Modify: `src/dashboard/waitlist.rs` (or a sibling `admin.rs`), `src/dashboard/mod.rs`, `src/dashboard/pages.rs`, `src/dashboard/tests.rs`

**Interfaces:**
- Consumes: `Store::waitlist_entries`, `Settings.admin_subjects`, dashboard sessions.
- Produces: `GET /admin/waitlist`; `pub fn admin_waitlist_page(ctx: Ctx<'_>, entries: &[WaitlistEntry]) -> String` — count at top ("N people on the waitlist"), then a table: joined (`show_utc`), AI app label, what for, "Added a Mac" yes/no, and the sign-in id in a `<code>` element. A line under the heading: "To invite someone, add their sign-in id to `inviteUserIds` in `infrastructure/pulumi/platform/zitadel-apps-relay` and merge."

- [ ] **Step 1: Write failing tests**: `admin_page_lists_entries_for_admins`; `admin_page_is_not_found_for_others` (signed-in non-admin gets byte-identical output to an unknown path; no session → sign-in redirect like other dashboard pages); `admin_page_is_404_when_waitlist_off`; `admin_page_escapes_answers`.
- [ ] **Step 2: Run** — fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — PASS.
- [ ] **Step 5: Commit** `feat(vitruvian-relay): waitlist admin page`.

### Task 6: Chart, docs

**Files:**
- Modify: `apps/suites/vitruvian-relay/relay/deploy/chart/values.yaml`, `templates/deployment.yaml`, `templates/httproute.yaml`, `tools/ci/chart-render/vitruvian-relay.values.yaml`, `apps/suites/vitruvian-relay/relay/README.md`, `apps/suites/vitruvian-relay/relay/deploy/README.md`

**Interfaces:**
- Produces values: `oidc.waitlistClientId`, `oidc.waitlistProjectId`, `oidc.waitlistOrgId` (all empty by default), `adminSubjects` (empty). When `oidc.waitlistClientId` is set the deployment gets the three `WAITLIST_*` env vars and the HTTPRoute adds `PathPrefix /waitlist` and `PathPrefix /admin/`; `ADMIN_SUBJECTS` is passed when non-empty. The chart fails to render if `waitlistClientId` is set without the other two.

- [ ] **Step 1:** Add the values and template blocks, following the `dashboardClientId` pattern.
- [ ] **Step 2: Run** `bazel run //tools/ci:chart_render` — renders; then render once with the three waitlist values set (a local values override) and confirm the env vars and the two new paths appear, and once with only `waitlistClientId` set and confirm it fails.
- [ ] **Step 3:** Docs: add the four routes to the relay README's route table and a "Waitlist" section (what it is, that it is off until the values are set, how to invite); in the deploy README, how to turn it on (the three ids from the `zitadel-apps-relay` stack outputs, read with `bazel run //infrastructure/pulumi/platform/zitadel-apps-relay:stack`).
- [ ] **Step 4: Commit** `feat(vitruvian-relay): chart values for the waitlist`.

### Task 7: Zitadel waitlist project

**Files:**
- Modify: `infrastructure/pulumi/platform/zitadel-apps-relay/main.go`, `main_test.go`, `README.md`

**Interfaces:**
- Produces: a `zitadel.Project` `relay-waitlist` (same `orgId`, `ProjectRoleCheck: false`, `ProjectRoleAssertion: false`, no roles), and one `zitadel.ApplicationOidc` `relay-waitlist-web`: `OIDC_APP_TYPE_WEB`, grant `OIDC_GRANT_TYPE_AUTHORIZATION_CODE`, response `OIDC_RESPONSE_TYPE_CODE`, auth method none (PKCE), redirect `https://relay.vitruviansoftware.dev/waitlist/callback`, access token type JWT (as the dashboard app). Exports `waitlistProjectId`, `waitlistClientId`, `waitlistOrgId`. The `relay` project and its `projectRoleCheck` are unchanged.

- [ ] **Step 1: Write failing tests** in `main_test.go` with Pulumi mocks (as the file already does): the new project has `ProjectRoleCheck == false`; the `relay` project still has its configured `projectRoleCheck`; the app's redirect list is exactly the one URL; the three outputs exist.
- [ ] **Step 2: Run** `bazel test //infrastructure/pulumi/platform/zitadel-apps-relay/...` — fail.
- [ ] **Step 3: Implement.** Preview with `bazel run //infrastructure/pulumi/platform/zitadel-apps-relay:preview` and confirm it shows only creates (one project, one app) and no change to existing resources. Never run `:up`; CI applies on merge.
- [ ] **Step 4: Run** tests — PASS. README: the new project and why it has no role check.
- [ ] **Step 5: Commit** `feat(zitadel-apps-relay): a waitlist sign-in project with no role check`.

### Final checks

- [ ] `bazel test //apps/suites/vitruvian-relay/... //packages/mcp-auth/... //infrastructure/pulumi/platform/zitadel-apps-relay/...` all pass, including the isolation and e2e tests.
- [ ] `bazel run //:tidy` leaves no changes; `bazel run //tools/secret-scan -- --staged` is clean.
