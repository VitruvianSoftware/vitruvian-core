# vrelay macOS permissions up front: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** vrelay runs as the app "Vitruvian Desktop Relay". You set up its macOS
permissions once, from the terminal. vrelay always shows their state, and it
explains a blocked call.

**Architecture:**
- A release adds a signed `Vitruvian Desktop Relay.app`. Its executable is the bare
  `vrelay`, which the release keeps for old updaters. The installer lays out
  the bundle, makes `~/.local/share/vrelay/vrelay` a link into it, and points
  both LaunchAgents at the bundle.
- The running agent reads its own permissions without prompting
  (`TCCAccessPreflight`, and `AEDeterminePermissionToAutomateTarget` for
  System Events) and writes them into `status.json`.
- `vrelay permissions` asks for permissions through a request file that the
  agent acts on, so every dialog names Vitruvian Desktop Relay.

**Tech Stack:** Rust (the connector crate and the `scripts` crate), raw macOS
FFI through `libc` and `extern "C"`, Bazel (`rules_rust`), launchd and
codesign.

**Spec:** `docs/superpowers/specs/2026-12-11-vrelay-macos-permissions-design.md`

All paths below are relative to `apps/suites/vitruvian-relay/connector/`
unless they start with `docs/` or `.github/`.

## Global constraints

- Bundle file name: `Vitruvian Desktop Relay.app`. `CFBundleIdentifier`:
  `dev.vitruvian.vrelay`. `CFBundleExecutable`: `vrelay`. `CFBundleName` and
  `CFBundleDisplayName`: `Vitruvian Desktop Relay`. `LSUIElement`: true.
  `CFBundlePackageType`: `APPL`. `LSMinimumSystemVersion`: `14.0`.
- Installed layout:
  - `~/.local/share/vrelay/Vitruvian Desktop Relay.app` is the bundle.
  - `~/.local/share/vrelay/vrelay` is a **relative** link to
    `Vitruvian Desktop Relay.app/Contents/MacOS/vrelay`.
  - Nothing else under `~/.local/share/vrelay` moves.
- Both LaunchAgents set `ProgramArguments[0]` to the bundle's executable
  (absolute path) and `AssociatedBundleIdentifiers` to
  `<array><string>dev.vitruvian.vrelay</string></array>`.
- The release tarball keeps a top-level plain-file, Developer ID signed
  `vrelay` beside `Vitruvian Desktop Relay.app/`. Releases up to 0.1.5 update through
  it.
- Usage strings: every one is
  `A program that an AI app runs on this Mac through Vitruvian Desktop Relay wants to <X>. Vitruvian Desktop Relay does not do this by itself.`
  The keys and their `<X>`:

| Key | `<X>` |
|---|---|
| NSDesktopFolderUsageDescription | open files in your Desktop folder |
| NSDocumentsFolderUsageDescription | open files in your Documents folder |
| NSDownloadsFolderUsageDescription | open files in your Downloads folder |
| NSRemovableVolumesUsageDescription | open files on removable drives |
| NSNetworkVolumesUsageDescription | open files on network drives |
| NSAppleEventsUsageDescription | control other apps with AppleScript |
| NSCameraUsageDescription | use your camera |
| NSMicrophoneUsageDescription | use your microphone |
| NSContactsUsageDescription | read your contacts |
| NSCalendarsUsageDescription | read your calendars |
| NSCalendarsFullAccessUsageDescription | read and change your calendars |
| NSCalendarsWriteOnlyAccessUsageDescription | add events to your calendars |
| NSRemindersUsageDescription | read your reminders |
| NSRemindersFullAccessUsageDescription | read and change your reminders |
| NSPhotoLibraryUsageDescription | use your photo library |
| NSLocationUsageDescription | know your location |
| NSLocationWhenInUseUsageDescription | know your location |
| NSBluetoothAlwaysUsageDescription | use Bluetooth |
| NSLocalNetworkUsageDescription | find and connect to devices on your local network |
| NSAudioCaptureUsageDescription | record your system's audio |

- Permission keys, which are also the JSON keys: `full_disk_access`,
  `desktop`, `documents`, `downloads`, `applescript`, `accessibility`,
  `screen_recording`. State strings: `allowed`, `not_allowed`, `not_asked`,
  `unknown`.
- Reading `TCCAccessPreflight` codes: 0 is allowed, 1 is not allowed, 2 is not
  asked. Anything else, or a failure to load or find the symbol, is unknown.
  Load it with `dlopen("/System/Library/PrivateFrameworks/TCC.framework/TCC")`.
