---
status: draft
date: 2026-12-10
---

# Vitruvian Desktop Relay waitlist

## Why

We want to know whether people outside the team want Vitruvian Desktop Relay
before we open it up or charge for it. A waitlist measures that: how many people
sign up, which AI app they use, and what they want it for. It also gives us the
list we invite from, in small batches, during a free closed beta.

## What a person sees

1. On vitruviansoftware.dev, a page for Vitruvian Desktop Relay explains what it
   does and has a **Join the waitlist** button.
2. The button opens the relay's waitlist sign-in. They create an account (or use
   one they have) on our sign-in service.
3. They land on **You're on the list** at relay.vitruviansoftware.dev. Two
   optional questions: which AI app they use (a short list plus "other") and what
   they would use it for (free text, up to 500 characters). Saving shows "Thanks,
   we'll email you when there's a spot."
4. Signing in again later shows the same page with their answers, which they can
   change. The page always has an "Already invited? Open your dashboard" link.
5. A **Remove me from the list** button deletes their waitlist entry at once.
   Their sign-in account itself is separate; the privacy page says how to have
   that deleted too.

The existing "You do not have access yet" page on the dashboard links to the
waitlist instead of saying "ask the person who runs it".

## What James sees and does

- An **admin page** on the dashboard, `/admin/waitlist`, for subjects listed in
  the relay's `ADMIN_SUBJECTS` setting: one row per person (joined, AI app,
  what for, and whether they have since added a Mac), newest first, with a
  count at the top. No email addresses: those
  stay in the sign-in service, looked up by the person's id.
- **Inviting stays as code.** Each row shows the person's sign-in id. Inviting
  means adding it to `inviteUserIds` in the `zitadel-apps-relay` stack config
  and merging; CI applies it, as for every invite today. Nothing is granted by
  hand.

## Constraints found while looking

- **The relay's sign-in project refuses anyone without the role.** Its Zitadel
  project has `projectRoleCheck: true`, so an un-invited person never gets a
  token for any relay app, and never reaches the relay's own "not invited" page.
  That check is one of the two layers keeping strangers out (the relay checks
  the role again). It stays on.
- **Self-registration is already allowed.** The login policy for the relay's
  organisation (the instance default) has `allowRegister: true`. No Google or
  other external sign-in is set up, so new people register with an email and
  password.
- **There is one organisation**, "Vitruvian" (`378818267051001367`), and the
  relay project belongs to it. A self-registered account is created there, so
  the existing `inviteUserIds` user grants work for it unchanged. The waitlist
  sign-in still asks for that org explicitly (the
  `urn:zitadel:iam:org:id:378818267051001367` scope), so a second org added
  later can't change where sign-ups land.
- **The shared auth library refuses a verifier that lets any subject in.**
  `packages/mcp-auth` requires either a list of subjects or a role. The
  waitlist needs "any signed-in person, for this one client only".
- **No privacy policy exists** on vitruviansoftware.dev. Collecting sign-ups
  needs one first (the launch checklist in
  [the relay design spec](./2026-11-07-vitruvian-relay-design.md) lists it).
- **Sign-in happens at auth.ipv1337.dev**, a personal domain, not a Vitruvian
  one. It works, but looks odd to a stranger. Out of scope here; noted for the
  launch checklist.

## Approaches

| | How | Trade-off |
|---|---|---|
| **A. Separate waitlist sign-in project (chosen)** | A new Zitadel project, `relay-waitlist`, with no role check and one web app. The relay's `/waitlist` flow signs in with that app, and a verifier pinned to its client id accepts any signed-in person, for waitlist routes only. | One more Zitadel project and client id to wire. A waitlist token is for a different project and client, so it can never reach devices, MCP or the dashboard. |
| B. Turn the role check off on the relay project | Every relay app could then sign in anyone; the relay would be the only layer checking the role. | Least work, but removes a security layer from every relay route to serve one page. Rejected. |
| C. An email form on the website | The site posts an email address to a new endpoint. | New backend, spam handling, and unverified addresses; no link to the account we later invite. Rejected. |

## Design

- **Zitadel (`infrastructure/pulumi/platform/zitadel-apps-relay`)**: a second
  project, `relay-waitlist`, `projectRoleCheck: false`, no roles, in the same
  org, with one OIDC web app (authorization code with PKCE, no secret, redirect
  `https://relay.vitruviansoftware.dev/waitlist/callback`). Export its client id.
  Same stack, applied by the existing CI workflow.
