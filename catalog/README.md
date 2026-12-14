# The tool catalog

`tools.json` is the list of tools Vitruvian offers on its Extensions page in
Settings, and on vitruviansoftware.dev/tools/catalog/.
VitruvianSoftware curates it: a tool is listed, changed or taken off by a
pull request that James merges.

## What listing means

Listing a tool means two things, and only these:

- **VitruvianSoftware read the tool's manifest** and the entry says what the
  manifest says: its id, version, name, publisher, summary, what it says it
  uses, and its commands.
- **The download is pinned.** The entry names one zip, its size and its
  SHA-256. The app refuses a download whose size or checksum is not the one
  listed, and a list that is not signed by VitruvianSoftware's key.

Listing does not mean the tool was audited, and it puts no limit on what the
tool does. A tool is a separate program with every permission Vitruvian has.
The app's agreement sheet says so before anything is installed, for a tool
from the catalog exactly as for a folder a person picked.

## An entry

```json
{
  "id": "dev.vitruvian.reference",
  "name": { "en": "Reference tool" },
  "publisher": "VitruvianSoftware",
  "summary": { "en": "Says hello. The smallest tool that speaks protocol 1." },
  "version": "0.1.0",
  "protocol": "1",
  "minimumAppVersion": "3.43.0",
  "source": "https://github.com/VitruvianSoftware/vitruvian-sdk",
  "download": {
    "url": "https://github.com/VitruvianSoftware/vitruvian-sdk/releases/download/v0.9.0/reference-tool-0.1.0.zip",
    "sha256": "<64 lower-case hex digits>",
    "size": 4096
  },
  "downloads": {
    "arm64": {
      "url": "https://github.com/VitruvianSoftware/vitruvian-sdk/releases/download/v0.9.0/reference-tool-0.1.0-arm64.zip",
      "sha256": "<64 lower-case hex digits>",
      "size": 2048
    },
    "x86_64": {
      "url": "https://github.com/VitruvianSoftware/vitruvian-sdk/releases/download/v0.9.0/reference-tool-0.1.0-x86_64.zip",
      "sha256": "<64 lower-case hex digits>",
      "size": 2048
    }
  },
  "uses": ["notify"],
  "commands": [{ "id": "hello", "title": { "en": "Say hello" } }]
}
```

`name`, `publisher`, `version`, `protocol`, `uses` and each command's `id` and
`title` are copied from the tool's `vitruvian-tool.json`; `summary` is its
`description`. `minimumAppVersion` is the oldest Vitruvian that may install it:
an older one does not show it. `downloads` is optional and holds per-architecture
zips (`arm64`, `x86_64`) with the same rules as `download`. Newer apps install
their architecture's zip when present and fall back to `download` otherwise.
Both `download.size` and every `downloads.<arch>.size` are rule-checked against
the `1..256 MB` (`FOLDER_BYTES`) limit for every tool in `tools.json`, not only
entries with `downloads`.

## The zip

The tool's folder, zipped so that `vitruvian-tool.json` is at the top of the
zip, not inside a folder of its own, with no links and nothing encrypted:

```sh
cd path/to/the-tool && zip -r -X ../the-tool-1.0.0.zip .
```

It is attached to a GitHub release of a `VitruvianSoftware` repository. Any
other place is refused by the schema; adding one is a change to the pattern
of `download.url` in `catalog.schema.json` and to `DOWNLOAD_PREFIXES` in
`catalog_rules.py`, in a pull request of its own.

## A pull request that lists a tool

- [ ] One entry added or changed in `tools.json`, and `generated` set to now,
      in UTC (`date -u +%Y-%m-%dT%H:%M:%SZ`). The app refuses a list older
      than one it has seen.
- [ ] `size` is `stat -f %z the-tool.zip` and `sha256` is
      `shasum -a 256 the-tool.zip`, of the file attached to the release.
- [ ] `bazel test //catalog/...` passes: the schema and the rules.
- [ ] `bazel run //tools/sync-site-tools:sync` has updated the website's
      page, and the pull request holds that change too.
