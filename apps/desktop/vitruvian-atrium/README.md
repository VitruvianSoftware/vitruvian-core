# Vitruvian Atrium (desktop)

A macOS menu-bar utility hub: per-app volume mixer, system monitor, app switcher,
window snapping, Dock previews, clipboard history, a Dynamic Island-style notch,
screen capture and recording, AI agent usage tracking and more, all behind one
menu-bar icon.

> **Status: released.** Vitruvian Atrium is a GPL-3.0-or-later fork of
> [vorssaint-utils](https://github.com/vorssaint/vorssaint-utils), renamed with its
> own bundle ID and icon. Each release on this repository's
> [Releases](https://github.com/VitruvianSoftware/vitruvian-core/releases) page
> (tags `vitruvian-atrium-vX.Y.Z`) carries `VitruvianAtrium-X.Y.Z.dmg` and the source it was
> built from. See [`UPSTREAM.md`](UPSTREAM.md) for provenance, the licensing
> rules and what is still open.

Requirements: macOS 14 or newer on Apple Silicon, and the Xcode pinned in the
repository's `.xcode-version`.

Vitruvian Atrium is macOS-only on purpose, and keeps taking upstream's fixes:
see [`docs/multi-os-strategy.md`](docs/multi-os-strategy.md) for the decision
against Linux, Windows, a shared Rust core and the Mac App Store, and what
would reopen it.

## Install

1. Download `VitruvianAtrium-X.Y.Z.dmg` from the latest `vitruvian-atrium-v*` release.
2. Open it and drag Vitruvian Atrium into Applications.
3. Open Vitruvian Atrium. Releases are not notarized yet, so macOS blocks the first
   open. Allow it under System Settings › Privacy & Security › Open Anyway, or
   remove the download's quarantine flag once:

   ```sh
   xattr -dr com.apple.quarantine "/Applications/Vitruvian Atrium.app"
   ```

## Permissions

Settings › Features › Permissions lists every permission below with its live
status, a button that asks, and one that opens System Settings. The first-run
setup shows the ones your chosen features need and lists the rest as optional.
Reading a status never shows a macOS dialog; only a button press may.

Extensions and tools you add run as Vitruvian Atrium's own child processes, so
they run with Atrium's permissions: macOS asks on Atrium's behalf and shows
Atrium's name in the dialog. Atrium can't see what a tool uses, and a tool's manifest does not say which
grants it needs, so while at least one tool is installed every row says tools can use it and
none ever suggests revoking the grant, even when no feature of Atrium's own is
using it. With no tool installed, a grant nothing uses is called unused again.
The rows marked *tools* are the ones a tool is known to use today.

| Permission | Why | Needed? |
| --- | --- | --- |
| Accessibility | Features that react to clicks and keys or move windows (switcher, scrolling, window layout, Command Bar and more) | By the features that use it |
| Screen Recording | Window thumbnails, screenshots, reading text on screen, screen recordings | By the features that use it |
| Full Disk Access | The cleaner and the uninstaller find leftover files everywhere | Optional |
| Files & Folders | WhatsApp downloads cleanup and the organizer | Optional |
| Notifications | Alerts you turned on | Optional |
| Finder automation | Moving files, emptying the Trash | Optional |
| Playback automation | Dynamic Island playback controls | Optional |
| App audio | The mixer, the island's music bars, the Mac's sound in recordings | Optional |
| Microphone (*tools*) | Screen recordings when you turn it on; Vitruvian Scribe's dictation | Optional |
| Camera | The camera preview | Optional |
| App Management | Updating or removing apps the package manager installed | Optional |
| Calendars | Upcoming events in the Dynamic Island | Optional |
| Bluetooth | The Power monitor's battery levels for Bluetooth mice, keyboards and headphones; Dynamic Island's accessory alerts when a paired device connects, disconnects or runs low | Optional |
| Local Network (*tools*) | Vitruvian Speaker, Hub, TV and Remote find your speakers, displays, TV and phone | Optional |
| System Events automation (*tools*) | Vitruvian Remote's agent presses keys and controls media players | Optional |

Two rows behave differently because of how macOS works:

- **Local Network** reads "can't check" with "Press Request to check" until
  you press Request in Atrium. macOS has no call that reads it, so it is
  checked by browsing the network, and a browse is what makes macOS ask. A
  tool may already have made macOS ask (Speaker's Cast does), so before that
  first press Atrium shows neither granted nor not granted. Request reads the
  answer, with no dialog if macOS already has one; while the dialog is up the
  row reads "Checking…", for up to 30 seconds. macOS has no link to the Local
  Network page either: Open System Settings opens Privacy & Security, and the
  row says to choose Local Network there.
- **System Events automation**: macOS only answers while System Events is
  running, which is most of the time not. Atrium keeps the last allowed or
  not-allowed answer, from a read or from Request, and shows it, saying it
  is from the last time Atrium could check, when it can't check live. It
  reads "can't check" until the first answer, and after a "not asked yet"
  one. Request starts System Events, hidden, and asks; it stays on the row
  while the answer shown is a kept one, so it can be checked live again.

## Releases

Two workflows share the work, the same split as the repository's other
release-please components:

- **`.github/workflows/vitruvian-atrium-release.yaml`** runs release-please over
  conventional commits under `apps/desktop/vitruvian-atrium/`. A `feat` or `fix`
  commit opens a release PR that bumps `CHANGELOG.md`, `Resources/Info.plist`
  and `.release-please-manifest.json`. Merging that PR tags `vitruvian-atrium-vX.Y.Z`
  and creates the GitHub Release.
- **The `vitruvian` delivery unit** (declared in `BUILD`, rendered into the
  generated `.github/workflows/delivery-vitruvian-atrium.yaml`) builds and publishes the DMG on
  the `xcode-27` runner by running `bazel run //apps/desktop/vitruvian-atrium:publish`:
  - on every push to `main` that touches the app, `VitruvianAtrium-beta.dmg` on the
    rolling `vitruvian-atrium-beta-latest` prerelease;
  - on each `vitruvian-atrium-v*` release, `VitruvianAtrium-X.Y.Z.dmg` on that release.

The release PR waits for the beta. `.github/workflows/release-beta-gate.yaml`
enables its auto-merge only once `vitruvian-atrium-beta` has succeeded for the code
the release would tag. A failed beta holds the PR with `do-not-automerge` and a
comment; a fix on `main` rebuilds the PR, and the gate releases it when that
beta succeeds. Other components' release PRs still auto-merge on open
(`release-pr-automerge.yaml`).

A release PR already in the merge queue cannot be updated. So when an app change
lands while it is queued, `vitruvian-atrium-release` first takes it out of the queue
(`//tools/ci:release_pr_dequeue`), release-please adds the change, and the gate
queues it again after that change's beta.

`publish` builds the app and hands it to `package_release`, which:

- signs it: with the `VITRUVIAN_SIGNING_CERT_P12` /
  `VITRUVIAN_SIGNING_CERT_PASSWORD` Developer ID when those secrets exist
  (`ci_setup_signing` imports it into a keychain first), ad hoc otherwise;
- notarizes it when the `VITRUVIAN_NOTARY_*` secrets exist (`notarize`);
- packages the DMGs with `make_dmg`: universal, arm64 and x86_64.

All of these are Rust programs in `bazel/src/` with a `bazel run` target of the
same name in `BUILD`. Their tests replay each command the release runs (codesign,
hdiutil, gh, notarytool) against a recording stand-in, so
`bazel test //apps/desktop/vitruvian-atrium:publish_test` and its siblings check the
release without a Mac's keychain or Apple's servers.

To publish a release's DMG again, run `delivery-vitruvian-atrium.yaml` by hand from the release
tag with unit `vitruvian` and environment `production`, or on a Mac, from a
checkout of the tag:

```sh
GRADE=production RELEASE_TAG=vitruvian-atrium-vX.Y.Z bazel run //apps/desktop/vitruvian-atrium:publish
```

Tags before `vitruvian-atrium-v3.7.0` cannot be published this way: earlier ones
predate the `publish` release path, and `vitruvian-atrium-v3.6.0` still staged the app under
`build/`, which is the package's `BUILD` file on macOS. The first release with
a DMG is `vitruvian-atrium-v3.7.0`.

## Build and test

Everything goes through Bazel with the `macos-app` config, which provides
Apple's CC toolchain for linking:

```sh
# The .app bundle (bazel-bin/apps/desktop/vitruvian-atrium/VitruvianAtrium.zip)
bazel build --config=macos-app //apps/desktop/vitruvian-atrium:VitruvianAtrium

# Upstream's unit tests, the app's --selftest, and the fan helper's --selftest
bazel test --config=macos-app //apps/desktop/vitruvian-atrium:unit_tests \
  //apps/desktop/vitruvian-atrium:selftest //apps/desktop/vitruvian-atrium:fan_helper_selftest

# One test group (the names are in Tests/TestGroups.swift)
bazel test --config=macos-app //apps/desktop/vitruvian-atrium:unit_tests --test_arg=--suite=notch
```

To run the app, unzip the bundle and open it:

```sh
ditto -x -k bazel-bin/apps/desktop/vitruvian-atrium/VitruvianAtrium.zip /tmp/vitruvian-atrium
open "/tmp/vitruvian-atrium/Vitruvian Atrium.app"
```

The bundle is signed ad hoc. macOS ties Accessibility and Screen Recording
grants to the exact binary, so they have to be granted again after each rebuild.

To check a surface with a tool that is in none of the app's fixed lists, build
with the sample tool registered. No release build has it:

```sh
bazel build --config=macos-app --define=vitruvian_sample_tool=true //apps/desktop/vitruvian-atrium:VitruvianAtrium
```

A tool that runs as its own program is added in Settings, on the
Extensions page: Add from Folder…, choose the tool's folder, read the
sheet, and agree. The same page lists the Vitruvian catalog's tools. To try it, choose `packages/vitruvian-sdk/samples/hello-python`,
or build the two Swift samples with
`bazel build --config=macos-app //packages/vitruvian-sdk:sample-folders` and
choose one under `bazel-bin/packages/vitruvian-sdk/built/`. To write a tool,
read `packages/vitruvian-sdk/docs/writing-a-tool.md`. There is no development
switch and no build define for it: every build adds a tool the same way. The
tool is a separate program with every permission the app has. The app keeps
a copy in
`~/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/<id>/`,
what the tool saves in `ToolData/<id>/` beside it, and the list of added
tools in `InstalledTools.json` there. That a tool stopped working is said
once on screen, and is in the system log:
`log stream --predicate 'category == "tools"'`.

What to expect:

- The app runs its copy, not your folder. After you change the tool, open
  its row and choose "Update from Folder…": the app asks again and replaces
  the copy. A folder may hold up to 256 MB and 10,000 files.
- When the catalog lists a newer version of a tool you added from a folder,
  under the same id, its row offers "Update from the catalog". The download
  is checked as any install from the catalog is, the sheet says the tool
  moves onto the catalog, and `ToolData/<id>/` is kept. From then on it
  updates from the catalog.
- Remove, in the tool's detail, deletes the copy. It deletes `ToolData/<id>/`
  and the tool's settings only if you pick that button. It first waits up
  to one second for the tool's program to end. If the program is still
  there after it is killed, what it saved is kept. A child process the tool
  started is not waited for.
- If you edit the app's copy by hand, the tool is held back at the next
  launch and listed as changed. Only the manifest file is compared.
- The tool gets the environment the app has, not your shell's. A program
  that starts with `#!/usr/bin/env python3` or `node` needs one on the short
  `PATH` macOS gives an app. The reference tool is such a program.
- A tool that crashes waits before it can run again: one second, doubling
  up to five minutes. After three crashes within a minute it stays stopped
  until you click Start Again on its row, or start the app again.
- Three known limits. A tool that closes its output and keeps running is
  noticed only after three requests go unanswered. A last line with no line
  break is dropped. At quit, after the final kill, the app does not wait to
  see the process gone.

The macOS targets are tagged `manual`, so a Linux `bazel build //...` skips them.
CI builds and tests them in the `vitruvian-desktop-macos` pipeline unit on the
`xcode-27` runner.

### Hand-kept source lists

Upstream's `build.sh` lists by hand which sources go into the unit-test binary,
the fan helper and the Now Playing adapter. `bazel/sources.bzl` is generated
from those lists and from what `Tests/generate_sources.py` emits. After an
upstream sync, or after changing any of those lists, regenerate it:

```sh
bazel run //apps/desktop/vitruvian-atrium:sync_sources
```

`//apps/desktop/vitruvian-atrium:sources_in_sync_test` fails if you forget. It runs on
Linux too.

`build.sh` is kept because upstream's tests read it as text and its lists feed
`bazel/sources.bzl`. It no longer builds the app: it compiles everything as one
module, and the app is now split into modules (see below). Use Bazel.

## Layout

| Path | What |
| --- | --- |
| `Sources/VitruvianAtrium/Core/` | The `VitruvianAtriumCore` module, the whole folder: preferences keys, the feature catalog, localization, strings and the pure `*Support` logic |
| `Sources/VitruvianAtrium/Design/` | The `VitruvianAtriumDesign` module: AppKit and SwiftUI building blocks shared by services and views (panels, backdrops, editors) |
| `Sources/VitruvianAtrium/Services/` | The `VitruvianAtriumServices` module: the singletons that own live system state, and the work behind each feature |
| `Sources/VitruvianAtrium/FanControlKit/` | The `FanControlKit` module: fan-control policy and the SMC temperature model, shared with the fan helper |
| `Sources/VitruvianAtrium/UI/` | The `VitruvianAtriumUI` module: the SwiftUI views and the windows that host them |
| `Sources/VitruvianAtrium/` (rest) | The app: `App/` lifecycle, `Support/` diagnostics, `main.swift` |
| `Sources/FanControlHelper/` | Privileged launchd helper for fan control |
| `Sources/NowPlayingAdapter/` | Dylib that `/usr/bin/perl` loads to read Now Playing |
| `Sources/HIDEventSystem/`, `Sources/VMStatisticsCompat/` | C module maps for private or compat headers |
| `Tests/` | Upstream's custom test runner, `generate_sources.py` extractor and fixtures |
| `Resources/` | Info.plist, entitlements, launchd plist, localized InfoPlist strings, brand masters, GIFs and images |
| `Tools/` | Icon and DMG background generators, `uninstall.sh`, and the by-hand and fixture tools |
| `bazel/` | Build glue: generated source lists, the Rust build, test and release tools (`bazel/src/`) |

Architecture review notes and the planned refactor are tracked in the PRs that
follow the import.

## Interface
- `[build.sh:script entrypoint]`
- Subdirectory: [Sources](./Sources/README.md)
- Subdirectory: [Tools](./Tools/README.md)
- Subdirectory: [bazel](./bazel/README.md)
- Subdirectory: [upstream](./upstream/README.md)

## Invariants
- [build.sh:224]: `# cfprefsd can recreate an emptied domain after the first removal. Require`

## Side Effects
- [build.sh:246]: `# Standalone automated tests: pure contracts plus isolated disk, subprocess,`

## Verification
- Run: `bazel test //apps/desktop/vitruvian-atrium/...`
