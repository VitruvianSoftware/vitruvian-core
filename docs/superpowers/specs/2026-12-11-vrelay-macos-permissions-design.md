---
status: draft
date: 2026-12-11
---

# vrelay: macOS permissions up front

## Why

A remote call that touches a protected folder, or drives another app, makes
macOS show a dialog on the Mac, and the call waits for it. On 2026-12-10 James
had to approve "access your Desktop folder" and "control System Events" while
calls were waiting. With nobody at the Mac, the call fails after at most 90
seconds (`CALL_BUDGET_SECS`). People should meet these questions once, while
setting vrelay up and sitting at the Mac, and be able to see at any time what
vrelay has been allowed to do.

## What a person sees

1. The install and `vrelay login` end by asking "Set up macOS permissions
   now?". Yes runs `vrelay permissions` (also runnable on its own at any time).
2. `vrelay permissions` lists each permission with one plain line on what it
   lets remote calls do, and its state: allowed, not allowed, or not asked yet.
3. **Recommended** (asked now if not decided): Desktop, Documents and Downloads,
   only those inside `allowed_folders`. vrelay touches each folder from the
   running agent, so macOS shows its dialog now, naming **Vitruvian Desktop Relay**.
4. **Optional**, each asked yes/no with its risk in one line:
   - control other apps with AppleScript (System Events),
   - Accessibility (press keys, click),
   - Screen Recording (see the screen),
   - Full Disk Access (everything, including Mail, Messages and other apps'
     data). macOS has no dialog for this one, so vrelay opens the right
     Settings page and shows Vitruvian Desktop Relay in Finder to drag into the list.
5. The command waits for the answers and prints the final states.
6. `vrelay status` and the MCP `status` tool gain a **Permissions** block.
   Reading it never makes macOS ask anything.
7. When a remote call still fails because macOS blocked it, the result Claude
   gets says which switch to turn on, instead of a bare "Operation not
   permitted".

Dialogs and System Settings show **Vitruvian Desktop Relay** with an icon, not
`vrelay`.

## How it works

### The app bundle

vrelay ships inside `Vitruvian Desktop Relay.app`: bundle id `dev.vitruvian.vrelay`
(the identifier vrelay is signed with today), executable `vrelay`,
`LSUIElement` (no Dock icon), and an icon made from `marketing/mark.jpg`.

macOS identifies a program in a bundle by its bundle id and shows its name and
icon. Some services refuse a program with no usage string without asking
(Wand hit this for Bluetooth: `apps/suites/vitruvian-wand/desktop/src/ble.rs`).
So `Info.plist` carries a usage string for every protected resource a remote
call might touch:

- folders: Desktop, Documents, Downloads, removable and network volumes;
- AppleScript;
- camera and microphone;
- contacts, calendars and reminders (all their variants);
- photos, location, Bluetooth, local network and system audio.

Each string says plainly that a program run through Vitruvian Desktop Relay is
asking, as Rex does ("A program running in a Rex terminal wants to …").

Installed layout:

- `~/.local/share/vrelay/Vitruvian Desktop Relay.app`: the bundle.
- `~/.local/share/vrelay/vrelay`: a relative link to
  `Vitruvian Desktop Relay.app/Contents/MacOS/vrelay`. Every existing reference keeps
  working: agent configs, plugin launchers, docs, and the six site data files.
- Both LaunchAgents run the bundle's executable directly, which is what makes
  macOS hold the bundle responsible (Rex's `Rex Server.app/Contents/MacOS/rex`
  launchd job works the same way). They gain
  `AssociatedBundleIdentifiers = dev.vitruvian.vrelay`, so Login Items shows
  the app.

### Release, update and compatibility

The tarball adds the signed `Vitruvian Desktop Relay.app/` and **keeps** the top-level
signed `vrelay`. vrelay 0.1.5 and older update by checking that `vrelay` and
`install` are plain Developer ID signed files, running `vrelay version`, then
running the new `install --from`. `update::check_unpacked` allows extra entries,
and `tarcheck` allows spaces, so an old updater accepts the new tarball, and the
new `install` does the move.

