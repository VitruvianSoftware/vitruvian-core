// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import Foundation

/// Static identity of the app, shared by UI, notifications and tooling.
package enum AppInfo {
    package static let name = "Vitruvian Atrium"
    /// The copyright line, exactly as the standard About box shows it: read
    /// from Info.plist's `NSHumanReadableCopyright`, so Settings > About and
    /// the About box never say different things.
    package static var copyright: String {
        Bundle.main.object(forInfoDictionaryKey: "NSHumanReadableCopyright") as? String ?? copyrightNotice
    }
    /// The same line for the bare binary (`--selftest`, the tests), which has
    /// no Info.plist; a test holds it equal to Info.plist's. Vitruvian Atrium is built
    /// on Vorssaint's GPL-3.0 work, whose notice stays (GPL-3.0 §5).
    package static let copyrightNotice = "© 2026 VitruvianSoftware. Portions © 2026 Vorssaint."
    /// Public home of the source, which the GPL obliges us to offer with every
    /// distributed build: this app's folder in the public monorepo, where each
    /// release is a tag (`VitruvianAtriumReleases`).
    package static let repositoryURL = URL(string: "https://github.com/VitruvianSoftware/vitruvian-core/tree/main/apps/desktop/vitruvian-atrium")!
    package static let websiteURL = URL(string: "https://vitruviansoftware.dev")!
    /// What a person who wants to build an extension or tool starts from:
    /// the protocol, the Swift kit and the `vitruvian-tool` command. The
    /// Extensions page links to it under the catalog.
    package static let sdkURL = URL(string: "https://github.com/VitruvianSoftware/vitruvian-sdk")!
    /// Upstream's Discord and X channels belong to upstream. The fork has none
    /// yet, so the Support page's community card and the post-update support
    /// prompt stay hidden, and these links fall back to the repository.
    package static let hasCommunityChannels = false
    /// Donations go through Stripe (infrastructure/pulumi/platform/stripe in the
    /// monorepo). The app opens a stable address on our own site, which forwards
    /// to the current Payment Link, so a replaced link never strands a shipped
    /// build. Settings > Support's Donate button opens it.
    package static let donateURL = URL(string: "https://vitruviansoftware.dev/donate/vitruvian/?src=app-vitruvian-atrium")!
    package static let coffeeURL = donateURL
    package static let discordURL = repositoryURL
    package static let socialURL = repositoryURL

    /// The bundle version. The fallback only applies to the bare binary
    /// (e.g. `--selftest`), never the shipped app, which reads its Info.plist.
    package static var version: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev"
    }

    /// True for the local "Vitruvian Atrium (Developer)" build (bundle id ends in `.dev`).
    /// It is never published and never auto-updates; all work is tested here first.
    package static var isDeveloperBuild: Bool {
        (Bundle.main.bundleIdentifier ?? "").hasSuffix(".dev")
    }

    /// True when the current version is a pre-release (e.g. 3.3.4-beta.1 or 3.3.4-rc.1)
    /// or packaged from the rolling beta channel.
    package static var isBeta: Bool {
        if isDeveloperBuild && UserDefaults.standard.bool(forKey: DefaultsKey.simulateBetaUI) {
            return true
        }
        if releaseChannel?.lowercased() == "beta" {
            return true
        }
        return isPrerelease(version)
    }

    /// Whether a version names a pre-release (e.g. 3.3.4-beta.1 or 3.3.4-rc.1).
    package static func isPrerelease(_ version: String) -> Bool {
        let v = version.lowercased()
        return v.contains("-beta") || v.contains("-rc") || v.contains("-alpha")
    }

    /// The git commit a Developer build was compiled from, e.g. "ed2ebba · 2026-06-15 21:30"
    /// (or with a "-dirty" suffix on the SHA for uncommitted changes). build.sh stamps
    /// this into the Developer bundle only, so you can confirm at a glance that the
    /// running dev app matches the source you are about to change. nil in the official app.
    package static var buildCommit: String? {
        Bundle.main.object(forInfoDictionaryKey: "VitruvianAtriumBuildCommit") as? String
    }

    /// The git commit a packaged release DMG was built from, stamped by `package_release`.
    package static var releaseCommit: String? {
        guard let raw = (Bundle.main.object(forInfoDictionaryKey: "VitruvianAtriumReleaseCommit") as? String)?
            .trimmingCharacters(in: .whitespacesAndNewlines),
              !raw.isEmpty else { return nil }
        return raw
    }

    /// The release channel a packaged release DMG belongs to (`"beta"` or `"production"`).
    package static var releaseChannel: String? {
        guard let raw = (Bundle.main.object(forInfoDictionaryKey: "VitruvianAtriumReleaseChannel") as? String)?
            .trimmingCharacters(in: .whitespacesAndNewlines),
              !raw.isEmpty else { return nil }
        return raw
    }
}
