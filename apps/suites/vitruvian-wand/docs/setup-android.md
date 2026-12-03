# Android Setup Guide

This guide explains how to install Vitruvian Wand on an Android phone, grant restricted accessibility permissions, and configure background permissions.

---

## 1. Install the APK

The simplest way: download `VitruvianWand-X.Y.Z.apk` from the [latest Wand release](https://github.com/VitruvianSoftware/vitruvian-core/releases?q=vitruvian-wand) on the phone and open it (allow installs from your browser when Android asks). To build it yourself instead:

Build and install the Vitruvian Wand universal APK using Bazel and ADB. Building requires `ANDROID_HOME` set to the Android SDK installation path (for example, `/opt/homebrew/share/android-commandlinetools`):

```bash
# Set Android SDK path
export ANDROID_HOME="/opt/homebrew/share/android-commandlinetools"

# Build the universal Android APK
bazel build //apps/suites/vitruvian-wand/android:vitruvian_wand_apk

# Install the APK onto a connected Android device
adb install bazel-bin/apps/suites/vitruvian-wand/android/vitruvian_wand_apk.apk
```

---

### What you will see

Until setup is finished, the **Connection** tab shows a yellow banner saying which step is still missing. Its buttons take you to the right Settings screen. Screenshots are from Wand 0.1.4 on a Pixel Fold emulator, before the accessibility service is turned on and with no controller connected.

| Phone, or a Fold folded | A Fold unfolded, or a tablet |
| --- | --- |
| <img src="images/android-connection-folded.png" alt="Wand's Connection tab on a narrow phone screen: a banner saying the accessibility service is not enabled, with Enable Accessibility and ADB Permission Setup buttons, then the controller status card with Connect, Recalibrate and Scan &amp; Pair buttons." width="280"> | <img src="images/android-connection-unfolded.png" alt="The same Connection tab on a wide screen: the full title VITRUVIAN WAND // AIR MOUSE with a Disconnected chip and a Phone Mode tag, and the buttons laid out on single lines." width="420"> |

On a narrow screen the header shortens to "VITRUVIAN WAND" and buttons wrap onto a second line, so no label is cut off.

---

## 2. Enable Restricted Settings (Android 13+)

On Android 13 and newer, sideloaded applications cannot enable accessibility services by default. If Android shows a "Restricted setting" prompt:

1. Open **Settings > Apps > All apps > Vitruvian Wand**.
2. Tap the **three-dot menu** in the top-right corner.
3. Select **Allow restricted settings**.
4. Authenticate using your device PIN, pattern, or biometric prompt.

---

## 3. Grant Accessibility Service

Vitruvian Wand uses an Accessibility Service to draw the system cursor overlay and dispatch screen touches, swipes, and navigation actions:

1. Open **Settings > Accessibility**.
2. Tap **Vitruvian Wand** under Downloaded Apps.
3. Toggle **Use Vitruvian Wand** to On.
4. Review the accessibility dialogue and tap **Allow**.

Once granted, the overlay pointer appears when the Daydream controller connects.

If you cannot turn the service on from Settings, tap **ADB Permission Setup** in the banner. It opens a screen with a one-time command to run from a computer over ADB, then **Try enable** turns the service on:

<img src="images/android-adb-setup.png" alt="Wand's ADB permission setup screen: the adb shell pm grant command for WRITE_SECURE_SETTINGS, with Copy ADB Command, Try Enable and Open System Settings buttons." width="280">

---

## 4. Grant Runtime Permissions

When you open Vitruvian Wand for the first time, grant the requested runtime permissions:

- **Nearby Devices (`BLUETOOTH_SCAN` / `BLUETOOTH_CONNECT`)**: Required on Android 12+ to discover, pair, and receive sensor data from the Daydream controller.
- **Notifications (`POST_NOTIFICATIONS`)**: Required on Android 13+ to maintain a persistent foreground service with quick Disconnect and Recalibrate controls.

---

## 5. Pair and Connect

1. Hold the **Home button** on the Daydream controller until the LED pulses.
2. Open **Settings > Connected devices > Pair new device** (or use the in-app connection tab).
3. Select **Daydream controller** to complete pairing.