- Reading `AEDeterminePermissionToAutomateTarget` for `com.apple.systemevents`:
  0 is allowed, -1743 is not allowed, -1744 is not asked. Anything else
  (-600, System Events not running, among others) is unknown.
- Settings links all start with `x-apple.systempreferences:com.apple.preference.security?`:
  - `Privacy_AllFiles`: Full Disk Access.
  - `Privacy_FilesAndFolders`: Desktop, Documents and Downloads.
  - `Privacy_Automation`: AppleScript.
  - `Privacy_Accessibility`: Accessibility.
  - `Privacy_ScreenCapture`: Screen Recording.
- No new crate dependencies. Use `libc` and raw `extern "C"` FFI. Code that is
  macOS-only sits behind `#[cfg(target_os = "macos")]`, and the crate still
  builds and tests on Linux, where the CI unit runs.
- Remote calls must never be able to ask for a permission. Only the terminal
  command `vrelay permissions` (and the `login` offer) writes the request file.
  No MCP tool and no relay tool is added for it.
- Use repo commands only:
  - test: `bazel test //apps/suites/vitruvian-relay/connector/...`
  - commit, from the worktree root: `bazel run //tools/git:commit -- --agent wren -m "<msg>" <paths>`
  - format: `bazel run //tools/format`
  - No raw `git commit` or `cargo test`.

## Review focus

1. **Upgrading from 0.1.5 through the old auto-updater.** The old updater runs
   the new `install --from`. The result must be the bundle and the link, with
   the agent running from the bundle and still signed in. Tested in Task 2
   (the old checks accept the tarball) and Task 3 (upgrade from a regular-file
   layout).
2. **The space in "Vitruvian Desktop Relay.app".** It goes into a plist (XML), the
   one-off launchd `/bin/sh` wrapper (`desktop.rs`) and agent configs. It must
   stay one argument everywhere. Tested in Task 3.
3. **`vrelay status` or `vrelay permissions` with no running agent, or a stale
   `status.json`.** It must say so plainly, and never report a guessed state.
   Tested in Tasks 4 and 5.
4. **The person clicks Don't Allow, or never answers.** The 120-second wait
   ends and the command prints the real states, without hanging. Tested in
   Task 5.
5. **A rollback after the link was made.** The previous layout must be back,
   either a regular-file `vrelay` or the older bundle, with the old agent
   running. Tested in Task 3.

---

### Task 1: The bundle: Info.plist, icon, assembly

**Files:**
- Create: `scripts/macos/Info.plist.in` (the `@VERSION@` placeholder appears
  twice: `CFBundleShortVersionString` and `CFBundleVersion`)
- Create: `scripts/macos/AppIcon.icns`, made once from
  `../marketing/mark.jpg` (1024×1024) with `sips` and `iconutil`. Commit the
  `.icns`.
- Create: `scripts/src/bundle.rs`, exported from `scripts/src/lib.rs`
- Modify: `scripts/BUILD`, so the `.in` and `.icns` are `compile_data`/`data`
  for `include_str!`/`include_bytes!`
- Test: `scripts/src/bundle_tests.rs`

**Interfaces:**
- Produces:
  - `pub const APP_NAME: &str = "Vitruvian Desktop Relay.app";`
  - `pub const BUNDLE_ID: &str = "dev.vitruvian.vrelay";`
  - `pub const USAGE: &[(&str, &str)]`, the 20 (key, `<X>`) pairs above.
  - `pub fn render_info_plist(version: &str) -> String`
  - `pub fn app_executable(app: &Path) -> PathBuf`, returning
    `app/Contents/MacOS/vrelay`.
  - `pub fn assemble_app(dir: &Path, vrelay: &Path, version: &str) -> Result<PathBuf, String>`.
    It creates `dir/Vitruvian Desktop Relay.app` with `Contents/MacOS/vrelay` (copied,
    mode 0755), `Contents/Info.plist`, `Contents/PkgInfo` (`APPL????`) and
    `Contents/Resources/AppIcon.icns`, and returns the app path. It refuses if
    the app already exists.