`install`'s sealed payload goes from v2 to v3 and adds a tree hash of the
`.app`. `install --from` verifies the bundle with
`codesign --verify --strict -R=<Developer ID requirement>` and the same team,
before it copies anything.

Notarizing the `.app` needs a change to the release workflow. That is a
protected path, so it goes in its own PR, for James to approve. Until it lands
the bundle is signed but not notarized. That doesn't block anything: the
release is fetched with `curl`, which sets no quarantine flag, so Gatekeeper
never checks it.

The first run after the upgrade is a new program to macOS. Grants made for the
bare binary's path do not carry over, so `vrelay status` says "Permissions:
not set up" until `vrelay permissions` is run. The changelog says so.

### Reading permission state without asking

macOS holds the running agent (`vrelay run`, started by launchd) responsible
for everything it starts. Only that process can see its own grants: a
`vrelay status` in Terminal would read Terminal's. So the agent checks, and
writes the result into `status.json`:

- at start, every 60 seconds, and when nudged (`SIGHUP`, as for reloads);
- through `TCCAccessPreflight` in the private `TCC.framework`, loaded at
  runtime. This is how Rex does it. On this Mac, macOS 27, it answered 0 for
  allowed, 1 for not allowed and 2 for not asked yet, for Full Disk Access,
  Desktop, Documents, Downloads, Screen Recording, Accessibility and Apple
  events, and never showed a dialog (spike, 2026-12-11);
- for "control System Events", through the public
  `AEDeterminePermissionToAutomateTarget` with `askUserIfNeeded = false`;
- if `TCC.framework` cannot be loaded, through the public calls where they
  exist (`AXIsProcessTrusted`, `CGPreflightScreenCaptureAccess`). Anything
  else reads "unknown", never a guess;
- with the responsible program's path, from
  `responsibility_get_pid_responsible_for_pid`, so status can show when
  something other than the bundle is being checked.

### Asking

Every dialog must come from the agent, so that macOS names Vitruvian Desktop Relay.
`vrelay permissions` writes a request file into the state folder, which is
0700 and one of the folders remote calls are refused, then nudges the agent.
The agent acts on each named item:

| Item | What the agent does |
|---|---|
| Desktop, Documents, Downloads | lists the folder once |
| AppleScript | `AEDeterminePermissionToAutomateTarget` for System Events with `askUserIfNeeded = true` |
| Accessibility | `AXIsProcessTrustedWithOptions` with the prompt option |
| Screen Recording | `CGRequestScreenCaptureAccess` |
| Full Disk Access | no dialog exists. The command opens `Privacy_AllFiles` and runs `open -R` on the bundle |

The command then waits up to 2 minutes, reading `status.json`, and prints the
outcome. Remote calls can't make these requests: the request file is in a
folder they can't write to, and neither the MCP tools nor remote tools gain
the ability. Asking changes nothing in `rules.toml`.

### Clearer errors

When a tool result says "Operation not permitted" or `EPERM`, and macOS
doesn't allow the matching permission, vrelay adds one line to the result:
which Settings page and switch to turn on, or "run `vrelay permissions` on the
Mac". This applies to protected folders, Apple events, the screen and
accessibility.

## Not in scope

- A graphical setup window. The session building up-front permissions for the
  other Mac apps owns a shared SwiftUI package. vrelay can adopt it later. The
  terminal flow here works today, where vrelay's setup already happens.
- Pre-approving through device management (MDM), which only managed Macs have.
- Turning on Full Disk Access by default.

## Testing

- Pure parts, run on the Linux CI unit:
  - the plist template;
  - the layout;
  - payload v3;
  - mapping the preflight number to a state;
  - rendering;
  - the error hint;
  - the request file's format;
  - the old-updater compatibility check (the current `check_unpacked` and
    `tarcheck` against the new tarball).
- macOS-only, the FFI: a test that runs only on macOS and reads every service
  without prompting.
- Live check on James's Mac:
  - install the build;
  - check that the agent runs from the bundle and status shows permissions;
  - check that the TCC log names `dev.vitruvian.vrelay` for the agent;
  - check that the login Keychain still works (signed in, no new prompt).
  - The dialogs themselves James clicks: no agent approves a permission
    dialog.
