---
status: draft
date: 2026-12-12
requested_by: James ("take the 2 open source versions and combine them into 1 single extension … setup a sync with upstream to keep the software maintained while we own the custom code that combines them"; "think of our chrome extension like a small platform or ecosystem of its own")
decided:
  name: Vitruvian Userkit (apps/extensions/chrome/vitruvian-userkit)
  license: GPL-3.0 for the shipped extension (Stylus is GPL-3.0); first-party glue keeps MIT headers
  delivery: GitHub release zip, released from the one-way mirror VitruvianSoftware/vitruvian-userkit
  defaults: ships clean; no preinstalled styles or scripts
---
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

# Vitruvian Userkit

## Why

People customise websites with two kinds of thing: **styles** (CSS that changes how a page
looks) and **scripts** (JavaScript that changes what it does). The best open-source tools for
each are separate extensions: [Stylus](https://github.com/openstyles/stylus) (GPL-3.0) and
[Violentmonkey](https://github.com/violentmonkey/violentmonkey) (MIT). A real fix for a site
often needs both. The example that started this: a VR video player whose controls should appear
only on hover (a style) and step one frame on `,` / `.` (a script).

Userkit is one extension that runs both, unmodified, and adds what neither has: a curated,
signed **catalog** where styles, scripts and **kits** (a named bundle of both, for one site or
purpose) can be browsed, installed, kept up to date and shared.

## Goals

1. One Chrome extension: one install, one toolbar button, one dashboard, both engines.
2. **Zero patches to upstream code.** Upstream syncs stay mechanical three-way merges.
3. Upstream changes arrive by the repo's standard tracking engine (`//packages/upstream-track`),
   with a daily watch and a written sync runbook.
4. A catalog that makes Userkit a small platform: browse, install, update, share.

Non-goals: Firefox (both upstreams support it; Userkit's host targets Chrome MV3 first),
the Chrome Web Store (a later decision), and changing either upstream's UI.

## How two extensions become one

A Chrome extension has exactly one manifest, one service worker, one origin, one toolbar
action, one offscreen document, and shared storage, alarms, menus and network rules.
Stylus and Violentmonkey each assume they own all of those. Building them into one package
without help breaks them in ways that are silent and real (all found in the first build):

| Shared resource | What goes wrong |
|---|---|
| `chrome.storage.session` key `init` | Both use it to detect a new browser session; whichever starts second skips its startup work. |
| Network rules (DNR) | Stylus clears every dynamic and session rule on startup; Violentmonkey clears every session rule it didn't make. Each wipes the other's. |
| Offscreen document | Chrome allows one; both create their own. The second fails. |
| `self.onfetch`, `self.onmessage` | Both assign them in the service worker; the second replaces the first. |
| `self.browser` | Each sets it to its own wrapper; the other then calls the wrong API. |
| `clients.matchAll()` | Each would message the other's pages. |
| `_locales` | Both define messages with the same names (`extName`, …) and different text. |
| Toolbar badge, icon, popup | Both set them; whoever ran last wins. |

### The tenant host

Userkit treats each upstream as a **tenant** and gives it a private view of the browser,
the way an operating system gives each process its own address space. All of it is
first-party code in `host/`; upstream files are copied verbatim.

```mermaid
flowchart TB
  subgraph SW["Service worker (sw.js)"]
    H["sw-host.js<br/>badge · offscreen · menus · event dispatch"]
    subgraph TS["Stylus tenant"]
      SG["own global object<br/>(self, global, browser)"] --> SC["tenant chrome<br/>stylus:* keys · DNR ids 1…2^24 · own clients"]
    end
    subgraph TV["Violentmonkey tenant"]
      VG["own global object"] --> VC["tenant chrome<br/>vm:* keys · DNR ids 2^24… · own clients"]
    end
    H --> TS
    H --> TV
  end
  P["Tenant pages<br/>(manage.html, options/index.html, …)<br/>page-shim.js first"] --> SC
  P --> VC
  O["One offscreen document<br/>userkit/offscreen.html"] -->|frame| OS["Stylus offscreen.html"]
  O -->|frame| OV["VM offscreen/index.html"]
  UI["Toolbar popup and dashboard<br/>userkit/shell.html"] -->|tab| SP["Stylus popup / manager"]
  UI -->|tab| VP["VM popup / dashboard"]
```

| Mechanism | File | Rule |
|---|---|---|
| Tenant `chrome` | `host/tenant-chrome.js` | storage keys `<tenant>:<key>` (get/set/remove/clear/onChanged); DNR rule ids offset by `index × 2^24`; alarms, menus, commands prefixed; `i18n.getMessage` reads `<tenant>_<name>`; `runtime.getManifest()` returns the tenant's own manifest; `runtime.onMessage` delivers only the tenant's messages (Violentmonkey's carry `cmd`, Stylus's don't — declared per tenant in `tenants.json`) |
| Tenant global | `host/sw-host.js` | Each tenant's service worker runs inside `with (tenantGlobal)` in a strict function, so its free identifiers resolve to a proxy: writes land in a private overlay, `chrome`/`clients`/`BroadcastChannel` are the tenant's, `self.on<event>` handlers are dispatched to every tenant (fetch: first `respondWith` wins; message: to the tenant that owns the sending page) |
| Pages | `host/page-shim.js` | First script in every tenant page; replaces `chrome` with the tenant view and namespaces `BroadcastChannel` |
| Offscreen | `host/offscreen.*` | One document; each tenant's offscreen page opens as a frame in it. Tenants find their frame by URL with `clients.matchAll`, exactly as they found their own document |
| Toolbar | `host/shell.*`, `sw-host.js` | Userkit owns the icon and popup; the popup and dashboard show each tenant's own page in a tab; the badge is the sum of tenants' counts |
| Assembly | `tools/assemble.mjs` | Copies each upstream build, wraps each service worker, injects the page shim, merges and prefixes `_locales`, writes the manifest. **Fails closed**: an upstream manifest key with no merge rule, or two tenants shipping the same file, stops the build |

Why a host and not patches: a patch is something every sync has to re-apply and re-review,
and the two upstreams change weekly. The host relies only on documented browser APIs and on
two facts per tenant written in `tenants.json` (how to recognise its messages, which pages are
its popup and dashboard). When an upstream changes in a way the host cannot absorb, the
end-to-end test fails on the sync PR rather than in a user's browser.

## Repository layout

```text
apps/extensions/chrome/vitruvian-userkit/
├── BUILD                         # upstream_tracking ×2, js_test, :build, :e2e
├── LICENSE                       # GPL-3.0 (the shipped extension)
├── README.md  SYNC.md  UPSTREAM.md  THIRD_PARTY_NOTICES.md  catalog-info.yaml
├── tenants.json                  # the two tenants, their views and message shape
├── host/                         # first-party: tenant-chrome, sw-host, page-shim, shell, offscreen, icons, _locales
├── tools/assemble.mjs            # merge two upstream builds into one extension
├── tools/build.sh                # pnpm-build each upstream at its pinned commit, then assemble
├── tests/                        # node:test unit tests + Chrome end-to-end test
├── local-changes-stylus.tsv      # upstream-stylus/ = openstyles/stylus@base + these rows
├── local-changes-violentmonkey.tsv
├── upstream-stylus/              # verbatim upstream source (minus .github/)
└── upstream-violentmonkey/
```

`apps/extensions/<host>/vitruvian-<noun>` is the repo's place for a product that lives only
inside a host app; the host here is Chrome.

### Building

Each upstream builds with its own toolchain and its own lockfile (`pnpm` at the version its
`package.json` pins). They are deliberately **not** members of the monorepo's pnpm workspace:
the One Version Rule allows a separate hub for a deliberate divergence, and forcing two
upstreams' dependency trees onto the monorepo's versions would turn every sync into a port.
`bazel run //apps/extensions/chrome/vitruvian-userkit:build` runs both builds and the assembler.
The hermetic `bazel test` targets cover the host and assembler; the end-to-end test needs
Chrome and a network install, so it runs in the release and upstream-sync workflows.

### Keeping up with upstream

Two `upstream_tracking(...)` declarations (one per `upstream-*/` folder — the SOP allows one
upstream repository per folder) give `:track_stylus` / `:track_violentmonkey` with
`check`, `status`, `sync`, and offline `:stylus_upstream_test` / `:violentmonkey_upstream_test`.
A daily watch workflow per upstream opens or updates a tracking issue when upstream moves.
`SYNC.md` is the runbook: `sync`, rebuild, run the end-to-end test, PR. Since there are no
patches, `local-changes-*.tsv` lists only `.github/` (CI config that is not part of the
extension) as deleted.

### Delivery

- **Mirror:** Copybara export-only component `vitruvian-userkit` →
  `github.com/VitruvianSoftware/vitruvian-userkit` (repo, deploy key and secrets provisioned by
  `infrastructure/pulumi/platform/repo-config`, as for every mirror).
- **Release:** release-please on the monorepo path; the release workflow builds, runs the
  end-to-end test, and attaches `VitruvianUserkit-<version>.zip` and `.sha256` to a release on the
  mirror. Installing is Developer mode → Load unpacked from the unzipped folder.
- **License:** the zip contains `LICENSE` (GPL-3.0), `THIRD_PARTY_NOTICES.md` (Stylus GPL-3.0,
  Violentmonkey MIT, and their bundled dependencies' licences, collected at build time), and the
  mirror carries the complete corresponding source.

## The catalog: Userkit as a platform

### What is in it

| Kind | What it is | Installed by |
|---|---|---|
| **Style** | A UserCSS file (`==UserStyle==` header) | the Stylus tenant |
| **Script** | A userscript (`==UserScript==` header) | the Violentmonkey tenant |
| **Kit** | A named set of styles and scripts that belong together, e.g. "VR player: hover controls + frame stepping" | Userkit, which hands each member to its tenant |

Kits are what make this more than two catalogs side by side: they're how a person shares
"the fix for this site" as one thing.

### How it works

```mermaid
sequenceDiagram
  autonumber
  actor Author
  participant Repo as userkit-catalog (GitHub)
  participant CI as Catalog CI
  participant CDN as Static host
  participant UK as Userkit
  actor User
  Author->>Repo: Pull request adding catalog/<id>/ (code + userkit.json)
  CI->>Repo: Validate metadata, lint, static checks, pin hashes
  Note over Repo: VitruvianSoftware reviews and merges
  CI->>CDN: Publish index.json + index.json.sig + item files
  UK->>CDN: Fetch index (daily, or on opening the Catalog tab)
  UK->>UK: Verify signature (embedded public key), match items to the current site
  User->>UK: Install
  UK->>CDN: Fetch item, verify size + SHA-256 from the signed index
  UK->>UK: Open the tenant's own install screen (shows code, permissions, @match)
  User->>UK: Confirm
```

- **Source of truth** is a Git repository of plain files (one folder per item: the code plus a
  small `userkit.json` with id, kind, title, summary, sites, tags, author, licence, version).
  Submissions are pull requests; listing is a merge by VitruvianSoftware. This is the same
  model as the existing tool catalog (`catalog/`), and reuses its pieces: Ed25519 signing,
  pinned size + SHA-256, and "listing means read, not audited".
- **CI** rejects what can be checked mechanically: unparsable headers, a script without
  `@match`/`@include`, `@require`/`@resource` without a pinned hash, `@connect *`,
  obfuscated code, a missing licence. It labels what a reviewer must look at: `GM_xmlhttpRequest`,
  `@grant unsafeWindow`, cookies, `@run-at document-start`, new `@connect` hosts.
- **Distribution** is static files (`index.json`, its signature, the item files). No server,
  no accounts, nothing to keep running; the index is cacheable and works offline once fetched.
- **Installing** never bypasses a tenant: Userkit fetches and verifies the file, then opens
  Stylus's or Violentmonkey's own install screen, which shows the code and what it can do.
  Each installed item records its catalog id, and its `@updateURL` points at the catalog,
  so the tenants' own updaters keep it current.
- **On the current site:** the popup's Catalog tab lists items whose `sites` match the open tab
  ("3 fixes for this site"), matched locally; the index never learns what you browse.
- **Sharing:** the dashboard's Catalog tab can bundle installed styles and scripts into a kit
  and export it as a folder ready for a pull request (phase 3), or as a single
  `.userkit.json` file to send to someone directly, which Userkit can import.

### Trust and safety

- The index is signed; Userkit refuses an unsigned or wrongly signed index and any file whose
  size or hash differs from the index.
- Every item shows its author, licence, sites and permissions before install, in the tenant's
  own screen.
- Removal is a PR; the next index drops the item and Userkit marks installed copies
  "no longer listed" without deleting anything.
- Reporting an item opens a pre-filled GitHub issue.
- No telemetry. Phase 4 (install counts, ratings) needs a server and is a separate decision.

### Phases

| Phase | Ships | Status |
|---|---|---|
| 1 | Userkit: both engines in one extension, upstream tracking, mirror, release zip | **this PR** |
| 2 | Catalog repo + signed index + Catalog tab (browse, "for this site", install, update) | **built**: the catalog in its own PR (`catalog/userkit/`), the Catalog tab in this one |
| 3 | Kits: create from installed items, export/import `.userkit.json`, contribute-by-PR helper | proposed |
| 4 | Community signals (install counts, ratings, reports) | needs a server — decide later |

## Decisions for phase 2 (made 2026-12-13)

James decided these on 2026-12-13; each follows a pattern the repo already had.

1. **Where the catalog lives.** In the monorepo at `catalog/userkit/`, next to the tool
   catalog, mirrored by Copybara to **`VitruvianSoftware/catalog-userkit`**. That sets the
   convention `catalog-<app>` for every app catalog. The mirror is one-way with PR import, like
   `oauth-user-inspector`. Contributors fork the mirror. A maintainer labels their pull request
   `import-to-monorepo`, and it comes back as a monorepo pull request, where the checks and
   browser tests run before it merges.
2. **Where the index is served.** `https://vitruviansoftware.dev/userkit/catalog/`, the way the
   tool catalog is served at `/tools/catalog/`. `catalog-publish` writes the files into the site
   by pull request, so nothing reaches the website that the merge queue did not see.
3. **Signing key.** The existing catalog key (`CATALOG_SIGNING_KEY`, public half in
   `catalog/public-key.txt`), which already signs both the tool catalog and Vitruvian Remote's
   update feed. A separate key would only add a secret to keep and a step for James.
   `:catalog_key_test` keeps `tenants.json`'s copy of the key equal to `catalog/public-key.txt`.
4. **Seed content.** Nothing tied to a particular site's brand. Instead, 19 original, broadly
   useful items for people and developers: video keyboard controls (the frame stepping from the
   first customisation, for any video), a JSON viewer, a selection decoder, dark mode, link
   cleaning, and more.

What changed from the design above:

- An item is `items/<id>/` with the code and a small `userkit.json`, which holds only the tags
  and an optional page to try it on. Name, version, author and licence come from the code's own
  header, so they live in one place.
- No `@updateURL` in the items. Userkit installs from the catalog address, and both tenants
  update from the address they installed from. Violentmonkey uses `lastInstallURL`; Stylus
  keeps the install page's `updateUrl`.
- `@require` and `@resource` are refused outright rather than pinned: phase 2 items are
  self-contained.
- Installing opens `install.html` in a new tab. It checks the item, then hands that tab to the
  tenant. From a tab, Violentmonkey replaces the sender's tab with its confirm page; from the
  popup, which has no tab, its confirm page would open in the background.

## Verification (phase 1)

- `bazel test //apps/extensions/chrome/vitruvian-userkit/...`: host and assembler unit tests,
  both `upstream_test`s.
- `tests/e2e.mjs` against the assembled extension in Chrome for Testing: a style installed
  through Stylus colours a page, a userscript installed through Violentmonkey runs on it, the
  popup has both tabs, both tenants share one offscreen document, each sees only its own pages,
  storage and network rules, the badge adds both counts, and Chrome records no runtime errors.