- [ ] **Step 1: Write the failing tests** in `bundle_tests.rs`:
  - `info_plist_has_identity`: the rendered plist contains the global
    constraint values for `CFBundleIdentifier`, `CFBundleExecutable`,
    `CFBundleName`, `CFBundleDisplayName`, `LSUIElement` (`<true/>`),
    `CFBundlePackageType`, `LSMinimumSystemVersion` and
    `CFBundleIconFile`=`AppIcon`.
  - `info_plist_has_every_usage_string`: for each `USAGE` pair, the plist
    contains `<key>{k}</key>` followed by the exact sentence from the global
    constraints.
  - `version_is_substituted`: `render_info_plist("0.2.0")` contains
    `<string>0.2.0</string>` twice and no `@VERSION@`.
  - `assemble_app_lays_out_bundle`: in a temp dir, check every path, that the
    executable is 0755 with the same bytes as the input, `PkgInfo`=`APPL????`,
    and that `app_executable` is right.
  - `assemble_app_refuses_existing`: a second call fails.
- [ ] **Step 2: Run** `bazel test //apps/suites/vitruvian-relay/connector/scripts/...`. Expect FAIL (no `bundle` module).
- [ ] **Step 3: Implement** `bundle.rs` and the two files. Make the icon with
  `sips -z` at 16, 32, 128, 256 and 512 (plus @2x) into `AppIcon.iconset`,
  then `iconutil -c icns`.
- [ ] **Step 4: Run** the tests. Expect PASS. Also run `plutil -lint` on a rendered plist
  written to a temp file (on the Mac). Expect `OK`.
- [ ] **Step 5: Commit** with the message `feat(vrelay): define the Vitruvian Desktop Relay app bundle`.

### Task 2: Release package and payload v3

**Files:**
- Modify: `scripts/src/package.rs`. `assemble` adds the app beside
  `vrelay`, `sign_app` is new, and `seal_and_sign` gets the new order.
- Modify: `scripts/src/payload.rs`. The slot goes to v3, and `Expected.app`
  is new.
- Modify: `src/update.rs`. `check_unpacked` now also requires
  `Vitruvian Desktop Relay.app` to be a directory.
- Test: `scripts/src/package_tests.rs`, `scripts/src/payload_tests.rs`,
  `scripts/src/package_tarball_test.rs`, `src/update_tests.rs`

**Interfaces:**
- Consumes: `bundle::{assemble_app, APP_NAME, app_executable}` (Task 1).
- Produces:
  - `pub fn sign_app(tools: &Tools, folder: &Path, backoff: Duration) -> Result<String>`
    runs `codesign --force --strip-disallowed-xattrs --options runtime --timestamp --sign <sha1> "<folder>/Vitruvian Desktop Relay.app"`,
    then `--verify --strict`, with the same 3-try retry as `sign_vrelay`.
  - `Expected { node_modules, plugin, vrelay, app: String }`, where `app` is
    the `tree_hash` of `Vitruvian Desktop Relay.app`. The slot magic is
    `VRELAY-PAYLOAD-SLOT:v3:` with four 64-hex fields. `parse_slot` accepts v3
    only, and `SLOT_LEN` grows to fit.
- Signing order in `seal_and_sign`:
  1. `sign_vrelay`
  2. `sign_app`
  3. `payload::seal`
  4. `sign_install`
  - Unsigned packages ad hoc sign the app (`resign_ad_hoc` on the bundle).

- [ ] **Step 1: Write the failing tests:**
  - `payload_v3_round_trip`: patch the slot, parse it back, and get the four
    hashes.
  - `payload_detects_changed_app_byte`: flip one byte in
    `Contents/Info.plist`, and `verify` errors naming the app.
  - `assemble_places_app_and_bare_vrelay`: the folder holds `vrelay` (a plain
    file), `Vitruvian Desktop Relay.app/Contents/MacOS/vrelay` with the same bytes
    before signing, `install`, both plists, `node_modules`, `plugin`.
  - `new_release_passes_old_updater_checks`: on an assembled and packed
    tarball, `vitruvian_relay_connector::tarcheck::inspect_file` accepts it.
    After unpacking, today's `update::check_unpacked` logic from v0.1.5 also
    accepts it. Copy that function's v0.1.5 body into the test as
    `check_unpacked_v015` to pin it; it lives at
    `src/update.rs:712-744` at base.
  - `check_unpacked_requires_app`: a folder without the app is refused with
    `"Vitruvian Desktop Relay.app is missing"`.
  - `package_tarball_test`: extend the expected entry list with the app's
    files.
- [ ] **Step 2: Run** `bazel test //apps/suites/vitruvian-relay/connector/...`. Expect FAIL.
- [ ] **Step 3: Implement** the changes in the files listed.
- [ ] **Step 4: Run** the tests. Expect PASS. On the Mac, run
  `bazel run -c opt //apps/suites/vitruvian-relay/connector/scripts:package -- --out <tmp> --sign --expect-version <current>`.
  Expect `codesign --verify --strict --deep "<tmp>/vrelay-<v>/Vitruvian Desktop Relay.app"` to exit 0, and
  `codesign -dvv` on it to show `Identifier=dev.vitruvian.vrelay` and
  `Format=app bundle`.