- [ ] The check **catalog-check** passed. It downloads each new or changed
      entry, compares its size and checksum, unpacks it the way the app
      does, runs `vitruvian-tool validate` on it, and compares its manifest
      with the entry.

What CI cannot judge, and the reviewer reads:

- **Who made the tool, and its source.** The link in `source` is the code
  the release was built from; read what it does with the services it lists
  and with the network.
- **The words.** `name`, `summary` and the command titles are shown in the
  app and on the website as the tool wrote them.
- **The release.** The zip is attached to a release of the repository in
  `source`, made by its owner, and was not replaced after it was checked.

After the merge, the workflow **catalog-publish** signs `tools.json` and opens
a pull request that writes the signed copy into the website. The app sees
the change once that pull request merges and the site is deployed.

## A new release of a listed tool

Nobody needs to write this pull request by hand. The workflow
**catalog-bump** compares the newest release of each tool in
`sources.json` with its entry. When the release is newer, and has its zip, it
runs

```sh
bazel run //catalog:bump -- --id dev.vitruvian.speaker --tag vitruvian-speaker-v1.20.0
```

and opens a pull request on `catalog/bump-<id>-<version>`.

**When it runs.** For a tool released from this repository (Vitruvian Speaker,
Vitruvian Remote, Vitruvian TV), as soon as the tool's release workflow
finishes: that workflow's last step checks the zip is on the release, so the zip
is there when the update starts. For a tool released from a mirror repository
(Vitruvian Code, Vitruvian GitHub), the mirror cannot start a workflow here
without storing a token for this repository; instead,
**catalog-await-release** watches the product's `.release-please-manifest.json`
on `main`, polls the mirror release via `bazel run //catalog:bump -- await`
until every expected zip and `.sha256` sidecar is uploaded, and then starts
`catalog-bump`. The job checks out `main` and waits for whatever manifest
versions are on `main` when it runs, not the pushed commit SHA (a later release
PR merging meanwhile is fine, because `catalog-bump` does a full compare). It
also runs each hour, as a backup, since GitHub drops scheduled runs when it is
busy (and if awaiting times out).