- **Auth library (`packages/mcp-auth`)**: a new, explicitly named constructor
  for a verifier that accepts any subject, pinned to given client ids. Additive:
  existing constructors and their refusals are unchanged.
- **Relay**:
  - Settings: `WAITLIST_CLIENT_ID` (unset means every waitlist route is a 404),
    `WAITLIST_PROJECT_ID` (for the audience scope), `ADMIN_SUBJECTS`
    (comma-separated, may be empty). The waitlist client id joins the
    disjointness check with the other client id lists.
  - Routes: `GET /waitlist` (start sign-in, or show the page for a waitlist
    session), `GET /waitlist/callback`, `POST /waitlist` (save answers),
    `GET /admin/waitlist`.
  - The callback verifies the token with the waitlist verifier, records the
    person (or finds their row) and starts a **waitlist session**, a separate
    session kind that no dashboard route accepts. The relay can't tell from a
    waitlist token whether the person was invited (the token is for the other
    project), so the page links to the dashboard rather than redirecting.
  - "Has added a Mac" on the admin page comes from the devices table: the
    subject owns at least one device.
  - Store: a `waitlist` table (`subject` primary key, `joined_at`, `ai_app`,
    `use_case`, `updated_at`), added as the next schema migration. Nothing else
    about the person.
  - Retention: an entry not updated for 12 months is deleted, by the same kind
    of periodic purge that already clears old activity. `POST /waitlist/remove`
    deletes it immediately (CSRF and origin rules as below), ends the waitlist
    session, and shows "You're off the list". Signing in again later puts them
    back on, as a new entry.
  - `POST /waitlist` follows the dashboard's rules: CSRF token, `Origin` equal to
    `PUBLIC_URL`. `ai_app` must be one of the listed values; `use_case` is
    trimmed and capped at 500 characters.
  - Admin page: dashboard session whose subject is in `ADMIN_SUBJECTS`;
    everyone else gets the same answer as a page that does not exist.
  - Pages are server-rendered with no JavaScript, in the dashboard's style.
- **Chart and GitOps**: values for the waitlist client id, project id and admin
  subjects; the chart renders without them (feature off).
- **Website**: a product page, `/relay/`, a shorter version of
  `apps/suites/vitruvian-relay/ARCHITECTURE.md` (PR #6370): what it does, when
  to use it, the diagram of the pieces, and the limits. It names only Claude and
  Gemini as supported, and marks planned work as planned. The Join button points at
  `https://relay.vitruviansoftware.dev/waitlist`. A privacy policy page,
  `/privacy/`, drafted for James to approve.

## Rollout

1. Code PR: auth library, relay routes, store, admin page, chart values, tests.
   Feature off (no waitlist client id set).
2. Zitadel PR: the `relay-waitlist` project and app. CI applies it.
3. Site PR: `/relay/` and the draft `/privacy/`, with the Join button hidden
   until the privacy page is approved.
4. Turn-on PR, after James approves the privacy text: set the client id, project
   id and admin subjects in GitOps values, and show the Join button.

## Goals, non-goals, anti-goals

- **Goals:** measure interest; collect invitable sign-ups tied to real accounts;
  keep invites as code.
- **Non-goals:** sending email (James emails invitees himself for now), Google
  sign-in, inviting from the admin page, paid plans, and an "invited" marker on
  the admin page. For the closed beta, "has added a Mac" plus the
  `inviteUserIds` list is enough; a synced invited list can come later if the
  list gets long.
- **Anti-goals:** anything that lets an un-invited account reach a device, MCP
  or the dashboard; storing email addresses or more personal data in the relay;
  turning off `projectRoleCheck`.

## Tests that must exist

- A waitlist token is refused at `/mcp`, `/devices`, `/connect` and every
  dashboard route; a dashboard or AI-app token is refused at `/waitlist/callback`.
- `POST /waitlist/remove` deletes only the caller's own entry, and the purge
  deletes entries untouched for 12 months and nothing newer.
- A waitlist session cannot open any dashboard page; a dashboard session of a
  non-admin gets a not-found answer at `/admin/waitlist`.
- With `WAITLIST_CLIENT_ID` unset, every waitlist and admin route is a 404.
- `POST /waitlist` without the CSRF token or with another origin is a 403; an
  unknown `ai_app` or an over-long `use_case` is refused or capped.
- The migration adds the table on an existing database without touching others.

## Left to the builder

Exact page copy and the AI app list (suggested: Claude, ChatGPT, Gemini,
Other; it asks what they use, and is not a list of what works).