- [ ] **Step 5: Commit** with the message `feat(vrelay): ship the app bundle in releases`.

### Task 3: Install, upgrade, rollback

**Files:**
- Modify: `scripts/src/lib.rs`:
  - `Paths` gains `app` and `app_bin`.
  - `Inputs` gains `app: Option<PathBuf>`.
  - `prepare`, `verify_prebuilt`, `finish`, `roll_back` and `uninstall_with`
    change.
  - The runfiles path assembles the app with `assemble_app` and signs it,
    as it signs `vrelay` today.
- Modify: `scripts/com.vitruvian.vrelay.plist`,
  `scripts/com.vitruvian.vrelay.update.plist`: add
  `AssociatedBundleIdentifiers`.
- Modify: `src/desktop.rs`, only if the `/bin/sh` wrapper does not already
  quote the executable path.
- Test: `scripts/src/tests.rs`, `src/desktop_tests.rs`

**Interfaces:**
- Consumes: Task 1 and Task 2 (`sign_app`, `Expected.app`).
- Produces:
  - `Paths.app` = `share/Vitruvian Desktop Relay.app`.
  - `Paths.app_bin` = `app_executable(&app)`.
  - `Paths.bin` keeps its path. After an install it is a link with the target
    `Vitruvian Desktop Relay.app/Contents/MacOS/vrelay`.
  - Plists get `__BIN__` = `app_bin`.
  - `agents install --command` still gets `Paths.bin`.
- Staging: `Vitruvian Desktop Relay.app.new`.
- `finish` order:
  1. Move the current `app` to `Vitruvian Desktop Relay.app.old`, if any, and the
     current `bin` to `vrelay.old` (a file or a link).
  2. Rename the new app in.
  3. Create the link.
  4. Move the plists, write `bridge.json`, enable, bootstrap.
- `roll_back` restores both `.old` entries exactly as they were.
- `install --from` verifies the app with
  `codesign --verify --strict -R=<developer_id_requirement(team)>` and the
  same Team ID as `vrelay`, before it copies anything.

- [ ] **Step 1: Write the failing tests** in `scripts/src/tests.rs`, using
  the existing fake tools and a temp HOME:
  - `install_lays_out_app_and_link`: the app is a directory, `bin` is a
    symlink whose `read_link` equals
    `Path::new("Vitruvian Desktop Relay.app/Contents/MacOS/vrelay")`, and
    `canonicalize(bin) == canonicalize(app_bin)`.
  - `plists_run_the_bundle`: both rendered plists have `ProgramArguments`
    first string = `app_bin`, XML-escaped, with the space intact. They also
    contain `<key>AssociatedBundleIdentifiers</key><array><string>dev.vitruvian.vrelay</string></array>`.
  - `upgrade_from_regular_file_layout`: pre-create the 0.1.5 layout, with
    `bin` a regular file and no app. After the install, the new layout is in
    place and there are no `.old` leftovers.
  - `rollback_restores_regular_file_layout`: make `bootstrap` fail with the
    fake. `bin` is a regular file again with its old bytes, the app is gone,
    and the old plist is restored.
  - `rollback_restores_previous_app`: the same, starting from an older app
    and link layout.
  - `from_release_requires_signed_app`: a release dir whose app fails the
    fake `codesign -R` is refused before anything is copied.
  - `uninstall_removes_app_and_link`.
  - In `desktop_tests.rs`, `one_off_wrapper_quotes_path_with_space`: the
    wrapper for `/tmp/x/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay` runs that
    path as a single argument. Assert on the rendered script and execute it
    with a fake binary.
- [ ] **Step 2: Run** the tests. Expect FAIL.
- [ ] **Step 3: Implement** the changes in the files listed.
- [ ] **Step 4: Run** `bazel test //apps/suites/vitruvian-relay/connector/...`. Expect PASS.
- [ ] **Step 5: Commit** with the message `feat(vrelay): install vrelay as Vitruvian Desktop Relay.app`.

### Task 4: Reading permission state

