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

# Upstreams

| Folder | Upstream | Branch | Licence | Pinned commit | Changes |
|---|---|---|---|---|---|
| `upstream-stylus/` | [openstyles/stylus](https://github.com/openstyles/stylus) | `master` | GPL-3.0-only | `# base` line of [local-changes-stylus.tsv](local-changes-stylus.tsv) | `.github/` removed |
| `upstream-violentmonkey/` | [violentmonkey/violentmonkey](https://github.com/violentmonkey/violentmonkey) | `master` | MIT | `# base` line of [local-changes-violentmonkey.tsv](local-changes-violentmonkey.tsv) | `.github/` removed |

The `# base` line is the source of truth for the pinned commit; `track_* -- sync` rewrites it.
At import (2026-12-12) they were Stylus 2.4.19 (`b0c6bc57`) and Violentmonkey 2.50.1
(`15655b3b`).

## What is vendored, and why all of it

The whole source tree, minus upstream CI. The extension is built from this source by
`tools/build.sh`, so the folder is also the GPL's "complete corresponding source" for every
release, and the mirror (`VitruvianSoftware/vitruvian-userkit`) publishes it.

## Patches

None, by design. Everything that lets the two run as one extension is first-party code in
`host/`. A behaviour change needed in an upstream goes upstream as a pull request, not into
these folders.

## Build-time divergence from the monorepo

Each upstream installs its own dependencies from its own `pnpm-lock.yaml`, with the pnpm
version its `package.json` pins. The folders are not pnpm workspace members, Renovate and
Dependabot don't update them, and `bazel run //:gazelle` skips them (`# gazelle:exclude` in
`BUILD`). Dependency updates arrive with upstream syncs.

## Trademarks and branding

Userkit uses its own name and icons. The upstreams' names appear only to credit them; their
icons ship inside their builds as each project's own UI assets and are not used as Userkit's
identity. The upstreams' Chrome Web Store keys are removed from the manifest.
