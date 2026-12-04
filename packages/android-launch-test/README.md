# android-launch-test

## What it gives you

A Bazel test that proves an Android app starts. It installs the APK on an
attached device or emulator, launches one activity, and fails when:

- the activity never draws its first frame;
- the app crashes, Java or native, in its main process or a `pkg:<name>` one
  (read from the crash buffer and from `FATAL EXCEPTION` in the main log);
- any of the app's processes logs a `NoClassDefFoundError` or
  `NoSuchMethodError`, even if the app caught it and kept running;
- the main process dies or is restarted during the 15 seconds after the first
  frame. The test polls about once a second and fails on the first sign.

A crash in another package that only shares the name's prefix
(`com.example.sub` for `com.example`) does not count.

On failure it saves the logcat, the crash buffer, the app's own log and a
screenshot as test outputs.

## When to use it

For every Android app that ships: phone, TV or Wear OS. Compiling proves the
code builds, not that it runs. A missing class after a dependency upgrade
compiles cleanly and only fails on the device. Vitruvian Remote's #2197 was
exactly that, and it reached `main` with every check green.

## When not to use it

It is not a UI test. It does not tap anything or check what the screen shows.
For behaviour, write an instrumentation or Compose test.

## Example

```starlark
load("//packages/android-launch-test:defs.bzl", "android_launch_test")

android_launch_test(
    name = "launch_test",
    apk = ":app.apk",
    app_package = "com.example.app",
    app_activity = ".MainActivity",
)
```

Run it against a booted emulator or a phone:

```sh
bazel test //path/to:launch_test \
  --test_env=ANDROID_HOME --test_env=ANDROID_SERIAL --test_env=PATH \
  --test_output=all
```

Set `ANDROID_SERIAL` when more than one device is attached. In CI, declare a
`pipeline_unit` with `needs_emulator = True` that lists the test; set
`emulator_system_image` for anything that is not a phone (a Wear OS app needs
a Wear OS image).

## Depend on it

Load `android_launch_test` from `//packages/android-launch-test:defs.bzl`. The
runner itself is `//packages/android-launch-test:vitruvian_android_launch_test`.

## Constraints

- The test is `manual`, `no-remote` and `exclusive`: run it by label, on the
  machine holding the device, one launch test at a time.
- The APK must contain an ABI the device runs. The CI emulator is x86_64; an
  emulator on Apple silicon and a phone are arm64-v8a.
- It uninstalls the package first, so the launch is a fresh install, as a new
  user sees it.
- Standard library only, no third-party crates.