**Shared crate (ruling 2026-12-11).** Remote's Mac agent needs the same macOS
calls, so they go in `packages/macos-permissions/rust/`, the
`macos_permissions` crate (`rust_library`, deps `libc` and `serde_json` from
`@crates`). This session owns `rust/**` only. The other session owns the
package's top-level `README.md`, `catalog-info.yaml` and `swift/`; if this PR
lands first, add only `rust/README.md`.

The crate exposes:
- `enum Service { FullDiskAccess, DesktopFolder, DocumentsFolder, DownloadsFolder, Accessibility, ScreenCapture, Microphone, Camera }`
  with `tcc_name()`.
- `enum State { Allowed, NotAllowed, NotAsked, Unknown }`, with
  `key()`/`parse()` and the global strings.
- `preflight(Service) -> State`, with the fallbacks below.
- `automation(target_bundle_id: &str) -> State`.
- `responsible_path() -> Option<PathBuf>`.
- `request_automation(bundle_id)`, `request_accessibility()` and
  `request_screen_capture()`.
- `Report { checked_at: u64, responsible: Option<String>, items: BTreeMap<String, State> }`
  with `to_json()`/`from_json()`.

On other platforms every call returns `Unknown` or `None`.

vrelay's `privacy.rs` keeps the vrelay-specific parts: the service list and
keys, labels, the `Probe` trait (the system implementation calls the crate),
`render`, the request file and the hints. The crate's own unit tests cover the
code mapping (0/1/2 and AE codes). `SystemProbe` and `SystemAsker` in Task 5
call the crate rather than FFI of their own.

**Files:**
- Create: `src/privacy.rs`, `src/privacy_tests.rs`, and add `pub mod privacy`
  to `src/lib.rs`.
- Modify: `src/link.rs`:
  - The `Status` JSON gains `"permissions"`.
  - It is computed at start, on every SIGHUP, and on its own 60-second tick.
  - The check runs on a blocking thread and is never on the link loop.
- Modify: `src/status.rs` (new reader); `src/main.rs` (`cmd_status` prints
  it); `src/mcp.rs` (the `status` tool prints it).
- Modify: `BUILD`, if new files need listing.

**Interfaces:**
- Produces, in `privacy.rs`:
  - `pub enum Service { FullDiskAccess, Desktop, Documents, Downloads, AppleScript, Accessibility, ScreenRecording }`
    and `pub const ALL: [Service; 7]`, in that order.
  - `impl Service`:
    - `pub fn key(self) -> &'static str`, the global keys.
    - `pub fn label(self) -> &'static str`: `Full Disk Access`,
      `Desktop folder`, `Documents folder`, `Downloads folder`,
      `Control other apps (AppleScript)`, `Accessibility (keys and clicks)`,
      `Screen Recording`.
    - `pub fn tcc_service(self) -> Option<&'static str>`:
      `kTCCServiceSystemPolicyAllFiles`,
      `kTCCServiceSystemPolicyDesktopFolder`,
      `kTCCServiceSystemPolicyDocumentsFolder`,
      `kTCCServiceSystemPolicyDownloadsFolder`, `None` for AppleScript,
      `kTCCServiceAccessibility`, `kTCCServiceScreenCapture`.
    - `pub fn settings_url(self) -> String`.
  - `pub enum State { Allowed, NotAllowed, NotAsked, Unknown }` with
    `pub fn key(self) -> &'static str` and
    `pub fn parse(s: &str) -> State`.
  - `pub fn state_from_preflight(code: Option<i32>) -> State` and
    `pub fn state_from_ae(code: i32) -> State`.
  - `pub trait Probe { fn preflight(&self, tcc_service: &str) -> Option<i32>; fn applescript(&self) -> State; fn responsible(&self) -> Option<String>; }`
  - `#[cfg(target_os = "macos")] pub struct SystemProbe;`:
    - `preflight` uses `dlopen` and `dlsym("TCCAccessPreflight")`, called with
      `NULL` options, on CFStrings from `CFStringCreateWithCString`.
    - `applescript` builds an `AEDesc` of type `typeApplicationBundleID` for
      `com.apple.systemevents` and calls
      `AEDeterminePermissionToAutomateTarget(&desc, typeWildCard, typeWildCard, false)`.
    - `responsible` uses `responsibility_get_pid_responsible_for_pid(getpid())`
      then `proc_pidpath`.
    - The fallbacks when `preflight` is `None`: `AXIsProcessTrusted` for
      Accessibility, `CGPreflightScreenCaptureAccess` for Screen Recording.
      Each maps true→Allowed and false→Unknown.
  - `pub struct Report { pub checked_at: u64, pub responsible: Option<String>, pub items: Vec<(Service, State)> }`
    with `pub fn to_json(&self) -> serde_json::Value`, shaped
    `{"checked_at":…,"responsible":…,"items":{"desktop":"allowed",…}}`, and
    `pub fn from_json(v: &serde_json::Value) -> Option<Report>`.
  - `pub fn report(probe: &dyn Probe, now: u64) -> Report`.
  - `pub fn render(r: &Report) -> String`. Its first line is
    `Permissions (checked as <app name from responsible path, or "unknown">):`,
    followed by one line per item, `  <label>: <allowed|not allowed|not asked yet|unknown>`.
    If every folder item is `NotAsked`, it ends with
    `  Not set up yet: run ~/.local/share/vrelay/vrelay permissions on this Mac.`