Every run checks every tool, whatever started it (a run by hand for one
release is the exception), so a run that GitHub drops loses nothing the next
one does not do. `sources.json`'s `releaseWorkflow` names each in-repo tool's
release workflow (matching `catalog-bump`'s `workflow_run` list), and
`releaseManifest` names each mirror tool's `.release-please-manifest.json`
(matching `catalog-await-release`'s `push.paths`):
`//catalog:release_trigger_test` fails when either list drifts, or when a row
lacks the field for where it releases.

The command refuses, and writes nothing, unless:

- the zip and its `.sha256` were uploaded by the account `sources.json`
  names for the tool (the release workflow's);
- the zip's size and SHA-256 are the ones GitHub records for the file, and
  the SHA-256 is the one in the `.sha256`;
- the zip is safe to unpack;
- every program in it runs on the oldest macOS the app runs on
  (`LSMinimumSystemVersion` in the app's `Info.plist`), and the tool's
  program holds both Intel and Apple silicon when `sources.json` says it has;
- its manifest has the entry's id and the tag's version.

These prove the file is the one the release's workflow uploaded, and that it
runs on every Mac the app does. They do not prove the release's code is
safe: the pull request links the release and the source's changes for that.

It sets the version and the download, copies what an entry copies from the
manifest, sets `generated`, and regenerates the website's page. It never
changes `minimumAppVersion`: when the manifest declares something only newer
apps draw, the pull request says so.

When a row in `sources.json` also lists `architectures` (keys `arm64`,
`x86_64` with `{version}` asset patterns), the command checks each present
per-architecture zip the same way, requiring every Mach-O in it to contain that
architecture. If any present per-architecture zip fails a check, the command
refuses the release and writes nothing. If every listed per-architecture zip is
present and passes, it writes `downloads`; if any listed per-architecture asset
is missing (or the row has no `architectures`), it removes any existing
`downloads` key and proceeds.

**Known gap:** per-architecture zips are checked statically (each Mach-O
contains its declared architecture, signature, and folder caps), but the
`x86_64` binary is never executed because the runner is `arm64`.

**Who merges it.** When nothing changed in what the tool asks for (`uses`),
its commands, its panels, its protocol or its publisher, the pull request may
merge itself: **catalog-check** arms auto-merge once it passes on the pull
request, at the commit it checked, and only while the branch holds nothing
but the workflow's one commit; it turns it off if it fails. A push by anyone
else to a bump branch turns auto-merge off at once and labels it
`needs-human`, and so does a branch that changes anything but `tools.json`
and the website's `_data/tools.yml`.

When anything in that list changed, the pull request is labelled
`needs-human`, never armed, and its description names each change. New words
in the name, the summary or a command's title do not hold it.

What that does not cover: on a pull request, GitHub runs catalog-check's
workflow file as the pull request has it, so someone with push access who
edits that file on a bump branch runs their own version of it, with the
App's key. That is true of every workflow in this repository while `main`
needs no approval. The fix is repository-wide, the App's key in an
environment only `main` can use, and is tracked on its own.

**Skipped, not failed:** a release with no zip yet, a draft or pre-release, a
tool not listed yet, a version whose pull request is still open, and a
version whose pull request a person closed. Reopen that pull request, or run
the workflow by hand, to bring it back.

**A person's commit is kept.** The workflow's commit on a bump branch carries
the trailer `Catalog-Bump: <id>@<version>`, and the branch holds only that
one. When a branch holds anything else, the workflow never rebuilds it over
them, even when it no longer merges; it says so once, in a comment.

**A refusal is recorded once.** The run that refuses a release fails and
opens the issue `catalog-bump refused <id> <version>` with the reasons. While
that issue is open every run skips the version; close it to try again.
Only a finding about the release itself is a refusal. When GitHub does not
answer, or a file cannot be downloaded, the run stays red, opens no issue,
and tries again on the next run.

`sources.json` says, for each tool, the repository its release is in, the
tag's prefix, the zip's name, optional `architectures` zip names, its uploader,
whether its program is universal, and either the workflow that releases it in
this repository (`releaseWorkflow`) or the release-please manifest path in this
repository for a mirror-released tool (`releaseManifest`). An entry kept by hand
is named under `manual` with the reason; `//catalog:bump_test` fails for an
entry in neither.

Run it by hand, for one release, from the workflow's page (**Run workflow**,
with the id and the tag) or with the command above. One run goes at a time;
GitHub drops a run that waits behind another when a third arrives, so if
another run starts while yours waits, run yours again.

## The signature

The app trusts a list only when it is signed with VitruvianSoftware's key.
The key is Ed25519. Its public half is in `public-key.txt` and, the same
line, in the app as `CatalogueSigning.publicKey`; `//catalog:catalog_test`
fails when the two differ. Its private half is the repository secret
`CATALOG_SIGNING_KEY`: the 32 bytes of the key, in base64. Only the workflow
**catalog-publish** reads it.

What is signed is the exact bytes of `tools.json` at the commit on `main`.
The website serves a byte copy of it at `/tools/catalog/tools.json` and the
signature at `/tools/catalog/tools.json.sig`: the 64 bytes of the signature in
base64, then a newline.

The same key signs two other things that catalog-publish writes into the
website: Vitruvian Remote's update feed (`android/vitruvian-remote.json`) and
the Vitruvian Userkit catalog's index (`userkit/index.json`, served at
`/userkit/catalog/`). Each client checks the signature with the public half it
is built with, so a key change reaches all three.

A new key is a new line in `public-key.txt`, a new constant in a new release
of each app, and a new secret. A release that has the old constant refuses
every list the new key signs, so the old key keeps signing until that release
is out; after that it signs nothing.

## Taking a tool off

Delete its entry and set `generated`. Within a day of the signed copy being
deployed the app stops offering it. A copy a person installed stays
installed: removing it is theirs to do.

## Subdirectories & Boundaries
- [src](./src/README.md): Component package providing implementation for catalog/src.
- [userkit](./userkit/README.md): the Vitruvian Userkit catalog of user scripts and user styles, mirrored to
  `VitruvianSoftware/catalog-userkit` where it takes contributions. App catalogs are named `catalog-<app>`.

