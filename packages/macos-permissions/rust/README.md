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

# macos_permissions (Rust)

Asks macOS what it has allowed this program to do, without popping up a
dialog. The package as a whole, and its Swift half, are described in
[`../README.md`](../README.md).

macOS decides each permission for the *responsible* program: the app that
started this process, or the process itself when launchd started it. So a
program started from Terminal gets Terminal's permissions, not its own.
`responsible_path()` tells you which program that is.

## What it gives you

- `preflight(Service) -> State`: one permission (Full Disk Access, the
  Desktop, Documents and Downloads folders, Accessibility, Screen Recording,
  the microphone, the camera). It never shows a dialog.
- `automation(bundle_id) -> State`: whether this program may control another
  app with Apple Events (AppleScript), for example `com.apple.systemevents`.
  The other app usually has to be running to get an answer.
- `automation_code(bundle_id) -> Option<i32>`: the raw code behind
  `automation` (0, -1743, -1744, or an error). `AE_TARGET_NOT_RUNNING` (-600)
  is what it says when the other app is not running: no answer, which is not a
  "no". A caller that wants to remember the last answer can tell that case
  apart from other failures with it.
- `responsible_path() -> Option<PathBuf>`: the program macOS checks.
- `request_automation(bundle_id)`, `request_accessibility()` and
  `request_screen_capture()`: these *do* ask. Only call them when the person
  in front of the Mac has just said yes to being asked.
- `Report`: a reading of several permissions as JSON,
  `{"checked_at": N, "responsible": "/path" or null, "items": {"<your key>": "<state>"}}`.

A `State` is `allowed`, `not_allowed`, `not_asked` (macOS will show its
dialog the first time) or `unknown`. When macOS gives no clear answer the
result is `unknown`: never a guessed yes or no.

## How it reads them

Raw `extern "C"` calls with no extra crates: TCC's private
`TCCAccessPreflight` (loaded with `dlopen`), `AEDeterminePermissionToAutomateTarget`,
`AXIsProcessTrusted` and `CGPreflightScreenCaptureAccess` (stand-ins when TCC
does not answer), and `responsibility_get_pid_responsible_for_pid`. The
functions that turn their codes into a `State` are plain Rust and are tested
on every platform.

On anything other than macOS, every call returns `unknown` or `None`, so code
that uses the crate still builds and tests on Linux.

## Using it

Depend on `//packages/macos-permissions/rust:macos_permissions` in Bazel. Its
tests run in the consumers' CI units (vrelay lists them), so it has no unit of
its own:

```sh
bazel test //packages/macos-permissions/rust:unit_tests
```