- Produces, in `status.rs`:
  `pub fn permissions(dir: &Path, now: u64) -> Option<privacy::Report>`,
  `None` when `status.json` is missing or stale, using the existing freshness
  rule.
- When there is no report, `vrelay status` and MCP `status` print
  `Permissions: not known (vrelay is not running, or is older than this version).`

- [ ] **Step 1: Write the failing tests** in `privacy_tests.rs`:
  - `preflight_codes`: `Some(0)`→Allowed, `Some(1)`→NotAllowed,
    `Some(2)`→NotAsked, `Some(7)`→Unknown, `None`→Unknown.
  - `ae_codes`: 0, -1743, -1744, -600.
  - `report_uses_probe` with a fake probe.
  - `json_round_trip`.
  - `render_exact`: the full expected text for a fixed report.
  - `render_not_set_up_hint`.
  - `unknown_never_guessed`: when the probe returns `None` everywhere, every
    item is Unknown.

  In `status` tests: `permissions_none_when_stale`,
  `permissions_read_when_fresh`.

  `#[cfg(target_os = "macos")] system_probe_reads_every_service`: every
  service's state is not a panic, and `responsible` is `Some`.
- [ ] **Step 2: Run** the tests. Expect FAIL.
- [ ] **Step 3: Implement** the changes in the files listed.
- [ ] **Step 4: Run** the tests. Expect PASS on the Mac, including the macOS-only
  one, and on the Linux unit (`bazel test` again with
  `--platforms` is not needed: CI covers it, but run
  `bazel build //apps/suites/vitruvian-relay/connector/...` locally).
- [ ] **Step 5: Commit** with the message `feat(vrelay): show macOS permission state in status`.

### Task 5: `vrelay permissions` and the agent's request handler

**Files:**
- Create: `src/permissions.rs` (the CLI flow and request file),
  `src/permissions_tests.rs`
- Modify: `src/privacy.rs`. Add the `Asker` trait, `SystemAsker`, and
  `act_on_request`.
- Modify: `src/link.rs` or `src/main.rs`, wherever SIGHUP is handled. On
  SIGHUP and on the 60-second tick, look for the request, act on it on a
  blocking thread, then refresh `"permissions"`.
- Modify: `src/main.rs`. Add `Some("permissions") => cmd_permissions(&cfg)`.
  At the end of a successful `cmd_login`, when stdin is a TTY, ask
  `Set up macOS permissions now? [Y/n] ` and run it.
- Modify: `scripts/src/lib.rs`. At the end of a non-updating install, print
  `Next: run ~/.local/share/vrelay/vrelay permissions to set up macOS permissions.`

**Interfaces:**
- Request file: `<state dir>/permission-request.json`, holding
  `{"created_at": u64, "items": ["desktop", …]}`.
  - Items are `Service::key` values. There are no paths.
  - It is written 0600 through a temp file and a rename.
  - The agent ignores and deletes a request older than 300 seconds, and
    ignores unknown keys.
  - `full_disk_access` is never put in a request.
- `pub fn write_request(dir: &Path, items: &[privacy::Service], now: u64) -> Result<()>`
  and `pub fn take_request(dir: &Path, now: u64) -> Option<Vec<privacy::Service>>`,
  which reads and deletes the file.
- `pub trait Asker { fn list_folder(&self, path: &Path); fn ask_applescript(&self); fn ask_accessibility(&self); fn ask_screen_recording(&self); }`
  - `SystemAsker` uses `std::fs::read_dir` (the result is ignored),
    `AEDeterminePermissionToAutomateTarget(…, true)`,
    `AXIsProcessTrustedWithOptions` with `kAXTrustedCheckOptionPrompt`=true,
    and `CGRequestScreenCaptureAccess`.
