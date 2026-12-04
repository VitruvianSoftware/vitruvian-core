# Copyright (c) 2026 VitruvianSoftware
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in
# all copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

"""`android_launch_test`: install an APK on a device, start it, fail on a crash."""

load("@rules_rust//rust:defs.bzl", "rust_test")

def android_launch_test(
        name,
        apk,
        app_package,
        app_activity,
        launch_timeout_s = None,
        settle_s = None,
        tags = [],
        **kwargs):
    """Declares a test that proves an Android app starts.

    It installs `apk` on the attached device or emulator, launches
    `app_package/app_activity`, and fails if the activity draws no frame, the
    app crashes (crash buffer or a FATAL EXCEPTION in the main log, from the
    main process or a `pkg:<name>` one), any of its processes logs a
    NoClassDefFoundError or NoSuchMethodError, or the main process dies or
    restarts while it is watched after the first frame.

    The test drives a real device, so it is `manual` (a wildcard `bazel test`
    skips it), `no-remote` (a remote executor has no device, and a cached
    verdict would describe a device rather than the inputs), and `exclusive`
    (two launch tests in one invocation share the device and would install
    over each other). Run it by label with the environment passed through:

        bazel test //path/to:launch_test \\
          --test_env=ANDROID_HOME --test_env=ANDROID_SERIAL --test_env=PATH \\
          --test_output=all

    Args:
      name: the test's name.
      apk: label of the APK file to install, e.g. ":app.apk". Must hold an ABI
        the device runs: x86_64 for the CI emulator, arm64-v8a for an Apple
        silicon emulator or a phone.
      app_package: the installed package name (the applicationId).
      app_activity: the activity to launch, relative (".MainActivity") or
        fully qualified. Matched against ActivityTaskManager's
        "Displayed <package>/<activity>" line, so spell it as the manifest
        does.
      launch_timeout_s: seconds to wait for boot and for the first frame.
        Default 90.
      settle_s: seconds the app is watched after its first frame, polling
        about once a second for a crash (any of its processes) or the main
        process dying or restarting; the first one fails the test. Default 15.
      tags: extra tags, added to the ones above.
      **kwargs: passed to rust_test (e.g. `target_compatible_with`).
    """
    env = {
        "APK": "$(rlocationpath %s)" % apk,
        "APP_PACKAGE": app_package,
        "APP_ACTIVITY": app_activity,
    }
    if launch_timeout_s != None:
        env["LAUNCH_TIMEOUT_S"] = str(launch_timeout_s)
    if settle_s != None:
        env["SETTLE_S"] = str(settle_s)

    rust_test(
        name = name,
        size = "large",
        srcs = [Label("//packages/android-launch-test:src/main.rs")],
        data = [apk],
        edition = "2021",
        env = env,
        rustc_flags = ["-Copt-level=3"],
        tags = [
            # Drives an external device: never hermetic, never cacheable, and
            # not something a wildcard build should pick up.
            "external",
            "manual",
            # MUST run on the machine holding the device. CI passes
            # --config=remote when a BuildBuddy key is present, which once
            # sent Remote's launch test to an executor with no emulator and no
            # adb ("no adb found" beside a healthy emulator). "no-remote"
            # covers remote execution AND remote caching.
            "no-remote",
            "no-sandbox",
            # One device, several tests: run them one at a time.
            "exclusive",
        ] + tags,
        use_libtest_harness = False,
        deps = [Label("//packages/android-launch-test:vitruvian_android_launch_test")],
        **kwargs
    )
