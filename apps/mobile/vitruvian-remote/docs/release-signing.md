# Release signing

Vitruvian Remote's releases are signed with Vitruvian Software's own release key. Before this,
they were signed with the public Android debug key, which anyone can use, and built debuggable.

**Never lose or replace this key.** Android only installs an update signed by the same key as
the app on the phone. A lost key means no installed copy can ever be updated again; a new one
means everyone reinstalls.

## How a release is signed

Once `release-signing-cert.sha256` (this app's directory) is committed, every release:

1. is built `-c opt`, which our Android rules do not mark debuggable;
2. is aligned and signed with the release key (APK Signature Scheme v2 and v3);
3. is checked with `apksigner verify` and `aapt2 dump badging`, and refused unless the release
   key is its **only** signer, v2 and v3 both verify, and it is not debuggable.

The key reaches only the release job, as secrets of the `vitruvian-remote-release` GitHub
Environment (`main` and `vitruvian-remote-v*` tags only). It never enters Bazel: a key in the
build graph would land in the build cache, which is shared with BuildBuddy. The code is
`tools/src/signing.rs`; publishing is `tools/src/publish.rs`.

While `release-signing-cert.sha256` is absent and the key's secrets are not set, releases keep
the old debug-key path; that is only so this could land before the key existed. Once the secrets
are set, a release without the pin is refused rather than quietly falling back to the debug key.

## Checking a published release

To check what phones are actually offered, after a release:

```bash
ANDROID_HOME=<your Android SDK> bazel run //apps/mobile/vitruvian-remote/tools:verify-release
```

It reads the live update feed the app reads, downloads the APK it names, and passes only if the
file's size and SHA-256 match the feed, it is `dev.vitruvian.remote` at the feed's version, and the
same signing checks as above hold. `--feed <https url>` checks another copy of the feed instead.
Nothing is installed; the download is deleted afterwards, unless you pass `--save <apk>`: then,
only if every check passes, the checked file is kept there, so a phone can be given exactly that
file (for example the one-time reinstall below, over `adb install`).

## Creating the key (once)

**Wait until 0.1.82 is released.** That version tells phones how to move to the new key, and the
release job refuses to run with the key's secrets set but no pin, so `apply` and the pin pull
request go together, after 0.1.82.

```bash
bazel run //tools/sync-env-secrets:unlock
```

```bash
bazel run //tools/sync-env-secrets:bw-pull
```

```bash
bazel run //apps/mobile/vitruvian-remote/tools:release-keygen -- --backup-dir /Volumes/<usb>
```

It needs a JDK on `PATH` (for `keytool`). It writes the keystore and a random password into the
secrets store, an offline copy onto the USB drive, and the certificate's SHA-256 into
`release-signing-cert.sha256`. It refuses to run twice, to write the backup inside the repo, or to
use a store that was not pulled first (pushing an un-pulled store would replace every other
environment's secrets in Bitwarden). Then:

```bash
bazel run //tools/sync-env-secrets:bw-push
```

```bash
bazel run //tools/sync-env-secrets:apply -- vitruvian-remote-release
```

Write the password (in Bitwarden, `vitruvian-remote-release/REMOTE_SIGNING_KEYSTORE_PASSWORD`) on
paper and keep it with the USB drive. Commit `release-signing-cert.sha256` in a pull request right
away; until it merges, a release would stop at the missing pin. The next release is the first one
signed with the key.

If keygen fails partway it removes everything it wrote, so fix the problem and run it again.

## Phones with an older copy

Releases signed with the debug key cannot update to one signed with the release key. Version
0.1.82 and later recognise this and tell the person to uninstall, reinstall from
vitruviansoftware.dev, and pair their Mac again; that version must be out before the first
release on the new key.

## Registering the package with Google

The Android Developer Console asks for a small APK, signed with the key, that contains a text
snippet it gives you. Save the snippet exactly as given to a file, then:

```bash
bazel run //apps/mobile/vitruvian-remote/tools:ownership-proof -- --token-file <snippet-file> --out ~/Desktop/ownership-proof.apk
```

It uses the key in the local secrets store and needs `ANDROID_HOME`. The snippet goes into
`assets/adi-registration.properties`; if the console names a different file, add
`--asset-name <name>`.