- `pub fn act_on_request(items: &[privacy::Service], home: &Path, asker: &dyn Asker)`.
  Folders map to `home/Desktop`, `home/Documents` and `home/Downloads` only.
- `pub trait Opener { fn open_url(&self, url: &str); fn reveal(&self, path: &Path); }`
  - `SystemOpener` runs `/usr/bin/open <url>` and `/usr/bin/open -R <path>`.
- `pub fn run(cfg: &Config, interactive: bool, input: &mut dyn BufRead, out: &mut dyn Write, opener: &dyn Opener, now: &dyn Fn() -> u64, sleep: &dyn Fn(Duration)) -> Result<()>`. The flow:
  1. No fresh agent (`status::agent_pid` is `None`): return
     `Err("vrelay is not running on this Mac. Run the install again, then try once more.")`.
  2. Print `privacy::render`.
  3. If not interactive, print
     `Run this in a terminal on the Mac to set them up.` and return.
  4. Recommended: folders inside `allowed_folders` (from the rules) whose
     state is NotAsked. Print
     `macOS will now ask about: <labels>. Click Allow for each one you want remote calls to reach. Continue? [Y/n] `.
  5. Optional, one at a time, for items not Allowed. Print the line below,
     then `[y/N]`:
     - AppleScript: `Let remote calls control other apps with AppleScript?`
     - Accessibility: `Let remote calls press keys and click for you? This also lets them read what apps show.`
     - Screen Recording: `Let remote calls see your screen?`
     - Full Disk Access:
       `Give remote calls Full Disk Access? This reaches everything, including Mail, Messages and other apps' data. Most people should say no.`
       On a yes it calls `opener.open_url(FullDiskAccess.settings_url())`
       and `opener.reveal(app)`, then prints
       `Click + below the list in System Settings, then drag Vitruvian Desktop Relay from the Finder window into it.`
  6. If anything was chosen (other than Full Disk Access): `write_request`,
     `status::nudge_agent`, then poll `status::permissions` every second for
     up to 120 seconds, until every requested item has left NotAsked. Print
     the final `render`. On timeout, print
     `Some questions weren't answered. Run vrelay permissions again any time.`
- Not exposed through `vrelay mcp`.

- [ ] **Step 1: Write the failing tests** in `permissions_tests.rs`:
  - `request_round_trip_and_delete`.
  - `request_expires`: a request older than 300 s gives `None`, and the file
    is gone.
  - `request_never_has_paths`: the file's JSON items are a subset of the
    keys.
  - `act_on_request_maps_fixed_folders`: a fake asker records exactly
    `home/Desktop` etc.
  - `act_on_request_ignores_unknown`.
  - `no_agent_is_an_error`: the exact text above.
  - `non_interactive_never_asks`: input is unread and no request is written.
  - `recommended_only_inside_allowed_folders`: with
    `allowed_folders = ["~/Documents"]`, only Documents is offered.
  - `full_disk_access_opens_settings_and_reveals`: the fake opener records
    the URL and the app path, and no request item is `full_disk_access`.
  - `waits_then_reports_timeout`: fake clock and status, unanswered for
    121 s, prints the timeout line and returns Ok.
  - `stops_waiting_when_answered`: the status flips to Allowed at t=3, and
    the poll count is 3 or fewer.
  - `mcp_has_no_permission_tool`: `vrelay mcp`'s tool list (from `mcp.rs`)
    has no tool whose name contains `permission`.
- [ ] **Step 2: Run** the tests. Expect FAIL.
- [ ] **Step 3: Implement** the changes in the files listed.
- [ ] **Step 4: Run** `bazel test //apps/suites/vitruvian-relay/connector/...`. Expect PASS.
- [ ] **Step 5: Commit** with the message `feat(vrelay): add vrelay permissions to set up macOS permissions`.

### Task 6: Explain a blocked call

**Files:**
- Modify: `src/privacy.rs`. Add `blocked_hint`.
- Modify: `src/link.rs`. Where a tool's `CallResult` text is built, append
  the hint when it returns `Some`.
- Test: `src/privacy_tests.rs`

