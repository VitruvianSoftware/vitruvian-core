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

Your own styles and scripts for any website, in one Chrome extension. Userkit runs
[Stylus](https://github.com/openstyles/stylus) (user styles) and
[Violentmonkey](https://github.com/violentmonkey/violentmonkey) (userscripts) side by side,
unmodified, behind one toolbar button and one dashboard.

Design and roadmap, including the planned catalog of styles, scripts and kits:
[docs/superpowers/specs/2026-12-12-vitruvian-userkit-design.md](../../../../docs/superpowers/specs/2026-12-12-vitruvian-userkit-design.md).

## Install

1. Download `VitruvianUserkit-<version>.zip` from the
   [latest release](https://github.com/VitruvianSoftware/vitruvian-userkit/releases/latest)
   and unzip it.
2. Open `chrome://extensions`, turn on **Developer mode**, click **Load unpacked** and pick the
   unzipped folder.
3. Open Userkit's **Details** and turn on **Allow User Scripts**. Violentmonkey needs it to run
   scripts; styles work without it.

## How it works

Each upstream is a **tenant**: an unmodified build that Userkit gives its own view of the
browser. `tools/assemble.mjs` merges the two builds; the host layer in `host/` keeps them apart.

| | Stylus tenant | Violentmonkey tenant |
|---|---|---|
| Storage keys | `stylus:<key>` | `vm:<key>` |
| Network rule ids | 1 … 2²⁴−1 | 2²⁴ + 1 … |
| Alarms, menus | `stylus:<name>` | `vm:<name>` |
| Commands, messages (`_locales`) | `stylus_<name>` | `vm_<name>` |
| Runtime messages it receives | without a `cmd` field | with a `cmd` field |
| Pages | `/*.html` | `/popup/`, `/options/`, `/confirm/`, `/offscreen/` |
| Offscreen page | a frame in `userkit/offscreen.html` | a frame in `userkit/offscreen.html` |
| Popup / dashboard tab | Styles | Scripts |

### Tenants

`tenants.json` lists them. For each: its `id` (the prefix above), the upstream folder, how to
recognise its runtime messages (`messages`), its popup and dashboard pages (`views`), and the
message that sets its own theme setting (`theme`: the message with `"$theme"` where the value
goes, and the tenant's value for each of `system`, `light` and `dark`).
Adding a third tenant is a new entry there, a new `upstream-*/` folder with its own
`upstream_tracking(...)`, and a build step in `tools/build.sh`.

### Files

| Path | What |
|---|---|
| `host/tenant-chrome.js` | The tenant's `chrome`: storage, network rules, alarms, menus, commands, i18n, messages |
| `host/sw-host.js` | Runs each tenant's service worker against its own global object; toolbar badge, shared offscreen document, menu ids, `self.on<event>` dispatch |
| `host/page-shim.js` | First script in every tenant page |
| `host/shell.*` | The toolbar popup and the dashboard |
| `host/theme.js` | Userkit's theme (system, light or dark), loaded first by Userkit's own pages |
| `host/framed.css` | Lets a tenant's page fill Userkit's frame (added by the page shim only there) |
| `design-system.lock`, `tools/design-system-lock.mjs` | The design-system files Userkit ships, pinned, so design changes cut a release |
| `host/offscreen.*` | The one offscreen document |
| `tools/assemble.mjs` | Merges two upstream builds into one extension; fails on anything it has no rule for |
| `tools/build.sh` | Builds each upstream with its own pinned pnpm, assembles, writes licence notices, zips |
| `upstream-stylus/`, `upstream-violentmonkey/` | Verbatim upstream source ([UPSTREAM.md](UPSTREAM.md)) |

### Look and theme

Userkit's own pages (the popup and the dashboard) use the
[Vitruvian design system](../../../../packages/design-system/web/README.md): the build copies its
`tokens.css`, fonts and brand mark into `userkit/design-system/`, and `host/shell.css` only lays
out its `.tabs`, `.tab` and `.seg` components. On the mirror, Copybara exports the design system
to `vendor/design-system`, and `tools/build.sh` reads it from there.

Design changes ship as Userkit releases. `design-system.lock` pins each design-system file the
extension ships by its sha256, and `:design_system_lock_test` fails when one changes until the
lock is rewritten (`bazel run //apps/extensions/chrome/vitruvian-userkit:design_system_lock`) in
the same pull request. That puts the change in this folder, so release-please cuts a Userkit
release, the mirror gets it and the end-to-end test runs. A pull request scoped to the design
system then needs `Releases: vitruvian-userkit` in its description.

The theme defaults to **System** (follows the operating system), with **Light** and **Dark** to
pin one, in the header. Picking one also sets Stylus's "Dark/light mode" and Violentmonkey's
"Theme", so their pages match; their own settings still work and Userkit does not undo them,
until you pick in Userkit again. Stylus ties that setting to which of a style's dark or light
variants applies too, as it does on its own.

### The Catalog tab

The popup and the dashboard have a third tab, **Catalog**. It lists the
[Userkit catalog](https://github.com/VitruvianSoftware/catalog-userkit): styles and scripts that
anyone can contribute and VitruvianSoftware reviews. They are served from
`https://vitruviansoftware.dev/userkit/catalog/`.

- In the popup, items made for the page you are on come first, then ones that work on every
  site. The page's address is matched in the extension and is never sent anywhere. On a fresh
  install with no styles or scripts yet, the popup opens on **Catalog** first; if Chrome's
  **Allow User Scripts** switch is off, a setup banner links straight to the extension's settings.
- Search, kind (All, Styles, Scripts, Installed), updates filter, and tag filters (single
  scrollable row in the popup, with a one-click **Clear filters** reset). Topic tags and permission
  notices are shown separately with plain-English tooltips.
- **Install** opens `install.html`, which loads the index, checks its Ed25519 signature with the
  key in `tenants.json`, downloads the item and checks its SHA-256 against the index (with **Try
  again** / **Back to Catalog** recovery if anything fails). Then it hands the tab to
  Violentmonkey's or Stylus's own install screen, where you read the code and confirm. Updates come
  from the same address through the tenants' own updaters.
- Installed items show **Installed** (or **Update to x.y.z**) alongside a **Manage** button that
  switches directly to that item's **Styles** or **Scripts** tab. The popup header also includes an
  **Open Dashboard** button and per-tab item counts; opening either tenant's dashboard routes into
  Userkit's unified dashboard. Their versions come from the tenants (Violentmonkey's `GetScriptVer`,
  Stylus's `styles.find`).
- The last checked index is cached for six hours and used offline. A copy edited in storage no
  longer verifies, so it is not used.

`host/catalog-core.js` holds the checks (`tests/catalog-core.test.mjs`). `tests/e2e.mjs` serves
a catalog signed with a key made for the run, then installs a style and a script through the
real install screens. It also checks that a changed file and a bad signature are refused.

## Interface

```sh
bazel run //apps/extensions/chrome/vitruvian-userkit:build -- --out /tmp/userkit --zip /tmp/userkit.zip
bazel run //apps/extensions/chrome/vitruvian-userkit:e2e -- /tmp/userkit
bazel test //apps/extensions/chrome/vitruvian-userkit/...
bazel run //apps/extensions/chrome/vitruvian-userkit:track_stylus -- status
bazel run //apps/extensions/chrome/vitruvian-userkit:track_violentmonkey -- status
```

`:build` needs Node.js 25+ and network access (each upstream installs its pinned dependencies).
`:e2e` needs Chrome 137+ (`CHROME_BIN` to choose one) and Node.js 22+.

## Invariants

- **No upstream patches.** `upstream-*/` equals upstream at the `# base` commit minus `.github/`
  (`track_* -- check` proves it). Anything that makes the tenants coexist goes in `host/`.
- **Fail closed.** The assembler stops on an upstream manifest key with no merge rule and on
  two tenants shipping the same file.
- **One identity.** The upstreams' Web Store `key`s, names, icons and popups are not Userkit's
  and never ship.

## Known limitations

- **Cloud sync sign-in.** Stylus's and Violentmonkey's Google Drive, Dropbox and OneDrive sync
  sign in with OAuth clients registered to *their* extensions, which don't accept Userkit as a
  redirect target. WebDAV sync, and export/import, work. Userkit-owned OAuth clients are a
  follow-up.
- **Extension ID.** An unpacked install's ID comes from its folder, so a fresh unzip in a new
  place is a new extension with empty storage. Export before moving it.

## Side effects

The extension asks for the union of both upstreams' permissions (`<all_urls>`, `userScripts`,
`declarativeNetRequestWithHostAccess`, `tabs`, `cookies`, …). It sends nothing anywhere of its
own; network use is the tenants' (update checks, sync if you turn it on).

## Verification

- `bazel test //apps/extensions/chrome/vitruvian-userkit/...`: host and assembler unit tests and
  both upstream trees' `local-changes` checks.
- `:e2e` (also run by the release workflow): a style installed through Stylus colours a page, a
  userscript installed through Violentmonkey runs on it, the popup has both tabs, each tenant's
  popup fills it, Userkit and both tenants follow a dark system and all turn light when Light is
  picked, the tenants share one offscreen document, each sees only its own pages, storage and
  network rules, the badge adds both counts, and Chrome records no runtime errors.

## Licence

The extension is distributed under the GNU GPL, version 3 ([LICENSE](LICENSE)), because Stylus
is. First-party files in this folder carry VitruvianSoftware's MIT header; MIT is compatible with
the GPL. Third-party licences: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md), and the
generated `THIRD_PARTY_NOTICES.txt` in every build. Userkit is not affiliated with or endorsed by
the Stylus or Violentmonkey projects.