**Interfaces:**
- `pub fn blocked_hint(tool: &str, args: &serde_json::Value, text: &str, report: Option<&Report>, home: &Path) -> Option<String>`
  - It fires only when `text` contains `Operation not permitted` or `EPERM`,
    and when the matched service's state in `report` is not Allowed (or there
    is no report).
  - It picks the service in this order:
    1. A string arg `path`, `source`, `destination` or `directory` under
       `home/Desktop`, `home/Documents` or `home/Downloads`: that folder.
    2. Else, a string arg `command` containing `osascript`: AppleScript.
    3. Containing `screencapture`: Screen Recording.
    4. Else, Full Disk Access.
  - It returns
    `\n\nmacOS blocked this on the Mac. To allow it: System Settings → Privacy & Security → <pane> → Vitruvian Desktop Relay, or run vrelay permissions on the Mac.`
    The panes are `Files & Folders` for folders, `Automation` for
    AppleScript, `Screen & System Audio Recording` for Screen Recording, and
    `Full Disk Access` for the rest.

- [ ] **Step 1: Write the failing tests:**
  - `hint_for_desktop_path`.
  - `hint_for_osascript`.
  - `hint_for_screencapture`.
  - `hint_falls_back_to_full_disk`.
  - `no_hint_when_allowed`.
  - `no_hint_without_eperm`.
  - `hint_appended_once`: a text that already ends with the hint gets
    nothing more.
- [ ] **Step 2: Run** the tests. Expect FAIL.
- [ ] **Step 3: Implement** the changes in the files listed.
- [ ] **Step 4: Run** the tests. Expect PASS.
- [ ] **Step 5: Commit** with the message `feat(vrelay): say which macOS switch a blocked call needs`.

### Task 7: Docs

**Files:**
- Modify: `README.md`:
  - The "macOS permissions" section: the app name, `vrelay permissions`, the
    Permissions block in status, and the one-time re-ask after the upgrade.
  - The Commands table gains a `vrelay permissions` row.
  - The Files table gains the app bundle and the link.
- Modify: `plugin/skills/vrelay-setup/SKILL.md`. Point at `vrelay permissions`.
- Modify: `../ARCHITECTURE.md`. One line under "who decides what" or the step
  list, saying permissions are asked during setup.

- [ ] **Step 1: Edit** the docs. Plain English, short sentences. Each claim
  must match Tasks 1–6.
- [ ] **Step 2: Run**
  `bazel test //apps/suites/vitruvian-relay/connector/...` (some tests read
  the README anchors) and `bazel run //tools/format`.
- [ ] **Step 3: Commit** with the message `docs(vrelay): document vrelay permissions and the app bundle`.

### Task 8 (separate PR, protected path): notarize the app

> **Ruling (final review, 2026-12-11): do not staple.** `package` seals the
> app's tree hash into the signed `install`, so stapling it afterwards (which
> adds `Contents/CodeResources`) would make every `install --from` fail its
> hash check. Notarize the zipped app and verify the result, but don't run
> `stapler`. Releases are fetched with `curl`, so they carry no quarantine
> flag and macOS never looks for a stapled ticket. The same PR also adds the
> Cargo path dependency on `packages/macos-permissions/rust`, the relay
> Dockerfile `COPY`, and the `macospermissions` named context in
> `vitruvian-relay-image.yaml`. It also corrects the README's notarization
> line.

**Files:**
- Modify: `.github/workflows/vitruvian-relay-connector-release.yaml`. In
  "Notarise vrelay and install":
  1. Also `ditto -c -k --keepParent "Vitruvian Desktop Relay.app"`.
  2. Submit it with `notarytool --wait`.
  3. `xcrun stapler staple` the app before `pack`.
  4. Verify it with `codesign --verify --strict --deep -R="$requirement"`.
- Modify: `scripts/src/workflow_tests.rs` to pin the new lines.

- [ ] **Step 1: Write the failing pin test** `notarise_step_staples_app`.
- [ ] **Step 2: Edit** the workflow, then lint it with `bazel run //tools/ci:actionlint`.
- [ ] **Step 3: Run** the tests. Expect PASS.
- [ ] **Step 4: Commit**, then open the PR saying it needs James's approval
  (`.github/workflows/**` is protected).

## After the tasks

1. Get a whole-branch review on the PR for Tasks 1–7.
2. Do a live check on James's Mac:
   1. `bazel run //apps/suites/vitruvian-relay/connector/scripts:install`.
   2. `~/.local/share/vrelay/vrelay status` shows "Signed in", the link
      connected, and a Permissions block "checked as Vitruvian Desktop Relay".
   3. `launchctl print gui/$(id -u)/com.vitruvian.vrelay` shows the program
      inside the bundle.
   4. `log show` for TCC after a `vrelay permissions` run names
      `dev.vitruvian.vrelay`.
   5. James clicks the dialogs himself.
3. Scout review, `pr-enqueue`, `watch-pr`, `pipeline-status`.
